// @feature execution
// @spec docs/features/execution.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @entrypoint ExecutionCommand::run
use super::print_json;
use anyhow::Result;
use clap::Subcommand;
use nexus::execution::{
    approve_assignment, check_assignment, inspect_manifest, install_policy, Assignment,
    CapabilityManifest,
};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(super) enum ExecutionCommand {
    /// Print the execution capability manifest JSON Schema.
    Schema,
    /// Validate a manifest and print a summary of its pinned configuration.
    Validate { manifest: PathBuf },
    /// Print the runner assignment JSON Schema.
    AssignmentSchema,
    /// Store an operator-selected policy and its referenced assets in private state.
    InstallPolicy {
        #[arg(long)]
        state_dir: PathBuf,
        manifest: PathBuf,
    },
    /// Preview the exact assignment and its local approval decision.
    CheckAssignment {
        #[arg(long)]
        state_dir: PathBuf,
        assignment: PathBuf,
    },
    /// Record local operator approval for this exact assignment.
    Approve {
        #[arg(long)]
        state_dir: PathBuf,
        assignment: PathBuf,
    },
    /// Run one locally approved lease in its configured isolation profile.
    #[cfg(feature = "sqlite")]
    RunLease {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        database: PathBuf,
        fence: PathBuf,
    },
    /// Read the worker's pending lease and its exact assignment.
    Pending {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Read a bounded page of retained attempt logs.
    #[cfg(feature = "sqlite")]
    Logs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        after: Option<i32>,
        attempt: uuid::Uuid,
    },
    /// Link previously recorded delivery evidence to a run.
    #[cfg(feature = "sqlite")]
    LinkDelivery {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database: PathBuf,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        delivery_id: String,
        run: uuid::Uuid,
    },
    /// Inspect a recorded run and its ordered action states in a local database.
    #[cfg(feature = "sqlite")]
    Inspect {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database: PathBuf,
        run: uuid::Uuid,
    },
}

impl ExecutionCommand {
    pub(super) fn run(&self) -> Result<()> {
        match self {
            Self::Schema => print_json(schemars::schema_for!(CapabilityManifest)),
            Self::AssignmentSchema => print_json(schemars::schema_for!(Assignment)),
            Self::Validate { manifest } => inspect_manifest(manifest).and_then(print_json),
            Self::InstallPolicy {
                state_dir,
                manifest,
            } => install_policy(state_dir, manifest).and_then(print_json),
            Self::CheckAssignment {
                state_dir,
                assignment,
            } => check_assignment(state_dir, assignment).and_then(print_json),
            Self::Approve {
                state_dir,
                assignment,
            } => approve_assignment(state_dir, assignment).and_then(print_json),
            #[cfg(feature = "sqlite")]
            Self::RunLease {
                state_dir,
                database,
                fence,
            } => nexus::execution::run_local_lease(state_dir, database, fence).and_then(print_json),
            Self::Pending { state_dir } => {
                nexus::execution::pending_local_execution(state_dir).and_then(print_json)
            }
            #[cfg(feature = "sqlite")]
            Self::Logs {
                project_id,
                database,
                after,
                attempt,
            } => nexus::persistence::Store::open(&database.canonicalize()?)?
                .read_execution_logs(project_id, *attempt, *after, chrono::Utc::now())
                .and_then(print_json),
            #[cfg(feature = "sqlite")]
            Self::LinkDelivery {
                project_id,
                database,
                kind,
                delivery_id,
                run,
            } => {
                let subject =
                    nexus::delivery::DeliverySubject::from_parts(kind, delivery_id.clone())?;
                link_delivery(project_id, database, *run, &subject)
            }
            #[cfg(feature = "sqlite")]
            Self::Inspect {
                project_id,
                database,
                run,
            } => inspect_run(project_id, database, *run),
        }
    }
}

#[cfg(feature = "sqlite")]
fn inspect_run(project_id: &str, database: &std::path::Path, run: uuid::Uuid) -> Result<()> {
    use anyhow::Context;
    let database = database
        .canonicalize()
        .context("locate execution database")?;
    let receipt = nexus::persistence::Store::open(&database)?
        .inspect_execution(project_id, run)?
        .context("execution run is unavailable in this project")?;
    print_json(receipt)
}

#[cfg(feature = "sqlite")]
fn link_delivery(
    project: &str,
    database: &std::path::Path,
    run: uuid::Uuid,
    subject: &nexus::delivery::DeliverySubject,
) -> Result<()> {
    nexus::persistence::Store::open(&database.canonicalize()?)?
        .link_execution_delivery(project, run, subject, chrono::Utc::now())
        .and_then(print_json)
}

#[cfg(target_os = "linux")]
pub(super) async fn maybe_run_provider_bridge() -> Result<()> {
    use anyhow::Context;

    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("__provider_bridge")) {
        return Ok(());
    }
    let provider = args
        .next()
        .and_then(|value| value.into_string().ok())
        .context("provider bridge requires its installed provider")?;
    let code = nexus::execution::run_provider_bridge(&provider, &args.collect::<Vec<_>>()).await?;
    std::process::exit(code);
}
