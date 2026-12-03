// @feature runtime
// @feature agent-memory
// @feature papercuts
// @spec docs/features/runtime.md
// @spec docs/features/agent-memory.md
// @spec docs/features/papercuts.md
use super::*;

impl From<MemoryScopeCli> for MemoryScopeArg {
    fn from(scope: MemoryScopeCli) -> Self {
        match scope {
            MemoryScopeCli::Global => Self::Global,
            MemoryScopeCli::Project => Self::Project,
        }
    }
}

impl From<MemoryReadScopeCli> for MemoryReadScopeArg {
    fn from(scope: MemoryReadScopeCli) -> Self {
        match scope {
            MemoryReadScopeCli::Layered => Self::Layered,
            MemoryReadScopeCli::Global => Self::Global,
            MemoryReadScopeCli::Project => Self::Project,
        }
    }
}

impl From<PapercutReviewDecisionCli> for PapercutReviewDecision {
    fn from(decision: PapercutReviewDecisionCli) -> Self {
        match decision {
            PapercutReviewDecisionCli::Approve => Self::Approve,
            PapercutReviewDecisionCli::Reject => Self::Reject,
        }
    }
}

pub(super) async fn request_and_print(
    loaded: &nexus::LoadedConfig,
    request: ServiceRequest,
) -> Result<()> {
    let result = NexusClient::new(loaded, None)
        .request(&request)
        .await
        .context("Nexus is not reachable")?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

pub(super) fn print_integration(
    host: IntegrationHost,
    explicit_config: Option<&Path>,
) -> Result<()> {
    let host = match host {
        IntegrationHost::Codex => Host::Codex,
        IntegrationHost::Claude => Host::Claude,
        IntegrationHost::Agy => Host::Agy,
    };
    let executable = std::env::current_exe()?;
    println!(
        "{}",
        serde_json::to_string_pretty(&integration::instructions(
            host,
            &executable,
            explicit_config,
        ))?
    );
    Ok(())
}
