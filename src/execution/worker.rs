// @feature execution
// @spec docs/features/execution.md
// @entrypoint run_local_lease
// @boundary local-execution: bounded fenced request and private attempt outcome.
mod agent_invocation;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod gateway;
#[cfg(target_os = "linux")]
pub use gateway::bridge::run as run_provider_bridge;
#[cfg(feature = "sqlite")]
mod daemon;
#[cfg(test)]
mod journal_tests;
mod live_capture;
mod live_delivery;
mod offers;
mod process;
mod remote;
#[cfg(feature = "sqlite")]
mod remote_daemon;
mod result_file;
mod workspace;

#[cfg(feature = "sqlite")]
pub(crate) use daemon::WorkerSettings;
pub use remote::{poll_remote_execution, run_remote_execution};

use super::{
    policy, Completion, ExecutionEvidence, ExecutionFence, ExecutionHeartbeat, ExecutionLease,
    ExecutionLogChunk, ExecutionPublication,
};
use crate::private_state;
#[cfg(feature = "sqlite")]
use crate::{config::read_bounded_config_file, persistence::Store};
use anyhow::{ensure, Context, Result};
#[cfg(feature = "sqlite")]
use chrono::TimeDelta;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const PENDING_FILE: &str = "pending.json";
const PENDING_LIMIT: u64 = 512 * 1024;
const JOURNAL_BYTES: u64 = 2 * 1024 * 1024;
#[cfg(feature = "sqlite")]
const RENEW_WINDOW: TimeDelta = TimeDelta::seconds(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Journal {
    StartIntent {
        fence: ExecutionFence,
        digest: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        log_chunks: Vec<ExecutionLogChunk>,
    },
    Finished {
        fence: ExecutionFence,
        report: LocalExecutionReport,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        log_chunks: Option<Vec<ExecutionLogChunk>>,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocalExecutionReport {
    outcome: Outcome,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    truncated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    retain_logs: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    result_invalid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<serde_json::Value>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Succeeded,
    Failed,
    TimedOut,
    Interrupted,
    Cancelled,
}

#[cfg(feature = "sqlite")]
pub fn run_local_lease(
    directory: &Path,
    database: &Path,
    input: &Path,
) -> Result<LocalExecutionReport> {
    let request = read_bounded_config_file(input, 4096)?;
    let fence: ExecutionFence =
        serde_json::from_str(&request).context("decode execution lease fence")?;
    let database = database
        .canonicalize()
        .context("locate local execution database")?;
    private_state::check_directory(directory)?;
    let stopped = AtomicBool::new(false);
    LocalWorker {
        directory,
        database,
        stopped: &stopped,
    }
    .run(&fence)
}

#[cfg(feature = "sqlite")]
struct LocalWorker<'a> {
    directory: &'a Path,
    database: PathBuf,
    stopped: &'a AtomicBool,
}

#[cfg(feature = "sqlite")]
impl LocalWorker<'_> {
    fn run(&self, fence: &ExecutionFence) -> Result<LocalExecutionReport> {
        let mut store = Store::open(&self.database)?;
        let worker = WorkerContext {
            directory: self.directory,
            protected: &self.database,
            stopped: self.stopped,
        };
        worker.run(&mut store, fence)
    }
}

trait AttemptTransport {
    fn accept(&mut self, fence: &ExecutionFence) -> Result<ExecutionLease>;
    fn start(&mut self, fence: &ExecutionFence) -> Result<DateTime<Utc>>;
    fn heartbeat(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<ExecutionHeartbeat>;
    fn publish(&mut self, fence: &ExecutionFence, publication: ExecutionPublication) -> Result<()>;
}

#[cfg(feature = "sqlite")]
impl AttemptTransport for Store {
    fn accept(&mut self, fence: &ExecutionFence) -> Result<ExecutionLease> {
        self.unstarted_execution(fence, Utc::now())
    }

    fn start(&mut self, fence: &ExecutionFence) -> Result<DateTime<Utc>> {
        self.start_execution(fence, Utc::now())
    }

    fn heartbeat(
        &mut self,
        fence: &ExecutionFence,
        now: DateTime<Utc>,
    ) -> Result<ExecutionHeartbeat> {
        self.heartbeat_execution(fence, now)
    }

    fn publish(&mut self, fence: &ExecutionFence, publication: ExecutionPublication) -> Result<()> {
        self.publish_execution(fence, &publication, Utc::now())
    }
}

struct WorkerContext<'a> {
    directory: &'a Path,
    protected: &'a Path,
    stopped: &'a AtomicBool,
}

impl WorkerContext<'_> {
    fn run(
        &self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
    ) -> Result<LocalExecutionReport> {
        let journal_path = self.journal_path(fence);
        let start = self.prepare(transport, fence, &journal_path)?;
        let finished = match start {
            Prepared::Replay(finished) => finished,
            Prepared::Launch(command, digest) => {
                self.launch(transport, fence, &journal_path, *command, digest)?
            }
            Prepared::Uncertain(chunks) => {
                live_delivery::send_chunks(transport, fence, &chunks)?;
                anyhow::bail!("execution has a prior start intent and requires reconciliation");
            }
        };
        self.publish_finished(transport, fence, &journal_path, &finished)?;
        Ok(finished.report)
    }

    fn publish_finished(
        &self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
        journal_path: &Path,
        finished: &FinishedReport,
    ) -> Result<()> {
        match &finished.log_chunks {
            Some(chunks) => live_delivery::send_chunks(transport, fence, chunks)?,
            None => live_delivery::send_legacy(transport, fence, &finished.report)?,
        }
        transport.publish(
            fence,
            ExecutionPublication::Outcome {
                evidence: finished.report.evidence(),
            },
        )?;
        if finished.needs_cleanup() {
            let saved = Journal::Finished {
                fence: fence.clone(),
                report: finished.report.receipted_copy(),
                log_chunks: Some(Vec::new()),
            };
            write_journal(journal_path, &saved)?;
        }
        Ok(())
    }

    fn journal_path(&self, fence: &ExecutionFence) -> PathBuf {
        self.directory
            .join(format!("attempt-{}.json", fence.attempt_id))
    }

    fn prepare(
        &self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
        journal_path: &Path,
    ) -> Result<Prepared> {
        let _lock = private_state::lock_file(self.directory, policy::LOCK_FILE)?;
        if let Some(bytes) = private_state::read(journal_path, JOURNAL_BYTES)? {
            return read_journal(fence, &bytes);
        }
        self.prepare_new(transport, fence, journal_path)
    }

    fn prepare_new(
        &self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
        journal_path: &Path,
    ) -> Result<Prepared> {
        let lease = transport.accept(fence)?;
        let (command, digest) = self.authorize(&lease)?;
        let intent = Journal::StartIntent {
            fence: fence.clone(),
            digest: digest.clone(),
            log_chunks: Vec::new(),
        };
        write_journal(journal_path, &intent)?;
        Ok(Prepared::Launch(Box::new(command), digest))
    }

    fn authorize(&self, lease: &ExecutionLease) -> Result<(workspace::PreparedCommand, String)> {
        let snapshot = policy::read_policy(self.directory)?;
        snapshot.check(&lease.assignment, Utc::now())?;
        let digest = policy::approved_digest(self.directory, &lease.assignment)?;
        Ok((workspace::prepare(self, &snapshot, lease)?, digest))
    }

    fn launch(
        &self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
        path: &Path,
        command: workspace::PreparedCommand,
        digest: String,
    ) -> Result<FinishedReport> {
        let expiry = transport.start(fence)?;
        let mut running = RunningAttempt {
            fence,
            path,
            digest,
            lease: RunningLease::new(expiry),
            logs: live_delivery::LiveDelivery::default(),
        };
        let report = process::run(command, self.stopped, |output| {
            running.observe(transport, output)
        });
        running.finish(report)
    }
}

