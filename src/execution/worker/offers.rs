// @feature execution
// @spec docs/features/execution.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
use crate::execution::{Capability, CapabilityManifest, ExecutorKind};
#[cfg(feature = "sqlite")]
use crate::{execution::PolicySnapshot, runner_identity::RunnerQueueOffer};
#[cfg(feature = "sqlite")]
use anyhow::Result;

pub(super) fn available(manifest: &CapabilityManifest, capability: &Capability) -> bool {
    manifest
        .profiles
        .contains_key(&capability.execution_profile)
        && match capability.kind {
            ExecutorKind::Command => capability.program.is_some(),
            ExecutorKind::Agent => capability
                .provider
                .is_some_and(|provider| manifest.agent_adapters.contains_key(&provider)),
        }
}

#[cfg(feature = "sqlite")]
pub(super) fn routes(snapshot: &PolicySnapshot) -> Result<Vec<RunnerQueueOffer>> {
    let revision = snapshot.revision()?;
    let manifest = &snapshot.manifest;
    Ok(manifest
        .capabilities
        .iter()
        .filter(|(_, capability)| available(manifest, capability))
        .flat_map(|(name, capability)| {
            capability.projects.iter().map(|project| RunnerQueueOffer {
                project_id: manifest.projects[project].project_id.clone(),
                project: project.clone(),
                capability: name.clone(),
                policy_revision: revision.clone(),
            })
        })
        .collect())
}
