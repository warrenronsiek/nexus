// @feature agent-traces
// @feature tickets
// @feature runtime
// @feature execution
// @feature hooks
// @spec docs/features/agent-traces.md
// @spec docs/features/tickets.md
// @spec docs/features/runtime.md
// @spec docs/features/execution.md
// @spec docs/features/hooks.md
// @boundary mcp-json
use super::support::{HttpMcpClient, RunningService};
use reqwest::StatusCode;
use serde_json::{json, Value};

#[tokio::test]
async fn streamable_http_mcp_exposes_bundled_skills() {
    let service = RunningService::start(Vec::new()).await;
    for (uri, source) in [
        (
            "nexus://skills/nexus-agent-traces",
            include_str!("../../skills/nexus-agent-traces/SKILL.md"),
        ),
        (
            "nexus://skills/nexus-tickets",
            include_str!("../../skills/nexus-tickets/SKILL.md"),
        ),
        (
            "nexus://skills/nexus-execution",
            include_str!("../../skills/nexus-execution/SKILL.md"),
        ),
        (
            "nexus://skills/nexus-hooks",
            include_str!("../../skills/nexus-hooks/SKILL.md"),
        ),
    ] {
        assert_skill_resource(&service, uri, source).await;
    }
}

async fn assert_skill_resource(service: &RunningService, uri: &str, source: &str) {
    const MIME_TYPE: &str = "text/markdown";
    let mut mcp = HttpMcpClient::new(service, "shared");
    let read = json!({
        "jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": uri}
    });
    let unauthorized = reqwest::Client::new()
        .post(service.endpoint("/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("x-nexus-project-id", "shared")
        .json(&read)
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    mcp.establish().await;
    let listed = mcp
        .send(json!({"jsonrpc":"2.0","id":2,"method":"resources/list"}))
        .await
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let entry = listed["result"]["resources"]
        .as_array()
        .expect("expected a resource catalog")
        .iter()
        .find(|entry| entry["uri"] == uri)
        .unwrap_or_else(|| panic!("{uri} must appear in resources/list"));
    assert_eq!(entry["mimeType"], MIME_TYPE);

    let response = mcp
        .send(read)
        .await
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let content = &response["result"]["contents"][0];
    assert_eq!(content["uri"], uri);
    assert_eq!(content["mimeType"], MIME_TYPE);
    assert_eq!(content["text"], source);
}
