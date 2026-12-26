// @feature work-history
// @spec docs/features/work-history.md
// @feature installation
// @feature code-concerns
// @spec docs/features/code-concerns.md
// @feature sos
// @feature usage-analytics
// @feature evals
// @feature tickets
// @spec docs/features/installation.md
// @spec docs/features/sos.md
// @spec docs/features/usage-analytics.md
// @spec docs/features/evals.md
// @spec docs/features/tickets.md
// @entrypoint setup_machine
// @entrypoint install_repository
// @boundary dynamic-json
mod project_binding;

use crate::agents::integration::{hook_configuration, mcp_server_arguments, Host};
use crate::config::{ClientConfig, Config};
use crate::persistence::Store;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[path = "installation_assets.rs"]
mod assets;
pub(crate) use assets::{AGENT_TRACES_SKILL, EXECUTION_SKILL, HOOKS_SKILL, TICKETS_SKILL};
use assets::{
    PI_EXTENSION_FILES, RETIRED_PI_UI_FILES, RETIRED_SKILL_FILES, SKILL_FILES, SKILL_NAMES,
};

const PROJECT_CONFIG: &str = "schema_version = 1\n";

#[derive(Debug, Serialize)]
pub struct MachineSetupReport {
    pub status: &'static str,
    pub executable: PathBuf,
    pub hosts: Vec<String>,
    pub skills: Vec<&'static str>,
    pub extensions: Vec<&'static str>,
    pub database: &'static str,
    pub mode: &'static str,
}

#[derive(Debug, Serialize)]
pub struct RepositoryInstallReport {
    pub status: &'static str,
    pub repository: PathBuf,
    pub config: PathBuf,
    pub database: &'static str,
    pub mode: &'static str,
}

pub fn setup_machine(
    executable: &Path,
    explicit_config: Option<&Path>,
) -> Result<MachineSetupReport> {
    prepare_machine(executable, explicit_config, SetupPurpose::Initial)
}

/// Refresh bundled assets after an update, including headless service installations.
pub fn refresh_machine(
    executable: &Path,
    explicit_config: Option<&Path>,
) -> Result<MachineSetupReport> {
    prepare_machine(executable, explicit_config, SetupPurpose::Refresh)
}

#[derive(PartialEq, Eq)]
enum SetupPurpose {
    Initial,
    Refresh,
}

struct HostHomes {
    home: PathBuf,
    codex: PathBuf,
    claude: PathBuf,
    agy: PathBuf,
}

impl HostHomes {
    fn resolve() -> Result<Self> {
        let home = dirs::home_dir().context("resolve home directory")?;
        let codex = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"));
        let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".claude"));
        let agy = std::env::var_os("AGY_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".gemini/config"));
        Ok(Self {
            home,
            codex,
            claude,
            agy,
        })
    }
}

fn prepare_machine(
    executable: &Path,
    explicit_config: Option<&Path>,
    purpose: SetupPurpose,
) -> Result<MachineSetupReport> {
    let homes = HostHomes::resolve()?;
    let (hosts, extensions) = install_agent_resources(executable, explicit_config, &homes)?;
    if hosts.is_empty() && purpose == SetupPurpose::Initial {
        bail!(
            "none of codex, claude, or agy is installed; install an agent host and rerun `nexus setup`"
        );
    }

    let loaded = Config::load(explicit_config, None)?;
    let database = match &loaded.config.client {
        ClientConfig::Local => {
            let _store = Store::open(&loaded.config.storage.database_path)?;
            "ready"
        }
        ClientConfig::Remote(_) => "remote",
    };
    Ok(MachineSetupReport {
        status: "ready",
        executable: executable.to_path_buf(),
        hosts,
        skills: SKILL_NAMES.to_vec(),
        extensions,
        database,
        mode: "advisory_only",
    })
}

fn install_agent_resources(
    executable: &Path,
    explicit_config: Option<&Path>,
    homes: &HostHomes,
) -> Result<(Vec<String>, Vec<&'static str>)> {
    [&homes.codex, &homes.claude, &homes.agy]
        .into_iter()
        .try_for_each(|root| {
            let skills = root.join("skills");
            install_embedded_files(&skills, &SKILL_FILES)?;
            remove_retired_files(&skills, &RETIRED_SKILL_FILES)
        })?;
    let hosts = install_host_integrations(executable, explicit_config, homes)?;
    let extensions = if command_available("pi") {
        install_pi_extension(
            &homes.home.join(".pi/agent/extensions/nexus"),
            executable,
            explicit_config,
        )?;
        vec!["pi:nexus"]
    } else {
        Vec::new()
    };
    Ok((hosts, extensions))
}

