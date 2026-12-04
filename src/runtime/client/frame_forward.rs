// @feature runtime
// @spec docs/features/runtime.md
// @boundary dynamic-json: forwarded MCP frames stay opaque JSON-RPC until the service decodes them.
use super::remote_transport::RemoteFailure;
use super::{daemon, NexusClient, RemoteResponsePolicy, WireRequest};
use crate::config::{ClientConfig, RemoteClientConfig};
use crate::runtime::mcp::relay::{classify_service_reply, ForwardOutcome, ForwardedMcpFrame};
use serde_json::Value;

impl NexusClient {
    /// Offers one host MCP frame to the configured service. Only a failure before the service
    /// could act is reported as unhandled; anything later may already have taken effect.
    pub(crate) async fn forward_mcp_frame(&self, frame: &ForwardedMcpFrame) -> ForwardOutcome {
        let Ok(params) = serde_json::to_value(frame) else {
            return ForwardOutcome::NotHandled;
        };
        match &self.loaded.config.client {
            ClientConfig::Local => {
                daemon::forward(
                    &self.loaded,
                    self.explicit_config.as_deref(),
                    WireRequest::forwarded_mcp(None, params),
                )
                .await
            }
            ClientConfig::Remote(remote) => self.forward_remote(remote, frame, params).await,
        }
    }

    async fn forward_remote(
        &self,
        remote: &RemoteClientConfig,
        frame: &ForwardedMcpFrame,
        params: Value,
    ) -> ForwardOutcome {
        let wire = WireRequest::forwarded_mcp(Some(remote.project_id.trim()), params)
            .named(remote.project_name.as_deref());
        let timeout = if frame.tool_method() == Some("analyze") {
            self.analyst_request_timeout()
        } else {
            self.request_timeout
        };
        match self
            .post_remote(
                remote,
                &wire,
                timeout,
                RemoteResponsePolicy::for_forwarded(frame),
            )
            .await
        {
            Ok(reply) => classify_service_reply(reply),
            Err(RemoteFailure::NotDispatched(_)) => ForwardOutcome::NotHandled,
            Err(RemoteFailure::Uncertain(error)) => {
                ForwardOutcome::Failed(format!("remote Nexus: {error:#}"))
            }
        }
    }
}
