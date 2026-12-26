// @feature execution
// @spec docs/features/execution.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint Store::runner_job
use super::{
    attempts, complete, fenced_attempt, interrupt, offer_job, renew_lease, running_heartbeat,
    start_execution, timestamp, unstarted_execution, AttemptRow, DbConnection, LeasePhase, Store,
};
use crate::{
    persistence::{
        runner_identity::{
            check_project, draining_since, observe_offer, record_contact, runner_group,
        },
        transaction::{transaction, TransactionMode},
    },
    runner_identity::{
        RunnerAttemptOperation, RunnerCertificateFingerprint, RunnerJobOperation, RunnerJobReply,
    },
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

impl Store {
    pub(crate) fn runner_job(
        &mut self,
        peer: &RunnerCertificateFingerprint,
        operation: RunnerJobOperation,
        now: DateTime<Utc>,
    ) -> Result<RunnerJobReply> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| {
                let machine = check_project(connection, peer, operation.project_id(), now)?;
                record_contact(connection, machine, now)?;
                apply_runner_job(connection, machine, operation, now)
            },
        )
    }
}

fn apply_runner_job(
    connection: &mut DbConnection,
    machine: Uuid,
    operation: RunnerJobOperation,
    now: DateTime<Utc>,
) -> Result<RunnerJobReply> {
    match operation {
        RunnerJobOperation::Poll { offer } => poll(connection, machine, offer, now, false),
        RunnerJobOperation::PollWithControl { offer } => {
            poll(connection, machine, offer, now, true)
        }
        RunnerJobOperation::Attempt { claim, action } => settle_attempt(
            connection,
            machine,
            &claim.for_machine(machine),
            action,
            now,
        ),
    }
}

fn poll(
    connection: &mut DbConnection,
    machine: Uuid,
    offer: crate::runner_identity::RunnerQueueOffer,
    now: DateTime<Utc>,
    report_control: bool,
) -> Result<RunnerJobReply> {
    let offer = offer.for_machine(machine);
    record_offer(connection, machine, &offer, now)?;
    let occupied = runner_occupied(connection, &offer.runner, now)?;
    let drain = draining_since(connection, machine)?;
    if let Some(since) = drain.filter(|_| report_control) {
        return Ok(RunnerJobReply::Draining { since });
    }
    let lease = if occupied || drain.is_some() {
        None
    } else {
        eligible_lease(connection, machine, &offer, now)?
    };
    Ok(RunnerJobReply::Lease { lease })
}

fn eligible_lease(
    connection: &mut DbConnection,
    machine: Uuid,
    offer: &crate::execution::RunnerOffer,
    now: DateTime<Utc>,
) -> Result<Option<Box<crate::execution::ExecutionLease>>> {
    let group = runner_group(connection, machine)?;
    offer_job(connection, offer, Some(&group), now).map(|lease| lease.map(Box::new))
}

fn record_offer(
    connection: &mut DbConnection,
    machine: Uuid,
    offer: &crate::execution::RunnerOffer,
    now: DateTime<Utc>,
) -> Result<()> {
    offer.validate()?;
    observe_offer(connection, machine, offer, now)
}

fn runner_occupied(
    connection: &mut DbConnection,
    runner: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let rows = attempts::table
        .filter(attempts::runner.eq(runner))
        .filter(attempts::result.is_null())
        .order((attempts::expires_at, attempts::id))
        .select(AttemptRow::as_select())
        .limit(8)
        .load(connection)?;
    settle_expired(connection, rows, now)
}

fn settle_expired(
    connection: &mut DbConnection,
    rows: Vec<AttemptRow>,
    now: DateTime<Utc>,
) -> Result<bool> {
    let page_full = rows.len() == 8;
    let time = timestamp(now);
    for row in rows {
        if row.expires_at > time {
            return Ok(true);
        }
        let fence = row.fence()?;
        interrupt(connection, &fence, &row, now)?;
    }
    Ok(page_full)
}

fn settle_attempt(
    connection: &mut DbConnection,
    machine: Uuid,
    fence: &crate::execution::ExecutionFence,
    action: RunnerAttemptOperation,
    now: DateTime<Utc>,
) -> Result<RunnerJobReply> {
    match action {
        RunnerAttemptOperation::Accept => {
            unstarted_execution(connection, fence, now).map(|lease| RunnerJobReply::Lease {
                lease: Some(Box::new(lease)),
            })
        }
        RunnerAttemptOperation::Start => start_execution(connection, fence, now)
            .map(|expires_at| RunnerJobReply::Expiry { expires_at }),
        RunnerAttemptOperation::PendingHeartbeat => {
            renew_lease(connection, fence, now, LeasePhase::Pending)
                .map(|expires_at| RunnerJobReply::Expiry { expires_at })
        }
        RunnerAttemptOperation::ObserveRunnerControl => {
            let state = running_heartbeat(connection, fence, now)?;
            let draining_since = draining_since(connection, machine)?;
            Ok(RunnerJobReply::RunnerControl {
                state,
                draining_since,
            })
        }
        RunnerAttemptOperation::RunningHeartbeat => legacy_heartbeat(connection, fence, now),
        RunnerAttemptOperation::ObserveRunning
        | RunnerAttemptOperation::ObserveExecutionEvidence => {
            running_heartbeat(connection, fence, now)
                .map(|state| RunnerJobReply::Heartbeat { state })
        }
        RunnerAttemptOperation::Publish { publication } => {
            super::evidence::publish(connection, fence, &publication, now)
                .map(|()| RunnerJobReply::Recorded)
        }
        RunnerAttemptOperation::Complete { result } => {
            complete(connection, fence, result, now).map(|()| RunnerJobReply::Recorded)
        }
        RunnerAttemptOperation::Reject => {
            reject(connection, fence, now).map(|()| RunnerJobReply::Recorded)
        }
    }
}

fn legacy_heartbeat(
    connection: &mut DbConnection,
    fence: &crate::execution::ExecutionFence,
    now: DateTime<Utc>,
) -> Result<RunnerJobReply> {
    let state = running_heartbeat(connection, fence, now)?;
    ensure!(
        !state.cancel_requested,
        "execution cancellation was requested"
    );
    Ok(RunnerJobReply::Expiry {
        expires_at: state.expires_at,
    })
}

fn reject(
    connection: &mut DbConnection,
    fence: &crate::execution::ExecutionFence,
    now: DateTime<Utc>,
) -> Result<()> {
    let attempt = fenced_attempt(connection, fence)?;
    ensure!(
        attempt.started_at.is_none(),
        "a started attempt cannot be rejected"
    );
    if attempt.result.as_deref() == Some("interrupted") {
        return Ok(());
    }
    ensure!(attempt.result.is_none(), "attempt is already terminal");
    interrupt(connection, fence, &attempt, now)
}
