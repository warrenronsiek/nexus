// @feature execution
// @spec docs/features/execution.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint serve
use super::{
    clear_pending, offers, pending_local_execution, policy,
    remote::{lock_pending, record_pending, run_pending},
    write_pending, ExecutionLease, WorkerContext, RENEW_WINDOW,
};
use crate::{
    execution::PolicySnapshot,
    private_state,
    runner_identity::{
        machine_runner, RunnerAttemptOperation, RunnerJobOperation, RunnerJobReply,
        RunnerQueueClient,
    },
};
use anyhow::{ensure, Result};
use chrono::Utc;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::runtime::Handle;

const REMOTE_POLL_PERIOD: Duration = Duration::from_millis(500);

pub(super) fn serve(
    policy: PathBuf,
    enrollment: PathBuf,
    runtime: Handle,
    stopped: &AtomicBool,
) -> Result<()> {
    private_state::check_directory(&policy)?;
    let _leader = private_state::lock_file(&policy, ".worker-lock")?;
    let enrollment = enrollment.canonicalize()?;
    let context = WorkerContext {
        directory: &policy,
        protected: &enrollment,
        stopped,
    };
    let mut daemon = RemoteDaemon {
        context,
        runtime,
        offer_index: 0,
    };
    let mut last_error = None;
    while !stopped.load(Ordering::Acquire) {
        let error = daemon.step().err().map(|error| format!("{error:#}"));
        if error != last_error {
            if let Some(error) = &error {
                eprintln!("remote execution worker: {error}");
            }
            last_error = error;
        }
        std::thread::sleep(REMOTE_POLL_PERIOD);
    }
    Ok(())
}

struct RemoteDaemon<'a> {
    context: WorkerContext<'a>,
    runtime: Handle,
    offer_index: usize,
}

impl RemoteDaemon<'_> {
    fn step(&mut self) -> Result<()> {
        let _lock = lock_pending(self.context.directory)?;
        let snapshot = policy::read_policy(self.context.directory)?;
        let runner = &snapshot.manifest.runner;
        if !runner.enabled {
            return Ok(());
        }
        let machine = runner
            .machine_id
            .ok_or_else(|| anyhow::anyhow!("remote execution requires a machine-bound policy"))?;
        let client = self.runtime.block_on(RunnerQueueClient::open_for_daemon(
            self.context.protected,
            machine,
        ))?;
        self.dispatch(client, &snapshot)
    }

    fn dispatch(&mut self, client: RunnerQueueClient, snapshot: &PolicySnapshot) -> Result<()> {
        if let Some(lease) = pending_local_execution(self.context.directory)? {
            return self.handle_pending(client, lease);
        }
        let offers = offers::routes(snapshot)?;
        let Some(count) = std::num::NonZeroUsize::new(offers.len()) else {
            return Ok(());
        };
        let index = self.offer_index % count;
        self.offer_index = index.wrapping_add(1);
        let offer = offers.into_iter().nth(index).expect("bounded offer index");
        let wait_ms = if count.get() == 1 {
            crate::runner_identity::MAX_POLL_WAIT_MS
        } else {
            0
        };
        self.runtime.block_on(record_pending(
            &client,
            self.context.directory,
            snapshot,
            offer,
            wait_ms,
        ))?;
        Ok(())
    }

    fn handle_pending(&self, client: RunnerQueueClient, mut lease: ExecutionLease) -> Result<()> {
        ensure!(
            lease.fence.runner == machine_runner(client.machine_id()),
            "pending lease belongs to another runner"
        );
        if policy::has_approval(self.context.directory, &lease.assignment)? {
            return self.execute(client, lease);
        }
        if lease.expires_at <= Utc::now() {
            return clear_pending(self.context.directory);
        }
        if lease.expires_at - Utc::now() <= RENEW_WINDOW
            && lease.expires_at < lease.assignment.deadline
        {
            self.refresh(&client, &mut lease)?;
        }
        Ok(())
    }

    fn execute(&self, client: RunnerQueueClient, lease: ExecutionLease) -> Result<()> {
        let expiry = lease.expires_at;
        let result = run_pending(client, &self.context, self.runtime.clone(), lease);
        if result.is_err() && expiry <= Utc::now() {
            clear_pending(self.context.directory)?;
        }
        result.map(|_| ())
    }

    fn refresh(&self, client: &RunnerQueueClient, lease: &mut ExecutionLease) -> Result<()> {
        let request = RunnerJobOperation::Attempt {
            claim: (&lease.fence).into(),
            action: RunnerAttemptOperation::PendingHeartbeat,
        };
        let RunnerJobReply::Expiry { expires_at } =
            self.runtime.block_on(client.request(request))?
        else {
            anyhow::bail!("unexpected pending heartbeat response");
        };
        lease.expires_at = expires_at;
        write_pending(self.context.directory, lease)
    }
}