fn install_pi_extension(
    root: &Path,
    executable: &Path,
    explicit_config: Option<&Path>,
) -> Result<()> {
    install_embedded_files(root, &PI_EXTENSION_FILES)?;
    let launch_context = pi_launch_context(executable, explicit_config)?;
    install_embedded_files(root, &[("launch-context.ts", launch_context.as_str())])?;
    remove_retired_files(root, &RETIRED_PI_UI_FILES)
}

fn pi_launch_context(executable: &Path, explicit_config: Option<&Path>) -> Result<String> {
    let executable = executable
        .to_str()
        .context("Nexus executable path must be UTF-8 for the Pi extension")?;
    let executable = serde_json::to_string(executable)?;
    let config = explicit_config
        .map(|path| {
            path.to_str()
                .context("Nexus configuration path must be UTF-8 for the Pi extension")
                .and_then(|path| serde_json::to_string(path).map_err(Into::into))
        })
        .transpose()?
        .map(|config| format!("  config: {config},\n"))
        .unwrap_or_default();
    Ok(format!(
        "// @feature runtime\n\
// @feature installation\n\
// @spec docs/features/runtime.md\n\
// @spec docs/features/installation.md\n\
\n\
export interface NexusLaunchContext {{\n\
  executable: string;\n\
  config?: string;\n\
}}\n\
\n\
export const nexusLaunchContext: NexusLaunchContext = {{\n\
  executable: {executable},\n\
{config}}};\n"
    ))
}

fn install_host_integrations(
    executable: &Path,
    explicit_config: Option<&Path>,
    homes: &HostHomes,
) -> Result<Vec<String>> {
    let mut hosts = Vec::new();
    for (host, settings) in [
        (Host::Codex, homes.codex.join("hooks.json")),
        (Host::Claude, homes.claude.join("settings.json")),
        (Host::Agy, homes.agy.join("hooks.json")),
    ] {
        if command_available(host.name()) {
            register_mcp(host, executable, explicit_config)?;
            let generated = hook_configuration(host, executable, explicit_config);
            if host == Host::Agy {
                merge_named_hook(&settings, generated)?;
            } else {
                merge_hooks(&settings, generated)?;
            }
            hosts.push(host.name().to_owned());
        }
    }
    Ok(hosts)
}

pub fn install_repository(
    repository: &Path,
    explicit_config: Option<&Path>,
    shared_with: Option<&Path>,
) -> Result<RepositoryInstallReport> {
    let repository = repository
        .canonicalize()
        .with_context(|| format!("resolve repository {}", repository.display()))?;
    let project_config = prepare_project_config(&repository)?;
    shared_with
        .map(|source| project_binding::share(&repository, source, &project_config, explicit_config))
        .transpose()?;
    let loaded = Config::load(explicit_config, Some(&repository))?;
    let database = match &loaded.config.client {
        ClientConfig::Local => {
            let _store = Store::open(&loaded.config.storage.database_path)?;
            "ready"
        }
        ClientConfig::Remote(_) => "remote",
    };
    Ok(RepositoryInstallReport {
        status: "ready",
        repository,
        config: project_config,
        database,
        mode: "advisory_only",
    })
}

fn prepare_project_config(repository: &Path) -> Result<PathBuf> {
    let project_config = repository_common_directory(repository)?.join("nexus.toml");
    ensure_project_config(&project_config)?;
    Ok(project_config)
}

fn ensure_project_config(project_config: &Path) -> Result<()> {
    if !project_config.exists() {
        std::fs::write(project_config, PROJECT_CONFIG)
            .with_context(|| format!("write {}", project_config.display()))?;
    }
    Ok(())
}

fn repository_common_directory(repository: &Path) -> Result<PathBuf> {
    crate::git_process::common_directory(repository)
        .context("read Git common directory")?
        .with_context(|| format!("{} is not a Git repository", repository.display()))
}

