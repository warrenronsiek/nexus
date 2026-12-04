// @feature runtime
// @spec docs/features/runtime.md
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
