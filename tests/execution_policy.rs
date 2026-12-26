// @feature execution
// @spec docs/features/execution.md
// @boundary test-cli-json: exercise the runner's typed assignment interface.

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

const POLICY: &str = r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = "/approved/backend"
project_id = "backend-id"
[capabilities.tests]
type = "command"
program = "/does-not-exist"
projects = ["backend"]
source_allowlist = ["alerts"]
input_schema = "inputs.json"
approval = "automatic"
execution_profile = "isolated"
timeout_seconds = 60
"#;

#[test]
fn policy_snapshot_and_approval_bind_the_exact_assignment() {
    let fixture = tempfile::tempdir().unwrap();
    let state = fixture.path().join("runner");
    let manifest = fixture.path().join("policy.toml");
    let schema = fixture.path().join("inputs.json");
    let request = fixture.path().join("job.json");
    fs::write(&manifest, POLICY).unwrap();
    fs::write(&schema, r#"{"type":"object","properties":{"package":{"type":"string"}},"required":["package"],"additionalProperties":false}"#).unwrap();
    let installed = checked_json("install-policy", &state, &manifest);
    let assignment = json!({
        "attempt_id": uuid::Uuid::new_v4(),
        "job_id": uuid::Uuid::new_v4(),
        "runner": "fixture",
        "project": "backend",
        "project_id": "backend-id",
        "capability": "tests",
        "policy_revision": installed["revision"],
        "source": "alerts",
        "deadline": (chrono::Utc::now() + chrono::TimeDelta::minutes(5)).to_rfc3339(),
        "inputs": {"package": "example"}
    });
    fs::write(&schema, "{}").unwrap();
    write_request(&request, &assignment);
    assert_eq!(
        checked_json("check-assignment", &state, &request)["decision"],
        "approval_required"
    );
    checked_json("approve", &state, &request);

    let mut changed = assignment.clone();
    changed["inputs"]["package"] = json!("substituted");
    write_request(&request, &changed);
    assert_ne!(
        checked_json("check-assignment", &state, &request)["decision"],
        "approved"
    );
    changed["inputs"]["package"] = json!(17);
    write_request(&request, &changed);
    assert!(!execution("check-assignment", &state, &request)
        .status
        .success());
    changed = assignment.clone();
    changed["program"] = json!("/bin/sh");
    write_request(&request, &changed);
    assert!(!execution("check-assignment", &state, &request)
        .status
        .success());

    write_request(&request, &assignment);
    assert_eq!(
        checked_json("check-assignment", &state, &request)["decision"],
        "approved"
    );
    fs::set_permissions(state.join("policy.json"), fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!execution("check-assignment", &state, &request)
        .status
        .success());
}

fn execution(action: &str, state: &Path, input: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["execution", action, "--state-dir"])
        .arg(state)
        .arg(input)
        .output()
        .unwrap()
}

fn checked_json(action: &str, state: &Path, input: &Path) -> Value {
    let output = execution(action, state, input);
    assert!(
        output.status.success(),
        "execution {action} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn write_request(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}
