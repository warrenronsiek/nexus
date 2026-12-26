// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::enqueue_execution
// @entrypoint Store::lease_execution
// @boundary execution-store: encode typed action inputs in portable job rows.
mod admission;
pub(crate) use admission::ExecutionQueueFull;
mod cancellation;
mod capacity;
mod delivery;
pub(super) use cancellation::CancellationRow;
pub(super) use delivery::DeliveryLinkRow;
mod event_receipts;
pub(super) use event_receipts::replay_execution_in;
pub(super) use event_receipts::EventReceiptRow;
mod evidence;
pub(super) use evidence::EvidenceRow;
mod expiry;
mod inspection;
mod progression;
use capacity::next_job;
use progression::progress_run;
mod related;
mod remote;
mod rows;
mod timeline;
use timeline::Timeline;
pub(super) use timeline::TransitionRow;
mod run_history;

pub(super) use rows::{AttemptRow, JobRow, RunRow};

use super::{
    backend::DbConnection,
    schema::{execution_attempts as attempts, execution_jobs as jobs, execution_runs as runs},
    transaction::{transaction, TransactionMode},
    Store,
};
use crate::execution::{
    Completion, ExecutionFence, ExecutionHeartbeat, ExecutionLease, QueueSubmission, RunnerOffer,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use diesel::prelude::*;
use uuid::Uuid;

const LEASE_SECONDS: i64 = 60;
const EMPTY_INPUTS: &str = "{}";
const TERMINAL_STATES: [&str; 5] = ["succeeded", "failed", "cancelled", "interrupted", "expired"];

pub(super) fn purge_terminal_inputs(connection: &mut DbConnection) -> QueryResult<usize> {
    diesel::update(
        jobs::table
            .filter(jobs::status.eq_any(TERMINAL_STATES))
            .filter(jobs::inputs_json.ne(EMPTY_INPUTS)),
    )
    .set(jobs::inputs_json.eq(EMPTY_INPUTS))
    .execute(connection)
}

#[derive(serde::Serialize)]
pub(crate) struct ExecutionEnqueueReceipt {
    pub run_id: Uuid,
    pub duplicate: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("delivery ID already has different execution inputs")]
pub(crate) struct ConflictingExecutionDelivery;

enum LeasePhase {
    Pending,
    Running,
}

impl Store {
    fn write_execution<T>(
        &mut self,
        operation: impl FnOnce(&mut DbConnection) -> Result<T>,
    ) -> Result<T> {
        transaction(&mut self.connection, TransactionMode::Immediate, operation)
    }

    pub fn enqueue_execution(
        &mut self,
        submission: &QueueSubmission,
        now: DateTime<Utc>,
    ) -> Result<Uuid> {
        self.write_execution(|connection| enqueue(connection, submission, now))
    }

    pub(crate) fn enqueue_execution_receipt(
        &mut self,
        submission: &QueueSubmission,
        now: DateTime<Utc>,
    ) -> Result<ExecutionEnqueueReceipt> {
        self.write_execution(|connection| enqueue_receipt(connection, submission, now))
    }

    pub fn lease_execution(
        &mut self,
        offer: &RunnerOffer,
        now: DateTime<Utc>,
    ) -> Result<Option<ExecutionLease>> {
        offer.validate()?;
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| offer_job(connection, offer, None, now),
        )
    }

    pub fn start_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| start_execution(connection, fence, now),
        )
    }

    pub fn unstarted_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<ExecutionLease> {
        unstarted_execution(&mut self.connection, fence, now)
    }

    pub fn renew_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>> {
        self.renew_lease(fence, now, LeasePhase::Running)
    }

    pub fn renew_unstarted_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>> {
        self.renew_lease(fence, now, LeasePhase::Pending)
    }

    fn renew_lease(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
        phase: LeasePhase,
    ) -> Result<DateTime<Utc>> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| renew_lease(connection, fence, now, phase),
        )
    }

    pub fn interrupt_expired_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| {
                let attempt = fenced_attempt(connection, fence)?;
                if attempt.result.is_some() {
                    return Ok(true);
                }
                if now < attempt.expires_at.parse::<DateTime<Utc>>()? {
                    return Ok(false);
                }
                interrupt(connection, fence, &attempt, now)?;
                Ok(true)
            },
        )
    }

    /// Renew a running lease and return the controller's persisted cancellation intent.
    pub fn heartbeat_execution(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<ExecutionHeartbeat> {
        self.write_execution(|connection| running_heartbeat(connection, fence, now))
    }

    pub fn complete_execution(
        &mut self,
        fence: &ExecutionFence,
        completion: Completion,
        now: DateTime<Utc>,
    ) -> Result<()> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| complete(connection, fence, completion, now),
        )
    }
}

