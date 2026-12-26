// @feature execution
// @spec docs/features/execution.md
// @boundary worker-fixture: construct and inspect a synthetic isolated action.
#![cfg(all(feature = "sqlite", any(target_os = "macos", target_os = "linux")))]

use chrono::{TimeDelta, Utc};
use nexus::execution::{QueueAction, QueueDeadline, QueueSubmission, RunnerOffer};
use nexus::persistence::Store;
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

#[path = "execution_worker/agents.rs"]
mod agents;
#[path = "execution_worker/gateway.rs"]
mod gateway;
#[path = "execution_worker/live.rs"]
mod live;
#[path = "execution_worker/remediation.rs"]
mod remediation;

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn exact_approval_runs_one_isolated_command_beyond_the_initial_lease() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().canonicalize().unwrap();
    let project = path.join("project");
    let state = path.join("private");
    let db = path.join("queue.db");
    let outside = path.join("outside");
    fs::create_dir(&project).unwrap();
    fs::write(&outside, "private fixture marker").unwrap();
    // Seatbelt disallows forks, so use shell builtins to outlast the initial lease.
    let delay = "while [ \"$SECONDS\" -lt 15 ]; do :; done;";
    let revision = install_probe_policy(&path, &project, &state, &outside, delay);
    let (fence, _) = queue_approved_fixture(&db, &path, &revision);

    let run = || run_lease_command(&state, &db, &fence).output().unwrap();
    assert!(!run().status.success());
    assert!(!project.join("ran").exists());
    approve_fixture(&path, &state);

    let finished = json_output(run());
    assert_eq!(finished["outcome"], "succeeded", "{finished}");
    assert_eq!(finished["stdout"], "isolated");
    assert_eq!(fs::read_to_string(project.join("ran")).unwrap(), "once");
    assert_eq!(
        fs::read_to_string(outside).unwrap(),
        "private fixture marker"
    );
    fs::remove_file(project.join("ran")).unwrap();
    assert_eq!(json_output(run())["outcome"], "succeeded");
    assert!(!project.join("ran").exists());
}

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn operator_cancellation_stops_the_isolated_command_and_remains_fenced() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().canonicalize().unwrap();
    let project = path.join("project");
    let state = path.join("private");
    let db = path.join("queue.db");
    let outside = path.join("outside");
    fs::create_dir(&project).unwrap();
    fs::write(&outside, "private fixture marker").unwrap();
    let delay = "printf started > started; while [ \"$SECONDS\" -lt 18 ]; do :; done;";
    let revision = install_probe_policy(&path, &project, &state, &outside, delay);
    let (fence, run) = queue_approved_fixture(&db, &path, &revision);
    approve_fixture(&path, &state);

    let child = run_lease_command(&state, &db, &fence)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    assert_cancelled_child(child, &project, &db, run);
}

fn run_lease_command(state: &Path, database: &Path, fence: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus"));
    command
        .args(["execution", "run-lease", "--state-dir"])
        .arg(state)
        .arg("--database")
        .arg(database)
        .arg(fence);
    command
}

fn approve_fixture(path: &Path, state: &Path) {
    let assignment = path.join("assignment.json");
    run_command(&[
        "approve",
        "--state-dir",
        state.to_str().unwrap(),
        assignment.to_str().unwrap(),
    ]);
}

fn assert_cancelled_child(
    child: std::process::Child,
    project: &Path,
    database: &Path,
    run: uuid::Uuid,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !project.join("started").exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "isolated command did not start"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let receipt = json_output(
        Command::new(env!("CARGO_BIN_EXE_nexus"))
            .args([
                "hooks",
                "cancel",
                "--project-id",
                "backend-id",
                "--database",
            ])
            .arg(database)
            .arg(run.to_string())
            .output()
            .unwrap(),
    );
    assert_eq!(receipt["run_id"], run.to_string());
    assert_eq!(
        json_output(child.wait_with_output().unwrap())["outcome"],
        "cancelled"
    );
    assert!(!project.join("ran").exists());
    let readback = Store::open(database)
        .unwrap()
        .inspect_execution("backend-id", run)
        .unwrap()
        .unwrap();
    assert!(readback.cancellation_requested_at.is_some());
    assert!(matches!(
        readback.actions[0].state,
        nexus::execution::ExecutionState::Cancelled
    ));
}

