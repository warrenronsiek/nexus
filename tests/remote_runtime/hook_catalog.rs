// @feature hooks
// @spec docs/features/hooks.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature runtime
// @spec docs/features/runtime.md
// @boundary mcp-json: compare the installed CLI's generated schema to the MCP readback.
use super::support::{HttpMcpClient, RunningService};
use serde_json::{json, Value};
use std::process::Command;

#[tokio::test]
async fn mcp_and_cli_discover_the_same_versioned_hook_event_schemas() {
    let service = RunningService::start(Vec::new()).await;
    let mut mcp = HttpMcpClient::new(&service, "shared");
    mcp.establish().await;
    let response: Value = mcp
        .send(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "nexus_execution_read",
                "arguments": {"kind": "hook_events"}
            }
        }))
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(response["result"]["isError"], false);
    let local = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["hooks", "events"])
        .output()
        .unwrap();
    assert!(local.status.success());
    let local: Value = serde_json::from_slice(&local.stdout).unwrap();
    let entries = &response["result"]["structuredContent"]["events"];
    assert_eq!(*entries, local["events"]);
    assert_eq!(entries[0]["event"], "papercut.upvote_count_changed");
    assert_eq!(entries[0]["version"], 1);
    let events = entries.as_array().unwrap();
    let source = |name: &str| events.iter().find(|event| event["event"] == name).unwrap();
    assert_eq!(
        source("sos.issue_report_count_changed")["count_field"],
        "/report_count"
    );
    assert_eq!(source("ticket.opened")["subject_field"], "/subject_id");
    assert_eq!(
        source("work.activity_started")["condition_types"],
        json!(["event", "threshold_crossing", "elapsed"])
    );
    assert!(entries[0]["payload_schema"]["properties"]["previous_upvote_count"].is_object());
}

#[tokio::test]
async fn runner_inventory_is_discoverable_as_a_read_only_mcp_tool() {
    let service = RunningService::start(Vec::new()).await;
    let mut mcp = HttpMcpClient::new(&service, "shared");
    mcp.establish().await;
    let list: Value = mcp
        .send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let tool = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "nexus_runner_inventory")
        .unwrap();
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["inputSchema"]["type"], "object");
    let response: Value = mcp
        .send(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {"name":"nexus_runner_inventory","arguments": {}}
        }))
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(response["result"]["isError"], false, "{response}");
    assert_eq!(
        response["result"]["structuredContent"]["runners"],
        json!([])
    );
}

#[tokio::test]
async fn inline_hook_draft_matches_offline_cli_and_enqueues_nothing() {
    let service = RunningService::start(Vec::new()).await;
    let mut mcp = HttpMcpClient::new(&service, "shared");
    mcp.establish().await;
    let fixture = tempfile::tempdir().unwrap();
    let schema = r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}},"additionalProperties":false}"#;
    let event = r#"{"id":"fixture-delivery"}"#;
    let manifest = r#"
version = 1
id = "fixture"
enabled = true
[trigger]
type = "webhook"
source = "fixture-source"
schema = "input.json"
idempotency_key = "/id"
[[actions]]
capability = "review"
project = "workspace"
[actions.inputs]
id = { event = "/id" }
"#;
    let local = local_preview(fixture.path(), manifest, schema, event);
    let preview = execution_read(&mut mcp, 2, draft_input(manifest, schema, event)).await;
    assert_eq!(preview["isError"], false);
    let mut local = local;
    local["ok"] = json!(true);
    assert_eq!(preview["structuredContent"], local);
    let unsafe_path = manifest.replace("input.json", "/etc/passwd");
    let denied = execution_read(&mut mcp, 3, draft_input(&unsafe_path, schema, event)).await;
    assert_eq!(denied["isError"], true);
    let history = execution_read(&mut mcp, 4, json!({"kind":"execution_runs"})).await;
    assert_eq!(history["structuredContent"]["runs"], json!([]));
    let schemas = execution_read(&mut mcp, 5, json!({"kind":"hook_schemas"})).await;
    assert!(schemas["structuredContent"]["hook_manifest"]["properties"]["trigger"].is_object());
    assert!(
        schemas["structuredContent"]["execution_manifest"]["properties"]["capabilities"]
            .is_object()
    );
}

fn draft_input(manifest: &str, schema: &str, event: &str) -> Value {
    json!({
        "kind": "hook_draft",
        "draft": {"manifest_toml": manifest, "schema_json": schema, "event_json": event}
    })
}

fn local_preview(directory: &std::path::Path, manifest: &str, schema: &str, event: &str) -> Value {
    std::fs::write(directory.join("hook.toml"), manifest).unwrap();
    std::fs::write(directory.join("input.json"), schema).unwrap();
    std::fs::write(directory.join("event.json"), event).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .current_dir(directory)
        .args(["hooks", "test", "hook.toml", "--input", "event.json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

async fn execution_read(mcp: &mut HttpMcpClient, id: u32, arguments: Value) -> Value {
    let response: Value = mcp
        .send(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "nexus_execution_read", "arguments": arguments}
        }))
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    response["result"].clone()
}
