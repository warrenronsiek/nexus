// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
use super::{jobs, runs, timestamp, DbConnection, QueueSubmission};
use chrono::{DateTime, Utc};
use diesel::{dsl::exists, prelude::*};

const MAX_OPEN_RUNS: i64 = 1024;
const MAX_OPEN_PROJECT_RUNS: i64 = 256;
const MAX_OPEN_HOOK_RUNS: i64 = 64;
const MAX_OPEN_WEBHOOK_RUNS: i64 = 32;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ExecutionQueueFull {
    #[error("controller execution queue is full")]
    Controller,
    #[error("project execution queue is full")]
    Project,
    #[error("hook execution queue is full")]
    Hook,
    #[error("webhook source execution queue is full")]
    WebhookSource,
}

#[diesel::dsl::auto_type]
fn open_runs<'a>(instant: &'a str) -> _ {
    let states: [&'static str; 3] = ["queued", "leased", "running"];
    let open_job = jobs::table
        .filter(jobs::project_id.eq(runs::project_id))
        .filter(jobs::run_id.eq(runs::id))
        .filter(jobs::status.eq_any(states));
    runs::table
        .filter(runs::deadline.gt(instant))
        .filter(diesel::dsl::exists(open_job))
}

// Evaluate admission only for a new receipt, under the same writer guard as
// the subsequent insert. Waiting followers always have a live predecessor.
pub(super) fn check(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let instant = timestamp(now);
    check_project(connection, submission, &instant)?;
    let controller = open_runs(&instant)
        .select(runs::id)
        .limit(1)
        .offset(MAX_OPEN_RUNS - 1);
    if diesel::select(exists(controller)).get_result::<bool>(connection)? {
        return Err(ExecutionQueueFull::Controller.into());
    }
    check_webhook(connection, submission, &instant)
}

fn check_project(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    instant: &str,
) -> anyhow::Result<()> {
    let project = || {
        open_runs(instant)
            .filter(runs::project_id.eq(&submission.project_id))
            .select(runs::id)
    };
    let hook = project().filter(runs::hook_id.eq(&submission.hook_id));
    if diesel::select(exists(hook.limit(1).offset(MAX_OPEN_HOOK_RUNS - 1)))
        .get_result::<bool>(connection)?
    {
        return Err(ExecutionQueueFull::Hook.into());
    }
    if diesel::select(exists(project().limit(1).offset(MAX_OPEN_PROJECT_RUNS - 1)))
        .get_result::<bool>(connection)?
    {
        return Err(ExecutionQueueFull::Project.into());
    }
    Ok(())
}

fn check_webhook(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    instant: &str,
) -> anyhow::Result<()> {
    if submission.delivery_id.starts_with("webhook:") {
        let receipts = open_runs(instant)
            .filter(runs::source.eq(&submission.source))
            .filter(runs::delivery_id.like("webhook:%"))
            .select(runs::id)
            .limit(1)
            .offset(MAX_OPEN_WEBHOOK_RUNS - 1);
        if diesel::select(exists(receipts)).get_result::<bool>(connection)? {
            return Err(ExecutionQueueFull::WebhookSource.into());
        }
    }
    Ok(())
}
