// @feature runtime
// @feature delivery-coordination
// @spec docs/features/runtime.md
// @spec docs/features/delivery-coordination.md
// @boundary dynamic-json
use super::{respond, McpInvocationContext, ServiceInvoker};
use crate::coordination::api::ServiceRequest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Wire method that carries one host MCP frame to the service that owns the tool protocol.
pub(crate) const MCP_FRAME_METHOD: &str = "mcp_frame";

/// One host JSON-RPC frame plus the host identity the stdio companion observed for it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForwardedMcpFrame {
    pub(crate) frame: Value,
    pub(crate) context: ForwardedMcpContext,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForwardedMcpContext {
    pub(crate) session_id: String,
    pub(crate) project_root: Option<String>,
    pub(crate) agent: String,
}

/// What became of a frame offered to the service.
pub(crate) enum ForwardOutcome {
    /// The service answered with its own JSON-RPC response.
    Answered(Value),
    /// The service never handled the frame: it was unreachable or predates frame relay.
    /// Answering locally cannot repeat a side effect.
    NotHandled,
    /// The frame may have reached the service. Retrying locally could repeat a write.
    Failed(String),
}

impl ForwardedMcpFrame {
    pub(crate) fn new(frame: Value, context: &McpInvocationContext) -> Self {
        Self {
            frame,
            context: ForwardedMcpContext {
                session_id: context.session_id.clone(),
                project_root: context.project_root.clone(),
                agent: context.agent.clone(),
            },
        }
    }

    /// Complete registry exports may exceed the ordinary bounded response size.
    pub(crate) fn exports_registry(&self) -> bool {
        let arguments = self.frame.pointer("/params/arguments");
        let action = arguments
            .and_then(|arguments| arguments.get("action"))
            .or_else(|| arguments.and_then(|arguments| arguments.pointer("/command/action")))
            .and_then(Value::as_str);
        self.frame.get("method").and_then(Value::as_str) == Some("resources/read")
            || action == Some("dump")
    }

    /// The tool method a `tools/call` frame names, without its `nexus_` prefix.
    pub(crate) fn tool_method(&self) -> Option<&str> {
        tool_call_method(&self.frame)
    }
}

fn tool_call_method(frame: &Value) -> Option<&str> {
    (frame.get("method").and_then(Value::as_str) == Some("tools/call"))
        .then(|| frame.pointer("/params/name").and_then(Value::as_str))
        .flatten()
        .and_then(|name| name.strip_prefix("nexus_"))
}

/// Frames the companion must answer itself because they depend on this machine: lifecycle
/// hooks resolve the host checkout and attach local capture and filesystem evidence, and
/// capture health reports the local companion. Everything else belongs to the service.
fn requires_local_answer(frame: &Value) -> bool {
    tool_call_method(frame).is_some_and(|method| {
        ServiceRequest::is_lifecycle_method(method) || method == "capture_health"
    })
}

/// Answers a host frame. The service owns tool definitions, arguments, results and resources,
/// so an updated service reaches long-running sessions without restarting their companion.
/// The embedded protocol answers only frames the service never handled.
pub(crate) async fn relay(
    invoker: &dyn ServiceInvoker,
    context: &McpInvocationContext,
    id: Value,
    request: Value,
) -> Value {
    if requires_local_answer(&request) {
        return respond(invoker, context, id, request).await;
    }
    let forwarded = ForwardedMcpFrame::new(request.clone(), context);
    match invoker.forward(&forwarded).await {
        ForwardOutcome::Answered(response) if answers(&response, &id) => {
            if response.pointer("/result/isError").and_then(Value::as_bool) == Some(false) {
                invoker.observe_forwarded(&forwarded, context).await;
            }
            response
        }
        ForwardOutcome::Answered(_) => service_error(id, "returned a response for another request"),
        ForwardOutcome::Failed(reason) => service_error(id, &reason),
        ForwardOutcome::NotHandled => respond(invoker, context, id, request).await,
    }
}

fn answers(response: &Value, id: &Value) -> bool {
    response.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && response.get("id") == Some(id)
        && (response.get("result").is_some() || response.get("error").is_some())
}

fn service_error(id: Value, reason: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":format!(
        "Nexus service did not complete this request ({reason}); it was not retried because it may already have taken effect"
    )}})
}

/// Classifies a service reply to `mcp_frame`: only a JSON-RPC envelope proves the service
/// relayed the frame. An older service answers the unknown method with a plain error.
pub(crate) fn classify_service_reply(reply: Value) -> ForwardOutcome {
    if reply.get("jsonrpc").and_then(Value::as_str) == Some("2.0") {
        ForwardOutcome::Answered(reply)
    } else {
        ForwardOutcome::NotHandled
    }
}

/// Service side of the relay: answers a forwarded frame with the forwarding host's identity.
pub(crate) async fn respond_forwarded(invoker: &dyn ServiceInvoker, params: Value) -> Value {
    let Ok(forwarded) = serde_json::from_value::<ForwardedMcpFrame>(params) else {
        return invalid_envelope("forwarded MCP frame is malformed");
    };
    let ForwardedMcpContext {
        session_id,
        project_root,
        agent,
    } = forwarded.context;
    let Ok(context) = McpInvocationContext::remote(session_id, project_root, agent) else {
        return invalid_envelope("forwarded MCP caller identity is invalid");
    };
    let Some(id) = forwarded.frame.get("id").cloned() else {
        return invalid_envelope("forwarded MCP frame is not a request");
    };
    respond(invoker, &context, id, forwarded.frame).await
}

fn invalid_envelope(message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":message}})
}
