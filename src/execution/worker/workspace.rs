// @feature execution
// @spec docs/features/execution.md
// @boundary workspace-isolation: platform sandbox parameters come from installed policy.
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::gateway::AgentGateway;
use super::{
    super::{Capability, ExecutionLease, ExecutorKind, Isolation, PolicySnapshot, Provider},
    agent_invocation,
    result_file::ResultFile,
    WorkerContext,
};
use anyhow::{ensure, Context, Result};
use chrono::{TimeDelta, Utc};
use serde_json::Value;
use std::{
    borrow::Cow,
    ffi::OsStr,
    fs::File,
    io::{Seek, Write},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const COMPLETION_RESERVE_MS: i64 = 750;

pub(super) struct PreparedCommand {
    pub(super) command: Command,
    pub(super) input: File,
    pub(super) deadline: Instant,
    pub(super) result_file: Option<ResultFile>,
    pub(super) retain_logs: bool,
    pub(super) provider: Option<Provider>,
    pub(super) agent_home: Option<tempfile::TempDir>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) gateway: Option<AgentGateway>,
}

pub(super) fn prepare(
    worker: &WorkerContext<'_>,
    snapshot: &PolicySnapshot,
    lease: &ExecutionLease,
) -> Result<PreparedCommand> {
    let capability = &snapshot.manifest.capabilities[&lease.assignment.capability];
    let mut invocation = invocation(snapshot, capability, &lease.assignment.inputs)?;
    let (paths, deadline) =
        prepare_workspace(worker, snapshot, lease, capability, invocation.program)?;
    let files = AttemptFiles::stage(
        worker.directory,
        snapshot,
        capability,
        &paths.project,
        invocation.input,
    )?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let gateway = prepare_gateway(
        &mut invocation.args,
        workspace_policy(worker, snapshot, capability, &paths),
        deadline,
        &files,
    )?;
    let mut sandbox_files = files.sandbox_paths();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        sandbox_files.gateway = gateway.as_ref().zip(capability.provider);
    }
    Ok(PreparedCommand {
        command: paths.command(&invocation.args, deadline, sandbox_files)?,
        result_file: files.result,
        retain_logs: capability.retain_logs,
        provider: capability.provider,
        agent_home: files.agent_home,
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        gateway,
        input: files.input,
        deadline,
    })
}

struct Invocation<'a> {
    program: &'a Path,
    args: Cow<'a, [String]>,
    input: Vec<u8>,
}

fn invocation<'a>(
    snapshot: &'a PolicySnapshot,
    capability: &'a Capability,
    inputs: &Value,
) -> Result<Invocation<'a>> {
    match capability.kind {
        ExecutorKind::Command => {
            let mut input = serde_json::to_vec(inputs)?;
            input.push(b'\n');
            Ok(Invocation {
                program: capability
                    .program
                    .as_deref()
                    .context("command has no program")?,
                args: Cow::Borrowed(capability.args.as_deref().unwrap_or_default()),
                input,
            })
        }
        ExecutorKind::Agent => {
            let provider = capability
                .provider
                .as_ref()
                .context("agent has no provider")?;
            let program = snapshot
                .manifest
                .agent_adapters
                .get(provider)
                .context("agent has no installed provider adapter executable")?;
            Ok(Invocation {
                program,
                args: Cow::Owned(agent_invocation::invocation_args(provider)),
                input: agent_invocation::prompt(snapshot, capability, inputs)?.into_bytes(),
            })
        }
    }
}

fn prepare_workspace(
    worker: &WorkerContext<'_>,
    snapshot: &PolicySnapshot,
    lease: &ExecutionLease,
    capability: &Capability,
    program: &Path,
) -> Result<(WorkspacePaths, Instant)> {
    let profile = snapshot
        .manifest
        .profiles
        .get(&capability.execution_profile)
        .context("capability has no installed isolation profile")?;
    let Isolation::Workspace = profile.isolation;
    let project = &snapshot.manifest.projects[&lease.assignment.project];
    Ok((
        WorkspacePaths::resolve(&project.path, program, worker)?,
        execution_deadline(lease, capability)?,
    ))
}

