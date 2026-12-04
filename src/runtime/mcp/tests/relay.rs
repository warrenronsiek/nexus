// @feature runtime
// @feature delivery-coordination
// @spec docs/features/runtime.md
// @spec docs/features/delivery-coordination.md
use super::*;
use crate::runtime::mcp::relay::{self as frame_relay, ForwardOutcome, ForwardedMcpFrame};
use std::sync::Mutex;

/// Records what the companion asked of the service and replays a scripted forwarding outcome.
struct ScriptedService {
    outcome: Mutex<Option<ForwardOutcome>>,
    forwarded: Mutex<Vec<Value>>,
    invoked: Mutex<Vec<String>>,
    observed: Mutex<usize>,
}

impl ScriptedService {
    fn answering(outcome: ForwardOutcome) -> Self {
        Self {
            outcome: Mutex::new(Some(outcome)),
            forwarded: Mutex::new(Vec::new()),
            invoked: Mutex::new(Vec::new()),
            observed: Mutex::new(0),
        }
    }
}

#[async_trait]
impl ServiceInvoker for ScriptedService {
    async fn invoke(&self, request: ServiceRequest, _lifecycle: bool) -> Result<Value> {
        self.invoked.lock().unwrap().push(format!("{request:?}"));
        Ok(json!({"ok":true,"recorded":true,"permitted":true,"advisories":[]}))
    }
    async fn forward(&self, frame: &ForwardedMcpFrame) -> ForwardOutcome {
        self.forwarded.lock().unwrap().push(frame.frame.clone());
        self.outcome
            .lock()
            .unwrap()
            .take()
            .unwrap_or(ForwardOutcome::NotHandled)
    }
    async fn observe_forwarded(&self, _frame: &ForwardedMcpFrame, _context: &McpInvocationContext) {
        *self.observed.lock().unwrap() += 1;
    }
}

fn host() -> McpInvocationContext {
    McpInvocationContext::remote(
        "host-session".into(),
        Some("/work/repo".into()),
        "codex".into(),
    )
    .unwrap()
}

