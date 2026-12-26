// @feature hooks
// @spec docs/features/hooks.md
// @boundary test-cli-json: verify mapped values in the dry-run response.
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const HOOK: &str = r#"
version = 1
id = "dependency-update"
[trigger]
type = "webhook"
source = "dependency-monitor"
schema = "schema.json"
idempotency_key = "/event_id"
[[actions]]
capability = "dependency-update"
project = "backend"
[actions.inputs]
package = { event = "/data/package" }
[[actions]]
capability = "run-tests"
project = "backend"
[actions.inputs]
suite = { constant = "unit" }
revision = { previous = "/revision" }
"#;

#[test]
fn dry_run_validates_and_maps_ordered_actions_without_a_service() {
    let fixture = tempfile::tempdir().unwrap();
    let hook = fixture.path().join("hook.toml");
    let input = fixture.path().join("event.json");
    fs::write(&hook, HOOK).unwrap();
    fs::write(fixture.path().join("schema.json"),
        r#"{"type":"object","required":["event_id","data"],"properties":{"event_id":{"type":"string"},"data":{"type":"object"}}}"#).unwrap();
    fs::write(
        &input,
        r#"{"event_id":"event-1","data":{"package":"example"}}"#,
    )
    .unwrap();
    let output = preview(&hook, &input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["delivery_id"], "event-1");
    assert_eq!(
        result["actions"],
        json!([
            {"capability":"dependency-update","project":"backend","inputs":{"package":"example"}},
            {"capability":"run-tests","project":"backend","inputs":{"suite":"unit"},"previous_inputs":{"revision":"/revision"}}
        ])
    );
    fs::write(&input, r#"{"event_id":42,"data":{"package":"example"}}"#).unwrap();
    assert!(!preview(&hook, &input).status.success());
    fs::write(&input, r#"{"event_id":"event-1","data":{}}"#).unwrap();
    assert!(!preview(&hook, &input).status.success());
    fs::write(
        &hook,
        HOOK.replace("event = \"/data/package\"", "previous = \"/package\""),
    )
    .unwrap();
    let invalid = preview(&hook, &input);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr)
        .contains("first action cannot consume a previous result"));
}

#[test]
fn an_internal_preview_only_maps_actions_on_a_crossing() {
    let fixture = tempfile::tempdir().unwrap();
    let hook = fixture.path().join("hook.toml");
    let input = fixture.path().join("event.json");
    fs::write(
        &hook,
        r#"
version = 1
id = "papercut-remediation"
[trigger]
type = "internal"
event = "papercut.upvote_count_changed"
project = "backend"
[trigger.condition]
type = "threshold_crossing"
field = "/upvote_count"
operator = "reaches"
value = 10
[trigger.firing]
policy = "once_per_subject"
subject = "/papercut_id"
[[actions]]
capability = "papercut-remediation"
project = "backend"
[actions.inputs]
papercut_id = { event = "/papercut_id" }
"#,
    )
    .unwrap();
    for (previous, next, expected) in [(8, 9, 0), (8, 12, 1), (10, 11, 0)] {
        let transition = json!({
            "transition_id": "transition-1", "project_id": "backend-id",
            "papercut_id": "papercut-1", "previous_upvote_count": previous, "upvote_count": next
        });
        fs::write(&input, serde_json::to_vec(&transition).unwrap()).unwrap();
        let result = preview(&hook, &input);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let result: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result["actions"].as_array().unwrap().len(), expected);
    }
}

fn preview(hook: &Path, input: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["--config", "/does-not-exist", "hooks", "test"])
        .arg(hook)
        .arg("--input")
        .arg(input)
        .output()
        .unwrap()
}
