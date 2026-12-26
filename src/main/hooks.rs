// @feature hooks
// @spec docs/features/hooks.md
// @entrypoint HookCommand::run
// @boundary configured-hook-read: validate remote read status before printing its response.
use super::print_json;
use anyhow::Result;
use clap::Subcommand;
use nexus::hooks::{
    domain_event_catalog, inspect_hook, preview_hook, HookManifest, PapercutTransition,
};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(super) enum HookCommand {
    /// Print the hook manifest JSON Schema.
    Schema,
    /// List supported internal event types, versions and generated schemas.
    Events,
    /// Print the papercut upvote transition JSON Schema.
    PapercutEventSchema,
    /// Validate a manifest and print its pinned revision.
    Validate { manifest: PathBuf },
    /// Preview action inputs for an event without enqueueing work.
    Test {
        manifest: PathBuf,
        #[arg(long)]
        input: PathBuf,
    },
    /// Submit a manual event to an enabled hook in the local queue.
    #[cfg(feature = "sqlite")]
    Trigger {
        manifest: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        database: PathBuf,
    },
    /// Create a linked run from the original event using the current manifest and policy.
    #[cfg(feature = "sqlite")]
    Replay {
        run: uuid::Uuid,
        #[arg(long)]
        operation_id: uuid::Uuid,
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        manifest: PathBuf,
        /// Original event bytes for a webhook. Omit for a committed internal firing.
        #[arg(long)]
        input: Option<PathBuf>,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        database: PathBuf,
    },
    /// Record cancellation intent for a project-scoped local run.
    #[cfg(feature = "sqlite")]
    Cancel {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database: PathBuf,
        run: uuid::Uuid,
    },
    /// List registered hooks through the configured local or remote Nexus service.
    List {
        #[arg(long)]
        after: Option<String>,
    },
    /// Read installed papercut subscriptions for a project.
    #[cfg(feature = "sqlite")]
    Subscriptions {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        after: Option<String>,
    },
    /// Install or pause a prospective internal papercut trigger.
    #[cfg(feature = "sqlite")]
    Apply {
        manifest: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        database: PathBuf,
    },
}

impl HookCommand {
    pub(super) fn run(&self) -> Result<()> {
        match self {
            Self::List { .. } => unreachable!("configured hook reads use the Nexus client"),
            Self::Schema => print_json(schemars::schema_for!(HookManifest)),
            Self::Events => print_json(domain_event_catalog()),
            Self::PapercutEventSchema => print_json(schemars::schema_for!(PapercutTransition)),
            Self::Validate { manifest } => inspect_hook(manifest).and_then(print_json),
            Self::Test { manifest, input } => preview_hook(manifest, input).and_then(print_json),
            #[cfg(feature = "sqlite")]
            Self::Trigger {
                manifest,
                input,
                state_dir,
                database,
            } => nexus::hooks::trigger_local_hook(manifest, input, state_dir, database)
                .and_then(print_json),
            #[cfg(feature = "sqlite")]
            Self::Replay {
                run,
                operation_id,
                project_id,
                manifest,
                input,
                state_dir,
                database,
            } => {
                let target = nexus::hooks::HookReplayTarget {
                    original_run: *run,
                    operation_id: *operation_id,
                    project_id: project_id.clone(),
                };
                nexus::hooks::replay_local_hook(
                    manifest,
                    input.as_deref(),
                    state_dir,
                    database,
                    &target,
                )
                .and_then(print_json)
            }
            #[cfg(feature = "sqlite")]
            Self::Cancel {
                project_id,
                database,
                run,
            } => {
                let path = database.canonicalize()?;
                nexus::persistence::Store::open(&path)?
                    .cancel_execution(project_id, *run, chrono::Utc::now())
                    .and_then(print_json)
            }
            #[cfg(feature = "sqlite")]
            Self::Subscriptions {
                project_id,
                database,
                after,
            } => nexus::persistence::Store::open(&database.canonicalize()?)?
                .list_papercut_hook_subscriptions(project_id, after.as_deref())
                .and_then(print_json),
            #[cfg(feature = "sqlite")]
            Self::Apply {
                manifest,
                state_dir,
                database,
            } => nexus::hooks::install_local_papercut_hook(manifest, state_dir, database)
                .and_then(print_json),
        }
    }
}

pub(super) async fn list(
    root: &std::path::Path,
    loaded: &nexus::LoadedConfig,
    config: Option<&std::path::Path>,
    after: Option<String>,
) -> Result<()> {
    use nexus::coordination::api::{ExecutionQuery, ExecutionReadRequest, ServiceRequest};
    let client = nexus::runtime::client::NexusClient::new(loaded, config);
    let response = client
        .ensure_and_request(&ServiceRequest::Execution(ExecutionReadRequest {
            query: ExecutionQuery::HookSubscriptions { after },
            project_root: Some(root.to_string_lossy().into_owned()),
        }))
        .await?;
    anyhow::ensure!(
        response.get("ok").and_then(serde_json::Value::as_bool) == Some(true),
        "hook listing failed: {}",
        response
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("invalid response")
    );
    print_json(response)
}
