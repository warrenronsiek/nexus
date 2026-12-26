// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::consume_papercut_hook_batch
// @boundary committed-event-json: decode only the bounded, service-owned transition kind.
mod cooldown;
mod firing;
mod rows;
mod subscription_reads;

pub(super) use rows::{FiringRow, RevisionRow, SubscriptionRow};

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
use crate::hooks::{PapercutHookRegistration, PapercutTransition, PAPERCUT_TRANSITION_KIND};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use diesel::{
    dsl::{exists, max},
    prelude::*,
};

const MAX_TRANSITIONS_PER_BATCH: i64 = 8;
const QUEUE_RETRY_SECONDS: i64 = 5;

pub(super) fn records_papercut_changes(
    connection: &mut DbConnection,
    project: &str,
) -> Result<bool> {
    Ok(diesel::select(exists(
        subscriptions::table
            .filter(subscriptions::project_id.eq(project))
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
    pub fn install_papercut_hook(&mut self, hook: &PapercutHookRegistration) -> Result<()> {
        let definition = serde_json::to_string(hook)?;
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| install(connection, hook, &definition),
        )
    }

    pub fn consume_papercut_hook_batch(&mut self, now: DateTime<Utc>) -> Result<usize> {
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
    hook: &PapercutHookRegistration,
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
    hook: &PapercutHookRegistration,
    definition: &str,
) -> Result<()> {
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
            subscriptions::cursor.eq(watermark),
            subscriptions::retry_after.eq(None::<String>),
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
        .filter(events::kind.eq(PAPERCUT_TRANSITION_KIND))
        .filter(events::id.gt(subscriptions::cursor));
    subscriptions::table
        .filter(subscriptions::enabled)
        .filter(
            subscriptions::retry_after
                .is_null()
                .or(subscriptions::retry_after.le(instant)),
        )
        .filter(exists(next_transition))
        .order((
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
    let events = load_transitions(connection, subscription)?;
    let mut fired = 0;
    let mut cursor = subscription.cursor;
    let mut retry_at = None;
    for transition in events {
        match evaluate(connection, &hook, &transition, now)? {
            Evaluation::Processed { matched } => {
                fired += usize::from(matched);
                cursor = transition.id;
            }
            Evaluation::RetryAt(instant) => {
                retry_at = Some(instant);
                break;
            }
        }
    }
    save_cursor(connection, subscription, cursor, retry_at)?;
    Ok(fired)
}

fn load_definition(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
) -> Result<PapercutHookRegistration> {
    let definition: String = revisions::table
        .find((
            &subscription.project_id,
            &subscription.hook_id,
            &subscription.revision,
        ))
        .select(revisions::definition)
        .first(connection)?;
    Ok(serde_json::from_str(&definition)?)
}

#[derive(Queryable)]
struct CommittedTransition {
    id: i64,
    payload: String,
}

fn load_transitions(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
) -> QueryResult<Vec<CommittedTransition>> {
    events::table
        .filter(events::project_id.eq(&subscription.project_id))
        .filter(events::kind.eq(PAPERCUT_TRANSITION_KIND))
        .filter(events::id.gt(subscription.cursor))
        .order(events::id)
        .limit(MAX_TRANSITIONS_PER_BATCH)
        .select((events::id, events::payload_json))
        .load(connection)
}

fn save_cursor(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
    cursor: i64,
    retry_at: Option<DateTime<Utc>>,
) -> Result<()> {
    diesel::update(subscriptions::table.find((&subscription.project_id, &subscription.hook_id)))
        .set((
            subscriptions::cursor.eq(cursor),
            subscriptions::retry_after.eq(retry_at.map(execution::timestamp)),
        ))
        .execute(connection)?;
    Ok(())
}

enum Evaluation {
    Processed { matched: bool },
    RetryAt(DateTime<Utc>),
}

fn evaluate(
    connection: &mut DbConnection,
    hook: &PapercutHookRegistration,
    transition: &CommittedTransition,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    let mut event: PapercutTransition = serde_json::from_str(&transition.payload)?;
    let Some(subject) = firing_subject(connection, hook, &event)? else {
        return Ok(Evaluation::Processed { matched: false });
    };
    if let Some(instant) = cooldown::next_firing_at(connection, hook, now)? {
        return Ok(Evaluation::RetryAt(instant));
    }
    event.papercut_id = subject;
    commit_firing(connection, hook, transition, &event, now)
}

fn commit_firing(
    connection: &mut DbConnection,
    hook: &PapercutHookRegistration,
    transition: &CommittedTransition,
    event: &PapercutTransition,
    now: DateTime<Utc>,
) -> Result<Evaluation> {
    let fingerprint = blake3::hash(transition.payload.as_bytes())
        .to_hex()
        .to_string();
    let submission = hook.submission(event, fingerprint)?;
    let run_id = match execution::enqueue(connection, &submission, now) {
        Ok(run) => run,
        Err(error) if error.is::<execution::ExecutionQueueFull>() => {
            return Ok(Evaluation::RetryAt(
                now + TimeDelta::seconds(QUEUE_RETRY_SECONDS),
            ));
        }
        Err(error) => return Err(error),
    };
    let firing = FiringRow::new(hook, &event.papercut_id, transition.id, run_id);
    diesel::insert_into(firings::table)
        .values(&firing)
        .execute(connection)?;
    Ok(Evaluation::Processed { matched: true })
}

fn firing_subject(
    connection: &mut DbConnection,
    hook: &PapercutHookRegistration,
    event: &PapercutTransition,
) -> Result<Option<String>> {
    if !hook.matches_transition(event)? {
        return Ok(None);
    }
    let subject = canonical_subject(connection, event)?;
    Ok((!fired_for_subject(connection, hook, &subject)?).then_some(subject))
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
    hook: &PapercutHookRegistration,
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