struct RunningAttempt<'a> {
    fence: &'a ExecutionFence,
    path: &'a Path,
    digest: String,
    lease: RunningLease,
    logs: live_delivery::LiveDelivery,
}

impl RunningAttempt<'_> {
    fn observe(
        &mut self,
        transport: &mut impl AttemptTransport,
        output: Option<&process::OutputCapture>,
    ) -> Result<bool> {
        let Some(cancel) = self
            .lease
            .maintain(|now| transport.heartbeat(self.fence, now))?
        else {
            return Ok(false);
        };
        if let Some(output) = output.filter(|_| !cancel) {
            let (stdout, stderr) = output.live_logs();
            if self.logs.harvest(&stdout, &stderr) {
                write_journal(
                    self.path,
                    &Journal::StartIntent {
                        fence: self.fence.clone(),
                        digest: self.digest.clone(),
                        log_chunks: self.logs.chunks().to_vec(),
                    },
                )?;
            }
            let _ = self.logs.send_one(transport, self.fence);
        }
        Ok(cancel)
    }

    fn finish(mut self, mut report: LocalExecutionReport) -> Result<FinishedReport> {
        if report.retain_logs {
            self.logs.harvest(&report.stdout, &report.stderr);
            report.truncated |= self.logs.truncated(&report.stdout, &report.stderr);
        }
        let log_chunks = Some(self.logs.into_chunks());
        write_journal(
            self.path,
            &Journal::Finished {
                fence: self.fence.clone(),
                report: report.receipted_copy(),
                log_chunks: log_chunks.clone(),
            },
        )?;
        Ok(FinishedReport { report, log_chunks })
    }
}

