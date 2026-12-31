// @feature hooks
// @spec docs/features/hooks.md
// @entrypoint compile_internal_hook
// @boundary committed-domain-mapping: fixed trigger facts are mapped to capability inputs.
use super::{
    result_bindings::{compile_result_mappings, Bindings},
    Action, Condition, DomainEvent, DomainFact, DomainTransition, Firing, LoadedHook, Trigger,
    MAX_PREVIEW_INPUT_BYTES,
};
use crate::execution::{LocalPolicyRoutes, QueueDeadline, QueueSubmission};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const PAPERCUT_TRANSITION_KIND: &str = "papercut_upvote_count_changed";

#[derive(Serialize)]
pub struct HookSubscriptionPage {
    pub subscriptions: Vec<HookSubscriptionReport>,
    pub next_after: Option<String>,
    pub webhooks: Vec<super::WebhookRegistrationReport>,
}

#[derive(Serialize)]
pub struct HookSubscriptionReport {
    pub id: String,
    pub revision: String,
    pub enabled: bool,
    pub retry_after: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(skip_serializing_if = "is_zero")]
    pub threshold: u64,
    pub event: &'static str,
    pub(crate) condition: Condition,
    pub firing: &'static str,
    pub cooldown_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner: Option<crate::execution::RunnerSelector>,
    pub actions: Vec<HookActionRoute>,
}

#[derive(Clone, Serialize)]
pub struct HookActionRoute {
    pub capability: String,
    pub project: String,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Serialize)]
pub struct DomainFiringReport {
    pub(crate) revision: String,
    pub(crate) condition: Condition,
    #[serde(flatten)]
    pub(crate) transition: DomainTransition,
}

#[derive(Serialize)]
pub struct PapercutFiringReport {
    pub subject_id: String,
    pub revision: String,
    pub threshold: u64,
    pub transition_id: String,
    pub occurred_at: chrono::DateTime<chrono::Utc>,
    pub previous_count: u64,
    pub current_count: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InternalHookRegistration {
    #[serde(default = "legacy_event")]
    pub(crate) event: DomainEvent,
    #[serde(default)]
    pub(crate) condition: Option<Condition>,
    #[serde(default)]
    pub(crate) per_event: bool,
    pub(crate) project_id: String,
    pub(crate) hook_id: String,
    pub(crate) revision: String,
    pub(crate) enabled: bool,
    pub(crate) threshold: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cooldown_seconds: Option<u32>,
    policy_revision: String,
    queue_timeout_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_concurrent_runs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) runner: Option<crate::execution::RunnerSelector>,
    actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "Bindings::is_empty")]
    bindings: Bindings,
}

fn legacy_event() -> DomainEvent {
    DomainEvent::PapercutUpvoteCountChanged
}

pub type PapercutHookRegistration = InternalHookRegistration;

pub fn compile_internal_hook(manifest: &Path, state: &Path) -> Result<InternalHookRegistration> {
    let hook = LoadedHook::read(manifest)?;
    let policy = LocalPolicyRoutes::read(state)?;
    InternalHookRegistration::compile(hook, &policy)
}

pub use compile_internal_hook as compile_papercut_hook;

impl InternalHookRegistration {
    pub(crate) fn condition(&self) -> Condition {
        self.condition
            .clone()
            .unwrap_or(Condition::ThresholdCrossing {
                field: super::CountField::UpvoteCount,
                operator: super::ThresholdOperator::Reaches,
                value: self.threshold as u64,
                state: None,
            })
    }

    pub(crate) fn action_names(&self) -> Vec<HookActionRoute> {
        self.actions.iter().map(Action::route).collect()
    }

    fn compile(hook: LoadedHook, policy: &LocalPolicyRoutes) -> Result<Self> {
        let Trigger::Internal {
            project,
            event,
            condition,
            firing,
        } = &hook.manifest.trigger
        else {
            anyhow::bail!("registration requires an internal trigger");
        };
        let cooldown_seconds = match firing {
            Firing::OncePerSubject {
                cooldown_seconds, ..
            }
            | Firing::PerEvent { cooldown_seconds } => *cooldown_seconds,
        };
        let enabled = hook.manifest.enabled;
        let project_id = policy.project_id(project)?.to_owned();
        let bindings = validate_routes(
            policy,
            &hook.manifest.actions,
            *event,
            condition,
            &project_id,
        )?;
        let revision = blake3::hash(&serde_json::to_vec(&(&hook.revision, policy.revision()))?)
            .to_hex()
            .to_string();
        Ok(Self {
            project_id,
            hook_id: hook.manifest.id,
            revision,
            enabled,
            threshold: condition.threshold(),
            event: *event,
            condition: Some(condition.clone()),
            per_event: matches!(firing, Firing::PerEvent { .. }),
            cooldown_seconds,
            policy_revision: policy.revision().to_owned(),
            queue_timeout_seconds: hook.manifest.execution.queue_timeout_seconds,
            max_concurrent_runs: Some(hook.manifest.execution.max_concurrent_runs),
            runner: hook.manifest.execution.runner.clone(),
            actions: hook.manifest.actions,
            bindings,
        })
    }

