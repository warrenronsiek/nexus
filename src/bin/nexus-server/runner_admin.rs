// @feature execution
// @spec docs/features/execution.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature hooks
// @spec docs/features/hooks.md
// @boundary runner-admin-output: operator reads are project-scoped; invitations remain private files.
use anyhow::Result;
use chrono::{TimeDelta, Utc};
use clap::{Args, Subcommand};
use nexus::{
    hooks::{apply_internal_hook, compile_internal_hook, replay_external_hook, HookReplayTarget},
    persistence::Store,
    runner_identity::{write_runner_invitation, ControllerOrigins, RunnerScope},
};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Subcommand)]
pub(super) enum RunnerAdmin {
    /// Create a one-use runner invitation as a PostgreSQL administrator.
    RunnerInvite(Invite),
    /// Read one page of runner inventory for a project.
    RunnerList {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        after: Option<Uuid>,
    },
    /// Stop new leases for an enrolled runner while allowing its current attempt to finish.
    RunnerDrain {
        runner_id: Uuid,
        /// Allow the runner to accept new jobs again.
        #[arg(long)]
        resume: bool,
    },
    /// Revoke a runner's invitations and workload credentials.
    RunnerRevoke { runner_id: Uuid },
    /// Read retained logs for a project-scoped execution attempt.
    ExecutionLogs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        after: Option<i32>,
        attempt: Uuid,
    },
    /// Read an execution run and its typed outcomes.
    ExecutionInspect {
        #[arg(long)]
        project_id: String,
        run: Uuid,
    },
    /// Link previously recorded delivery evidence to a project-scoped run.
    ExecutionLinkDelivery(DeliveryLink),
    /// Record cancellation intent for a project-scoped run on this controller.
    ExecutionCancel {
        #[arg(long)]
        project_id: String,
        run: Uuid,
    },
    /// Replay an accepted webhook using the current private source configuration.
    ExecutionReplay(Replay),
    /// Read installed internal subscriptions for a project.
    #[command(alias = "papercut-hook-list")]
    HookList {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        after: Option<String>,
    },
    /// Install or pause a prospective internal hook.
    #[command(alias = "papercut-hook-apply")]
    HookApply(HookPolicy),
    /// Replay a committed internal firing against the active hook and policy.
    #[command(alias = "papercut-hook-replay")]
    HookReplay(HookReplay),
}

#[derive(Debug, Args)]
pub(super) struct DeliveryLink {
    #[arg(long)]
    project_id: String,
    #[arg(long)]
    kind: String,
    #[arg(long)]
    delivery_id: String,
    run: Uuid,
}

#[derive(Debug, Args)]
pub(super) struct HookPolicy {
    #[arg(long)]
    manifest: PathBuf,
    #[arg(long)]
    state_dir: PathBuf,
}

#[derive(Debug, Args)]
pub(super) struct HookReplay {
    run: Uuid,
    #[arg(long)]
    operation_id: Uuid,
    #[arg(long)]
    project_id: String,
    #[command(flatten)]
    policy: HookPolicy,
}

#[derive(Debug, Args)]
pub(super) struct Replay {
    run: Uuid,
    #[arg(long)]
    operation_id: Uuid,
    #[arg(long)]
    project_id: String,
    #[arg(long)]
    source_dir: PathBuf,
    #[arg(long)]
    input: PathBuf,
}

#[derive(Debug, Args)]
pub(super) struct Invite {
    #[arg(long)]
    name: String,
    #[arg(long)]
    group: String,
    #[arg(long = "project-id", required = true)]
    projects: Vec<String>,
    #[arg(long)]
    enrollment_url: String,
    #[arg(long)]
    workload_url: String,
    #[arg(long)]
    server_ca: PathBuf,
    #[arg(long)]
    runner_ca: PathBuf,
    /// A new file in a private directory. The invitation token is written only here.
    #[arg(long)]
    output: PathBuf,
}

impl RunnerAdmin {
    pub(super) fn run(self, database_url: &str) -> Result<()> {
        self.dispatch(&mut Store::connect(database_url)?)
    }

    fn dispatch(self, store: &mut Store) -> Result<()> {
        match self {
            Self::RunnerInvite(invite) => invite.write(store),
            Self::RunnerList { project_id, after } => {
                print_execution(store.list_project_runners(&project_id, after, Utc::now())?)
            }
            Self::RunnerDrain { runner_id, resume } => {
                print_execution(store.set_runner_draining(runner_id, !resume, Utc::now())?)
            }
            Self::RunnerRevoke { runner_id } => store.revoke_runner(runner_id, Utc::now()),
            Self::ExecutionLogs {
                project_id,
                after,
                attempt,
            } => print_execution(store.read_execution_logs(
                &project_id,
                attempt,
                after,
                Utc::now(),
            )?),
            Self::ExecutionInspect { project_id, run } => {
                print_execution(store.inspect_execution(&project_id, run)?)
            }
            Self::ExecutionCancel { project_id, run } => {
                print_execution(store.cancel_execution(&project_id, run, Utc::now())?)
            }
            Self::ExecutionLinkDelivery(link) => link.record(store),
            Self::ExecutionReplay(replay) => replay.submit(store),
            Self::HookList { project_id, after } => store
                .list_internal_hook_subscriptions(&project_id, after.as_deref())
                .and_then(print_execution),
            Self::HookApply(policy) => policy.apply(store),
            Self::HookReplay(replay) => replay.submit(store),
        }
    }
}

impl DeliveryLink {
    fn record(self, store: &mut Store) -> Result<()> {
        let subject = nexus::delivery::DeliverySubject::from_parts(&self.kind, self.delivery_id)?;
        print_execution(store.link_execution_delivery(
            &self.project_id,
            self.run,
            &subject,
            Utc::now(),
        )?)
    }
}

impl HookPolicy {
    fn apply(self, store: &mut Store) -> Result<()> {
        print_execution(apply_internal_hook(store, &self.manifest, &self.state_dir)?)
    }
}

impl HookReplay {
    fn submit(self, store: &mut Store) -> Result<()> {
        let target = HookReplayTarget {
            original_run: self.run,
            operation_id: self.operation_id,
            project_id: self.project_id,
        };
        let hook = compile_internal_hook(&self.policy.manifest, &self.policy.state_dir)?;
        print_execution(store.replay_internal_firing(&target, &hook, Utc::now())?)
    }
}

impl Replay {
    fn submit(self, store: &mut Store) -> Result<()> {
        let target = HookReplayTarget {
            original_run: self.run,
            operation_id: self.operation_id,
            project_id: self.project_id,
        };
        print_execution(replay_external_hook(
            store,
            &self.source_dir,
            &self.input,
            &target,
        )?)
    }
}

fn print_execution(output: impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}

impl Invite {
    fn write(self, store: &mut Store) -> Result<()> {
        let controller = ControllerOrigins::from_ca_files(
            self.enrollment_url,
            self.workload_url,
            &self.server_ca,
            &self.runner_ca,
        )?;
        let scope = RunnerScope {
            name: self.name,
            group: self.group,
            projects: self.projects,
        };
        let now = Utc::now();
        let invitation = store.invite_runner(&scope, now + TimeDelta::minutes(30), now)?;
        if let Err(error) = write_runner_invitation(&self.output, &invitation, controller) {
            store.revoke_runner(invitation.runner_id, Utc::now())?;
            return Err(error);
        }
        println!(
            "{}",
            serde_json::json!({"runner_id": invitation.runner_id, "expires_at": invitation.expires_at})
        );
        Ok(())
    }
}
