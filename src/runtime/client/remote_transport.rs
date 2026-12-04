// @feature runtime
// @spec docs/features/runtime.md
// @boundary dynamic-json: remote replies are decoded by the caller's typed response policy.
use super::{NexusClient, RemoteResponsePolicy, WireRequest};
use crate::config::RemoteClientConfig;
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::time::Duration;

/// Why a remote request produced no reply, by whether the service could have acted on it.
pub(super) enum RemoteFailure {
    /// Rejected before dispatch or never delivered: credentials, connection or validation.
    NotDispatched(anyhow::Error),
    /// The request may have reached the service; repeating it could repeat its effect.
    Uncertain(anyhow::Error),
}

impl RemoteFailure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::NotDispatched(error) | Self::Uncertain(error) => error,
        }
    }
}

impl NexusClient {
    pub(super) async fn send_remote(
        &self,
        remote: &RemoteClientConfig,
        request: &WireRequest,
        timeout: Duration,
        response_policy: RemoteResponsePolicy,
    ) -> Result<Value> {
        self.post_remote(remote, request, timeout, response_policy)
            .await
            .map_err(RemoteFailure::into_error)
    }

    /// Posts one wire request to the remote service and classifies any failure.
    pub(super) async fn post_remote(
        &self,
        remote: &RemoteClientConfig,
        request: &WireRequest,
        timeout: Duration,
        response_policy: RemoteResponsePolicy,
    ) -> std::result::Result<Value, RemoteFailure> {
        let secret = self
            .remote_secret(remote)
            .await
            .map_err(RemoteFailure::NotDispatched)?;
        let endpoint = format!(
            "{}/api/v1/request",
            remote.endpoint.trim().trim_end_matches('/')
        );
        let response = self
            .http
            .post(endpoint)
            .bearer_auth(secret.expose())
            .json(request)
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| {
                let not_dispatched = error.is_connect();
                let error = anyhow!(error).context("connect to remote Nexus service");
                if not_dispatched {
                    RemoteFailure::NotDispatched(error)
                } else {
                    RemoteFailure::Uncertain(error)
                }
            })?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(RemoteFailure::NotDispatched(anyhow!(
                "remote Nexus rejected the configured bearer secret"
            )));
        }
        if status.is_client_error() {
            return Err(RemoteFailure::NotDispatched(anyhow!(
                "remote Nexus request failed with HTTP {status}"
            )));
        }
        if !status.is_success() {
            return Err(RemoteFailure::Uncertain(anyhow!(
                "remote Nexus request failed with HTTP {status}"
            )));
        }
        response_policy
            .decode(response)
            .await
            .map_err(RemoteFailure::Uncertain)
    }
}
