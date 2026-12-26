// @feature execution
// @spec docs/features/execution.md
// @feature runtime
// @spec docs/features/runtime.md
// @entrypoint DaemonWorker::start
// @boundary local-worker-pending: decode only the private runner's bounded pending lease.
use super::{
    clear_pending, maintain_lease, offers, pending_local_execution, policy, write_pending,
    LocalWorker,
};
use crate::{
    execution::{ExecutionLease, RunnerOffer},
    persistence::Store,
    private_state,
};
use anyhow::{Context, Result};
use chrono::Utc;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::task::JoinHandle;

const MAX_OFFERS_PER_POLL: usize = 8;
const POLL_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) struct DaemonWorker {
    stopped: Arc<AtomicBool>,
    task: Option<JoinHandle<()>>,
}

pub(crate) enum WorkerSettings {
    Local {
        policy: PathBuf,
        database: PathBuf,
    },
    Remote {
        policy: PathBuf,
        enrollment: PathBuf,
    },
}

impl WorkerSettings {
    pub(crate) fn from_config(config: &crate::Config) -> Option<Self> {
        let policy = config.runtime.execution_state_dir.clone()?;
        Some(match config.runtime.execution_enrollment_dir.clone() {
            Some(enrollment) => Self::Remote { policy, enrollment },
            None => Self::Local {
                policy,
                database: config.storage.database_path.clone(),
            },
        })
    }

    pub(crate) fn start(self) -> DaemonWorker {
        match self {
            Self::Local { policy, database } => DaemonWorker::start(policy, database),
            Self::Remote { policy, enrollment } => DaemonWorker::start_remote(policy, enrollment),
        }
    }
}

impl DaemonWorker {
    pub(crate) fn start(directory: PathBuf, database: PathBuf) -> Self {
        Self::spawn("local", move |stopped| {
            serve(&directory, &database, stopped)
        })
    }

    pub(crate) fn start_remote(directory: PathBuf, enrollment: PathBuf) -> Self {
        let runtime = tokio::runtime::Handle::current();
        Self::spawn("remote", move |stopped| {
            super::remote_daemon::serve(directory, enrollment, runtime, stopped)
        })
    }

    fn spawn(
        label: &'static str,
        serve: impl FnOnce(&AtomicBool) -> Result<()> + Send + 'static,
    ) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let cancellation = stopped.clone();
        let task = tokio::task::spawn_blocking(move || {
            if let Err(error) = serve(&cancellation) {
                eprintln!("{label} execution worker: {error:#}");
            }
        });
        Self {
            stopped,
            task: Some(task),
        }
    }

    pub(crate) async fn stop(mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for DaemonWorker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

fn serve(directory: &Path, database: &Path, stopped: &AtomicBool) -> Result<()> {
    private_state::check_directory(directory)?;
    let _leader = private_state::lock_file(directory, ".worker-lock")?;
    let database = database
        .canonicalize()
        .context("locate local execution database")?;
    let worker = LocalWorker {
        directory,
        database,
        stopped,
    };
    let mut state = PollState::new(&worker)?;
    while !stopped.load(Ordering::Acquire) {
        state.tick(&worker);
        std::thread::sleep(POLL_INTERVAL);
    }
    Ok(())
}

struct PollState {
    offer_index: usize,
    store: Store,
    last_error: Option<String>,
}

impl PollState {
    fn new(worker: &LocalWorker<'_>) -> Result<Self> {
        Ok(Self {
            offer_index: 0,
            store: Store::open(&worker.database)?,
            last_error: None,
        })
    }

    fn tick(&mut self, worker: &LocalWorker<'_>) {
        let error = self.step(worker).err().map(|error| format!("{error:#}"));
        if error != self.last_error {
            if let Some(error) = &error {
                eprintln!("local execution worker: {error}");
            }
            self.last_error = error;
        }
    }

    fn step(&mut self, worker: &LocalWorker<'_>) -> Result<()> {
        if let Some(lease) = pending_local_execution(worker.directory)? {
            self.handle_pending(worker, lease)
        } else {
            self.find_ready(worker)
        }
    }

    fn handle_pending(
        &mut self,
        worker: &LocalWorker<'_>,
        mut lease: ExecutionLease,
    ) -> Result<()> {
        if self
            .store
            .interrupt_expired_execution(&lease.fence, Utc::now())?
        {
            return clear_pending(worker.directory);
        }
        if policy::has_approval(worker.directory, &lease.assignment)? {
            return run_pending(worker, &lease);
        }
        self.refresh_pending(worker, &mut lease)
    }

    fn refresh_pending(
        &mut self,
        worker: &LocalWorker<'_>,
        lease: &mut ExecutionLease,
    ) -> Result<()> {
        let previous = lease.expires_at;
        maintain_lease(&mut lease.expires_at, lease.assignment.deadline, |now| {
            self.store.renew_unstarted_execution(&lease.fence, now)
        })?;
        if lease.expires_at != previous {
            write_pending(worker.directory, lease)?;
        }
        Ok(())
    }

    fn find_ready(&mut self, worker: &LocalWorker<'_>) -> Result<()> {
        let offers = local_offers(worker.directory)?;
        let Some(count) = std::num::NonZeroUsize::new(offers.len()) else {
            return Ok(());
        };
        for _ in 0..MAX_OFFERS_PER_POLL.min(count.get()) {
            let index = self.offer_index % count;
            self.offer_index = index + 1;
            if let Some(lease) = self.store.lease_execution(&offers[index], Utc::now())? {
                return write_pending(worker.directory, &lease);
            }
        }
        Ok(())
    }
}

fn run_pending(worker: &LocalWorker<'_>, lease: &ExecutionLease) -> Result<()> {
    worker.run(&lease.fence)?;
    clear_pending(worker.directory)
}

fn local_offers(directory: &Path) -> Result<Vec<RunnerOffer>> {
    let snapshot = policy::read_policy(directory)?;
    let manifest = &snapshot.manifest;
    if !manifest.runner.enabled || manifest.runner.machine_id.is_some() {
        return Ok(Vec::new());
    }
    Ok(offers::routes(&snapshot)?
        .into_iter()
        .map(|route| RunnerOffer {
            runner: manifest.runner.name.clone(),
            project_id: route.project_id,
            project: route.project,
            capability: route.capability,
            policy_revision: route.policy_revision,
        })
        .collect())
}
