// @feature execution
// @spec docs/features/execution.md
// @boundary isolated-process-output: capture only bounded output from a policy-authorized child.
use super::{
    agent_invocation, live_capture::LogCapture, workspace::PreparedCommand, LocalExecutionReport,
    Outcome,
};
use crate::process_capture::{self, CapturedOutput};
use anyhow::{Context, Result};
use std::{
    os::unix::process::CommandExt,
    process::{Child, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const STREAM_LIMIT: usize = 64 * 1024;

pub(super) fn run(
    command: PreparedCommand,
    stop: &AtomicBool,
    keep_lease: impl FnMut(Option<&OutputCapture>) -> Result<bool>,
) -> LocalExecutionReport {
    let mut command = command;
    let result_file = command.result_file.take();
    let _agent_home = command.agent_home.take();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let _gateway = command.gateway.take();
    let retain_logs = command.retain_logs;
    let provider = command.provider;
    let mut report = match supervise(command, stop, keep_lease) {
        Ok(report) => report,
        Err(_) => LocalExecutionReport {
            stderr: "local process supervision did not produce a confirmed result".into(),
            ..empty_report(Outcome::Interrupted)
        },
    };
    report.retain_logs = retain_logs;
    if matches!(report.outcome, Outcome::Succeeded)
        && provider.is_some_and(|provider| !agent_invocation::completed(provider, &report.stdout))
    {
        report.result_invalid = true;
        report.outcome = Outcome::Failed;
    }
    if let Some(result_file) = result_file.filter(|_| matches!(report.outcome, Outcome::Succeeded))
    {
        match result_file.read() {
            Ok(result) => report.output = Some(result),
            Err(_) => {
                report.result_invalid = true;
                report.outcome = Outcome::Failed;
            }
        }
    }
    report
}

fn supervise(
    prepared: PreparedCommand,
    stop: &AtomicBool,
    mut keep_lease: impl FnMut(Option<&OutputCapture>) -> Result<bool>,
) -> Result<LocalExecutionReport> {
    anyhow::ensure!(!stop.load(Ordering::Acquire), "local execution is stopping");
    if keep_lease(None)? {
        return Ok(empty_report(Outcome::Cancelled));
    }
    anyhow::ensure!(
        prepared.deadline > Instant::now(),
        "local execution has expired before spawn"
    );
    let deadline = prepared.deadline;
    let retain_logs = prepared.retain_logs;
    SupervisedChild::start(prepared)?.collect(deadline, stop, retain_logs, keep_lease)
}

fn empty_report(outcome: Outcome) -> LocalExecutionReport {
    LocalExecutionReport {
        outcome,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        truncated: false,
        retain_logs: false,
        result_invalid: false,
        output: None,
    }
}

pub(super) struct OutputCapture {
    stopped: Arc<AtomicBool>,
    stdout: process_capture::OutputReader,
    stderr: process_capture::OutputReader,
    observed_stdout: LogCapture,
    observed_stderr: LogCapture,
}

impl OutputCapture {
    fn start(child: &mut Child, retain_logs: bool) -> Result<Self> {
        let stdout = child.stdout.take().context("isolated stdout")?;
        let stderr = child.stderr.take().context("isolated stderr")?;
        process_capture::set_nonblocking(&stdout)?;
        process_capture::set_nonblocking(&stderr)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let observed_stdout = LogCapture::new(retain_logs);
        let observed_stderr = LogCapture::new(retain_logs);
        Ok(Self {
            stdout: process_capture::spawn_draining_capture(
                observed_stdout.observe(stdout),
                STREAM_LIMIT,
                stopped.clone(),
            ),
            stderr: process_capture::spawn_draining_capture(
                observed_stderr.observe(stderr),
                STREAM_LIMIT,
                stopped.clone(),
            ),
            observed_stdout,
            observed_stderr,
            stopped,
        })
    }

    pub(super) fn live_logs(&self) -> (String, String) {
        (self.observed_stdout.text(), self.observed_stderr.text())
    }

    fn finish(self) -> Result<(CapturedOutput, CapturedOutput)> {
        self.stopped.store(true, Ordering::Release);
        let join = |reader: process_capture::OutputReader| {
            reader
                .join()
                .map_err(|_| anyhow::anyhow!("isolated process capture stopped"))?
                .context("read isolated process output")
        };
        let stdout = join(self.stdout);
        let stderr = join(self.stderr);
        Ok((stdout?, stderr?))
    }
}

enum ProcessStatus {
    Exited(ExitStatus),
    TimedOut,
    Cancelled,
}

fn wait_status(
    child: &mut Child,
    deadline: Instant,
    stop: &AtomicBool,
    mut keep_lease: impl FnMut() -> Result<bool>,
) -> Result<ProcessStatus> {
    loop {
        anyhow::ensure!(!stop.load(Ordering::Acquire), "local execution stopped");
        if keep_lease()? {
            return Ok(ProcessStatus::Cancelled);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if let Some(status) = child.wait_timeout(remaining.min(Duration::from_millis(50)))? {
            return Ok(ProcessStatus::Exited(status));
        }
        if remaining.is_zero() {
            return Ok(ProcessStatus::TimedOut);
        }
    }
}

fn report(
    status: ProcessStatus,
    stdout: CapturedOutput,
    stderr: CapturedOutput,
) -> LocalExecutionReport {
    let (outcome, exit_code) = match status {
        ProcessStatus::Exited(status) if status.success() => (Outcome::Succeeded, status.code()),
        ProcessStatus::Exited(status) => (Outcome::Failed, status.code()),
        ProcessStatus::TimedOut => (Outcome::TimedOut, None),
        ProcessStatus::Cancelled => (Outcome::Cancelled, None),
    };
    LocalExecutionReport {
        outcome,
        exit_code,
        stdout: String::from_utf8_lossy(&stdout.bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr.bytes).into_owned(),
        truncated: stdout.exceeded || stderr.exceeded,
        ..empty_report(Outcome::Interrupted)
    }
}

struct SupervisedChild(Child);

impl SupervisedChild {
    fn start(mut prepared: PreparedCommand) -> Result<Self> {
        prepared
            .command
            .process_group(0)
            .stdin(Stdio::from(prepared.input))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(Self)
            .context("start isolated process")
    }

    fn collect(
        mut self,
        deadline: Instant,
        stop: &AtomicBool,
        retain_logs: bool,
        mut keep_lease: impl FnMut(Option<&OutputCapture>) -> Result<bool>,
    ) -> Result<LocalExecutionReport> {
        let outputs = OutputCapture::start(&mut self.0, retain_logs)?;
        let status = wait_status(&mut self.0, deadline, stop, || keep_lease(Some(&outputs)));
        let termination = if matches!(status, Ok(ProcessStatus::Exited(_))) {
            Ok(())
        } else {
            self.terminate()
        };
        drop(self);
        let (stdout, stderr) = outputs.finish()?;
        termination?;
        Ok(report(status?, stdout, stderr))
    }

    fn terminate(&mut self) -> Result<()> {
        if self.0.try_wait()?.is_none() {
            signal_process_group(&self.0)?;
            kill_launcher(&mut self.0)?;
            self.0.wait().context("reap isolated execution process")?;
        }
        Ok(())
    }
}

fn signal_process_group(child: &Child) -> Result<()> {
    let group = i32::try_from(child.id()).context("isolated process group out of range")?;
    // SAFETY: launch assigned a separate group identified by the child PID.
    let signal = unsafe { libc::kill(-group, libc::SIGKILL) };
    if signal == -1 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error).context("stop isolated execution group");
        }
    }
    Ok(())
}

fn kill_launcher(child: &mut Child) -> Result<()> {
    // The sandbox launcher can move to a new group when creating an isolated session.
    if let Err(error) = child.kill() {
        if child.try_wait()?.is_none() {
            return Err(error).context("stop isolated execution process");
        }
    }
    Ok(())
}

impl Drop for SupervisedChild {
    fn drop(&mut self) {
        if self.terminate().is_err() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
