// @feature audit-registry
// @feature runtime
// @spec docs/features/audit-registry.md
// @spec docs/features/runtime.md
// @feature agent-traces
// @spec docs/features/agent-traces.md
// @feature tickets
// @spec docs/features/tickets.md
// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
use super::{
    audit_cli, hooks_cli, run_admin_command, run_configured, run_memory_command,
    run_papercuts_command, run_query_command, sos_cli, tickets_cli, traces_cli, Cli, CliInvocation,
    Command,
};
use anyhow::Result;
use nexus::LoadedConfig;
use std::path::Path;

pub(super) async fn entry(cli: Cli) -> Result<()> {
    match &cli.command {
        Command::UpdateResume { snapshot } => {
            nexus::runtime::daemon_control::resume(snapshot).await
        }
        Command::HookAgy => {
            nexus::runtime::hooks::agy_hook(cli.config.as_deref()).await;
            Ok(())
        }
        Command::Traces(traces_cli::TraceCliCommand::Schema) => traces_cli::print_schema(),
        Command::Tickets(tickets_cli::TicketCliCommand::Schema) => tickets_cli::print_schema(),
        Command::Execution(command) => command.run(),
        Command::Hooks(command) if !matches!(command, hooks_cli::HookCommand::List { .. }) => {
            command.run()
        }
        Command::Runner(command) => command.run().await,
        _ => run_configured(CliInvocation::resolve(cli)?).await,
    }
}

pub(super) async fn run(
    command: Command,
    root: &Path,
    loaded: &LoadedConfig,
    config: Option<&Path>,
) -> Result<()> {
    match command {
        Command::Hooks(hooks_cli::HookCommand::List { after }) => {
            hooks_cli::list(root, loaded, config, after).await
        }
        Command::Memory { command } => run_memory_command(command, root, loaded).await,
        Command::Papercuts { command } => run_papercuts_command(command, root, loaded).await,
        Command::Sos { command } => sos_cli::run(command, root, loaded).await,
        Command::Traces(command) => traces_cli::run(command, root, loaded, config).await,
        query @ (Command::Status
        | Command::Events { .. }
        | Command::Sessions { .. }
        | Command::Claims { .. }
        | Command::Conflicts { .. }) => run_query_command(query, loaded).await,
        Command::Audit(command) => audit_cli::run(command, root, loaded, config).await,
        Command::Tickets(command) => tickets_cli::run(command, root, loaded, config).await,
        Command::ReviewCommit(args) => args.run(root, loaded, config).await,
        command => run_admin_command(command, root, loaded, config).await,
    }
}
