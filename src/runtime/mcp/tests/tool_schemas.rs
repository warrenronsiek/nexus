// @feature runtime
// @spec docs/features/runtime.md
// @feature tickets
// @spec docs/features/tickets.md
// @boundary tickets-mcp-json: verify the published tool schema and caller binding.
use super::*;

#[tokio::test]
async fn tools_list_advertises_an_object_input_schema_for_every_tool() {
    let response = respond(
        &SuccessfulInvoker,
        &McpInvocationContext {
            session_id: "mcp-session-test".into(),
            project_root: Some("/tmp/project".into()),
            agent: "claude".into(),
            internal_process: false,
        },
        json!(1),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
    )
    .await;
    let tools = response["result"]["tools"].as_array().unwrap();

    assert!(!tools.is_empty());
    let non_object = tools
        .iter()
        .filter(|tool| tool["inputSchema"]["type"] != "object")
        .filter_map(|tool| tool["name"].as_str())
        .collect::<Vec<_>>();
    assert!(
        non_object.is_empty(),
        "non-object input schemas: {non_object:?}"
    );
}
#[test]
fn tickets_mcp_advertises_and_binds_the_typed_actions() {
    assert_eq!(supported_tool_method("nexus_tickets"), Some("tickets"));
    let tools = tool_definitions();
    let ticket_tool = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "nexus_tickets")
        .unwrap();
    assert_eq!(ticket_tool["inputSchema"]["type"], "object");
    let context = McpInvocationContext {
        session_id: "ticket-session".into(),
        project_root: Some("/tmp/project".into()),
        agent: "codex".into(),
        internal_process: false,
    };
    let command = json!({"action":"create","key":"assignment-1","title":"Keep ticket links","summary":"Record the assignment."});
    let arguments = bind_tool_context("tickets", command.clone(), &context).unwrap();
    assert_eq!(arguments["context"]["session_id"], "ticket-session");
    assert_eq!(arguments["command"], command);
    let request = ServiceRequest::decode("tickets", arguments.clone()).unwrap();
    let (method, wire) = request.wire_parts().unwrap();
    assert_eq!(method, "tickets");
    assert_eq!(wire["context"]["session_id"], "ticket-session");
    assert_eq!(wire["command"]["key"], "assignment-1");
    ServiceRequest::decode(method, wire).unwrap();
    let invalid = bind_tool_context("tickets", json!({"action":"close"}), &context).unwrap();
    assert!(ServiceRequest::decode("tickets", invalid).is_err());
}
