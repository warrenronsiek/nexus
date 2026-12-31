// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::consume_internal_hook_batch
// @boundary committed-event-json: decode only the bounded, service-owned transition kind.
mod cooldown;
mod firing;
mod pending;
mod rows;
mod subscription_reads;
#[cfg(test)]
mod tests;

pub(super) use rows::{CounterRow, FiringRow, RevisionRow, SubscriptionRow, TimerRow};

use super::{
    backend::DbConnection,
    execution,
    schema::{
        events, papercut_hook_firings as firings, papercut_hook_revisions as revisions,
        papercut_hook_subscriptions as subscriptions, papercut_upvotes, papercuts,
    },
    store::append_event,
    transaction::{transaction, TransactionMode},
    Store,
};
use crate::hooks::{
    Condition, CountField, DomainEvent, DomainFact, DomainTransition, InternalHookRegistration,
    PapercutTransition, PAPERCUT_TRANSITION_KIND,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, TimeDelta, Utc};
use diesel::{
    dsl::{exists, max},
    prelude::*,
};

const MAX_TRANSITIONS_PER_BATCH: i64 = 8;
const QUEUE_RETRY_SECONDS: i64 = 5;

pub(super) fn publish(
    connection: &mut DbConnection,
    project: &str,
    fact: DomainFact,
) -> Result<()> {
    if listening(connection, project, fact.event)? {
        publish_subscribed(connection, project, fact)?;
    }
    Ok(())
}

pub(super) fn publish_subscribed(
    connection: &mut DbConnection,
    project: &str,
    fact: DomainFact,
) -> Result<()> {
    let event = fact.event;
    let transition = DomainTransition::new(project, fact);
    transition.validate(event)?;
    append_event(connection, project, None, event.storage_kind(), transition)
}

pub(super) fn records_papercut_changes(
    connection: &mut DbConnection,
    project: &str,
) -> Result<bool> {
    listening(connection, project, DomainEvent::PapercutUpvoteCountChanged)
}

pub(super) fn listening(
    connection: &mut DbConnection,
    project: &str,
    event: DomainEvent,
) -> Result<bool> {
    Ok(diesel::select(exists(
        subscriptions::table
            .filter(subscriptions::project_id.eq(project))
            .filter(subscriptions::event_kind.eq(event.storage_kind()))
            .filter(subscriptions::enabled),
    ))
    .get_result(connection)?)
}

pub(super) fn count_papercut_votes(
    connection: &mut DbConnection,
    project: &str,
    subject: &str,
) -> Result<u64> {
    let count: i64 = papercut_upvotes::table
        .filter(papercut_upvotes::project_id.eq(project))
        .filter(papercut_upvotes::papercut_id.eq(subject))
        .count()
        .get_result(connection)?;
    Ok(u64::try_from(count)?)
}

pub(super) fn publish_papercut_transition(
    connection: &mut DbConnection,
    transition: PapercutTransition,
) -> Result<()> {
    append_event(
        connection,
        &transition.project_id,
        None,
        PAPERCUT_TRANSITION_KIND,
        &transition,
    )
}

impl Store {
    pub fn install_papercut_hook(&mut self, hook: &InternalHookRegistration) -> Result<()> {
        self.install_internal_hook(hook)
    }

    pub fn install_internal_hook(&mut self, hook: &InternalHookRegistration) -> Result<()> {
        let definition = serde_json::to_string(hook)?;
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| install(connection, hook, &definition),
        )
    }

    pub fn consume_papercut_hook_batch(&mut self, now: DateTime<Utc>) -> Result<usize> {
        self.consume_internal_hook_batch(now)
    }

    pub fn consume_internal_hook_batch(&mut self, now: DateTime<Utc>) -> Result<usize> {
        let instant = execution::timestamp(now);
        let Some(subscription) = due_subscription(&mut self.connection, &instant)? else {
            return Ok(0);
        };
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| {
                // Re-read under the writer guard. A concurrent consumer or operator can
                // advance the cursor, change the revision, or pause the subscription.
                let current = subscriptions::table
                    .find((&subscription.project_id, &subscription.hook_id))
                    .select(SubscriptionRow::as_select())
                    .first(connection)?;
                if current.due_at(&instant) {
                    consume(connection, &current, now)
                } else {
                    Ok(0)
                }
            },
        )
    }
}

fn install(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    definition: &str,
) -> Result<()> {
    let key = (&hook.project_id, &hook.hook_id);
    let current = subscriptions::table
        .find(key)
        .select(subscriptions::revision)
        .first::<String>(connection)
        .optional()?;
    if current.as_deref() == Some(hook.revision.as_str()) {
        return Ok(());
    }
    upsert_subscription(connection, hook, definition)
}

