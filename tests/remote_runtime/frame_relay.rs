// @feature runtime
// @feature delivery-coordination
// @spec docs/features/runtime.md
// @spec docs/features/delivery-coordination.md
// @boundary dynamic-json
use super::support::*;
use serde_json::{json, Value};

/// A companion forwards non-lifecycle MCP frames; the service answers them with its own
/// protocol and returns hook text it composed for lifecycle requests.
#[tokio::test]
async fn remote_service_answers_forwarded_frames_and_composes_lifecycle_hook_output() {
    let service = RunningService::start(Vec::new()).await;
    let endpoint = service.endpoint("/api/v1/request");
    let client = reqwest::Client::new();
    let post = |body: Value| {
        client
            .post(&endpoint)
            .bearer_auth(TEST_SECRET)
            .json(&body)
            .send()
    };

    let forwarded = post(json!({
        "method":"mcp_frame",
        "project_id":TEST_PROJECT,
        "params":{
            "frame":{"jsonrpc":"2.0","id":"list-1","method":"tools/list"},
            "context":{"session_id":"host-session","project_root":"/client/repo","agent":"codex"}
        }
    }))
    .await
    .unwrap();
    assert_eq!(forwarded.status(), reqwest::StatusCode::OK);
    let reply = forwarded.json::<Value>().await.unwrap();
    assert_eq!(reply["jsonrpc"], "2.0", "{reply}");
    assert_eq!(reply["id"], "list-1", "{reply}");
    assert!(reply["result"]["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty()));

    let malformed = post(json!({
        "method":"mcp_frame","project_id":TEST_PROJECT,
        "params":{"frame":{"jsonrpc":"2.0","id":1,"method":"tools/list"}}
    }))
    .await
    .unwrap()
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(malformed["error"]["code"], -32600, "{malformed}");

    let lifecycle = post(json!({
        "method":"user_prompt",
        "project_id":TEST_PROJECT,
        "params":{"session_id":"host-session","agent":"codex","project_root":"/client/repo","prompt":"continue"}
    }))
    .await
    .unwrap()
    .json::<Value>()
    .await
    .unwrap();
    assert!(
        lifecycle["mcp_hook_output"]["additionalContext"]
            .as_str()
            .is_some_and(|text| text.contains("Nexus coordination")),
        "{lifecycle}"
    );
}
