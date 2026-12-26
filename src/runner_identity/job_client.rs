// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
use super::{
    jobs::{RunnerJobRequest, JOBS_PATH},
    local::{workload_identity, LocalCredential},
    transport::{controller_client, runner_endpoint, runner_post_with_limit},
    RunnerJobOperation, RunnerJobReply, RUNNER_PROTOCOL_VERSION,
};
use crate::automation_input::MAX_EVENT_BYTES;
use anyhow::Result;
use reqwest::{Client, Url};
use std::path::Path;
use uuid::Uuid;

pub struct RunnerQueueClient {
    machine: Uuid,
    client: Client,
    endpoint: Url,
}

impl RunnerQueueClient {
    pub fn open(directory: &Path) -> Result<Self> {
        let (local, identity) = workload_identity(directory)?;
        Self::from_identity(local, identity)
    }

    #[cfg(feature = "sqlite")]
    pub(crate) async fn open_for_daemon(directory: &Path, machine: Uuid) -> Result<Self> {
        let (local, identity) =
            super::local_renewal::current_daemon_identity(directory, machine).await?;
        Self::from_identity(local, identity)
    }

    fn from_identity(local: LocalCredential, identity: reqwest::Identity) -> Result<Self> {
        Ok(Self {
            machine: local.credential.runner_id,
            client: controller_client(&local.controller.server_ca, Some(identity))?,
            endpoint: runner_endpoint(&local.controller.workload_url, JOBS_PATH)?,
        })
    }

    pub fn machine_id(&self) -> Uuid {
        self.machine
    }

    pub async fn request(&self, operation: RunnerJobOperation) -> Result<RunnerJobReply> {
        self.request_with_wait(operation, 0).await
    }

    pub(crate) async fn request_with_wait(
        &self,
        operation: RunnerJobOperation,
        wait_ms: u16,
    ) -> Result<RunnerJobReply> {
        let request = RunnerJobRequest {
            version: RUNNER_PROTOCOL_VERSION,
            wait_ms,
            operation,
        };
        runner_post_with_limit(
            &self.client,
            self.endpoint.clone(),
            &request,
            MAX_EVENT_BYTES + 8192,
        )
        .await
    }
}
