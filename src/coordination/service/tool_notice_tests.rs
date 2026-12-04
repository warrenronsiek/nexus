// @feature delivery-coordination
// @feature coordination
// @spec docs/features/delivery-coordination.md
// @spec docs/features/coordination.md
// @boundary dynamic-json: delivery fixtures are recorded through the service's JSON command envelope.
use super::tests::service_with;
use super::*;
use crate::config::Config;
use serde_json::{json, Value};

/// Runs one delivery command for a shepherd session in `project`.
fn delivery(service: &NexusService, project: &str, command: Value) -> Value {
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
}

/// Records a contribution owned by `codex/worker` and queues one handoff addressed to it.
fn queue_handoff(service: &NexusService, project: &str, id: &str) {
    let revision = |commit: char| json!({"repository":"repo","object_format":"sha1","commit":commit.to_string().repeat(40)});
    let recorded = delivery(
        service,
        project,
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
    let queued = delivery(
        service,
        project,
        json!({"action":"remediate","request":{
            "id":id,
            "origin":{"repository":"repo","feature":"routing"},
            "recipient":{"agent":"codex","session_id":"worker"},
            "title":"Fix the shard hang",
            "message":"Shard 3 stalls after the video change"
        }}),
    );
    assert_eq!(queued["state"], "requested", "{queued}");
}

/// Sends one lifecycle hook for `codex/session`.
fn hook(service: &NexusService, project: &str, method: &str, session: &str, call: &str) -> Value {
    let mut input = json!({
        "session_id":session,"agent":"codex","project_root":"/client/project",
        "tool_use_id":call,"tool_name":"Read","tool_input":{"file_path":"README.md"}
    });
    if method == "post_tool_failure" {
        input["error"] = json!("boom");
    }
    if method == "user_prompt" {
        input = json!({"session_id":session,"agent":"codex","project_root":"/client/project","prompt":"continue"});
    }
    service
        .handle_remote(project, ServiceRequest::decode(method, input).unwrap())
        .to_json()
}

#[test]
fn a_pending_handoff_reaches_the_recipients_pre_tool_hook_once_and_prompts_until_acknowledged() {
    let service = service_with(Config::default());
    let project = "project-tool-notices";
    queue_handoff(&service, project, "handoff-1");

    let first = hook(&service, project, "pre_tool_use", "worker", "call-1");
    assert_eq!(
        first["remediation_notices"][0]["id"], "handoff-1",
        "{first}"
    );
    let repeat = hook(&service, project, "pre_tool_use", "worker", "call-2");
    assert!(repeat.get("remediation_notices").is_none(), "{repeat}");
    let other = hook(&service, project, "pre_tool_use", "other", "call-3");
    assert!(other.get("remediation_notices").is_none(), "{other}");

    let prompt = hook(&service, project, "user_prompt", "worker", "");
    assert_eq!(
        prompt["remediation_notices"][0]["id"], "handoff-1",
        "{prompt}"
    );
}

#[test]
fn completed_and_failed_tool_hooks_leave_a_pending_handoff_for_the_next_call() {
    let service = service_with(Config::default());
    let project = "project-post-tool";
    queue_handoff(&service, project, "handoff-2");

    for (method, call) in [("post_tool_use", "c1"), ("post_tool_failure", "c2")] {
        let after = hook(&service, project, method, "worker", call);
        assert!(
            after.get("remediation_notices").is_none(),
            "{method}: {after}"
        );
    }
    let next = hook(&service, project, "pre_tool_use", "worker", "c3");
    assert_eq!(next["remediation_notices"][0]["id"], "handoff-2", "{next}");
}