fn execution_deadline(lease: &ExecutionLease, capability: &Capability) -> Result<Instant> {
    let available =
        (lease.assignment.deadline - Utc::now() - TimeDelta::milliseconds(COMPLETION_RESERVE_MS))
            .to_std()
            .context("execution assignment lacks time to run and report")?;
    Ok(Instant::now() + available.min(Duration::from_secs(capability.timeout_seconds.into())))
}

struct WorkspacePaths {
    project: PathBuf,
    program: PathBuf,
}

struct ChildFiles<'a> {
    result: Option<&'a OsStr>,
    agent_home: Option<&'a Path>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    gateway: Option<(&'a AgentGateway, Provider)>,
}

struct AttemptFiles {
    input: File,
    result: Option<ResultFile>,
    agent_home: Option<tempfile::TempDir>,
}

impl AttemptFiles {
    fn stage(
        state: &Path,
        snapshot: &PolicySnapshot,
        capability: &Capability,
        project: &Path,
        mut input: Vec<u8>,
    ) -> Result<Self> {
        let result = ResultFile::prepare(snapshot, capability, project)?;
        let agent_home = capability
            .provider
            .map(|_| create_agent_home(state))
            .transpose()?;
        if let Some((_, file)) = capability.provider.zip(result.as_ref()) {
            agent_invocation::request_result_file(&mut input, file.name())?;
        }
        Ok(Self {
            input: input_file(&input)?,
            result,
            agent_home,
        })
    }