fn install_policy(path: &Path, project: &Path, state: &Path, outside: &Path) -> String {
    install_probe_policy(path, project, state, outside, "")
}

fn install_probe_policy(
    path: &Path,
    project: &Path,
    state: &Path,
    outside: &Path,
    delay: &str,
) -> String {
    install_configured_probe(
        path,
        project,
        state,
        outside,
        ProbeOptions {
            delay,
            retain_logs: false,
        },
    )
}

struct ProbeOptions<'a> {
    delay: &'a str,
    retain_logs: bool,
}

fn install_configured_probe(
    path: &Path,
    project: &Path,
    state: &Path,
    outside: &Path,
    options: ProbeOptions<'_>,
) -> String {
    let ProbeOptions { delay, retain_logs } = options;
    let manifest = path.join("policy.toml");
    fs::write(
        path.join("input.json"),
        r#"{"type":"object","additionalProperties":false}"#,
    )
    .unwrap();
    let script = format!("if IFS= read -r outside < \"$1\"; then exit 9; fi; if printf forbidden > \"$1\"; then exit 10; fi; IFS= read -r input; [ \"$input\" = '{{}}' ] || exit 11; {delay} printf once > ran; printf isolated");
    let program = if cfg!(target_os = "linux") {
        "/usr/bin/bash"
    } else {
        "/bin/bash"
    };
    let contents = format!(
        r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = {project:?}
project_id = "backend-id"
[profiles.workspace]
isolation = "workspace"
[capabilities.probe]
type = "command"
program = {program:?}
args = ["-c", {script:?}, "probe", {outside:?}]
projects = ["backend"]
source_allowlist = ["fixture", "papercut.upvote_count_changed"]
input_schema = "input.json"
approval = "required"
execution_profile = "workspace"
timeout_seconds = 25
retain_logs = {retain_logs}
"#
    );
    fs::write(&manifest, contents).unwrap();
    run_command(&[
        "install-policy",
        "--state-dir",
        state.to_str().unwrap(),
        manifest.to_str().unwrap(),
    ])["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn queue_approved_fixture(
    db: &Path,
    path: &Path,
    revision: &str,
) -> (std::path::PathBuf, uuid::Uuid) {
    queue_fixture_with_inputs(db, path, revision, json!({}))
}

fn queue_fixture_with_inputs(
    db: &Path,
    path: &Path,
    revision: &str,
    inputs: Value,
) -> (std::path::PathBuf, uuid::Uuid) {
    let mut store = Store::open(db).unwrap();
    let now = Utc::now();
    enqueue_fixture(&mut store, revision, now, inputs);
    let lease = store
        .lease_execution(
            &RunnerOffer {
                runner: "fixture".into(),
                project_id: "backend-id".into(),
                project: "backend".into(),
                capability: "probe".into(),
                policy_revision: revision.into(),
            },
            now - TimeDelta::seconds(46),
        )
        .unwrap()
        .unwrap();
    let fence = path.join("fence.json");
    fs::write(&fence, serde_json::to_vec(&lease.fence).unwrap()).unwrap();
    fs::write(
        path.join("assignment.json"),
        serde_json::to_vec(&lease.assignment).unwrap(),
    )
    .unwrap();
    (fence, lease.run_id)
}

fn enqueue_fixture(store: &mut Store, revision: &str, now: chrono::DateTime<Utc>, inputs: Value) {
    let action = QueueAction {
        project: "backend".into(),
        capability: "probe".into(),
        policy_revision: revision.into(),
        inputs,
        result_mapping: None,
    };
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: "backend-id".into(),
                source: "fixture".into(),
                delivery_id: "delivery".into(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: None,
                hook_id: "fixture".into(),
                hook_revision: "a".repeat(64),
                deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(1)),
                actions: vec![action],
            },
            now,
        )
        .unwrap();
}

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn daemon_resumes_a_pending_assignment_and_runs_only_after_approval() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().canonicalize().unwrap();
    let project = path.join("project");
    let state = path.join("private");
    let db = path.join("queue.db");
    let outside = path.join("outside");
    fs::create_dir(&project).unwrap();
    fs::write(&outside, "private fixture marker").unwrap();
    install_policy(&path, &project, &state, &outside);
    Store::open(&db).unwrap();
    let delivery = r#"{"id":"fixture-delivery"}"#;
    let first_run = json_output(trigger_local_hook(&path, &state, &db, delivery));
    let replay = json_output(trigger_local_hook(&path, &state, &db, delivery));
    assert_eq!(first_run["run_id"], replay["run_id"]);
    let changed = trigger_local_hook(
        &path,
        &state,
        &db,
        r#"{"id":"fixture-delivery","extra":42}"#,
    );
    assert!(!changed.status.success(), "accepted a conflicting delivery");
    let config = daemon_config(&path, &db, &state);

    let daemon = TestDaemon::start(&config);
    let first = wait_for(|| pending(&state).filter(|lease| lease.is_object()));
    assert!(!project.join("ran").exists());
    drop(daemon);
    let _restarted = TestDaemon::start(&config);
    let resumed = wait_for(|| pending(&state).filter(|lease| lease.is_object()));
    assert_eq!(
        first["assignment"]["attempt_id"],
        resumed["assignment"]["attempt_id"]
    );
    assert!(!project.join("ran").exists());
    approve_pending(&path, &state, &resumed["assignment"]);
    wait_for(|| {
        fs::read_to_string(project.join("ran"))
            .ok()
            .filter(|marker| marker == "once")
    });
    wait_for(|| pending(&state).filter(Value::is_null));
}

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn committed_papercut_crossing_reaches_the_daemon_approval_gate() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let project = root.join("project");
    let state = root.join("private");
    let db = root.join("queue.db");
    let outside = root.join("outside");
    fs::create_dir(&project).unwrap();
    fs::write(&outside, "private fixture marker").unwrap();
    install_policy(&root, &project, &state, &outside);
    let mut store = Store::open(&db).unwrap();
    let hook = apply_papercut_hook(&root, &state, &db);
    assert_internal_trigger_rejected(&root, &hook, &state, &db);
    raise_papercut_threshold(&mut store);

    let config = daemon_config(&root, &db, &state);
    let _daemon = TestDaemon::start(&config);
    let lease = wait_for(|| pending(&state).filter(|lease| lease.is_object()));
    assert_eq!(
        lease["assignment"]["source"],
        "papercut.upvote_count_changed"
    );
    assert!(!project.join("ran").exists());
    approve_pending(&root, &state, &lease["assignment"]);
    wait_for(|| {
        fs::read_to_string(project.join("ran"))
            .ok()
            .filter(|marker| marker == "once")
    });
    wait_for(|| pending(&state).filter(Value::is_null));
    let receipt = inspect_run(&db, lease["run_id"].as_str().unwrap());
    assert_eq!(receipt["actions"][0]["state"], "succeeded");
}

