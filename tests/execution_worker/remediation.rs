// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @boundary fixture-approval: inspect exact queued JSON and feed it back through the CLI.
use super::{
    agents::write_agent_fixture, approve_pending, daemon_config, inspect_run, pending,
    raise_papercut_threshold, run_command, wait_for, TestDaemon,
};
use nexus::{
    delivery::{DeliveryAction, DeliveryQuery, DeliveryResponse},
    hooks::install_local_papercut_hook,
    persistence::Store,
    work_history::WorkActor,
};
use serde_json::{json, Value};
use std::{fs, path::Path};

const HOOK: &str = r#"
version = 1
id = "remediation-chain"
enabled = true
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
capability = "probe"
project = "backend"
[actions.inputs]
papercut_id = { event = "/papercut_id" }
[[actions]]
capability = "verify"
project = "backend"
[actions.inputs]
verified = { previous = "/verified" }
[[actions]]
capability = "deploy-fixture"
project = "backend"
[actions.inputs]
verified = { previous = "/verified" }
"#;

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn remediation_uses_exact_approvals_and_stops_on_verification_failure() {
    for verify_ok in [false, true] {
        exercise_remediation(verify_ok);
    }
}

fn exercise_remediation(verify_ok: bool) {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let workspace = root.join("project");
    let state = root.join("private");
    let db = root.join("queue.db");
    fs::create_dir(&workspace).unwrap();
    install_chain_policy(&root, &workspace, &state, verify_ok);
    let manifest = root.join("hook.toml");
    fs::write(&manifest, HOOK).unwrap();
    let mut store = Store::open(&db).unwrap();
    install_local_papercut_hook(&manifest, &state, &db).unwrap();
    raise_papercut_threshold(&mut store);

    let _daemon = TestDaemon::start(&daemon_config(&root, &db, &state));
    let agent = expected_assignment(&state, "probe");
    let run = agent["run_id"].as_str().unwrap();
    assert!(!workspace.join("invocation").exists());
    approve_pending(&root, &state, &agent["assignment"]);
    let tests = expected_assignment(&state, "verify");
    assert_eq!(tests["assignment"]["inputs"], json!({"verified": true}));
    approve_pending(&root, &state, &tests["assignment"]);
    finish_chain(&root, &state, &db, run, verify_ok);
    assert_no_delivery_evidence(&mut store);
}

fn expected_assignment(state: &Path, capability: &str) -> Value {
    wait_for(|| pending(state).filter(|lease| lease["assignment"]["capability"] == capability))
}

fn finish_chain(root: &Path, state: &Path, db: &Path, run: &str, verify_ok: bool) {
    let marker = root.join("project/deployment-requested");
    if verify_ok {
        let deploy = expected_assignment(state, "deploy-fixture");
        assert!(!marker.exists());
        assert_eq!(deploy["assignment"]["inputs"], json!({"verified": true}));
        approve_pending(root, state, &deploy["assignment"]);
        wait_for(|| (inspect_run(db, run)["actions"][2]["state"] == "succeeded").then_some(()));
        assert_eq!(fs::read_to_string(marker).unwrap(), "synthetic");
    } else {
        let report = wait_for(|| {
            let report = inspect_run(db, run);
            (report["actions"][2]["state"] == "cancelled").then_some(report)
        });
        assert_eq!(report["actions"][1]["state"], "failed");
        assert!(!marker.exists());
    }
}

fn install_chain_policy(root: &Path, workspace: &Path, state: &Path, verify_ok: bool) {
    let manifest = write_agent_fixture(root, workspace, "codex", "local_template");
    let mut contents = fs::read_to_string(&manifest).unwrap();
    let test = if verify_ok {
        r#"IFS= read -r input; [ "$input" = '{"verified":true}' ] && [ -f invocation ] || exit 12; printf '%s' '{"verified":true}' > "$NEXUS_RESULT_FILE""#
    } else {
        "exit 13"
    };
    contents.push_str(&command("verify", test, "result_schema = \"result.json\""));
    contents.push_str(&command(
        "deploy-fixture",
        r#"IFS= read -r input; [ "$input" = '{"verified":true}' ] || exit 14; printf synthetic > deployment-requested"#,
        "",
    ));
    fs::write(&manifest, contents).unwrap();
    run_command(&[
        "install-policy",
        "--state-dir",
        state.to_str().unwrap(),
        manifest.to_str().unwrap(),
    ]);
}

fn command(capability: &str, script: &str, result: &str) -> String {
    let program = if cfg!(target_os = "linux") {
        "/usr/bin/bash"
    } else {
        "/bin/bash"
    };
    format!(
        r#"
[capabilities.{capability}]
type = "command"
program = {program:?}
args = ["-c", {script:?}]
projects = ["backend"]
source_allowlist = ["papercut.upvote_count_changed"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "restricted"
timeout_seconds = 10
{result}
"#
    )
}

fn assert_no_delivery_evidence(store: &mut Store) {
    let actor = WorkActor {
        agent: "fixture".into(),
        session_id: "workflow".into(),
        model_id: None,
        config_hash: "fixture".into(),
    };
    let receipt = store
        .delivery_command(
            "backend-id",
            &actor,
            &DeliveryAction::List {
                project_id: None,
                query: DeliveryQuery::default(),
            },
        )
        .unwrap();
    assert!(matches!(receipt, DeliveryResponse::Page { items, .. } if items.is_empty()));
}