fn offer_job(
    connection: &mut DbConnection,
    offer: &RunnerOffer,
    group: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<ExecutionLease>> {
    next_job(connection, offer, group, now)?
        .map(|job| lease(connection, offer, job, now))
        .transpose()
}

fn start_execution(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>> {
    let attempt = fenced_attempt(connection, fence)?;
    let expires_at = attempt.expires_at.parse::<DateTime<Utc>>()?;
    ensure!(
        attempt.result.is_none() && now < expires_at,
        "execution lease is no longer active"
    );
    if attempt.started_at.is_none() {
        change_job(connection, fence, "leased", "running", now)?;
        diesel::update(attempt_key(fence))
            .set(attempts::started_at.eq(timestamp(now)))
            .execute(connection)?;
    }
    Ok(expires_at)
}

fn unstarted_execution(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    now: DateTime<Utc>,
) -> Result<ExecutionLease> {
    let attempt = fenced_attempt(connection, fence)?;
    let expires_at = attempt.expires_at.parse::<DateTime<Utc>>()?;
    ensure!(
        attempt.started_at.is_none() && attempt.result.is_none() && now < expires_at,
        "execution lease is no longer available to start"
    );
    let job = jobs::table
        .find((&fence.project_id, fence.job_id.to_string()))
        .filter(jobs::status.eq("leased"))
        .select(JobRow::as_select())
        .first(connection)?;
    let deadline = job.deadline.parse::<DateTime<Utc>>()?;
    job.into_lease(fence.clone(), deadline, expires_at, connection)
}

fn running_heartbeat(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    now: DateTime<Utc>,
) -> Result<ExecutionHeartbeat> {
    let expires_at = renew_lease(connection, fence, now, LeasePhase::Running)?;
    Ok(ExecutionHeartbeat {
        expires_at,
        cancel_requested: cancellation::job_cancelled(connection, fence)?,
    })
}

fn renew_lease(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    now: DateTime<Utc>,
    phase: LeasePhase,
) -> Result<DateTime<Utc>> {
    let attempt = fenced_attempt(connection, fence)?;
    let expires_at = attempt.expires_at.parse::<DateTime<Utc>>()?;
    ensure!(
        attempt.started_at.is_some() == matches!(phase, LeasePhase::Running)
            && attempt.result.is_none()
            && now < expires_at,
        "execution lease cannot be renewed"
    );
    let deadline: String = jobs::table
        .find((&fence.project_id, fence.job_id.to_string()))
        .select(jobs::deadline)
        .first(connection)?;
    let renewed = deadline
        .parse::<DateTime<Utc>>()?
        .min(now + TimeDelta::seconds(LEASE_SECONDS));
    let expiry = expires_at.max(renewed);
    diesel::update(attempt_key(fence))
        .set(attempts::expires_at.eq(timestamp(expiry)))
        .execute(connection)?;
    Ok(expiry)
}

fn interrupt(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    attempt: &AttemptRow,
    now: DateTime<Utc>,
) -> Result<()> {
    let previous = if attempt.started_at.is_some() {
        "running"
    } else {
        "leased"
    };
    change_job(connection, fence, previous, "interrupted", now)?;
    diesel::update(attempt_key(fence))
        .set((
            attempts::finished_at.eq(timestamp(now)),
            attempts::result.eq("interrupted"),
        ))
        .execute(connection)?;
    progress_run(connection, fence, Completion::Interrupted, now)
}

pub(super) fn enqueue(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    now: DateTime<Utc>,
) -> Result<Uuid> {
    enqueue_receipt(connection, submission, now).map(|receipt| receipt.run_id)
}

fn enqueue_receipt(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    now: DateTime<Utc>,
) -> Result<ExecutionEnqueueReceipt> {
    let digest = submission_digest(submission)?;
    if let Some(receipt) = existing_run(connection, submission)? {
        return replay_execution(receipt, &digest).map(|run_id| ExecutionEnqueueReceipt {
            run_id,
            duplicate: true,
        });
    }
    admission::check(connection, submission, now)?;
    insert_run(connection, submission, &digest, now).map(|run_id| ExecutionEnqueueReceipt {
        run_id,
        duplicate: false,
    })
}

fn submission_digest(submission: &QueueSubmission) -> Result<String> {
    submission.validate()?;
    Ok(blake3::hash(&serde_json::to_vec(submission)?)
        .to_hex()
        .to_string())
}

fn replay_execution(receipt: (String, String), digest: &str) -> Result<Uuid> {
    let (id, known_digest) = receipt;
    if known_digest != digest {
        return Err(ConflictingExecutionDelivery.into());
    }
    Ok(id.parse()?)
}

fn insert_run(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
    digest: &str,
    now: DateTime<Utc>,
) -> Result<Uuid> {
    let deadline = submission.deadline.deadline_at(now)?;
    let run_id = Uuid::new_v4();
    let row = RunRow::new(submission, run_id, digest, now, deadline);
    diesel::insert_into(runs::table)
        .values(&row)
        .execute(connection)?;
    event_receipts::record_event(connection, run_id, submission)?;
    insert_actions(connection, &row, &submission.actions, now)?;
    Ok(run_id)
}

fn insert_actions(
    connection: &mut DbConnection,
    run: &RunRow,
    actions: &[crate::execution::QueueAction],
    now: DateTime<Utc>,
) -> Result<()> {
    let jobs = JobRow::from_submission(run, actions)?;
    diesel::insert_into(jobs::table)
        .values(&jobs)
        .execute(connection)?;
    let timeline = Timeline {
        project: &run.project_id,
        run: &run.id,
        now,
    };
    timeline.append(connection, "accepted", None, None)?;
    for job in jobs {
        timeline.append(connection, &job.status, Some(job.id), None)?;
    }
    Ok(())
}

fn existing_run(
    connection: &mut DbConnection,
    submission: &QueueSubmission,
) -> QueryResult<Option<(String, String)>> {
    let receipts = runs::table
        .filter(runs::source.eq(&submission.source))
        .filter(runs::delivery_id.eq(&submission.delivery_id));
    let mut scope = receipts.into_boxed();
    if !submission.delivery_id.starts_with("webhook:") {
        scope = scope
            .filter(runs::project_id.eq(&submission.project_id))
            .filter(runs::hook_id.eq(&submission.hook_id));
    }
    scope
        .select((runs::id, runs::submission_digest))
        .first(connection)
        .optional()
}

fn lease(
    connection: &mut DbConnection,
    offer: &RunnerOffer,
    job: JobRow,
    now: DateTime<Utc>,
) -> Result<ExecutionLease> {
    let fence = ExecutionFence {
        project_id: job.project_id.clone(),
        job_id: job.id.parse()?,
        attempt_id: Uuid::new_v4(),
        runner: offer.runner.clone(),
    };
    let deadline = job.deadline.parse::<DateTime<Utc>>()?;
    let expires_at = deadline.min(now + TimeDelta::seconds(LEASE_SECONDS));
    let lease = job.into_lease(fence, deadline, expires_at, connection)?;
    change_job(connection, &lease.fence, "queued", "leased", now)?;
    let attempt = AttemptRow::new(&lease, now);
    diesel::insert_into(attempts::table)
        .values(&attempt)
        .execute(connection)?;
    Ok(lease)
}

fn complete(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    completion: Completion,
    now: DateTime<Utc>,
) -> Result<()> {
    let attempt = fenced_attempt(connection, fence)?;
    let result = completion.status();
    if let Some(previous) = attempt.result {
        ensure!(
            previous == result,
            "attempt already completed with a different result"
        );
        return Ok(());
    }
    ensure!(
        attempt.started_at.is_some() && now < attempt.expires_at.parse::<DateTime<Utc>>()?,
        "execution attempt is not running under a current lease"
    );
    if matches!(completion, Completion::Cancelled) {
        ensure!(
            cancellation::job_cancelled(connection, fence)?,
            "execution cancellation was not requested"
        );
    }
    change_job(connection, fence, "running", result, now)?;
    diesel::update(attempt_key(fence))
        .set((
            attempts::finished_at.eq(timestamp(now)),
            attempts::result.eq(result),
        ))
        .execute(connection)?;
    progress_run(connection, fence, completion, now)
}

fn change_job(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    previous: &str,
    next: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let run = diesel::update(
        jobs::table
            .find((&fence.project_id, fence.job_id.to_string()))
            .filter(jobs::status.eq(previous)),
    )
    .set((
        jobs::status.eq(next),
        TERMINAL_STATES
            .contains(&next)
            .then(|| jobs::inputs_json.eq(EMPTY_INPUTS)),
    ))
    .returning(jobs::run_id)
    .get_result::<String>(connection)
    .optional()?
    .ok_or_else(|| anyhow::anyhow!("job does not have the required execution state"))?;
    Timeline {
        project: &fence.project_id,
        run: &run,
        now,
    }
    .append(
        connection,
        next,
        Some(fence.job_id.to_string()),
        Some(fence.attempt_id),
    )
}

type AttemptKey<'a> = diesel::dsl::Filter<
    diesel::dsl::Find<attempts::table, (&'a str, String)>,
    diesel::dsl::And<
        diesel::dsl::Eq<attempts::job_id, String>,
        diesel::dsl::Eq<attempts::runner, &'a str>,
    >,
>;

fn attempt_key(fence: &ExecutionFence) -> AttemptKey<'_> {
    attempts::table
        .find((fence.project_id.as_str(), fence.attempt_id.to_string()))
        .filter(
            attempts::job_id
                .eq(fence.job_id.to_string())
                .and(attempts::runner.eq(fence.runner.as_str())),
        )
}

fn fenced_attempt(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
) -> QueryResult<AttemptRow> {
    attempt_key(fence)
        .select(AttemptRow::as_select())
        .first(connection)
}

pub(super) fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Nanos, true)
}