fn inspect_run(db: &Path, run: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args([
            "execution",
            "inspect",
            "--project-id",
            "backend-id",
            "--database",
        ])
        .arg(db)
        .arg(run)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn assert_internal_trigger_rejected(root: &Path, hook: &Path, state: &Path, db: &Path) {
    let sample = root.join("transition.json");
    fs::write(&sample, "{}").unwrap();
    let spoof = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["hooks", "trigger"])
        .arg(hook)
        .arg("--input")
        .arg(sample)
        .arg("--state-dir")
        .arg(state)
        .arg("--database")
        .arg(db)
        .output()
        .unwrap();
    assert!(!spoof.status.success());
}

fn raise_papercut_threshold(store: &mut Store) {
    let actor = nexus::papercuts::PapercutActor {
        agent: "fixture".into(),
        session_id: "fixture".into(),
        model_id: None,
        config_hash: "fixture".into(),
    };
    let subject = store
        .report_papercut("backend-id", "Recurring failure", "Observed", &actor)
        .unwrap();
    for _ in 0..9 {
        store
            .upvote_papercut("backend-id", &subject.papercut.id, None, &actor)
            .unwrap();
    }
}

fn apply_papercut_hook(root: &Path, state: &Path, database: &Path) -> std::path::PathBuf {
    let hook = root.join("internal.toml");
    fs::write(
        &hook,
        r#"
version = 1
id = "fixture-papercut"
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
"#,
    )
    .unwrap();
    let installed = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["hooks", "apply"])
        .arg(&hook)
        .arg("--state-dir")
        .arg(state)
        .arg("--database")
        .arg(database)
        .output()
        .unwrap();
    assert_eq!(json_output(installed)["enabled"], true);
    hook
}

