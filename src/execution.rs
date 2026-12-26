// @feature execution
// @spec docs/features/execution.md
// @entrypoint inspect_manifest
// @boundary execution-manifest: decode bounded operator-selected TOML and input schemas.
pub(crate) mod evidence;
mod inspection;
mod policy;
mod queue;
mod result_inputs;
mod run_history;
pub use result_inputs::{ResultInputFailure, ResultInputMapping};
pub use run_history::{
    ExecutionRunCursor, ExecutionRunFilter, ExecutionRunListItem, ExecutionRunPage,
};
mod worker;
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use worker::run_provider_bridge;

pub use evidence::{
    ExecutionEvidence, ExecutionLogChunk, ExecutionLogEntry, ExecutionLogPage,
    ExecutionPublication, ExecutionStream,
};
pub use inspection::{
    ExecutionActionReport, ExecutionAttemptReport, ExecutionEventReport, ExecutionRunReport,
    ExecutionState,
};
pub use inspection::{ExecutionDeliveryEvidence, ExecutionTransition, ExecutionWorkEvidence};
pub(crate) use policy::LocalPolicyRoutes;
pub use policy::{approve_assignment, check_assignment, install_policy, Assignment};
pub(crate) use queue::MAX_RUN_ACTIONS;
pub use queue::{
    Completion, ExecutionCancellation, ExecutionFence, ExecutionHeartbeat, ExecutionLease,
    ExecutionReplay, QueueAction, QueueDeadline, QueueSubmission, RunnerOffer, RunnerSelector,
};
#[cfg(feature = "sqlite")]
pub use worker::run_local_lease;
#[cfg(feature = "sqlite")]
pub(crate) use worker::WorkerSettings;
pub use worker::{pending_local_execution, poll_remote_execution, run_remote_execution};