fn upsert_subscription(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    definition: &str,
) -> Result<()> {
    pending::reset(connection, hook)?;
    let watermark = events::table
        .filter(events::project_id.eq(&hook.project_id))
        .select(max(events::id))
        .first::<Option<i64>>(connection)?
        .unwrap_or(0);
    let revision = RevisionRow::new(hook, definition);
    diesel::insert_into(revisions::table)
        .values(&revision)
        .on_conflict_do_nothing()
        .execute(connection)?;
    let subscription = SubscriptionRow::new(hook, watermark);
    diesel::insert_into(subscriptions::table)
        .values(&subscription)
        .on_conflict((subscriptions::project_id, subscriptions::hook_id))
        .do_update()
        .set((
            subscriptions::revision.eq(&hook.revision),
            subscriptions::enabled.eq(hook.enabled),
            subscriptions::event_kind.eq(hook.event.storage_kind()),
            subscriptions::cursor.eq(watermark),
            subscriptions::retry_after.eq(None::<String>),
            subscriptions::served_at.eq(None::<String>),
        ))
        .execute(connection)?;
    Ok(())
}

fn due_subscription(
    connection: &mut DbConnection,
    instant: &str,
) -> QueryResult<Option<SubscriptionRow>> {
    let next_transition = events::table
        .filter(events::project_id.eq(subscriptions::project_id))
        .filter(events::kind.eq(subscriptions::event_kind))
        .filter(events::id.gt(subscriptions::cursor));
    use super::schema::hook_timers as timers;
    let due = timers::table
        .filter(timers::project_id.eq(subscriptions::project_id))
        .filter(timers::hook_id.eq(subscriptions::hook_id))
        .filter(timers::due_at.le(instant));
    subscriptions::table
        .filter(subscriptions::enabled)
        .filter(
            subscriptions::retry_after
                .is_null()
                .or(subscriptions::retry_after.le(instant)),
        )
        .filter(exists(next_transition).or(exists(due)))
        .order((
            subscriptions::served_at.is_not_null(),
            subscriptions::served_at,
            subscriptions::cursor,
            subscriptions::project_id,
            subscriptions::hook_id,
        ))
        .select(SubscriptionRow::as_select())
        .first(connection)
        .optional()
}

fn consume(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
    now: DateTime<Utc>,
) -> Result<usize> {
    let hook = load_definition(connection, subscription)?;
    let (timers, events) = load_transitions(connection, subscription, now)?;
    let mut fired = 0;
    let mut cursor = subscription.cursor;
    let mut retry_at = None;
    for transition in events {
        match evaluate(connection, &hook, &transition, now)? {
            Evaluation::Processed { matched } => {
                fired += usize::from(matched);
                if timers {
                    pending::remove(connection, &hook, transition.id)?;
                } else {
                    cursor = transition.id;
                }
            }
            Evaluation::RetryAt(instant) => {
                retry_at = Some(instant);
                break;
            }
        }
    }
    save_cursor(connection, subscription, cursor, retry_at, now)?;
    Ok(fired)
}

fn load_definition(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
) -> Result<InternalHookRegistration> {
    let definition: String = revisions::table
        .find((
            &subscription.project_id,
            &subscription.hook_id,
            &subscription.revision,
        ))
        .select(revisions::definition)
        .first(connection)?;
    let hook: InternalHookRegistration = serde_json::from_str(&definition)?;
    ensure!(
        subscription.event_kind == hook.event.storage_kind(),
        "hook source mismatch"
    );
    Ok(hook)
}

#[derive(Queryable)]
struct CommittedTransition {
    id: i64,
    payload: String,
}

fn load_transitions(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
    now: DateTime<Utc>,
) -> QueryResult<(bool, Vec<CommittedTransition>)> {
    let timers = pending::due(connection, subscription, now, MAX_TRANSITIONS_PER_BATCH)?;
    let source = events::table
        .filter(events::project_id.eq(&subscription.project_id))
        .filter(events::kind.eq(&subscription.event_kind))
        .select((events::id, events::payload_json));
    if timers.is_empty() {
        source
            .filter(events::id.gt(subscription.cursor))
            .order(events::id)
            .limit(MAX_TRANSITIONS_PER_BATCH)
            .load(connection)
            .map(|rows| (false, rows))
    } else {
        source
            .filter(events::id.eq_any(timers))
            .order(events::id)
            .load(connection)
            .map(|rows| (true, rows))
    }
}