fn trigger_local_hook(
    path: &Path,
    state: &Path,
    database: &Path,
    payload: &str,
) -> std::process::Output {
    let manifest = path.join("hook.toml");
    let sample = path.join("event.json");
    fs::write(
        path.join("event-schema.json"),
        r#"{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}"#,
    )
    .unwrap();
    fs::write(&sample, payload).unwrap();
    fs::write(
        &manifest,
        r#"
version = 1
id = "fixture-hook"
enabled = true
[trigger]
type = "webhook"
source = "fixture"
schema = "event-schema.json"
idempotency_key = "/id"
[[actions]]
capability = "probe"
project = "backend"
"#,
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["hooks", "trigger"])
        .arg(manifest)
        .arg("--input")
        .arg(sample)
        .arg("--state-dir")
        .arg(state)
        .arg("--database")
        .arg(database)
        .output()
        .unwrap()
}

fn pending(state: &Path) -> Option<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["execution", "pending", "--state-dir"])
        .arg(state)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "pending fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).ok()
}

fn approve_pending(path: &Path, state: &Path, assignment: &Value) {
    let selected = path.join("selected.json");
    fs::write(&selected, serde_json::to_vec(&assignment).unwrap()).unwrap();
    run_command(&[
        "approve",
        "--state-dir",
        state.to_str().unwrap(),
        selected.to_str().unwrap(),
    ]);
}

fn daemon_config(path: &Path, database: &Path, state: &Path) -> std::path::PathBuf {
    let config = path.join("nexus.toml");
    let socket = path.join("n.sock");
    let lock = path.join("n.lock");
    fs::write(
        &config,
        format!(
            r#"
[storage]
database_path = {database:?}
[runtime]
socket_path = {socket:?}
lock_path = {lock:?}
execution_state_dir = {state:?}
"#
        ),
    )
    .unwrap();
    config
}

struct TestDaemon(std::process::Child);

impl TestDaemon {
    fn start(config: &Path) -> Self {
        let process = Command::new(env!("CARGO_BIN_EXE_nexus"))
            .arg("--config")
            .arg(config)
            .arg("daemon")
            .current_dir(config.parent().unwrap())
            .env_remove("NEXUS_ENDPOINT")
            .spawn()
            .unwrap();
        Self(process)
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "daemon fixture timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

fn run_command(args: &[&str]) -> Value {
    json_output(
        Command::new(env!("CARGO_BIN_EXE_nexus"))
            .arg("execution")
            .args(args)
            .output()
            .unwrap(),
    )
}

fn json_output(output: std::process::Output) -> Value {
    assert!(
        output.status.success(),
        "worker fixture command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("worker fixture JSON")
}
