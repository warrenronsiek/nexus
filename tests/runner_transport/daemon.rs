// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature execution
// @spec docs/features/execution.md
// @boundary runner-daemon-fixture: private local credentials and policy inputs belong to a disposable test.
use super::*;
use uuid::Uuid;

#[test]
#[ignore = "requires a separately built SQLite CLI and a provisioned workspace sandbox"]
fn enrolled_daemon_resumes_and_executes_an_approved_remote_lease() {
    let fixture = EnrolledFixture::start();
    exercise_daemon(&fixture.root, &fixture.state, &fixture.runner);
}

#[test]
#[ignore = "requires a separately built SQLite CLI"]
fn enrolled_daemon_claims_without_spawning_until_local_approval() {
    let fixture = EnrolledFixture::start();
    let (machine, old_credential) = fixture.install_near_expiry();
    let policy = fixture.root.join("daemon-policy");
    let workspace = fixture.root.join("workspace");
    let revision = install_agent_route(&fixture.root, &policy, &workspace, &machine);
    let mut store = fixture_store();
    let run = enqueue(&mut store, &revision);
    let config = daemon_configuration(&fixture.root, &fixture.state, &policy);
    let _daemon = start_runner_daemon(&config);
    await_file(&policy.join("pending.json"));
    assert_ne!(
        fs::read(fixture.state.join("runner-credential.json")).unwrap(),
        old_credential
    );
    assert!(!workspace.join("recorded").exists());
    let receipt = store.inspect_execution("allowed", run).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(receipt).unwrap()["actions"][0]["state"],
        "leased"
    );
}

fn install_agent_route(root: &Path, policy: &Path, workspace: &Path, machine: &str) -> String {
    fs::create_dir(workspace).unwrap();
    fs::write(root.join("inputs.json"), r#"{"type":"object"}"#).unwrap();
    fs::write(root.join("instruction.txt"), "Fixture input review").unwrap();
    let manifest = root.join("capabilities.toml");
    fs::write(
        &manifest,
        format!(
            r#"
version = 1
[runner]
name = "fixture"
machine_id = {machine:?}
enabled = true
[projects.workspace]
project_id = "allowed"
path = {workspace:?}
[profiles.fixture]
isolation = "workspace"
[agent_adapters]
codex = "/bin/echo"
[capabilities.record-result]
type = "agent"
provider = "codex"
instruction_source = "local_template"
instruction_template = "instruction.txt"
projects = ["workspace"]
source_allowlist = ["fixture"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "fixture"
timeout_seconds = 10
"#
        ),
    )
    .unwrap();
    let output = run(Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["execution", "install-policy", "--state-dir"])
        .arg(policy)
        .arg(&manifest));
    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["revision"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
#[ignore = "requires a separately built SQLite CLI and a provisioned workspace sandbox"]
fn controller_cancels_an_enrolled_daemons_running_process() {
    let fixture = EnrolledFixture::start();
    let policy = fixture.root.join("cancellation-policy");
    let workspace = fixture.root.join("workspace");
    let script = "printf started > started; while [ \"$SECONDS\" -lt 8 ]; do :; done; printf failed > recorded";
    let revision = install_process_policy(
        &fixture.root,
        &policy,
        &workspace,
        &fixture.runner,
        FixtureProcess {
            script,
            output_policy: "",
            input_schema: None,
        },
    );
    let mut store = fixture_store();
    let run_id = enqueue(&mut store, &revision);
    let config = daemon_configuration(&fixture.root, &fixture.state, &policy);
    let _daemon = start_runner_daemon(&config);
    let pending = policy.join("pending.json");
    approve_remote_lease(&fixture.root, &policy, &await_file(&pending));
    await_file(&workspace.join("started"));
    request_remote_cancellation(run_id);
    await_condition(|| !pending.exists());
    check_cancelled(&mut store, &workspace, run_id);
}

fn request_remote_cancellation(run_id: Uuid) {
    let receipt = run(admin().args([
        "execution-cancel",
        "--project-id",
        "allowed",
        &run_id.to_string(),
    ]));
    let receipt: serde_json::Value = serde_json::from_slice(&receipt.stdout).unwrap();
    assert_eq!(receipt["run_id"], run_id.to_string());
}

fn check_cancelled(store: &mut Store, workspace: &Path, run_id: Uuid) {
    assert!(!workspace.join("recorded").exists());
    let report = store.inspect_execution("allowed", run_id).unwrap().unwrap();
    assert!(report.cancellation_requested_at.is_some());
    assert!(matches!(
        report.actions[0].state,
        nexus::execution::ExecutionState::Cancelled
    ));
}

fn exercise_daemon(root: &Path, enrollment: &Path, machine: &str) {
    let policy = root.join("daemon-policy");
    let workspace = root.join("workspace");
    let revision = install_remote_policy(root, &policy, &workspace, machine);
    let mut store = fixture_store();
    let run_id = enqueue(&mut store, &revision);
    finish_approved_work(root, enrollment, &policy, &workspace, run_id);
}

pub(super) fn finish_approved_work(
    root: &Path,
    enrollment: &Path,
    policy: &Path,
    workspace: &Path,
    run_id: Uuid,
) {
    let _daemon = restart_before_approval(root, enrollment, policy, workspace);
    await_condition(|| !policy.join("pending.json").exists());
    assert_succeeded(&mut fixture_store(), run_id);
}

pub(super) fn restart_before_approval(
    root: &Path,
    enrollment: &Path,
    policy: &Path,
    workspace: &Path,
) -> TestController {
    let config = daemon_configuration(root, enrollment, policy);
    let before = start_runner_daemon(&config);
    let pending = policy.join("pending.json");
    let lease = await_file(&pending);
    assert!(!workspace.join("recorded").exists());
    drop(before);

    let after = start_runner_daemon(&config);
    approve_remote_lease(root, policy, &lease);
    assert_eq!(
        await_file(&workspace.join("recorded")),
        b"{\"synthetic\":true}"
    );
    after
}

fn daemon_configuration(root: &Path, enrollment: &Path, policy: &Path) -> std::path::PathBuf {
    let config = root.join("daemon.toml");
    let socket = root.join("worker.sock");
    let lock = root.join("worker.lock");
    let database = root.join("worker.sqlite");
    fs::write(&config, format!(
        "[runtime]\nsocket_path = {socket:?}\nlock_path = {lock:?}\nexecution_state_dir = {policy:?}\nexecution_enrollment_dir = {enrollment:?}\n[storage]\ndatabase_path = {database:?}\n"
    )).unwrap();
    config
}

fn start_runner_daemon(config: &Path) -> TestController {
    let binary = std::env::var_os("NEXUS_TEST_SQLITE_CLI")
        .expect("build the SQLite nexus CLI and set NEXUS_TEST_SQLITE_CLI");
    TestController(
        Command::new(binary)
            .arg("--config")
            .arg(config)
            .arg("daemon")
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    )
}

fn await_file(path: &Path) -> Vec<u8> {
    await_condition(|| path.is_file());
    fs::read(path).unwrap()
}

pub(super) fn await_condition(mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !condition() {
        assert!(
            std::time::Instant::now() < deadline,
            "fixture worker did not reach the expected state"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}
