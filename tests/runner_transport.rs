// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-process-fixture: synthetic server keys and machine credentials use disposable state.
#![cfg(feature = "postgres")]

#[path = "runner_transport/selectors.rs"]
mod selectors;

use chrono::{TimeDelta, Utc};
use nexus::{
    execution::{Completion, ExecutionLease, QueueAction, QueueDeadline, QueueSubmission},
    persistence::Store,
    runner_identity::{
        RunnerAttemptOperation, RunnerJobOperation, RunnerJobReply, RunnerQueueClient,
        RunnerQueueOffer,
    },
};
use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair, KeyUsagePurpose};
use std::{
    fs,
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, Output, Stdio},
    time::Duration,
};

#[test]
fn process_enrollment_requires_private_invitation_and_authenticates_workload() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    write_controller_keys(&root);
    let [service, enrollment, workload] = endpoints();
    let _server = TestController::start(&root, &service, &enrollment, &workload);
    wait_for_controller(&service);

    let invite = root.join("invite.json");
    let runner = invite_machine(&root, &invite, &enrollment, &workload);
    reject_wrong_controller(&root, &invite);
    let state = root.join("machine");
    run(&mut enroll(&state, &invite));
    assert_eq!(
        state
            .join("runner-credential.json")
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert!(probe(&state, "allowed").status.success());
    assert!(!probe(&state, "forbidden").status.success());
    recover_renewal_reply(&state);
    assert!(!enroll(&root.join("replay"), &invite)
        .output()
        .unwrap()
        .status
        .success());
    reject_bearer_workload(&root, &workload);
    let second_invite = root.join("second-invite.json");
    invite_machine(&root, &second_invite, &enrollment, &workload);
    let second = root.join("second-machine");
    run(&mut enroll(&second, &second_invite));
    verify_queue_authority(&state, &second);
    run(admin().args(["runner-revoke", &runner]));
    assert!(!probe(&state, "allowed").status.success());
}

fn recover_renewal_reply(state: &Path) {
    let credential = state.join("runner-credential.json");
    let old = fs::read(&credential).unwrap();
    run(nexus().args(["runner", "renew", "--state-dir"]).arg(state));
    let replacement = fs::read(&credential).unwrap();
    assert_ne!(old, replacement);
    fs::write(&credential, old).unwrap();
    assert!(!probe(state, "allowed").status.success());
    run(nexus().args(["runner", "renew", "--state-dir"]).arg(state));
    assert_eq!(fs::read(&credential).unwrap(), replacement);
    assert!(probe(state, "allowed").status.success());
}

fn nexus() -> Command {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
}

fn verify_queue_authority(state: &Path, second: &Path) {
    let mut store = fixture_store();
    let revision = "a".repeat(64);
    let run = enqueue(&mut store, &revision);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let client = RunnerQueueClient::open(state).unwrap();
        let outsider = RunnerQueueClient::open(second).unwrap();
        let lease = claim_fixture_job(&client, revision).await;
        assert_eq!(lease.run_id, run);
        let stolen = operation(&lease, RunnerAttemptOperation::Start);
        assert!(outsider.request(stolen).await.is_err());
        complete_fixture_job(&client, &lease).await;
    });
    assert_succeeded(&mut store, run);
}

fn fixture_offer(revision: &str) -> RunnerQueueOffer {
    RunnerQueueOffer {
        project_id: "allowed".into(),
        project: "workspace".into(),
        capability: "record-result".into(),
        policy_revision: revision.into(),
    }
}

async fn claim_fixture_job(client: &RunnerQueueClient, revision: String) -> ExecutionLease {
    let request = || RunnerJobOperation::Poll {
        offer: fixture_offer(&revision),
    };
    let RunnerJobReply::Lease { lease: Some(lease) } = client.request(request()).await.unwrap()
    else {
        panic!("scoped job was not leased")
    };
    assert!(matches!(
        client.request(request()).await.unwrap(),
        RunnerJobReply::Lease { lease: None }
    ));
    let renewal = client
        .request(operation(&lease, RunnerAttemptOperation::PendingHeartbeat))
        .await
        .unwrap();
    assert!(matches!(renewal, RunnerJobReply::Expiry { .. }));
    *lease
}