use crate::automation_input::{valid_name, validate_schema, ManifestAssets, MAX_MANIFEST_BYTES};
use crate::config::{canonical_project_id, read_bounded_config_file, ModelProvider as Provider};
use anyhow::{ensure, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const MAX_POLICY_ENTRIES: usize = 128;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityManifest {
    #[schemars(range(min = 1, max = 1))]
    version: u32,
    runner: Runner,
    projects: BTreeMap<String, Project>,
    capabilities: BTreeMap<String, Capability>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    agent_adapters: BTreeMap<Provider, PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    agent_egress: BTreeMap<Provider, AgentEgress>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    profiles: BTreeMap<String, ExecutionProfile>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExecutionProfile {
    isolation: Isolation,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Isolation {
    Workspace,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentEgress {
    model: String,
    credential_file: PathBuf,
    #[schemars(range(min = 1, max = 64))]
    request_limit: u8,
}

impl AgentEgress {
    fn validate(&self) -> Result<()> {
        ensure!(
            (1..=128).contains(&self.model.len())
                && self
                    .model
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte)),
            "invalid provider model name"
        );
        ensure!(
            self.credential_file.is_absolute() && (1..=64).contains(&self.request_limit),
            "provider egress needs an absolute credential file and a request limit between 1 and 64"
        );
        Ok(())
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Runner {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    machine_id: Option<uuid::Uuid>,
    #[serde(default)]
    enabled: bool,
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 128))]
    max_concurrent_jobs: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Project {
    path: PathBuf,
    project_id: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Approval {
    Automatic,
    Required,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ExecutorKind {
    Command,
    Agent,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Instruction {
    LocalTemplate,
    AuthenticatedUser,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Capability {
    #[serde(rename = "type")]
    kind: ExecutorKind,
    program: Option<PathBuf>,
    args: Option<Vec<String>>,
    provider: Option<Provider>,
    instruction_source: Option<Instruction>,
    instruction_template: Option<PathBuf>,
    projects: Vec<String>,
    source_allowlist: Vec<String>,
    input_schema: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result_schema: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    retain_logs: bool,
    approval: Approval,
    execution_profile: String,
    #[schemars(range(min = 1, max = 86400))]
    timeout_seconds: u32,
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 128))]
    max_concurrent: u32,
}

const fn one() -> u32 {
    1
}

#[derive(Serialize)]
pub struct ManifestSummary {
    version: u32,
    runner: String,
    enabled: bool,
    revision: String,
    capabilities: Vec<String>,
}

pub fn inspect_manifest(path: &Path) -> Result<ManifestSummary> {
    PolicySnapshot::load(path)?.summary()
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PolicySnapshot {
    manifest: CapabilityManifest,
    assets: BTreeMap<PathBuf, String>,
}

impl PolicySnapshot {
    fn load(path: &Path) -> Result<Self> {
        let path = path.canonicalize().context("locate capability manifest")?;
        let manifest = CapabilityManifest::load(&path)?;
        let directory = path.parent().context("manifest has no parent directory")?;
        let assets = load_assets(directory, &manifest)?;
        Ok(Self { manifest, assets })
    }

    fn revision(&self) -> Result<String> {
        let mut revision = blake3::Hasher::new();
        revision.update(b"nexus-execution-manifest-v1\0");
        revision.update(&serde_json::to_vec(&(&self.manifest, &self.assets))?);
        Ok(revision.finalize().to_hex().to_string())
    }

    fn summary(&self) -> Result<ManifestSummary> {
        Ok(ManifestSummary {
            version: self.manifest.version,
            runner: self.manifest.runner.name.clone(),
            enabled: self.manifest.runner.enabled,
            revision: self.revision()?,
            capabilities: self.manifest.capabilities.keys().cloned().collect(),
        })
    }
}

impl CapabilityManifest {
    fn load(path: &Path) -> Result<Self> {
        let source = read_bounded_config_file(path, MAX_MANIFEST_BYTES)?;
        let manifest: Self = toml::from_str(&source).context("parse capability manifest")?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported execution manifest version");
        ensure!(valid_name(&self.runner.name), "invalid runner name");
        ensure!(
            self.runner
                .machine_id
                .is_none_or(|machine| !machine.is_nil()),
            "invalid runner machine ID"
        );
        ensure!(
            (1..=128).contains(&self.runner.max_concurrent_jobs),
            "runner concurrency must be between 1 and 128"
        );
        ensure!(
            (1..=MAX_POLICY_ENTRIES).contains(&self.projects.len())
                && (1..=MAX_POLICY_ENTRIES).contains(&self.capabilities.len()),
            "manifest needs between 1 and {MAX_POLICY_ENTRIES} projects and capabilities"
        );
        for (alias, project) in &self.projects {
            ensure!(valid_name(alias), "invalid project alias");
            ensure!(
                project.path.is_absolute()
                    && canonical_project_id(&project.project_id) == Ok(project.project_id.as_str()),
                "project {alias} needs an absolute path and a canonical project ID"
            );
        }
        for (name, capability) in &self.capabilities {
            ensure!(valid_name(name), "invalid capability name");
            capability
                .validate(self)
                .with_context(|| format!("validate capability {name}"))?;
        }
        ensure!(
            self.profiles.len() <= MAX_POLICY_ENTRIES
                && self.profiles.keys().all(|name| valid_name(name)),
            "invalid execution profiles"
        );
        ensure!(
            self.agent_adapters
                .values()
                .all(|program| program.is_absolute()),
            "agent adapters require absolute executable paths"
        );
        self.validate_agent_egress()
    }

    fn egress_for(&self, capability: &Capability) -> Option<(Provider, &AgentEgress)> {
        let provider = capability.provider?;
        self.agent_egress
            .get(&provider)
            .map(|config| (provider, config))
    }

    fn validate_agent_egress(&self) -> Result<()> {
        for (provider, egress) in &self.agent_egress {
            ensure!(
                self.agent_adapters.contains_key(provider),
                "provider egress requires an installed agent adapter"
            );
            egress.validate()?;
        }
        Ok(())
    }
}

impl Capability {
    fn validate(&self, manifest: &CapabilityManifest) -> Result<()> {
        ensure!(
            (1..=MAX_POLICY_ENTRIES).contains(&self.projects.len())
                && self
                    .projects
                    .iter()
                    .all(|name| manifest.projects.contains_key(name))
                && unique(&self.projects),
            "projects must be a nonempty list of distinct, defined aliases"
        );
        ensure!(
            (1..=MAX_POLICY_ENTRIES).contains(&self.source_allowlist.len())
                && self
                    .source_allowlist
                    .iter()
                    .all(|source| valid_name(source))
                && unique(&self.source_allowlist),
            "source_allowlist must be a nonempty list of distinct source names"
        );
        ensure!(
            valid_name(&self.execution_profile)
                && (1..=86_400).contains(&self.timeout_seconds)
                && (1..=manifest.runner.max_concurrent_jobs).contains(&self.max_concurrent),
            "invalid execution profile, timeout, or concurrency"
        );
        match self.kind {
            ExecutorKind::Command => self.validate_command(),
            ExecutorKind::Agent => self.validate_agent(manifest),
        }
    }

    fn validate_command(&self) -> Result<()> {
        ensure!(
            self.provider.is_none()
                && self.instruction_source.is_none()
                && self.instruction_template.is_none(),
            "command capabilities cannot set agent fields"
        );
        let args = self.args.as_deref().unwrap_or_default();
        ensure!(
            self.program
                .as_ref()
                .is_some_and(|program| program.is_absolute())
                && args.len() <= MAX_POLICY_ENTRIES
                && args
                    .iter()
                    .all(|arg| arg.len() <= 8_192 && !arg.contains('\0')),
            "command needs an absolute program and bounded arguments"
        );
        Ok(())
    }

    fn validate_agent(&self, manifest: &CapabilityManifest) -> Result<()> {
        let egress = manifest.egress_for(self).is_some();
        ensure!(
            !egress || matches!(self.approval, Approval::Required),
            "provider egress requires local approval"
        );
        ensure!(
            self.provider.is_some() && self.program.is_none() && self.args.is_none(),
            "agent needs a provider and cannot set command fields"
        );
        match (&self.instruction_source, &self.instruction_template) {
            (Some(Instruction::LocalTemplate), Some(_)) => {}
            (Some(Instruction::AuthenticatedUser), None) => ensure!(
                matches!(self.approval, Approval::Required),
                "authenticated user instructions require local approval"
            ),
            _ => anyhow::bail!("agent needs exactly the fields for its instruction source"),
        }
        Ok(())
    }
}

fn unique(names: &[String]) -> bool {
    names.iter().collect::<BTreeSet<_>>().len() == names.len()
}

fn load_assets(
    directory: &Path,
    manifest: &CapabilityManifest,
) -> Result<BTreeMap<PathBuf, String>> {
    let mut assets = ManifestAssets::new(directory);
    for (name, capability) in &manifest.capabilities {
        capability
            .load_assets(&mut assets)
            .with_context(|| format!("load assets for capability {name}"))?;
    }
    Ok(assets.contents)
}

impl Capability {
    fn load_assets(&self, assets: &mut ManifestAssets<'_>) -> Result<()> {
        let schema = assets.read(&self.input_schema)?;
        validate_schema(schema)?;
        if let Some(result_schema) = &self.result_schema {
            validate_schema(assets.read(result_schema)?)?;
        }
        if let Some(instruction_template) = &self.instruction_template {
            ensure!(
                !assets.read(instruction_template)?.trim().is_empty(),
                "empty instruction template"
            );
        }
        Ok(())
    }
}
