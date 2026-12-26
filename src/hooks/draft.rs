// @feature hooks
// @spec docs/features/hooks.md
// @boundary hook-draft: accepts inline bounded manifest, schema and sample event bytes.
use super::{
    parse_event, HookManifest, HookPreview, HookSummary, LoadedHook, Trigger, MAX_EVENT_BYTES,
    MAX_MANIFEST_BYTES,
};
use crate::automation_input::{check_asset_reference, MAX_ASSET_BYTES};
use anyhow::{ensure, Context, Result};
use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HookDraft {
    pub manifest_toml: String,
    pub schema_json: Option<String>,
    pub event_json: Option<String>,
}

impl std::fmt::Debug for HookDraft {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("HookDraft").finish_non_exhaustive()
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum HookDraftReport {
    Valid(HookSummary),
    Preview(HookPreview),
}

#[derive(Serialize)]
pub struct HookSchemas {
    pub hook_manifest: Schema,
    pub execution_manifest: Schema,
    pub max_manifest_bytes: usize,
    pub max_schema_bytes: usize,
    pub max_event_bytes: usize,
}

pub(crate) fn schemas() -> HookSchemas {
    HookSchemas {
        hook_manifest: schemars::schema_for!(HookManifest),
        execution_manifest: schemars::schema_for!(crate::execution::CapabilityManifest),
        max_manifest_bytes: MAX_MANIFEST_BYTES,
        max_schema_bytes: MAX_ASSET_BYTES,
        max_event_bytes: MAX_EVENT_BYTES,
    }
}

impl HookDraft {
    pub(crate) fn check(self) -> Result<HookDraftReport> {
        ensure!(
            self.manifest_toml.len() <= MAX_MANIFEST_BYTES,
            "hook manifest exceeds its byte limit"
        );
        let manifest = HookManifest::parse(&self.manifest_toml)?;
        check_asset(&manifest.trigger, self.schema_json.as_deref())?;
        let loaded = LoadedHook::build(manifest, self.schema_json.as_deref())?;
        match self.event_json {
            Some(event) => preview(&loaded, &event).map(HookDraftReport::Preview),
            None => Ok(HookDraftReport::Valid(loaded.summary())),
        }
    }
}

fn check_asset(trigger: &Trigger, schema_json: Option<&str>) -> Result<()> {
    match trigger {
        Trigger::Webhook { schema, .. } => {
            check_asset_reference(schema)?;
            let bytes = schema_json.context("schema_json is required for a webhook draft")?;
            ensure!(
                bytes.len() <= MAX_ASSET_BYTES,
                "inline schema exceeds its byte limit"
            );
        }
        Trigger::Internal { .. } => ensure!(
            schema_json.is_none(),
            "an internal draft uses the catalog schema"
        ),
    }
    Ok(())
}

fn preview(loaded: &LoadedHook, event: &str) -> Result<HookPreview> {
    ensure!(
        event.len() <= MAX_EVENT_BYTES,
        "sample event exceeds its byte limit"
    );
    loaded.preview(parse_event(event.as_bytes())?)
}