async fn complete_fixture_job(client: &RunnerQueueClient, lease: &ExecutionLease) {
    assert!(client
        .request(operation(lease, RunnerAttemptOperation::RunningHeartbeat))
        .await
        .is_err());
    assert!(matches!(
        client
            .request(operation(lease, RunnerAttemptOperation::Accept))
            .await
            .unwrap(),
        RunnerJobReply::Lease { lease: Some(_) }
    ));
    client
        .request(operation(lease, RunnerAttemptOperation::Start))
        .await
        .unwrap();
    client
        .request(operation(lease, RunnerAttemptOperation::RunningHeartbeat))
        .await
        .unwrap();
    for _ in 0..2 {
        client
            .request(operation(
                lease,
                RunnerAttemptOperation::Complete {
                    result: Completion::Succeeded,
                },
            ))
            .await
            .unwrap();
    }
    assert!(client
        .request(operation(
            lease,
            RunnerAttemptOperation::Complete {
                result: Completion::Failed
            }
        ))
        .await
        .is_err());
}

fn operation(lease: &ExecutionLease, action: RunnerAttemptOperation) -> RunnerJobOperation {
    RunnerJobOperation::Attempt {
        claim: (&lease.fence).into(),
        action,
    }
}

fn fixture_store() -> Store {
    Store::connect(&std::env::var("NEXUS_TEST_DATABASE_URL").unwrap()).unwrap()
}

fn enqueue(store: &mut Store, revision: &str) -> uuid::Uuid {
    let now = Utc::now();
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: "allowed".into(),
                source: "fixture".into(),
                delivery_id: uuid::Uuid::new_v4().to_string(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: None,
                hook_id: "job-transport".into(),
                hook_revision: "b".repeat(64),
                deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(2)),
                actions: vec![QueueAction {
                    project: "workspace".into(),
                    capability: "record-result".into(),
                    policy_revision: revision.into(),
                    inputs: serde_json::json!({"synthetic":true}),
                    result_mapping: None,
                }],
            },
            now,
        )
        .unwrap()
}

fn assert_succeeded(store: &mut Store, run: uuid::Uuid) {
    let record = store.inspect_execution("allowed", run).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(record).unwrap()["actions"][0]["state"],
        "succeeded"
    );
}

fn invite_machine(root: &Path, invite: &Path, enrollment: &str, workload: &str) -> String {
    let receipt = run(admin()
        .args([
            "runner-invite",
            "--name",
            "fixture-machine",
            "--group",
            "fixtures",
            "--project-id",
            "allowed",
            "--enrollment-url",
            &https(enrollment),
            "--workload-url",
            &https(workload),
            "--server-ca",
        ])
        .arg(root.join("server.pem"))
        .arg("--runner-ca")
        .arg(root.join("runner-ca.pem"))
        .arg("--output")
        .arg(&invite));
    assert_eq!(
        invite.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!String::from_utf8_lossy(&receipt.stdout).contains("token"));
    let receipt: serde_json::Value = serde_json::from_slice(&receipt.stdout).unwrap();
    receipt["runner_id"].as_str().unwrap().into()
}

fn admin() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus-server"));
    command.env(
        "NEXUS_DATABASE_URL",
        std::env::var("NEXUS_TEST_DATABASE_URL").unwrap(),
    );
    command
}

fn reject_wrong_controller(root: &Path, invite: &Path) {
    let mut contents: serde_json::Value =
        serde_json::from_slice(&fs::read(invite).unwrap()).unwrap();
    contents["controller"]["server_ca"] = fs::read_to_string(root.join("runner-ca.pem"))
        .unwrap()
        .into();
    let wrong = root.join("wrong-server-ca.json");
    fs::write(&wrong, serde_json::to_vec(&contents).unwrap()).unwrap();
    fs::set_permissions(&wrong, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!enroll(&root.join("wrong-ca"), &wrong)
        .output()
        .unwrap()
        .status
        .success());
}

fn reject_bearer_workload(root: &Path, address: &str) {
    let root_ca =
        reqwest::Certificate::from_pem(&fs::read(root.join("server.pem")).unwrap()).unwrap();
    let client = reqwest::Client::builder()
        .tls_built_in_root_certs(false)
        .add_root_certificate(root_ca)
        .build()
        .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let reply = runtime.block_on(
        client
            .post(format!("{}/runner/v1/check", https(address)))
            .bearer_auth("fixture-controller-bearer-credential")
            .json(&serde_json::json!({"version": 1, "project_id": "allowed"}))
            .send(),
    );
    assert!(
        reply.is_err(),
        "bearer request completed the workload handshake"
    );
}
fn enroll(state: &Path, invite: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus"));
    command
        .args(["runner", "enroll", "--state-dir"])
        .arg(state)
        .arg("--invitation-file")
        .arg(invite);
    command
}

