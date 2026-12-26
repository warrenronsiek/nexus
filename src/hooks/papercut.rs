// @feature hooks
// @spec docs/features/hooks.md
// @feature papercuts
// @spec docs/features/papercuts.md
// @entrypoint compile_papercut_hook
// @boundary committed-papercut-mapping: fixed trigger facts are mapped to capability inputs.
use super::{
    result_bindings::{compile_result_mappings, Bindings},
    Action, Condition, Firing, LoadedHook, PapercutTransition, Trigger, MAX_PREVIEW_INPUT_BYTES,
};
use crate::execution::{LocalPolicyRoutes, QueueDeadline, QueueSubmission};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const PAPERCUT_SOURCE: &str = "papercut.upvote_count_changed";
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
    pub threshold: u64,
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
pub struct PapercutHookRegistration {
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

pub fn compile_papercut_hook(manifest: &Path, state: &Path) -> Result<PapercutHookRegistration> {
    let hook = LoadedHook::read(manifest)?;
    let policy = LocalPolicyRoutes::read(state)?;
    PapercutHookRegistration::compile(hook, &policy)
}

impl PapercutHookRegistration {
    pub(crate) fn action_names(&self) -> Vec<HookActionRoute> {
        self.actions.iter().map(Action::route).collect()
    }

    pub(crate) fn matches_transition(&self, event: &PapercutTransition) -> Result<bool> {
        Ok(event.project_id == self.project_id && event.crosses(u64::try_from(self.threshold)?))
    }

    fn compile(hook: LoadedHook, policy: &LocalPolicyRoutes) -> Result<Self> {
        let Trigger::Internal {
            project,
            condition,
            firing: Firing::OncePerSubject {
                cooldown_seconds, ..
            },
            ..
        } = &hook.manifest.trigger
        else {
            anyhow::bail!("registration requires a papercut transition hook");
        };
        let Condition::ThresholdCrossing { value, .. } = condition;
        let enabled = hook.manifest.enabled;
        let project_id = policy.project_id(project)?.to_owned();
        validate_actions(policy, &hook.manifest.actions, &project_id)?;
        let bindings = compile_result_mappings(policy, PAPERCUT_SOURCE, &hook.manifest.actions)?;
        let revision = blake3::hash(&serde_json::to_vec(&(&hook.revision, policy.revision()))?)
            .to_hex()
            .to_string();
        Ok(Self {
            project_id,
            hook_id: hook.manifest.id,
            revision,
            enabled,
            threshold: i64::try_from(*value)?,
            cooldown_seconds: *cooldown_seconds,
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
        event: &PapercutTransition,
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
            source: PAPERCUT_SOURCE.into(),
            delivery_id: format!("internal:{}", event.transition_id),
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
pub fn install_local_papercut_hook(
    manifest: &Path,
    state: &Path,
    database: &Path,
) -> Result<super::HookSummary> {
    let database = database.canonicalize()?;
    apply_papercut_hook(
        &mut crate::persistence::Store::open(&database)?,
        manifest,
        state,
    )
}

pub fn apply_papercut_hook(
    store: &mut crate::persistence::Store,
    manifest: &Path,
    state: &Path,
) -> Result<super::HookSummary> {
    let compiled = compile_papercut_hook(manifest, state)?;
    store.install_papercut_hook(&compiled)?;
    Ok(super::HookSummary {
        id: compiled.hook_id,
        enabled: compiled.enabled,
        revision: compiled.revision,
        runner: compiled.runner,
    })
}

fn validate_actions(policy: &LocalPolicyRoutes, actions: &[Action], project: &str) -> Result<()> {
    let sample = serde_json::to_value(PapercutTransition {
        project_id: project.into(),
        transition_id: "example-transition".into(),
        papercut_id: "example-subject".into(),
        previous_upvote_count: 0,
        upvote_count: 1,
    })?;
    let mut budget = MAX_PREVIEW_INPUT_BYTES;
    for action in actions {
        ensure!(
            policy.bind(PAPERCUT_SOURCE, &action.capability, &action.project)? == project,
            "internal hook actions must match the trigger's canonical project"
        );
        action.resolve(&sample, &mut budget)?;
    }
    Ok(())
}
