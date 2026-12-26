// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @entrypoint replay_external_hook
use super::ingress::WebhookSource;
use crate::automation_input::MAX_EVENT_BYTES;
use crate::config::read_bounded_config_file;
use crate::execution::{ExecutionReplay, QueueSubmission};
use crate::persistence::Store;
use anyhow::{ensure, Context, Result};
use chrono::Utc;
use std::path::Path;
use uuid::Uuid;

pub struct HookReplayTarget {
    pub project_id: String,
    pub original_run: Uuid,
    pub operation_id: Uuid,
}

impl HookReplayTarget {
    pub(super) fn submit(
        &self,
        store: &mut Store,
        submission: QueueSubmission,
    ) -> Result<ExecutionReplay> {
        ensure!(
            submission.project_id == self.project_id,
            "the current hook routes to a different project"
        );
        store.replay_execution(self.original_run, self.operation_id, submission, Utc::now())
    }
}

pub fn replay_external_hook(
    store: &mut Store,
    sources: &Path,
    input: &Path,
    target: &HookReplayTarget,
) -> Result<ExecutionReplay> {
    let source = replay_source(store, sources, target)?;
    let body = read_bounded_config_file(input, MAX_EVENT_BYTES)?;
    target.submit(store, source.submission(body.as_bytes())?)
}

fn replay_source(
    store: &mut Store,
    sources: &Path,
    target: &HookReplayTarget,
) -> Result<WebhookSource> {
    let original = store
        .inspect_execution(&target.project_id, target.original_run)?
        .context("original run does not exist in this project")?;
    WebhookSource::load_all(sources)?
        .remove(&original.source)
        .context("the original webhook source is no longer configured")
}