    pub(crate) fn submission(
        &self,
        event: &impl Serialize,
        transition_id: &str,
        fingerprint: String,
    ) -> Result<QueueSubmission> {
        let payload = serde_json::to_value(event)?;
        let mut budget = MAX_PREVIEW_INPUT_BYTES;
        let actions = self
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let mapped = action.resolve(&payload, &mut budget)?;
                Ok(mapped.queue_action(&self.policy_revision, self.bindings.get(&index).cloned()))
            })
            .collect::<Result<_>>()?;
        Ok(QueueSubmission {
            project_id: self.project_id.clone(),
            source: self.event.name().into(),
            delivery_id: format!("internal:{transition_id}"),
            event_fingerprint: Some(fingerprint),
            hook_id: self.hook_id.clone(),
            hook_revision: self.revision.clone(),
            max_concurrent_runs: self.max_concurrent_runs,
            runner: self.runner.clone(),
            deadline: QueueDeadline::After {
                seconds: self.queue_timeout_seconds,
            },
            actions,
        })
    }
}

#[cfg(feature = "sqlite")]
pub fn install_local_internal_hook(
    manifest: &Path,
    state: &Path,
    database: &Path,
) -> Result<super::HookSummary> {
    let database = database.canonicalize()?;
    apply_internal_hook(
        &mut crate::persistence::Store::open(&database)?,
        manifest,
        state,
    )
}

#[cfg(feature = "sqlite")]
pub use install_local_internal_hook as install_local_papercut_hook;

pub fn apply_internal_hook(
    store: &mut crate::persistence::Store,
    manifest: &Path,
    state: &Path,
) -> Result<super::HookSummary> {
    let compiled = compile_internal_hook(manifest, state)?;
    store.install_internal_hook(&compiled)?;
    Ok(super::HookSummary {
        id: compiled.hook_id,
        enabled: compiled.enabled,
        revision: compiled.revision,
        runner: compiled.runner,
    })
}

pub use apply_internal_hook as apply_papercut_hook;

fn validate_routes(
    policy: &LocalPolicyRoutes,
    actions: &[Action],
    event: DomainEvent,
    condition: &Condition,
    project: &str,
) -> Result<Bindings> {
    let source = event.name();
    let sample = sample(event, condition, project)?;
    let mut budget = MAX_PREVIEW_INPUT_BYTES;
    for action in actions {
        policy.requires_approval(source, &action.capability, &action.project)?;
        ensure!(
            policy.bind(source, &action.capability, &action.project)? == project,
            "internal hook actions must match the trigger's canonical project"
        );
        action.resolve(&sample, &mut budget)?;
    }
    compile_result_mappings(policy, source, actions)
}

fn sample(event: DomainEvent, condition: &Condition, project: &str) -> Result<serde_json::Value> {
    if event == legacy_event() {
        return Ok(serde_json::to_value(super::PapercutTransition {
            project_id: project.into(),
            transition_id: "example-transition".into(),
            papercut_id: "example-subject".into(),
            previous_upvote_count: 0,
            upvote_count: 1,
        })?);
    }
    // Bound expansion before activation, including repeated pointers to long
    // identifiers. An otherwise valid event must never wedge a cursor.
    let longest_id = "\x01".repeat(1024);
    let mut fact = DomainFact::new(event, &longest_id).state(&"x".repeat(128));
    if event == DomainEvent::SosReportCount {
        fact = fact.count(u64::MAX - 1, u64::MAX);
    }
    let mut transition = DomainTransition::new(project, fact);
    transition.transition_id = "x".repeat(36);
    match condition {
        Condition::Elapsed { seconds, .. } => {
            transition.elapsed_seconds = Some(u64::from(*seconds))
        }
        Condition::ThresholdCrossing {
            field: super::CountField::Count,
            ..
        } => {
            transition.previous_count = Some(u64::MAX - 1);
            transition.count = Some(u64::MAX);
        }
        _ => {}
    }
    Ok(serde_json::to_value(transition)?)
}