#[cfg(feature = "sqlite")]
fn maintain_lease(
    expiry: &mut DateTime<Utc>,
    deadline: DateTime<Utc>,
    renew: impl FnOnce(DateTime<Utc>) -> Result<DateTime<Utc>>,
) -> Result<()> {
    let now = Utc::now();
    ensure!(now < *expiry, "local execution lease expired");
    if *expiry < deadline && *expiry - now <= RENEW_WINDOW {
        let renewed = renew(now)?;
        ensure!(
            Utc::now() < *expiry,
            "local execution lease expired during renewal"
        );
        *expiry = renewed;
    }
    Ok(())
}

struct RunningLease {
    expiry: DateTime<Utc>,
    next_check: Instant,
}

impl RunningLease {
    fn new(expiry: DateTime<Utc>) -> Self {
        Self {
            expiry,
            next_check: Instant::now(),
        }
    }

    fn maintain(
        &mut self,
        heartbeat: impl FnOnce(DateTime<Utc>) -> Result<ExecutionHeartbeat>,
    ) -> Result<Option<bool>> {
        let now = Utc::now();
        ensure!(now < self.expiry, "local execution lease expired");
        if Instant::now() < self.next_check {
            return Ok(None);
        }
        let state = heartbeat(now)?;
        ensure!(
            Utc::now() < self.expiry,
            "local execution lease expired during heartbeat"
        );
        self.expiry = state.expires_at;
        self.next_check = Instant::now() + HEARTBEAT_INTERVAL;
        Ok(Some(state.cancel_requested))
    }
}

impl LocalExecutionReport {
    fn receipted_copy(&self) -> Self {
        let mut saved = self.clone();
        saved.stdout.clear();
        saved.stderr.clear();
        saved.truncated = self.evidence().output_truncated;
        saved.retain_logs = false;
        saved
    }

    fn evidence(&self) -> ExecutionEvidence {
        let exported_truncation = self.retain_logs
            && self.stdout.len().max(self.stderr.len()) > super::evidence::LOG_STREAM_BYTES;
        ExecutionEvidence {
            result: self.completion(),
            exit_code: self.exit_code,
            timed_out: matches!(self.outcome, Outcome::TimedOut),
            output_truncated: self.truncated || exported_truncation,
            result_invalid: self.result_invalid,
            output: self.output.clone(),
        }
    }

    fn completion(&self) -> Completion {
        match self.outcome {
            Outcome::Succeeded => Completion::Succeeded,
            Outcome::Failed | Outcome::TimedOut => Completion::Failed,
            Outcome::Interrupted => Completion::Interrupted,
            Outcome::Cancelled => Completion::Cancelled,
        }
    }
}

struct FinishedReport {
    report: LocalExecutionReport,
    log_chunks: Option<Vec<ExecutionLogChunk>>,
}

impl FinishedReport {
    fn needs_cleanup(&self) -> bool {
        self.log_chunks
            .as_ref()
            .is_some_and(|chunks| !chunks.is_empty())
            || self.report.retain_logs
    }
}

enum Prepared {
    Launch(Box<workspace::PreparedCommand>, String),
    Replay(FinishedReport),
    Uncertain(Vec<ExecutionLogChunk>),
}

fn read_journal(expected: &ExecutionFence, bytes: &[u8]) -> Result<Prepared> {
    match serde_json::from_slice::<Journal>(bytes).context("decode execution attempt journal")? {
        Journal::StartIntent {
            fence, log_chunks, ..
        } => {
            ensure!(&fence == expected, "execution journal fence mismatch");
            Ok(Prepared::Uncertain(log_chunks))
        }
        Journal::Finished {
            fence,
            report,
            log_chunks,
        } => {
            ensure!(&fence == expected, "execution journal fence mismatch");
            Ok(Prepared::Replay(FinishedReport { report, log_chunks }))
        }
    }
}

fn write_journal(path: &Path, journal: &Journal) -> Result<()> {
    private_state::write(path, &serde_json::to_vec(journal)?)
}

pub fn pending_local_execution(directory: &Path) -> Result<Option<ExecutionLease>> {
    private_state::check_directory(directory)?;
    private_state::read(&directory.join(PENDING_FILE), PENDING_LIMIT)?
        .map(|bytes| serde_json::from_slice(&bytes).context("decode pending execution lease"))
        .transpose()
}

fn write_pending(directory: &Path, lease: &ExecutionLease) -> Result<()> {
    private_state::write(&directory.join(PENDING_FILE), &serde_json::to_vec(lease)?)
}

fn clear_pending(directory: &Path) -> Result<()> {
    std::fs::remove_file(directory.join(PENDING_FILE))?;
    std::fs::File::open(directory)?.sync_all()?;
    Ok(())
}
