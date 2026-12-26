// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint RunnerCommand::run
use anyhow::Result;
use clap::Subcommand;
use nexus::execution::{poll_remote_execution, run_remote_execution};
use nexus::runner_identity::{
    check_runner_connection, enroll_runner, prepare_runner_enrollment, renew_runner_credential,
};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(super) enum RunnerCommand {
    /// Prepare a public enrollment request using a locally owned private key.
    PrepareEnrollment {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Enroll this installation over HTTPS using a private one-use invitation.
    Enroll {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        invitation_file: PathBuf,
    },
    /// Verify the enrolled machine's project scope over mutually authenticated HTTPS.
    CheckConnection {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        project_id: String,
    },
    /// Renew the enrolled runner's certificate using its current identity.
    Renew {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Request an eligible lease and save its pending assignment for local review.
    Poll {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        policy_dir: PathBuf,
        #[arg(long)]
        project: String,
        #[arg(long)]
        capability: String,
    },
    /// Run the pending remote lease after exact local approval.
    RunPending {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        policy_dir: PathBuf,
    },
}

impl RunnerCommand {
    pub(super) async fn run(&self) -> Result<()> {
        match self {
            Self::PrepareEnrollment { state_dir } => {
                super::print_json(prepare_runner_enrollment(state_dir)?)
            }
            Self::Enroll {
                state_dir,
                invitation_file,
            } => super::print_json(enroll_runner(state_dir, invitation_file).await?),
            Self::CheckConnection {
                state_dir,
                project_id,
            } => super::print_json(check_runner_connection(state_dir, project_id.clone()).await?),
            Self::Renew { state_dir } => renew(state_dir).await,
            Self::Poll {
                state_dir,
                policy_dir,
                project,
                capability,
            } => super::print_json(
                poll_remote_execution(state_dir, policy_dir, project, capability).await?,
            ),
            Self::RunPending {
                state_dir,
                policy_dir,
            } => run_pending(state_dir.clone(), policy_dir.clone()).await,
        }
    }
}

async fn renew(state: &std::path::Path) -> Result<()> {
    super::print_json(renew_runner_credential(state).await?)
}

async fn run_pending(state_dir: PathBuf, policy_dir: PathBuf) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let report =
        tokio::task::spawn_blocking(move || run_remote_execution(&state_dir, &policy_dir, runtime))
            .await??;
    super::print_json(report)
}
