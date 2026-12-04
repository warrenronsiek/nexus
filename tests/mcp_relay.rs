// @feature runtime
// @feature delivery-coordination
// @spec docs/features/runtime.md
// @spec docs/features/delivery-coordination.md
// @boundary dynamic-json
mod support;

use serde_json::{json, Value};
use support::Harness;

fn revision(commit: char) -> Value {
    json!({"repository":"repo","object_format":"sha1","commit":commit.to_string().repeat(40)})
}

fn hook_context(response: &Value) -> String {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    let output: Value = serde_json::from_str(text).unwrap_or_default();
    output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

/// The daemon answers forwarded tool frames and composes hook text, so a handoff queued through
/// one tool reaches the recipient's next tool hook without waiting for its user's next prompt.
#[test]
fn a_handoff_queued_through_the_service_reaches_the_recipients_next_tool_hook_once() {
    let mut harness = Harness::start();
    let root = harness.root.to_string_lossy().to_string();
    let recorded = harness.call(
        "nexus_delivery",
        json!({"action":"record","observations":[{
            "id":"c1","occurred_at":"2026-12-04T12:00:00Z",
            "body":{"event":"contribution_registered","contribution":{
                "id":"video","repository":"repo","title":"video",
                "origin":{"agent":"codex","session_id":"worker"},
                "work_session_id":"work","worktree":"/tmp/work","branch":"video",
                "base_revision":revision('a'),"head_revision":revision('b'),
                "features":["routing"],"rationale":"r","constraints":[]
            }}
        }]}),
    );
    assert_eq!(recorded["inserted"], 1, "{recorded}");
    let queued = harness.call(
        "nexus_delivery",
        json!({"action":"remediate","request":{
            "id":"handoff-1","origin":{"repository":"repo","feature":"routing"},
            "recipient":{"agent":"codex","session_id":"worker"},
            "title":"Fix the shard hang","message":"Shard 3 stalls after the video change"
        }}),
    );
    assert_eq!(queued["state"], "requested", "{queued}");

    let hook = |tool_use_id: &str| {
        json!({"name":"nexus_pre_tool_use","arguments":{
            "session_id":"worker","agent":"codex","project_root":root,
            "tool_use_id":tool_use_id,"tool_name":"Read","tool_input":{"file_path":"README.md"}
        }})
    };
    let first = harness.request("tools/call", hook("read-1"));
    let context = hook_context(&first);
    assert!(
        context.contains("handoff-1 · Fix the shard hang"),
        "{first}"
    );
    assert!(
        first["result"]["structuredContent"]
            .get("mcp_hook_output")
            .is_none(),
        "the companion consumes the service-composed field: {first}"
    );

    let second = harness.request("tools/call", hook("read-2"));
    assert!(!hook_context(&second).contains("handoff-1"), "{second}");
}