fn save_cursor(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
    cursor: i64,
    retry_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<()> {
    diesel::update(subscriptions::table.find((&subscription.project_id, &subscription.hook_id)))
        .set((
            subscriptions::cursor.eq(cursor),
            subscriptions::served_at.eq(execution::timestamp(now)),
            subscriptions::retry_after.eq(retry_at.map(execution::timestamp)),
        ))
        .execute(connection)?;
    Ok(())
}

enum Evaluation {
    Processed { matched: bool },
    RetryAt(DateTime<Utc>),
}

struct Candidate {
    event_id: i64,
    key: String,
    submission: crate::execution::QueueSubmission,
    evaluation: Option<String>,
}

impl CommittedTransition {
    fn fingerprint(&self) -> String {
        blake3::hash(self.payload.as_bytes()).to_hex().to_string()
    }

    fn domain(&self, hook: &InternalHookRegistration) -> Result<DomainTransition> {
        let event: DomainTransition = serde_json::from_str(&self.payload)?;
        event.validate(hook.event)?;
        ensure!(
            event.project_id == hook.project_id,
            "internal event project mismatch"
        );
        Ok(event)
    }
}

fn evaluate(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    transition: &CommittedTransition,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    if hook.event == DomainEvent::PapercutUpvoteCountChanged {
        return evaluate_papercut(connection, hook, transition, now);
    }
    let mut event = transition.domain(hook)?;
    let condition = hook.condition();
    let decision = match condition {
        _ if !condition.accepts_state(&event.state) => Ok(false),
        Condition::Elapsed { .. } => {
            pending::evaluate_deadline(connection, hook, transition.id, &mut event, now)
        }
        Condition::ThresholdCrossing {
            field: CountField::Count,
            ..
        } => pending::evaluate_count(connection, hook, &mut event),
        _ => condition.matches(&event),
    };
    let result = if decision? {
        evaluate_fact(connection, hook, transition, &event, now)?
    } else {
        Evaluation::Processed { matched: false }
    };
    if let (Some(count), Evaluation::Processed { .. }) = (event.count, &result) {
        pending::save_count(connection, hook, &event.subject_id, count)?;
    }
    Ok(result)
}

fn evaluate_papercut(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    transition: &CommittedTransition,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    let mut event: PapercutTransition = serde_json::from_str(&transition.payload)?;
    if !papercut_matches(connection, hook, &mut event)? {
        return Ok(Evaluation::Processed { matched: false });
    }
    let submission = hook.submission(&event, &event.transition_id, transition.fingerprint())?;
    commit_firing(
        connection,
        hook,
        Candidate {
            event_id: transition.id,
            key: event.papercut_id,
            submission,
            evaluation: None,
        },
        now,
    )
}

fn evaluate_fact(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    transition: &CommittedTransition,
    event: &DomainTransition,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    // Edits to actions and policy preserve the receipt for the same trigger.
    let identity = if hook.per_event {
        &event.transition_id
    } else {
        &event.subject_id
    };
    let key = crate::identity::stable_id(&[
        hook.event.name(),
        &serde_json::to_string(&hook.condition())?,
        identity,
    ]);
    let existing = firings::table.find((&hook.project_id, &hook.hook_id, hook.threshold, &key));
    if diesel::select(exists(existing)).get_result(connection)? {
        return Ok(Evaluation::Processed { matched: false });
    }
    let candidate = Candidate {
        event_id: transition.id,
        key,
        submission: hook.submission(event, &event.transition_id, transition.fingerprint())?,
        evaluation: Some(serde_json::to_string(event)?),
    };
    commit_firing(connection, hook, candidate, now)
}

fn commit_firing(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    candidate: Candidate,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    if let Some(instant) = cooldown::next_firing_at(connection, hook, now)? {
        return Ok(Evaluation::RetryAt(instant));
    }
    let run_id = match execution::enqueue(connection, &candidate.submission, now) {
        Ok(run) => run,
        Err(error) if error.is::<execution::ExecutionQueueFull>() => {
            return Ok(Evaluation::RetryAt(
                now + TimeDelta::seconds(QUEUE_RETRY_SECONDS),
            ));
        }
        Err(error) => return Err(error),
    };
    let firing = FiringRow::new(
        hook,
        &candidate.key,
        candidate.event_id,
        run_id,
        candidate.evaluation,
    );
    diesel::insert_into(firings::table)
        .values(&firing)
        .execute(connection)?;
    Ok(Evaluation::Processed { matched: true })
}

fn papercut_matches(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    event: &mut PapercutTransition,
) -> Result<bool> {
    if event.project_id != hook.project_id || !event.crosses(hook.threshold as u64) {
        return Ok(false);
    }
    event.papercut_id = canonical_subject(connection, event)?;
    Ok(!fired_for_subject(connection, hook, &event.papercut_id)?)
}

fn canonical_subject(
    connection: &mut DbConnection,
    event: &PapercutTransition,
) -> QueryResult<String> {
    let target: Option<String> = papercuts::table
        .find(&event.papercut_id)
        .filter(papercuts::project_id.eq(&event.project_id))
        .select(papercuts::consolidated_into)
        .first(connection)?;
    Ok(target.unwrap_or_else(|| event.papercut_id.clone()))
}

fn fired_for_subject(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    subject: &str,
) -> QueryResult<bool> {
    // Consolidation flattens aliases in the registry transaction. Include old
    // firing subjects in the canonical scope without rewriting immutable receipts.
    let aliases = papercuts::table
        .filter(papercuts::project_id.eq(&hook.project_id))
        .filter(
            papercuts::consolidated_into
                .eq(subject)
                .or(papercuts::id.eq(subject)),
        )
        .select(papercuts::id);
    diesel::select(exists(
        firings::table
            .filter(firings::project_id.eq(&hook.project_id))
            .filter(firings::hook_id.eq(&hook.hook_id))
            .filter(firings::threshold.eq(hook.threshold))
            .filter(firings::subject_id.eq_any(aliases)),
    ))
    .get_result(connection)
}
