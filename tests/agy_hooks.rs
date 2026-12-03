// @feature runtime
// @feature coordination
// @feature work-history
// @feature usage-analytics
// @feature agent-memory
// @spec docs/features/runtime.md
// @spec docs/features/coordination.md
// @spec docs/features/work-history.md
// @spec docs/features/usage-analytics.md
// @spec docs/features/agent-memory.md
// @boundary child-process-json
mod support;

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use support::Harness;

fn run_hook_agy(harness: &Harness, payload: &Value, extra_env: &[(&str, &str)]) -> Value {
    let mut command = harness.cli();
    command
        .arg("hook-agy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra_env {
        command.env(key, value);
    }
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(serde_json::to_vec(payload).unwrap().as_slice())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn agy_hooks_inject_initial_memory_and_skip_loop_continuations() {
    let mut harness = Harness::start();
    harness.initialize_git();
    let root = harness.root.to_str().unwrap().to_owned();
    let memory = harness.call(
        "nexus_memory_add",
        json!({"scope": "project", "content": "Antigravity integration test note"}),
    );
    assert_eq!(memory["ok"], true);

    let integration = harness.cli().args(["integrate", "agy"]).output().unwrap();
    assert!(integration.status.success());
    let integration_json: Value = serde_json::from_slice(&integration.stdout).unwrap();
    assert_eq!(integration_json["host"], "agy");
    assert_eq!(
        integration_json["hooks_file"],
        "~/.gemini/config/hooks.json"
    );

    let start = run_hook_agy(
        &harness,
        &json!({
            "hookEventName": "SessionStart",
            "conversationId": "agy-conv-1",
            "cwd": root,
            "workspacePaths": [root],
            "modelName": "gemini-4-carbon-medium"
        }),
        &[],
    );
    assert_eq!(start, json!({}));

    let first_pre = run_hook_agy(
        &harness,
        &json!({
            "hookEventName": "PreInvocation",
            "invocationNum": 0,
            "initialNumSteps": 0,
            "conversationId": "agy-conv-1",
            "cwd": root,
            "modelName": "gemini-4-carbon-medium",
            "lastUserInput": "Update tracked.txt"
        }),
        &[],
    );
    let injected = first_pre["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .expect("first PreInvocation should inject Nexus memory context");
    assert!(injected.contains("Antigravity integration test note"));

    let followup_pre = run_hook_agy(
        &harness,
        &json!({
            "hookEventName": "PreInvocation",
            "invocationNum": 1,
            "initialNumSteps": 0,
            "conversationId": "agy-conv-1",
            "cwd": root,
            "modelName": "gemini-4-carbon-medium",
            "lastUserInput": "Update tracked.txt"
        }),
        &[],
    );
    assert_eq!(followup_pre, json!({}));

    let stop = run_hook_agy(
        &harness,
        &json!({
            "hookEventName": "Stop",
            "terminationReason": "NO_TOOL_CALL",
            "fullyIdle": true,
            "conversationId": "agy-conv-1",
            "cwd": root,
            "modelName": "gemini-4-carbon-medium"
        }),
        &[],
    );
    assert_eq!(stop, json!({"decision": "stop"}));
}

fn tool_event(event: &str, root: &str, id: &str, name: &str, args: Value) -> Value {
    json!({
        "hookEventName": event,
        "conversationId": "agy-conv-2",
        "cwd": root,
        "toolCall": {"id": id, "name": name, "args": args}
    })
}

#[test]
fn agy_hooks_record_file_and_shell_claims_without_blocking() {
    let mut harness = Harness::start();
    harness.initialize_git();
    let alias_dir = tempfile::tempdir().unwrap();
    let alias_root = alias_dir.path().join("workspace-link");
    std::os::unix::fs::symlink(&harness.root, &alias_root).unwrap();
    let root = alias_root.to_str().unwrap().to_owned();
    let tracked = json!({"Path": format!("{root}/tracked.txt")});
    let touch = json!({"CommandLine": "touch generated.txt"});
    harness.hook(
        "nexus_pre_tool_use",
        "codex-peer",
        "peer-edit-1",
        "Edit",
        json!({"file_path": "tracked.txt", "line_start": 1, "line_end": 1}),
    );

    let pre_edit = run_hook_agy(
        &harness,
        &tool_event(
            "PreToolUse",
            &root,
            "call-edit-1",
            "edit_file",
            tracked.clone(),
        ),
        &[],
    );
    assert_eq!(pre_edit["decision"], "allow");
    assert!(pre_edit["reason"].as_str().unwrap().contains("codex-peer"));
    assert!(pre_edit.get("overwrite").is_none());

    let post_edit = run_hook_agy(
        &harness,
        &tool_event("PostToolUse", &root, "call-edit-1", "edit_file", tracked),
        &[],
    );
    assert_eq!(post_edit, json!({}));

    let pre_cmd = run_hook_agy(
        &harness,
        &tool_event(
            "PreToolUse",
            &root,
            "call-cmd-1",
            "run_command",
            touch.clone(),
        ),
        &[],
    );
    assert_eq!(pre_cmd["decision"], "allow");

    let claims = harness.call("nexus_claims", json!({}));
    for expected in ["tracked.txt", "generated.txt"] {
        assert!(
            claims["claims"]
                .as_array()
                .unwrap()
                .iter()
                .any(|claim| claim["session_id"] == "agy-conv-2" && claim["path"] == expected),
            "expected {expected} claim in {claims}"
        );
    }

    let mut failed_payload = tool_event("PostToolUse", &root, "call-cmd-1", "run_command", touch);
    failed_payload["error"] = json!("exit status 1");
    assert_eq!(run_hook_agy(&harness, &failed_payload, &[]), json!({}));
}

#[test]
fn agy_hooks_fail_open_for_internal_and_offline_processes() {
    let harness = Harness::start();
    let root = harness.root.to_str().unwrap().to_owned();
    let internal = run_hook_agy(
        &harness,
        &json!({
            "hookEventName": "PreToolUse",
            "conversationId": "internal-agy",
            "cwd": root,
            "toolCall": {"id": "c-int", "name": "edit_file", "args": {"Path": "tracked.txt"}}
        }),
        &[("NEXUS_INTERNAL_PROCESS", "1")],
    );
    assert_eq!(internal, json!({"decision": "allow"}));

    let unreachable_cfg = harness._temp.path().join("unreachable.toml");
    std::fs::write(
        &unreachable_cfg,
        "schema_version = 1\n[client]\ntransport = \"remote\"\nendpoint = \"http://127.0.0.1:9\"\nproject_id = \"fixture\"\n",
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["--config", unreachable_cfg.to_str().unwrap(), "hook-agy"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(
            serde_json::to_vec(&json!({
                "hookEventName": "PreToolUse",
                "conversationId": "offline-agy",
                "cwd": root,
                "toolCall": {"id": "c1", "name": "run_command", "args": {"CommandLine": "true"}}
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let json_out: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json_out["decision"], "allow");
}
