// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{execution, DbConnection, InternalHookRegistration, SubscriptionRow};
use crate::hooks::{DomainEvent, DomainTransition};
use crate::persistence::schema::{hook_counters as counters, hook_timers as timers};
use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use diesel::prelude::*;

pub(super) fn reset(connection: &mut DbConnection, hook: &InternalHookRegistration) -> Result<()> {
    diesel::delete(
        timers::table
            .filter(timers::project_id.eq(&hook.project_id))
            .filter(timers::hook_id.eq(&hook.hook_id)),
    )
    .execute(connection)?;
    diesel::delete(
        counters::table
            .filter(counters::project_id.eq(&hook.project_id))
            .filter(counters::hook_id.eq(&hook.hook_id)),
    )
    .execute(connection)?;
    Ok(())
}

pub(super) fn due(
    connection: &mut DbConnection,
    subscription: &SubscriptionRow,
    now: DateTime<Utc>,
    limit: i64,
) -> QueryResult<Vec<i64>> {
    timers::table
        .filter(timers::project_id.eq(&subscription.project_id))
        .filter(timers::hook_id.eq(&subscription.hook_id))
        .filter(timers::due_at.le(execution::timestamp(now)))
        .order((timers::due_at, timers::event_id))
        .select(timers::event_id)
        .limit(limit)
        .load(connection)
}

pub(super) fn schedule(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    id: i64,
    due: DateTime<Utc>,
) -> Result<()> {
    diesel::insert_into(timers::table)
        .values((
            timers::project_id.eq(&hook.project_id),
            timers::hook_id.eq(&hook.hook_id),
            timers::event_id.eq(id),
            timers::due_at.eq(execution::timestamp(due)),
        ))
        .execute(connection)?;
    Ok(())
}

pub(super) fn remove(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    id: i64,
) -> Result<()> {
    diesel::delete(timers::table.find((&hook.project_id, &hook.hook_id, id)))
        .execute(connection)?;
    Ok(())
}

pub(super) fn evaluate_count(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    event: &mut DomainTransition,
) -> Result<bool> {
    let count = next_count(connection, hook, &event.subject_id)?;
    event.previous_count = Some(count - 1);
    event.count = Some(count);
    hook.condition().matches(event)
}

fn next_count(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    subject: &str,
) -> Result<u64> {
    let previous = counters::table
        .find((&hook.project_id, &hook.hook_id, subject))
        .select(counters::occurrences)
        .first::<i64>(connection)
        .optional()?
        .unwrap_or(0);
    Ok(u64::try_from(
        previous.checked_add(1).context("hook count overflow")?,
    )?)
}

pub(super) fn save_count(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    subject: &str,
    count: u64,
) -> Result<()> {
    let value = i64::try_from(count)?;
    diesel::insert_into(counters::table)
        .values((
            counters::project_id.eq(&hook.project_id),
            counters::hook_id.eq(&hook.hook_id),
            counters::subject_id.eq(subject),
            counters::occurrences.eq(value),
        ))
        .on_conflict((
            counters::project_id,
            counters::hook_id,
            counters::subject_id,
        ))
        .do_update()
        .set(counters::occurrences.eq(value))
        .execute(connection)?;
    Ok(())
}

pub(super) fn evaluate_deadline(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
    event_id: i64,
    event: &mut DomainTransition,
    now: DateTime<Utc>,
) -> Result<bool> {
    let super::Condition::Elapsed { seconds, .. } = hook.condition() else {
        unreachable!("deadlines apply only to elapsed conditions");
    };
    let Some(due) = event
        .occurred_at
        .checked_add_signed(TimeDelta::seconds(i64::from(seconds)))
    else {
        return Ok(false);
    };
    if due > now {
        schedule(connection, hook, event_id, due)?;
        return Ok(false);
    }
    event.elapsed_seconds = Some((now - event.occurred_at).num_seconds() as u64);
    still_active(connection, hook.event, event)
}

/// Recheck authoritative evidence under the enqueue transaction, even when the
/// timer was first processed after an outage or delayed by queue pressure.
macro_rules! open_subject {
    ($table:ident, $connection:expr, $project:expr, $subject:expr) => {{
        let subject = $table::table
            .find($subject)
            .filter($table::project_id.eq($project))
            .filter($table::status.eq("open"));
        Ok(diesel::select(diesel::dsl::exists(subject)).get_result($connection)?)
    }};
}

fn still_active(
    connection: &mut DbConnection,
    event: DomainEvent,
    fact: &DomainTransition,
) -> Result<bool> {
    use crate::persistence::{
        schema::{conflicts, papercuts, sessions},
        tickets, work_history,
    };
    let project = &fact.project_id;
    let subject = &fact.subject_id;
    match event {
        DomainEvent::TicketOpened => tickets::ticket_still_open(connection, project, subject),
        DomainEvent::WorkStarted => work_history::activity_still_running(
            connection,
            project,
            subject,
            fact.occurred_at,
            &fact.state,
        ),
        DomainEvent::SosIssueChanged | DomainEvent::SosReportCount
            if !matches!(fact.state.as_str(), "resolved" | "deprecated") =>
        {
            issue_still_open(connection, fact)
        }
        DomainEvent::PapercutReported => open_subject!(papercuts, connection, project, subject),
        DomainEvent::ConflictChanged if matches!(fact.state.as_str(), "detected" | "reopened") => {
            open_subject!(conflicts, connection, project, subject)
        }
        DomainEvent::SessionSeen => {
            let session = sessions::table
                .find((project, subject))
                .filter(sessions::status.eq("active"));
            Ok(diesel::select(diesel::dsl::exists(session)).get_result(connection)?)
        }
        _ => Ok(true),
    }
}

fn issue_still_open(connection: &mut DbConnection, fact: &DomainTransition) -> Result<bool> {
    use crate::persistence::schema::{sos_issue_lifecycle as lifecycle, sos_issues as issues};
    let closed = lifecycle::table
        .filter(lifecycle::project_id.eq(&fact.project_id))
        .filter(lifecycle::issue_id.eq(&fact.subject_id))
        .filter(lifecycle::transition.ne("reopened"))
        .filter(lifecycle::created_at.ge(fact.occurred_at.to_rfc3339()));
    let issue = issues::table
        .find(&fact.subject_id)
        .filter(issues::project_id.eq(&fact.project_id))
        .filter(issues::status.eq("open"));
    Ok(diesel::select(
        diesel::dsl::exists(issue).and(diesel::dsl::not(diesel::dsl::exists(closed))),
    )
    .get_result(connection)?)
}
