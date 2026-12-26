// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @entrypoint trigger_local_hook
// @boundary hook-inputs: resolved event values become schema-checked job inputs.
#[cfg(feature = "sqlite")]
use super::{read_event, result_bindings::compile_result_mappings};
use super::{EventInput, LoadedHook, PreviewAction, Trigger};
use crate::execution::{LocalPolicyRoutes, QueueAction, QueueDeadline, QueueSubmission};
#[cfg(feature = "sqlite")]
use crate::persistence::Store;
use anyhow::{ensure, Context, Result};
#[cfg(feature = "sqlite")]
use chrono::Utc;
#[cfg(feature = "sqlite")]
use serde::Serialize;
#[cfg(feature = "sqlite")]
use std::path::Path;
#[cfg(feature = "sqlite")]
use uuid::Uuid;

#[cfg(feature = "sqlite")]
#[derive(Serialize)]
pub struct ManualHookReceipt {
    run_id: Uuid,
    delivery_id: String,
}

#[cfg(feature = "sqlite")]
pub fn trigger_local_hook(
    manifest: &Path,
    input: &Path,
    state: &Path,
    database: &Path,
) -> Result<ManualHookReceipt> {
    let (submission, delivery_id) = manual_submission(manifest, input, state)?;
    let database = database
        .canonicalize()
        .context("locate local execution database")?;
    let run_id = Store::open(&database)?.enqueue_execution(&submission, Utc::now())?;
    Ok(ManualHookReceipt {
        run_id,
        delivery_id,
    })
}

#[cfg(feature = "sqlite")]
pub fn replay_local_hook(
    manifest: &Path,
    input: Option<&Path>,
    state: &Path,
    database: &Path,
    target: &super::HookReplayTarget,
) -> Result<crate::execution::ExecutionReplay> {
    let database = database
        .canonicalize()
        .context("locate local execution database")?;
    let mut store = Store::open(&database)?;
    if let Some(input) = input {
        let (submission, _) = manual_submission(manifest, input, state)?;
        target.submit(&mut store, submission)
    } else {
        let hook = super::compile_papercut_hook(manifest, state)?;
        store.replay_papercut_firing(target, &hook, Utc::now())
    }
}

#[cfg(feature = "sqlite")]
fn manual_submission(
    manifest: &Path,
    input: &Path,
    state: &Path,
) -> Result<(QueueSubmission, String)> {
    let hook = LoadedHook::read(manifest)?;
    let routes = LocalPolicyRoutes::read(state)?;
    let Trigger::Webhook { source, .. } = &hook.manifest.trigger else {
        anyhow::bail!("internal events require a committed domain transition");
    };
    let bindings = compile_result_mappings(&routes, source, &hook.manifest.actions)?;
    submission(&hook, read_event(input)?, &routes, "manual", bindings)
}

pub(super) fn submission(
    hook: &LoadedHook,
    event: EventInput,
    routes: &LocalPolicyRoutes,
    origin: &str,
    bindings: super::result_bindings::Bindings,
) -> Result<(QueueSubmission, String)> {
    ensure!(hook.manifest.enabled, "hook is disabled");
    let Trigger::Webhook { source, .. } = &hook.manifest.trigger else {
        anyhow::bail!("internal events require a committed domain transition");
    };
    let preview = hook.preview(event)?;
    let (project_id, actions) = resolve_actions(routes, source, preview.actions, bindings)?;
    let delivery_id = preview.delivery_id;
    let submission = QueueSubmission {
        project_id,
        source: source.clone(),
        delivery_id: format!("{origin}:{}", blake3::hash(delivery_id.as_bytes()).to_hex()),
        event_fingerprint: Some(preview.payload_fingerprint),
        hook_id: hook.manifest.id.clone(),
        hook_revision: hook.revision.clone(),
        max_concurrent_runs: Some(hook.manifest.execution.max_concurrent_runs),
        runner: hook.manifest.execution.runner.clone(),
        deadline: QueueDeadline::After {
            seconds: hook.manifest.execution.queue_timeout_seconds,
        },
        actions,
    };
    Ok((submission, delivery_id))
}

fn resolve_actions(
    policy: &LocalPolicyRoutes,
    source: &str,
    actions: Vec<PreviewAction>,
    mut bindings: super::result_bindings::Bindings,
) -> Result<(String, Vec<QueueAction>)> {
    let mut routes = actions.into_iter().enumerate().map(|(index, action)| {
        let action = action.queue_action(policy.revision(), bindings.remove(&index));
        Ok::<_, anyhow::Error>((policy.check_routed_inputs(source, &action)?, action))
    });
    let (project, first) = routes.next().context("hook event has no actions")??;
    let mut mapped = vec![first];
    for route in routes {
        let (target, action) = route?;
        ensure!(
            project == target,
            "hook actions must share a canonical project"
        );
        mapped.push(action);
    }
    Ok((project, mapped))
}