fn install_embedded_files(root: &Path, files: &[(&str, &str)]) -> Result<()> {
    for (relative_path, contents) in files {
        let path = root.join(relative_path);
        let directory = path.parent().context("embedded file must have a parent")?;
        std::fs::create_dir_all(directory)
            .with_context(|| format!("create {}", directory.display()))?;
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*contents) {
            std::fs::write(&path, contents).with_context(|| format!("write {}", path.display()))?;
        }
    }
    Ok(())
}

fn remove_retired_files(root: &Path, files: &[&str]) -> Result<()> {
    files.iter().try_for_each(|relative_path| {
        let path = root.join(relative_path);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error)
                .with_context(|| format!("remove retired Nexus resource {}", path.display())),
        }
    })
}

fn command_available(command: &str) -> bool {
    Command::new(command)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn register_mcp(host: Host, executable: &Path, explicit_config: Option<&Path>) -> Result<()> {
    let remove: Vec<OsString> = match host {
        Host::Codex | Host::Agy => ["mcp", "remove", "nexus"]
            .into_iter()
            .map(OsString::from)
            .collect(),
        Host::Claude => ["mcp", "remove", "--scope", "user", "nexus"]
            .into_iter()
            .map(OsString::from)
            .collect(),
    };
    let mut add: Vec<OsString> = match host {
        Host::Codex | Host::Agy => ["mcp", "add", "nexus", "--"]
            .into_iter()
            .map(OsString::from)
            .collect(),
        Host::Claude => [
            "mcp",
            "add",
            "--transport",
            "stdio",
            "--scope",
            "user",
            "nexus",
            "--",
        ]
        .into_iter()
        .map(OsString::from)
        .collect(),
    };
    add.extend(mcp_server_arguments(host, executable, explicit_config));
    let _ = Command::new(host.name())
        .args(remove)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let output = Command::new(host.name())
        .args(add)
        .output()
        .with_context(|| format!("register Nexus with {}", host.name()))?;
    if !output.status.success() {
        bail!(
            "{} MCP registration failed: {}",
            host.name(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn read_json_object(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(Value::Object(Default::default()));
    }
    let bytes = std::fs::read(path)?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_slice::<Value>(&bytes).with_context(|| format!("parse {}", path.display()))
}

fn merge_named_hook(path: &Path, generated: Value) -> Result<()> {
    let mut settings = read_json_object(path)?;
    let settings_object = settings
        .as_object_mut()
        .context("agent hooks root must be a JSON object")?;
    let generated_object = generated
        .as_object()
        .context("generated named hook must be a JSON object")?;
    for (name, definition) in generated_object {
        settings_object.insert(name.clone(), definition.clone());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(&settings)?)
        .with_context(|| format!("write {}", path.display()))
}

fn merge_hooks(path: &Path, generated: Value) -> Result<()> {
    let mut settings = read_json_object(path)?;
    let settings_object = settings
        .as_object_mut()
        .context("agent settings root must be a JSON object")?;
    let hooks = settings_object
        .entry("hooks")
        .or_insert_with(|| Value::Object(Default::default()))
        .as_object_mut()
        .context("agent hooks setting must be a JSON object")?;
    let generated_hooks = generated
        .get("hooks")
        .and_then(Value::as_object)
        .context("generated hooks must be a JSON object")?;
    for (event, generated_entries) in generated_hooks {
        let entries = hooks
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .with_context(|| format!("hook event {event} must be an array"))?;
        remove_nexus_handlers(entries);
        entries.extend(
            generated_entries
                .as_array()
                .with_context(|| format!("generated hook event {event} must be an array"))?
                .iter()
                .cloned(),
        );
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(&settings)?)
        .with_context(|| format!("write {}", path.display()))
}

fn remove_nexus_handlers(entries: &mut Vec<Value>) {
    for entry in entries.iter_mut() {
        if let Some(handlers) = entry.get_mut("hooks").and_then(Value::as_array_mut) {
            handlers.retain(|handler| !contains_nexus_hook(handler));
        }
    }
    entries.retain(|entry| {
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_none_or(|handlers| !handlers.is_empty())
    });
}

fn contains_nexus_hook(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            object.get("server").and_then(Value::as_str) == Some("nexus")
                || object
                    .get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|command| {
                        command.contains(" hook-session-end --agent ")
                            || command.contains(" work host-event --host ")
                    })
                || object.values().any(contains_nexus_hook)
        }
        Value::Array(values) => values.iter().any(contains_nexus_hook),
        _ => false,
    }
}