fn tool_call(id: i64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

#[tokio::test]
async fn the_service_answers_catalog_and_tool_frames_for_running_companions() {
    let service_answer =
        json!({"jsonrpc":"2.0","id":7,"result":{"tools":[{"name":"nexus_new_tool"}]}});
    let service = ScriptedService::answering(ForwardOutcome::Answered(service_answer.clone()));
    let frame = json!({"jsonrpc":"2.0","id":7,"method":"tools/list"});

    let response = frame_relay::relay(&service, &host(), json!(7), frame.clone()).await;

    assert_eq!(response, service_answer);
    assert_eq!(service.forwarded.lock().unwrap().as_slice(), [frame]);
    assert!(service.invoked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn lifecycle_hooks_and_capture_health_stay_with_the_local_companion() {
    let service = ScriptedService::answering(ForwardOutcome::NotHandled);
    let hook = tool_call(
        1,
        "nexus_pre_tool_use",
        json!({"session_id":"s","agent":"codex","project_root":"/work/repo","tool_use_id":"t",
               "tool_name":"Read","tool_input":{"file_path":"a.rs"}}),
    );
    frame_relay::relay(&service, &host(), json!(1), hook).await;
    frame_relay::relay(
        &service,
        &host(),
        json!(2),
        tool_call(2, "nexus_capture_health", json!({})),
    )
    .await;

    assert!(service.forwarded.lock().unwrap().is_empty());
    assert_eq!(
        service.invoked.lock().unwrap().len(),
        1,
        "only the hook reaches the service"
    );
}

#[tokio::test]
async fn an_unhandled_frame_is_answered_by_the_embedded_protocol() {
    let service = ScriptedService::answering(ForwardOutcome::NotHandled);
    let response = frame_relay::relay(
        &service,
        &host(),
        json!(3),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
    )
    .await;

    assert_eq!(response["result"]["tools"], tool_definitions());
}

#[tokio::test]
async fn a_frame_that_may_have_reached_the_service_is_never_repeated_locally() {
    let service = ScriptedService::answering(ForwardOutcome::Failed("timed out".into()));
    let response = frame_relay::relay(
        &service,
        &host(),
        json!(4),
        tool_call(
            4,
            "nexus_delivery",
            json!({"action":"acknowledge","id":"req-1"}),
        ),
    )
    .await;

    assert_eq!(response["id"], 4);
    assert_eq!(response["error"]["code"], -32603);
    assert!(response["error"]["message"]
        .as_str()
        .unwrap()
        .contains("timed out"));
    assert!(service.invoked.lock().unwrap().is_empty(), "no local retry");
}

#[tokio::test]
async fn a_service_reply_for_another_request_is_rejected() {
    let service = ScriptedService::answering(ForwardOutcome::Answered(
        json!({"jsonrpc":"2.0","id":99,"result":{}}),
    ));
    let response = frame_relay::relay(
        &service,
        &host(),
        json!(5),
        json!({"jsonrpc":"2.0","id":5,"method":"tools/list"}),
    )
    .await;
    assert_eq!(response["id"], 5);
    assert_eq!(response["error"]["code"], -32603);
}

#[tokio::test]
async fn only_successful_forwarded_tool_results_feed_local_observations() {
    for (is_error, expected) in [(false, 1), (true, 0)] {
        let service = ScriptedService::answering(ForwardOutcome::Answered(
            json!({"jsonrpc":"2.0","id":6,"result":{"content":[],"isError":is_error}}),
        ));
        frame_relay::relay(
            &service,
            &host(),
            json!(6),
            tool_call(6, "nexus_analytics", json!({})),
        )
        .await;
        assert_eq!(*service.observed.lock().unwrap(), expected);
    }
}

#[test]
fn only_a_json_rpc_envelope_proves_the_service_relayed_the_frame() {
    assert!(matches!(
        frame_relay::classify_service_reply(
            json!({"ok":false,"error":"unknown method: mcp_frame"})
        ),
        ForwardOutcome::NotHandled
    ));
    assert!(matches!(
        frame_relay::classify_service_reply(json!({"jsonrpc":"2.0","id":1,"result":{}})),
        ForwardOutcome::Answered(_)
    ));
}

#[tokio::test]
async fn the_service_binds_forwarded_tool_calls_to_the_forwarding_hosts_identity() {
    let service = ScriptedService::answering(ForwardOutcome::NotHandled);
    let forwarded = ForwardedMcpFrame::new(
        tool_call(8, "nexus_delivery", json!({"action":"inbox"})),
        &host(),
    );

    let response =
        frame_relay::respond_forwarded(&service, serde_json::to_value(&forwarded).unwrap()).await;

    assert_eq!(response["id"], 8, "{response}");
    let invoked = service.invoked.lock().unwrap();
    assert_eq!(invoked.len(), 1);
    assert!(
        invoked[0].contains("host-session") && invoked[0].contains("codex"),
        "{}",
        invoked[0]
    );
}

#[tokio::test]
async fn malformed_forwarded_frames_are_rejected_without_dispatch() {
    let service = ScriptedService::answering(ForwardOutcome::NotHandled);
    for params in [
        json!({"frame":{"method":"tools/list"}}),
        json!({"frame":{"method":"tools/list"},"context":{"session_id":"","project_root":null,"agent":"codex"}}),
        json!({"frame":{"method":"tools/list"},"context":{"session_id":"s","project_root":null,"agent":"codex"}}),
    ] {
        let response = frame_relay::respond_forwarded(&service, params).await;
        assert_eq!(response["error"]["code"], -32600, "{response}");
    }
    assert!(service.invoked.lock().unwrap().is_empty());
}

#[test]
fn registry_exports_use_the_complete_response_policy() {
    let dump = ForwardedMcpFrame::new(
        tool_call(1, "nexus_papercuts", json!({"action":"dump"})),
        &host(),
    );
    let concern = ForwardedMcpFrame::new(
        tool_call(1, "nexus_concerns", json!({"command":{"action":"dump"}})),
        &host(),
    );
    let read = ForwardedMcpFrame::new(tool_call(1, "nexus_status", json!({})), &host());
    assert!(dump.exports_registry() && concern.exports_registry());
    assert!(!read.exports_registry());
}

#[test]
fn companions_adopt_hook_output_composed_by_the_service() {
    let mut response = json!({"permitted":true,"recorded":true,"advisories":[],
        "remediation_notices":[{"id":"r","title":"t","message":"m"}]});
    attach_service_hook_output("post_tool_use", &mut response);
    assert!(response["mcp_hook_output"]["additionalContext"]
        .as_str()
        .unwrap()
        .contains("- r · t"));

    let mut adopted = response.clone();
    adopted["remediation_notices"] = json!([]);
    hook_output::add_hook_context("post_tool_use", &mut adopted);
    assert!(adopted.get("mcp_hook_output").is_none());
    assert_eq!(adopted["hookSpecificOutput"], response["mcp_hook_output"]);

    let mut silent = json!({"permitted":true,"recorded":true,"advisories":[]});
    attach_service_hook_output("post_tool_use", &mut silent);
    assert!(silent["mcp_hook_output"].is_null());
    silent["remediation_notices"] = json!([{"id":"stale","title":"t","message":"m"}]);
    hook_output::add_hook_context("post_tool_use", &mut silent);
    assert!(
        silent.get("hookSpecificOutput").is_none(),
        "service silence is not recomposed"
    );

    let mut not_lifecycle = json!({"ok":true});
    attach_service_hook_output("status", &mut not_lifecycle);
    assert!(not_lifecycle.get("mcp_hook_output").is_none());
}
