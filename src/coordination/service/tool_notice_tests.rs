// @feature delivery-coordination
// @feature coordination
// @spec docs/features/delivery-coordination.md
// @spec docs/features/coordination.md
// @boundary dynamic-json: delivery fixtures are recorded through the service's JSON command envelope.
use super::tests::service_with;
use super::*;
use crate::config::Config;
use serde_json::json;

#[test]
fn a_pending_handoff_reaches_the_recipients_tool_hooks_once_and_prompts_until_acknowledged() {
    let service = service_with(Config::default());
    let project = "project-tool-notices";
    let delivery = |command: serde_json::Value| {
        service
            .handle_remote(
                project,
                ServiceRequest::decode(
                    "delivery",
                    json!({
                        "context": {"session_id":"shepherd","agent":"claude","project_root":null},
                        "command": command
                    }),
                )
                .unwrap(),
            )
            .to_json()
    };
    let revision = |commit: char| json!({"repository":"repo","object_format":"sha1","commit":commit.to_string().repeat(40)});
    let recorded = delivery(json!({"action":"record","observations":[{
        "id":"c1","occurred_at":"2026-12-04T12:00:00Z",
        "body":{"event":"contribution_registered","contribution":{
            "id":"video","repository":"repo","title":"video",
            "origin":{"agent":"codex","session_id":"worker"},
            "work_session_id":"work","worktree":"/tmp/work","branch":"video",
            "base_revision":revision('a'),"head_revision":revision('b'),
            "features":["routing"],"rationale":"r","constraints":[]
        }}
    }]}));
    assert_eq!(recorded["inserted"], 1, "{recorded}");
    let queued = delivery(json!({"action":"remediate","request":{
        "id":"handoff-1",
        "origin":{"repository":"repo","feature":"routing"},
        "recipient":{"agent":"codex","session_id":"worker"},
        "title":"Fix the shard hang",
        "message":"Shard 3 stalls after the video change"
    }}));
    assert_eq!(queued["state"], "requested", "{queued}");
    let tool = |session: &str, agent: &str, call: &str| {
        service
            .handle_remote(
                project,
                ServiceRequest::decode(
                    "pre_tool_use",
                    json!({
                        "session_id": session,
                        "agent": agent,
                        "project_root": "/client/project",
                        "tool_use_id": call,
                        "tool_name": "Read",
                        "tool_input": {"file_path":"README.md"}
                    }),
                )
                .unwrap(),
            )
            .to_json()
    };

    let first = tool("worker", "codex", "call-1");
    assert_eq!(
        first["remediation_notices"][0]["id"], "handoff-1",
        "{first}"
    );
    assert!(tool("worker", "codex", "call-2")
        .get("remediation_notices")
        .is_none());
    assert!(tool("other", "codex", "call-3")
        .get("remediation_notices")
        .is_none());

    let prompt = service
        .handle_remote(
            project,
            ServiceRequest::decode(
                "user_prompt",
                json!({"session_id":"worker","agent":"codex","project_root":"/client/project","prompt":"continue"}),
            )
            .unwrap(),
        )
        .to_json();
    assert_eq!(
        prompt["remediation_notices"][0]["id"], "handoff-1",
        "{prompt}"
    );
}