fn probe(state: &Path, project: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["runner", "check-connection", "--state-dir"])
        .arg(state)
        .args(["--project-id", project])
        .output()
        .unwrap()
}

fn run(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

struct TestController(Child);
impl TestController {
    fn start(root: &Path, service: &str, enrollment: &str, workload: &str) -> Self {
        Self::spawn(Self::command(root, service, enrollment, workload))
    }

    fn spawn(mut command: Command) -> Self {
        Self(command.spawn().unwrap())
    }

    fn command(root: &Path, service: &str, enrollment: &str, workload: &str) -> Command {
        fs::write(root.join("fixture.toml"), "").unwrap();
        let mut command = admin();
        command
            .args([
                "--listen",
                service,
                "--runner-enrollment-listen",
                enrollment,
                "--runner-workload-listen",
                workload,
                "--runner-tls-dir",
            ])
            .arg(root)
            .arg("--config")
            .arg(root.join("fixture.toml"))
            .arg("--web-credentials-file")
            .arg(root.join("fixture-browser.json"))
            .env("NEXUS_SECRET", "fixture-controller-bearer-credential")
            .env_remove("NEXUS_HEALTH_READY_FILE")
            .env_remove("NEXUS_IMPORT_SQLITE_IF_PRESENT")
            .env_remove("NEXUS_SECRET_FILE")
            .env_remove("NEXUS_TRACE_CREDENTIALS_FILE")
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        command
    }
}

impl Drop for TestController {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn endpoints<const N: usize>() -> [String; N] {
    let sockets: [TcpListener; N] =
        std::array::from_fn(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    sockets.map(|socket| socket.local_addr().unwrap().to_string())
}

fn https(address: &str) -> String {
    format!(
        "https://localhost:{}",
        address.split(':').next_back().unwrap()
    )
}

fn wait_for_controller(address: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let address = address.parse().unwrap();
    while std::net::TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "fixture controller never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn write_controller_keys(root: &Path) {
    let server = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    fs::write(root.join("server.pem"), server.cert.pem()).unwrap();
    write_key(root, "server-key.pem", &server.signing_key);
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    fs::write(
        root.join("runner-ca.pem"),
        params.self_signed(&key).unwrap().pem(),
    )
    .unwrap();
    write_key(root, "runner-ca-key.pem", &key);
}

fn write_key(root: &Path, filename: &str, key: &KeyPair) {
    let path = root.join(filename);
    fs::write(&path, key.serialize_pem()).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn enrolled_cli_executes_a_remote_job_after_exact_local_approval() {
    let fixture = EnrolledFixture::start();
    complete_remote_command(&fixture.root, &fixture.state, &fixture.runner);
}

struct EnrolledFixture {
    _server: TestController,
    _directory: tempfile::TempDir,
    root: std::path::PathBuf,
    state: std::path::PathBuf,
    runner: String,
}

impl EnrolledFixture {
    fn start() -> Self {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        write_controller_keys(&root);
        let [service, enrollment, workload] = endpoints();
        let server = TestController::start(&root, &service, &enrollment, &workload);
        wait_for_controller(&service);
        let state = root.join("remote-state");
        let invitation = root.join("invitation.json");
        let runner = invite_machine(&root, &invitation, &enrollment, &workload);
        run(&mut enroll(&state, &invitation));
        Self {
            _server: server,
            _directory: fixture,
            root,
            state,
            runner,
        }
    }

    fn install_near_expiry(&self) -> (String, Vec<u8>) {
        let now = Utc::now() - TimeDelta::hours(21);
        let mut store = fixture_store();
        let scope = nexus::runner_identity::RunnerScope {
            name: "expiring-fixture".into(),
            group: "fixtures".into(),
            projects: vec!["allowed".into()],
        };
        let invite = store
            .invite_runner(&scope, now + TimeDelta::minutes(1), now)
            .unwrap();
        let credential = store
            .enroll_runner(
                &fixture_authority(&self.root),
                invite.token(),
                &prepared_csr(&self.state),
                now,
            )
            .unwrap();
        let path = self.state.join("runner-credential.json");
        let mut local =
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        let id = credential.runner_id.to_string();
        local["credential"] = serde_json::to_value(credential).unwrap();
        let encoded = serde_json::to_vec(&local).unwrap();
        fs::write(path, &encoded).unwrap();
        (id, encoded)
    }
}

fn fixture_authority(root: &Path) -> nexus::runner_identity::RunnerAuthority {
    nexus::runner_identity::RunnerAuthority::from_pem(
        &fs::read_to_string(root.join("runner-ca.pem")).unwrap(),
        &fs::read_to_string(root.join("runner-ca-key.pem")).unwrap(),
    )
    .unwrap()
}

fn prepared_csr(state: &Path) -> String {
    let reply = run(nexus()
        .args(["runner", "prepare-enrollment", "--state-dir"])
        .arg(state));
    serde_json::from_slice::<serde_json::Value>(&reply.stdout).unwrap()["csr"]
        .as_str()
        .unwrap()
        .into()
}

fn complete_remote_command(root: &Path, state: &Path, machine: &str) {
    let policy = root.join("policy-state");
    let workspace = root.join("workspace");
    let revision = install_remote_policy(root, &policy, &workspace, machine);
    let mut store = fixture_store();
    let run_id = enqueue(&mut store, &revision);
    let output = run(runner_command("poll", state, &policy).args([
        "--project",
        "workspace",
        "--capability",
        "record-result",
    ]));
    assert!(!runner_command("run-pending", state, &policy)
        .output()
        .unwrap()
        .status
        .success());
    approve_remote_lease(root, &policy, &output.stdout);
    run(&mut runner_command("run-pending", state, &policy));
    let record = workspace.join("recorded");
    assert_eq!(fs::read_to_string(&record).unwrap(), "{\"synthetic\":true}");
    assert_succeeded(&mut store, run_id);
    fs::remove_file(&record).unwrap();
    assert!(!runner_command("run-pending", state, &policy)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!record.exists());
}

fn runner_command(operation: &str, state: &Path, policy: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexus"));
    command
        .args(["runner", operation, "--state-dir"])
        .arg(state)
        .arg("--policy-dir")
        .arg(policy);
    command
}

fn approve_remote_lease(root: &Path, policy: &Path, bytes: &[u8]) {
    let lease: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let path = root.join("assignment.json");
    fs::write(&path, serde_json::to_vec(&lease["assignment"]).unwrap()).unwrap();
    run(Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["execution", "approve", "--state-dir"])
        .arg(policy)
        .arg(path));
}

fn install_remote_policy(root: &Path, policy: &Path, workspace: &Path, machine: &str) -> String {
    install_process_policy(
        root,
        policy,
        workspace,
        machine,
        FixtureProcess {
            script: "IFS= read -r job; printf %s \"$job\" > recorded",
            output_policy: "",
            input_schema: None,
        },
    )
}

struct FixtureProcess<'a> {
    script: &'a str,
    output_policy: &'a str,
    input_schema: Option<&'a str>,
}

fn install_process_policy(
    root: &Path,
    policy: &Path,
    workspace: &Path,
    machine: &str,
    process: FixtureProcess<'_>,
) -> String {
    let FixtureProcess {
        script: program_script,
        output_policy,
        input_schema,
    } = process;
    fs::create_dir(workspace).unwrap();
    fs::write(root.join("inputs.json"), input_schema.unwrap_or(r#"{"type":"object","required":["synthetic"],"additionalProperties":false,"properties":{"synthetic":{"type":"boolean"}}}"#)).unwrap();
    let bash = if cfg!(target_os = "linux") {
        "/usr/bin/bash"
    } else {
        "/bin/bash"
    };
    let program = Path::new(bash).canonicalize().unwrap();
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
[capabilities.record-result]
type = "command"
program = {program:?}
args = ["-c", {program_script:?}]
projects = ["workspace"]
source_allowlist = ["fixture"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "fixture"
timeout_seconds = 10
{output_policy}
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

#[path = "runner_transport/daemon.rs"]
mod daemon;
#[path = "runner_transport/webhook.rs"]
mod webhook;

#[path = "runner_transport/drain.rs"]
mod drain;
