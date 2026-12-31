// @feature hooks
// @spec docs/features/hooks.md
// @entrypoint preview_hook
// @boundary hook-manifest: typed trigger definitions and schema-validated JSON event inputs.
use crate::automation_input::{
    valid_name, validate_pointer, validate_schema, ManifestAssets, MAX_EVENT_BYTES,
    MAX_MANIFEST_BYTES,
};
use crate::config::{canonical_project_id, read_bounded_config_file};
use anyhow::{ensure, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_PREVIEW_INPUT_BYTES: usize = 256 * 1024;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HookManifest {
    #[schemars(range(min = 1, max = 1))]
    version: u32,
    id: String,
    name: Option<String>,
    #[serde(default)]
    enabled: bool,
    trigger: Trigger,
    actions: Vec<Action>,
    #[serde(default)]
    execution: Limits,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Trigger {
    Webhook {
        source: String,
        schema: PathBuf,
        idempotency_key: String,
    },
    Internal {
        event: DomainEvent,
        project: String,
        condition: Condition,
        firing: Firing,
    },
}

mod domain;
pub(crate) use domain::{DomainEvent, DomainFact, DomainTransition};

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Condition {
    Event {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
    },
    ThresholdCrossing {
        field: CountField,
        operator: ThresholdOperator,
        value: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
    },
    Elapsed {
        #[schemars(range(min = 1, max = 31536000))]
        seconds: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) enum CountField {
    #[serde(rename = "/upvote_count")]
    UpvoteCount,
    #[serde(rename = "/report_count")]
    ReportCount,
    #[serde(rename = "/count")]
    Count,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThresholdOperator {
    Reaches,
    Exceeds,
}

impl ThresholdOperator {
    fn crossing_at(self, value: u64) -> Option<i64> {
        let value = i64::try_from(value).ok()?;
        match self {
            Self::Reaches => (value > 0).then_some(value),
            Self::Exceeds => value.checked_add(1),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "policy", rename_all = "snake_case", deny_unknown_fields)]
enum Firing {
    OncePerSubject {
        subject: SubjectField,
        #[schemars(range(min = 1, max = 86400))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cooldown_seconds: Option<u32>,
    },
    PerEvent {
        #[schemars(range(min = 1, max = 86400))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cooldown_seconds: Option<u32>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum SubjectField {
    #[serde(rename = "/papercut_id")]
    PapercutId,
    #[serde(rename = "/subject_id")]
    SubjectId,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PapercutTransition {
    pub(crate) transition_id: String,
    pub(crate) project_id: String,
    pub(crate) papercut_id: String,
    pub(crate) previous_upvote_count: u64,
    pub(crate) upvote_count: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Action {
    capability: String,
    project: String,
    #[serde(default)]
    inputs: BTreeMap<String, InputBinding>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
enum InputBinding {
    Event { event: String },
    Previous { previous: String },
    Constant { constant: Value },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Limits {
    #[schemars(range(min = 1, max = 128))]
    max_concurrent_runs: u32,
    #[schemars(range(min = 1, max = 604800))]
    queue_timeout_seconds: u32,
    #[schemars(range(min = 1, max = 16))]
    max_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runner: Option<crate::execution::RunnerSelector>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_concurrent_runs: 1,
            queue_timeout_seconds: 3600,
            max_attempts: 1,
            runner: None,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct WebhookRegistrationReport {
    #[serde(flatten)]
    hook: HookSummary,
    source: String,
    endpoint_path: String,
    authentication: &'static str,
    actions: Vec<HookActionRoute>,
}

#[derive(Clone, Serialize)]
pub struct HookSummary {
    id: String,
    enabled: bool,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    runner: Option<crate::execution::RunnerSelector>,
}

#[derive(Serialize)]
pub struct HookPreview {
    #[serde(flatten)]
    hook: HookSummary,
    delivery_id: String,
    payload_fingerprint: String,
    matched: bool,
    actions: Vec<PreviewAction>,
}

struct EventInput {
    payload: Value,
    fingerprint: String,
}

#[derive(Serialize)]
struct PreviewAction {
    capability: String,
    project: String,
    inputs: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    previous_inputs: BTreeMap<String, String>,
}

struct LoadedHook {
    manifest: HookManifest,
    revision: String,
    validator: Option<jsonschema::Validator>,
}

pub fn inspect_hook(path: &Path) -> Result<HookSummary> {
    Ok(LoadedHook::read(path)?.summary())
}

pub fn preview_hook(path: &Path, input: &Path) -> Result<HookPreview> {
    let hook = LoadedHook::read(path)?;
    hook.preview(read_event(input)?)
}

fn read_event(input: &Path) -> Result<EventInput> {
    let original = read_bounded_config_file(input, MAX_EVENT_BYTES)?;
    parse_event(original.as_bytes())
}

fn parse_event(original: &[u8]) -> Result<EventInput> {
    let payload = serde_json::from_slice(original).context("parse event input")?;
    let fingerprint = blake3::hash(original).to_hex().to_string();
    Ok(EventInput {
        payload,
        fingerprint,
    })
}

mod catalog;
mod draft;
pub use catalog::{domain_event_catalog, DomainEventCatalog};
pub(crate) use draft::schemas;
pub use draft::{HookDraft, HookDraftReport, HookSchemas};
pub(crate) mod ingress;
#[path = "hooks/local.rs"]
mod local;
#[cfg(feature = "sqlite")]
pub use local::{replay_local_hook, trigger_local_hook};
mod internal;
mod replay;
pub use replay::{replay_external_hook, HookReplayTarget};
mod result_bindings;
pub(crate) use internal::PAPERCUT_TRANSITION_KIND;
pub use internal::{
    apply_internal_hook, apply_papercut_hook, compile_internal_hook, compile_papercut_hook,
    DomainFiringReport, HookActionRoute, HookSubscriptionPage, HookSubscriptionReport,
    InternalHookRegistration, PapercutFiringReport, PapercutHookRegistration,
};
#[cfg(feature = "sqlite")]
pub use internal::{install_local_internal_hook, install_local_papercut_hook};

impl LoadedHook {
    fn read(path: &Path) -> Result<Self> {
        let path = path.canonicalize().context("locate hook manifest")?;
        let source = read_bounded_config_file(&path, MAX_MANIFEST_BYTES)?;
        let manifest = HookManifest::parse(&source)?;
        let directory = path
            .parent()
            .context("hook manifest has no parent directory")?;
        let mut assets = ManifestAssets::new(directory);
        let schema_json = match &manifest.trigger {
            Trigger::Webhook { schema, .. } => Some(assets.read(schema)?),
            Trigger::Internal { .. } => None,
        };
        Self::build(manifest, schema_json)
    }

    fn build(manifest: HookManifest, schema_json: Option<&str>) -> Result<Self> {
        let assets = match &manifest.trigger {
            Trigger::Webhook { schema, .. } => {
                BTreeMap::from([(schema, schema_json.context("missing webhook schema")?)])
            }
            Trigger::Internal { .. } => BTreeMap::new(),
        };
        let validator = schema_json.map(validate_schema).transpose()?;
        let mut revision = blake3::Hasher::new();
        revision.update(b"nexus-hook-manifest-v1\0");
        revision.update(&serde_json::to_vec(&(&manifest, &assets))?);
        Ok(Self {
            manifest,
            validator,
            revision: revision.finalize().to_hex().to_string(),
        })
    }

    fn summary(&self) -> HookSummary {
        HookSummary {
            id: self.manifest.id.clone(),
            enabled: self.manifest.enabled,
            revision: self.revision.clone(),
            runner: self.manifest.execution.runner.clone(),
        }
    }

    fn preview(&self, event: EventInput) -> Result<HookPreview> {
        let EventInput {
            payload,
            fingerprint,
        } = event;
        let (delivery_id, matched) = self.evaluate(&payload)?;
        let mut remaining = MAX_PREVIEW_INPUT_BYTES;
        let actions = if matched {
            self.manifest
                .actions
                .iter()
                .map(|action| action.resolve(&payload, &mut remaining))
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        Ok(HookPreview {
            hook: self.summary(),
            delivery_id,
            payload_fingerprint: fingerprint,
            matched,
            actions,
        })
    }

    fn evaluate(&self, payload: &Value) -> Result<(String, bool)> {
        match &self.manifest.trigger {
            Trigger::Webhook {
                idempotency_key, ..
            } => {
                let validator = self
                    .validator
                    .as_ref()
                    .context("missing hook input schema")?;
                if let Err(error) = validator.validate(payload) {
                    anyhow::bail!(
                        "event does not match its input schema at {}",
                        error.instance_path
                    );
                }
                let id = payload
                    .pointer(idempotency_key)
                    .and_then(Value::as_str)
                    .filter(|value| identity(value))
                    .context("event is missing a bounded delivery ID")?;
                Ok((id.to_owned(), true))
            }
            Trigger::Internal {
                event, condition, ..
            } => condition.evaluate(*event, payload),
        }
    }
}

impl Condition {
    fn evaluate(&self, event: DomainEvent, payload: &Value) -> Result<(String, bool)> {
        if event == DomainEvent::PapercutUpvoteCountChanged {
            let transition =
                PapercutTransition::deserialize(payload).context("decode papercut transition")?;
            ensure!(
                identity(&transition.transition_id)
                    && identity(&transition.papercut_id)
                    && canonical_project_id(&transition.project_id)
                        == Ok(transition.project_id.as_str()),
                "invalid papercut transition identity"
            );
            let crossed = transition.crosses(self.threshold() as u64);
            return Ok((transition.transition_id, crossed));
        }
        let transition =
            DomainTransition::deserialize(payload).context("decode internal transition")?;
        transition.validate(event)?;
        let matched = self.matches(&transition)?;
        Ok((transition.transition_id, matched))
    }

    pub(crate) fn threshold(&self) -> i64 {
        match self {
            Self::ThresholdCrossing {
                operator, value, ..
            } => operator.crossing_at(*value).unwrap_or_default(),
            _ => 0,
        }
    }

    pub(crate) fn accepts_state(&self, state: &str) -> bool {
        let expected = match self {
            Self::Event { state }
            | Self::Elapsed { state, .. }
            | Self::ThresholdCrossing { state, .. } => state,
        };
        expected.as_deref().is_none_or(|expected| expected == state)
    }

    pub(crate) fn matches(&self, transition: &DomainTransition) -> Result<bool> {
        if !self.accepts_state(&transition.state) {
            return Ok(false);
        }
        match self {
            Self::Event { .. } => Ok(true),
            Self::ThresholdCrossing { .. } => {
                let previous = transition
                    .previous_count
                    .context("missing previous_count")?;
                let current = transition
                    .report_count
                    .or(transition.count)
                    .context("missing count")?;
                let threshold = self.threshold() as u64;
                Ok(previous < threshold && current >= threshold)
            }
            Self::Elapsed { seconds, .. } => Ok(transition
                .elapsed_seconds
                .context("missing elapsed_seconds")?
                >= u64::from(*seconds)),
        }
    }
}

impl PapercutTransition {
    pub(crate) fn crosses(&self, threshold: u64) -> bool {
        self.previous_upvote_count < threshold && self.upvote_count >= threshold
    }
}

impl HookManifest {
    fn parse(source: &str) -> Result<Self> {
        let manifest: Self = toml::from_str(source).context("parse hook manifest")?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && valid_name(&self.id),
            "invalid hook version or ID"
        );
        ensure!(
            (1..=crate::execution::MAX_RUN_ACTIONS).contains(&self.actions.len())
                && self.execution.valid(),
            "invalid hook action count or execution limits"
        );
        self.trigger.validate()?;
        ensure!(
            self.actions[0].previous_inputs().is_empty(),
            "the first action cannot consume a previous result"
        );
        self.actions.iter().try_for_each(Action::validate)
    }
}

impl Limits {
    fn valid(&self) -> bool {
        (1..=128).contains(&self.max_concurrent_runs)
            && (1..=604_800).contains(&self.queue_timeout_seconds)
            && (1..=16).contains(&self.max_attempts)
            && self
                .runner
                .as_ref()
                .is_none_or(crate::execution::RunnerSelector::validate)
    }
}

impl Trigger {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Webhook {
                source,
                idempotency_key,
                ..
            } => {
                ensure!(
                    valid_name(source)
                        && !DomainEvent::ALL.iter().any(|event| event.name() == source),
                    "invalid or reserved webhook source"
                );
                validate_pointer(idempotency_key)?;
            }
            Self::Internal {
                project,
                event,
                condition,
                firing,
            } => {
                ensure!(valid_name(project), "invalid internal project");
                event.validate(condition, firing)?;
                let state = match condition {
                    Condition::Event { state }
                    | Condition::Elapsed { state, .. }
                    | Condition::ThresholdCrossing { state, .. } => state,
                };
                ensure!(
                    state.as_deref().is_none_or(valid_name),
                    "invalid internal state filter"
                );
                if let Condition::Elapsed { seconds, .. } = condition {
                    ensure!(
                        (1..=31_536_000).contains(seconds),
                        "elapsed seconds must be between 1 and 31536000"
                    );
                }
                let cooldown = match firing {
                    Firing::OncePerSubject {
                        cooldown_seconds, ..
                    }
                    | Firing::PerEvent { cooldown_seconds } => cooldown_seconds,
                };
                ensure!(
                    cooldown.is_none_or(|seconds| (1..=86400).contains(&seconds)),
                    "internal hook cooldown must be between 1 and 86400 seconds"
                );
            }
        }
        Ok(())
    }
}

impl Action {
    fn route(&self) -> HookActionRoute {
        HookActionRoute {
            capability: self.capability.clone(),
            project: self.project.clone(),
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            valid_name(&self.project) && valid_name(&self.capability),
            "invalid action capability or project"
        );
        ensure!(self.inputs.len() <= 128, "too many action inputs");
        for (name, binding) in &self.inputs {
            ensure!(valid_name(name), "invalid action input name");
            match binding {
                InputBinding::Event { event } | InputBinding::Previous { previous: event } => {
                    validate_pointer(event)?
                }
                InputBinding::Constant { .. } => {}
            }
        }
        Ok(())
    }

    fn resolve(&self, event: &Value, remaining: &mut usize) -> Result<PreviewAction> {
        let previous_inputs = self.previous_inputs();
        let binding_bytes = previous_inputs
            .iter()
            .map(|(name, pointer)| name.len() + pointer.len() + 8)
            .sum();
        let mut action_remaining = (*remaining).min(MAX_EVENT_BYTES);
        spend_mapping_budget(&mut action_remaining, remaining, binding_bytes)?;
        let inputs = self
            .inputs
            .iter()
            .filter(|(_, binding)| !matches!(binding, InputBinding::Previous { .. }))
            .map(|(name, binding)| {
                let value = match binding {
                    InputBinding::Event { event: pointer } => event
                        .pointer(pointer)
                        .with_context(|| format!("event is missing input {name}"))?,
                    InputBinding::Constant { constant } => constant,
                    InputBinding::Previous { .. } => {
                        anyhow::bail!("previous result is resolved at execution time")
                    }
                };
                let bytes = name.len() + serde_json::to_vec(value)?.len() + 8;
                spend_mapping_budget(&mut action_remaining, remaining, bytes)?;
                Ok((name.clone(), value.clone()))
            })
            .collect::<Result<_>>()?;
        Ok(PreviewAction {
            capability: self.capability.clone(),
            project: self.project.clone(),
            inputs,
            previous_inputs,
        })
    }

    fn previous_inputs(&self) -> BTreeMap<String, String> {
        self.inputs
            .iter()
            .filter_map(|(field, binding)| match binding {
                InputBinding::Previous { previous } => Some((field.clone(), previous.clone())),
                _ => None,
            })
            .collect()
    }
}

fn spend_mapping_budget(action: &mut usize, total: &mut usize, bytes: usize) -> Result<()> {
    ensure!(
        bytes <= *action,
        "mapped input exceeds the action or preview byte limit"
    );
    *action -= bytes;
    *total -= bytes;
    Ok(())
}

fn identity(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
}
