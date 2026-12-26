// @feature execution
// @spec docs/features/execution.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint poll_remote_execution
// @entrypoint run_remote_execution
use super::{
    clear_pending, offers, pending_local_execution, policy, write_pending, AttemptTransport,
    ExecutionLease, LocalExecutionReport, WorkerContext,
};
use crate::{
    execution::{ExecutionFence, ExecutionHeartbeat, ExecutionPublication},
    private_state,
    runner_identity::{
        machine_runner, RunnerAttemptOperation, RunnerJobOperation, RunnerJobReply,
        RunnerQueueClient, RunnerQueueOffer,
    },
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use std::{path::Path, sync::atomic::AtomicBool};
use tokio::runtime::Handle;

const PENDING_LOCK: &str = "remote-pending.lock";

pub async fn poll_remote_execution(
    enrollment: &Path,
    policy_dir: &Path,
    project: &str,
    capability: &str,
) -> Result<Option<ExecutionLease>> {
    let client = RunnerQueueClient::open(enrollment)?;
    let _lock = lock_pending(policy_dir)?;
    let snapshot = policy::read_policy(policy_dir)?;
    let offer = queue_offer(&client, &snapshot, project, capability)?;
    record_pending(&client, policy_dir, &snapshot, offer, 0).await
}

pub(super) async fn record_pending(
    client: &RunnerQueueClient,
    policy_dir: &Path,
    snapshot: &crate::execution::PolicySnapshot,
    offer: RunnerQueueOffer,
    wait_ms: u16,
) -> Result<Option<ExecutionLease>> {
    let lease = poll(client, policy_dir, offer, wait_ms).await?;
    if let Some(lease) = &lease {
        snapshot.check(&lease.assignment, Utc::now())?;
        write_pending(policy_dir, lease)?;
    }
    Ok(lease)
}

fn queue_offer(
    client: &RunnerQueueClient,
    snapshot: &crate::execution::PolicySnapshot,
    project: &str,
    capability: &str,
) -> Result<RunnerQueueOffer> {
    let runner = &snapshot.manifest.runner;
    ensure!(
        runner.enabled && runner.machine_id == Some(client.machine_id()),
        "installed policy must enable the enrolled machine"
    );
    let capability_policy = snapshot
        .manifest
        .capabilities
        .get(capability)
        .context("unknown installed capability")?;
    ensure!(
        capability_policy
            .projects
            .iter()
            .any(|allowed| allowed == project),
        "project is outside the installed capability"
    );
    ensure!(
        offers::available(&snapshot.manifest, capability_policy),
        "installed capability needs its execution profile and adapter"
    );
    let project_id = snapshot
        .manifest
        .projects
        .get(project)
        .context("unknown installed project alias")?
        .project_id
        .clone();
    Ok(RunnerQueueOffer {
        project_id,
        project: project.into(),
        capability: capability.into(),
        policy_revision: snapshot.revision()?,
    })
}

async fn poll(
    client: &RunnerQueueClient,
    policy_dir: &Path,
    offer: RunnerQueueOffer,
    wait_ms: u16,
) -> Result<Option<ExecutionLease>> {
    if let Some(mut pending) = pending_local_execution(policy_dir)? {
        ensure!(
            pending.fence.runner == machine_runner(client.machine_id()),
            "pending lease belongs to another runner"
        );
        ensure!(
            pending.assignment.project_id == offer.project_id
                && pending.assignment.project == offer.project
                && pending.assignment.capability == offer.capability
                && pending.assignment.policy_revision == offer.policy_revision,
            "pending lease belongs to a different policy or offer"
        );
        let RunnerJobReply::Expiry { expires_at } = client
            .request(RunnerJobOperation::Attempt {
                claim: (&pending.fence).into(),
                action: RunnerAttemptOperation::PendingHeartbeat,
            })
            .await?
        else {
            anyhow::bail!("unexpected pending heartbeat response")
        };
        pending.expires_at = expires_at;
        return Ok(Some(pending));
    }
    match client
        .request_with_wait(RunnerJobOperation::PollWithControl { offer }, wait_ms)
        .await?
    {
        RunnerJobReply::Lease { lease } => Ok(lease.map(|lease| *lease)),
        RunnerJobReply::Draining { .. } => Ok(None),
        _ => anyhow::bail!("unexpected runner poll response"),
    }
}

pub fn run_remote_execution(
    enrollment: &Path,
    policy_dir: &Path,
    runtime: Handle,
) -> Result<LocalExecutionReport> {
    let _lock = lock_pending(policy_dir)?;
    let pending =
        pending_local_execution(policy_dir)?.context("no remote execution lease is pending")?;
    let client = RunnerQueueClient::open(enrollment)?;
    let protected = enrollment.canonicalize()?;
    let stopped = AtomicBool::new(false);
    let context = WorkerContext {
        directory: policy_dir,
        protected: &protected,
        stopped: &stopped,
    };
    run_pending(client, &context, runtime, pending)
}

pub(super) fn run_pending(
    client: RunnerQueueClient,
    context: &WorkerContext<'_>,
    runtime: Handle,
    pending: ExecutionLease,
) -> Result<LocalExecutionReport> {
    ensure!(
        pending.fence.runner == machine_runner(client.machine_id()),
        "pending lease belongs to another runner"
    );
    let mut transport = RemoteAttempt {
        client,
        runtime,
        pending,
    };
    let fence = transport.pending.fence.clone();
    let report = context.run(&mut transport, &fence)?;
    clear_pending(context.directory)?;
    Ok(report)
}

pub(super) fn lock_pending(directory: &Path) -> Result<std::fs::File> {
    private_state::check_directory(directory)?;
    private_state::lock_file(directory, PENDING_LOCK)
}

struct RemoteAttempt {
    client: RunnerQueueClient,
    runtime: Handle,
    pending: ExecutionLease,
}

impl RemoteAttempt {
    fn request(
        &self,
        fence: &ExecutionFence,
        action: RunnerAttemptOperation,
    ) -> Result<RunnerJobReply> {
        self.runtime
            .block_on(self.client.request(RunnerJobOperation::Attempt {
                claim: fence.into(),
                action,
            }))
    }

    fn expiry(
        &self,
        fence: &ExecutionFence,
        action: RunnerAttemptOperation,
    ) -> Result<DateTime<Utc>> {
        match self.request(fence, action)? {
            RunnerJobReply::Expiry { expires_at } => Ok(expires_at),
            _ => anyhow::bail!("unexpected runner expiry response"),
        }
    }
}

impl AttemptTransport for RemoteAttempt {
    fn accept(&mut self, fence: &ExecutionFence) -> Result<ExecutionLease> {
        let RunnerJobReply::Lease { lease: Some(lease) } =
            self.request(fence, RunnerAttemptOperation::Accept)?
        else {
            anyhow::bail!("controller did not confirm the execution lease");
        };
        ensure!(
            &lease.fence == fence
                && lease.assignment.digest()? == self.pending.assignment.digest()?,
            "controller changed the pending execution assignment"
        );
        Ok(*lease)
    }

    fn start(&mut self, fence: &ExecutionFence) -> Result<DateTime<Utc>> {
        self.expiry(fence, RunnerAttemptOperation::Start)
    }

    fn heartbeat(
        &mut self,
        fence: &ExecutionFence,
        _now: DateTime<Utc>,
    ) -> Result<ExecutionHeartbeat> {
        match self.request(fence, RunnerAttemptOperation::ObserveRunnerControl)? {
            RunnerJobReply::RunnerControl { state, .. } => Ok(state),
            _ => anyhow::bail!("unexpected runner heartbeat response"),
        }
    }

    fn publish(&mut self, fence: &ExecutionFence, publication: ExecutionPublication) -> Result<()> {
        let action = RunnerAttemptOperation::Publish { publication };
        ensure!(
            matches!(self.request(fence, action)?, RunnerJobReply::Recorded),
            "unexpected runner evidence receipt"
        );
        Ok(())
    }
}