    fn sandbox_paths(&self) -> ChildFiles<'_> {
        ChildFiles {
            result: self.result.as_ref().map(ResultFile::name),
            agent_home: self.agent_home.as_ref().map(tempfile::TempDir::path),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            gateway: None,
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
struct GatewayPolicy<'a> {
    provider: Provider,
    config: &'a super::super::AgentEgress,
    workspace: &'a Path,
    state: &'a Path,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn workspace_policy<'a>(
    worker: &'a WorkerContext<'_>,
    snapshot: &'a PolicySnapshot,
    capability: &'a Capability,
    paths: &'a WorkspacePaths,
) -> Option<GatewayPolicy<'a>> {
    let (provider, config) = snapshot.manifest.egress_for(capability)?;
    Some(GatewayPolicy {
        provider,
        config,
        workspace: &paths.project,
        state: worker.directory,
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn prepare_gateway(
    args: &mut Cow<'_, [String]>,
    policy: Option<GatewayPolicy<'_>>,
    deadline: Instant,
    files: &AttemptFiles,
) -> Result<Option<AgentGateway>> {
    let Some(policy) = policy else {
        return Ok(None);
    };
    let credential = canonical_path(&policy.config.credential_file)?;
    ensure!(
        !overlap(&credential, policy.workspace) && !system_readable(&credential),
        "provider credential must be outside the isolated workspace"
    );
    let gateway = AgentGateway::start(policy.provider, policy.config, policy.state, deadline)?;
    #[cfg(target_os = "linux")]
    crate::private_state::write(
        &files
            .agent_home
            .as_ref()
            .context("agent home is absent")?
            .path()
            .join(super::gateway::bridge::CREDENTIAL_FILE),
        gateway.token().as_bytes(),
    )?;
    #[cfg(target_os = "macos")]
    let _ = files;
    let argv = args.to_mut();
    let offset = argv.len() - usize::from(matches!(policy.provider, Provider::Codex));
    argv.splice(
        offset..offset,
        agent_invocation::gateway_args(policy.provider, gateway.port(), &policy.config.model),
    );
    Ok(Some(gateway))
}

fn create_agent_home(state: &Path) -> std::io::Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix(".nexus-agent-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(state.canonicalize()?)
}

impl WorkspacePaths {
    fn command(
        &self,
        args: &[String],
        deadline: Instant,
        files: ChildFiles<'_>,
    ) -> Result<Command> {
        let mut command = isolated_command(self, args, files)?;
        command.current_dir(&self.project);
        limit_resources(&mut command, deadline);
        Ok(command)
    }

    fn resolve(project: &Path, program: &Path, worker: &WorkerContext<'_>) -> Result<Self> {
        let project = canonical_path(project)?;
        ensure!(
            project.is_dir() && project.parent().is_some(),
            "workspace must be a non-root directory"
        );
        let state = worker
            .directory
            .canonicalize()
            .context("resolve runner state directory")?;
        ensure!(
            !overlap(&project, &state)
                && !overlap(&project, worker.protected)
                && !system_readable(&state)
                && !system_readable(worker.protected),
            "workspace overlaps private execution or credential state"
        );
        let program = canonical_path(program)?;
        let metadata = program.metadata()?;
        ensure!(
            metadata.is_file()
                && metadata.permissions().mode() & 0o022 == 0
                && !program.starts_with(&project),
            "workspace executable must be a regular program outside the writable project"
        );
        Ok(Self { project, program })
    }
}

fn system_readable(path: &Path) -> bool {
    [
        "/System", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/dev", "/proc",
    ]
    .iter()
    .any(|root| path.starts_with(root))
}

fn limit_resources(command: &mut Command, deadline: Instant) {
    let cpu_seconds = deadline.saturating_duration_since(Instant::now()).as_secs() + 2;
    // SAFETY: the child setup performs only async-signal-safe system calls.
    unsafe {
        command.pre_exec(move || {
            let cpu = libc::rlimit {
                rlim_cur: cpu_seconds + 1,
                rlim_max: cpu_seconds + 1,
            };
            let size = libc::rlimit {
                rlim_cur: 64 * 1024 * 1024,
                rlim_max: 64 * 1024 * 1024,
            };
            if libc::setrlimit(libc::RLIMIT_CPU, &cpu) != 0
                || libc::setrlimit(libc::RLIMIT_FSIZE, &size) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

fn canonical_path(path: &Path) -> Result<PathBuf> {
    let resolved = path
        .canonicalize()
        .context("resolve installed execution path")?;
    ensure!(
        resolved == path,
        "installed execution path must be canonical"
    );
    Ok(resolved)
}

fn overlap(first: &Path, second: &Path) -> bool {
    first.starts_with(second) || second.starts_with(first)
}

fn input_file(inputs: &[u8]) -> Result<File> {
    let mut input = tempfile::tempfile()?;
    input.write_all(inputs)?;
    input.rewind()?;
    Ok(input)
}

#[cfg(target_os = "macos")]
fn isolated_command(
    paths: &WorkspacePaths,
    args: &[String],
    files: ChildFiles<'_>,
) -> Result<Command> {
    const SANDBOX: &str = "/usr/bin/sandbox-exec";
    const PROFILE: &str = r#"
        (version 1)
        (deny default)
        (allow sysctl-read)
        (allow process-exec (literal (param "PROGRAM")))
        (allow file-read-metadata)
        (allow file-read* (literal "/" "/dev/null") (literal (param "PROGRAM"))
            (subpath "/System" "/usr/lib" "/bin" "/usr/bin")
            (subpath (param "WORKSPACE")))
        (allow file-write* (subpath (param "WORKSPACE")))
    "#;
    ensure!(
        Path::new(SANDBOX).is_file(),
        "workspace isolation is unavailable"
    );
    let project = paths
        .project
        .to_str()
        .context("workspace path is not UTF-8")?;
    let program = paths
        .program
        .to_str()
        .context("execution program path is not UTF-8")?;
    let mut command = Command::new(SANDBOX);
    command.env_clear();
    let mut profile = PROFILE.to_owned();
    if let Some(result) = files.result {
        command.env("NEXUS_RESULT_FILE", result);
    }
    if let Some(home) = files.agent_home {
        let path = home.to_str().context("agent home is not UTF-8")?;
        profile.push_str("\n(allow file-read* file-write* (subpath (param \"AGENT_HOME\")))\n");
        command.args(["-D", &format!("AGENT_HOME={path}")]);
        command.env("HOME", home);
    }
    if let Some((gateway, provider)) = files.gateway {
        configure_mac_gateway(&mut command, &mut profile, gateway, provider);
    }
    command
        .args([
            "-p",
            &profile,
            "-D",
            &format!("WORKSPACE={project}"),
            "-D",
            &format!("PROGRAM={program}"),
        ])
        .arg(&paths.program)
        .args(args);
    Ok(command)
}

#[cfg(target_os = "macos")]
fn configure_mac_gateway(
    command: &mut Command,
    profile: &mut String,
    gateway: &AgentGateway,
    provider: Provider,
) {
    profile.push_str(
        r#"
(allow network-outbound (remote ip (param "PROVIDER_ENDPOINT")))
"#,
    );
    command.args([
        "-D",
        &format!("PROVIDER_ENDPOINT=localhost:{}", gateway.port()),
    ]);
    match provider {
        Provider::Codex => {
            command.env("NEXUS_PROVIDER_GATEWAY_TOKEN", gateway.token());
        }
        Provider::Claude => {
            command.env("ANTHROPIC_AUTH_TOKEN", gateway.token()).env(
                "ANTHROPIC_BASE_URL",
                format!("http://127.0.0.1:{}", gateway.port()),
            );
        }
    }
}

#[cfg(target_os = "linux")]
fn isolated_command(
    paths: &WorkspacePaths,
    args: &[String],
    files: ChildFiles<'_>,
) -> Result<Command> {
    const SANDBOX: &str = "/usr/bin/bwrap";
    ensure!(
        Path::new(SANDBOX).is_file(),
        "workspace isolation requires bubblewrap"
    );
    // The controller owner is the host identity that would own workspace writes.
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "workspace execution requires a non-root runner"
    );
    let mut command = Command::new(SANDBOX);
    command.env_clear();
    command.args([
        "--unshare-user",
        "--disable-userns",
        "--unshare-pid",
        "--unshare-net",
        "--unshare-ipc",
        "--unshare-uts",
        "--new-session",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
        "--size",
        "67108864",
        "--tmpfs",
        "/tmp",
    ]);
    for root in ["/usr", "/bin", "/sbin", "/lib", "/lib64"] {
        command.args(["--ro-bind-try", root, root]);
    }
    linux_mount_workspace(&mut command, paths, &files);
    if let Some((gateway, provider)) = files.gateway {
        linux_provider_bridge(&mut command, paths, gateway, provider)?;
    } else if system_readable(&paths.program) {
        command.arg("--").arg(&paths.program);
    } else {
        command.arg("--ro-bind").arg(&paths.program).args([
            "/nexus-program",
            "--",
            "/nexus-program",
        ]);
    }
    command.args(args);
    Ok(command)
}

#[cfg(target_os = "linux")]
fn linux_mount_workspace(command: &mut Command, paths: &WorkspacePaths, files: &ChildFiles<'_>) {
    let home = if let Some(home) = files.agent_home {
        command.arg("--bind").arg(home).arg("/nexus-agent-home");
        "/nexus-agent-home"
    } else {
        "/workspace"
    };
    command
        .arg("--bind")
        .arg(&paths.project)
        .arg("/workspace")
        .args(["--chdir", "/workspace", "--setenv", "HOME"])
        .arg(home)
        .args(["--setenv", "PATH", "/usr/bin:/bin"]);
    if let Some(result) = files.result {
        command.args(["--setenv", "NEXUS_RESULT_FILE"]).arg(result);
    }
}

#[cfg(target_os = "linux")]
fn linux_provider_bridge(
    command: &mut Command,
    paths: &WorkspacePaths,
    gateway: &AgentGateway,
    provider: Provider,
) -> Result<()> {
    use super::gateway::bridge;

    let nexus = std::env::current_exe()?.canonicalize()?;
    ensure!(
        !overlap(&nexus, &paths.project),
        "provider bridge must be outside the writable project"
    );
    let provider = match provider {
        Provider::Codex => "codex",
        Provider::Claude => "claude",
    };
    command
        .args(["--dir", "/run/nexus", "--ro-bind"])
        .arg(gateway.socket_path())
        .args([bridge::GATEWAY_SOCKET, "--ro-bind"])
        .arg(nexus)
        .args([bridge::BRIDGE_PROGRAM, "--ro-bind"])
        .arg(&paths.program)
        .args([
            bridge::ADAPTER_PROGRAM,
            "--",
            bridge::BRIDGE_PROGRAM,
            "__provider_bridge",
            provider,
        ]);
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn isolated_command(
    paths: &WorkspacePaths,
    _args: &[String],
    _files: ChildFiles<'_>,
) -> Result<Command> {
    anyhow::bail!(
        "workspace isolation for {} is unavailable on this platform",
        paths.program.display()
    );
}
