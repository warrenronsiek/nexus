// @feature hooks
// @spec docs/features/hooks.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary signed-fixture-http: send a synthetic signed body into an enrolled runner test.
use super::*;
use uuid::Uuid;

const FIXTURE_SECRET: &str = "signed-fixture-key-not-valid-for-any-real-service";

#[test]
#[ignore = "requires a separately built SQLite CLI and a provisioned workspace sandbox"]
fn signed_webhook_completes_after_enrolled_daemon_local_approval() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let [service, enrollment, workload, webhook] = endpoints();
    let _server = start_signed_controller(&root, [&service, &enrollment, &workload, &webhook]);
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(assert_registered_webhook(&service));
    let state = root.join("machine");
    run(&mut enroll(&state, &root.join("invitation.json")));
    let receipt = deliver_event(&webhook, &root.join("original-event.json"));
    let policy = root.join("policy");
    let workspace = root.join("workspace");
    let _daemon = daemon::restart_before_approval(&root, &state, &policy, &workspace);
    check_live_output(receipt);
    approve_followup(&root, &policy, &workspace);
    check_output(receipt, &policy);
    replay_signed_run(&root, receipt, &policy, &workspace);
}

async fn assert_registered_webhook(service: &str) {
    let client = reqwest::Client::new();
    let client = &client;
    let read = move |project: &'static str| async move {
        let reply = client
            .post(format!("http://{service}/api/v1/request"))
            .bearer_auth("fixture-controller-bearer-credential")
            .header("x-nexus-project-id", project)
            .json(&serde_json::json!({
                "method": "execution_read",
                "project_id": project,
                "params": {"query": {"kind": "hook_subscriptions"}}
            }))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        reply.json::<serde_json::Value>().await.unwrap()
    };
    let registration = read("allowed").await;
    assert_eq!(registration["ok"], true, "{registration}");
    let route = &registration["webhooks"][0];
    assert_eq!(route["source"], "fixture");
    assert_eq!(route["authentication"], "github_hmac_sha256");
    assert_eq!(route["endpoint_path"], "/v1/hooks/fixture");
    assert_eq!(route["enabled"], true);
    assert!(!route.to_string().contains(FIXTURE_SECRET));
    assert_eq!(read("unrelated").await["webhooks"], serde_json::json!([]));
}

fn replay_signed_run(root: &Path, original: Uuid, policy: &Path, workspace: &Path) {
    fs::rename(
        workspace.join("applied"),
        workspace.join("original-applied"),
    )
    .unwrap();
    let operation = Uuid::new_v4();
    let replay = || {
        super::run(
            admin()
                .args([
                    "execution-replay",
                    "--project-id",
                    "allowed",
                    "--operation-id",
                    &operation.to_string(),
                    &original.to_string(),
                ])
                .arg("--source-dir")
                .arg(root)
                .arg("--input")
                .arg(root.join("original-event.json")),
        )
    };
    let response: serde_json::Value = serde_json::from_slice(&replay().stdout).unwrap();
    assert_eq!(
        response,
        serde_json::from_slice::<serde_json::Value>(&replay().stdout).unwrap()
    );
    assert_eq!(response["replay_of"], original.to_string());
    let new_run: Uuid = response["run_id"].as_str().unwrap().parse().unwrap();
    assert_ne!(new_run, original);
    let pending = policy.join("pending.json");
    let mut bytes = None;
    daemon::await_condition(|| {
        bytes = fs::read(&pending).ok();
        bytes.is_some()
    });
    let readback = fixture_store()
        .inspect_execution("allowed", new_run)
        .unwrap()
        .unwrap();
    assert!(matches!(
        readback.actions[0].state,
        nexus::execution::ExecutionState::Leased
    ));
    assert_eq!(readback.event.unwrap().replay_of, Some(original));
    assert!(readback.actions[0]
        .attempt
        .as_ref()
        .unwrap()
        .started_at
        .is_none());
    approve_remote_lease(root, policy, &bytes.unwrap());
    approve_followup(root, policy, workspace);
    check_output(new_run, policy);
}

fn start_signed_controller(root: &Path, addresses: [&str; 4]) -> TestController {
    let [service, enrollment, workload, webhook] = addresses;
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
    write_controller_keys(root);
    let runner = invite_machine(root, &root.join("invitation.json"), enrollment, workload);
    let policy = root.join("policy");
    install_evidence_policy(root, &policy, &runner);
    signed_event(root, &policy);
    let mut command = TestController::command(root, service, enrollment, workload);
    command
        .args(["--webhook-listen", webhook, "--webhook-sources-dir"])
        .arg(root);
    let server = TestController::spawn(command);
    wait_for_controller(service);
    server
}

fn install_evidence_policy(root: &Path, policy: &Path, runner: &str) {
    fs::write(root.join("result.json"), r#"{"type":"object","required":["verified"],"properties":{"verified":{"type":"boolean"}},"additionalProperties":false}"#).unwrap();
    let script = r#"IFS= read -r job; if [ "$job" = '{"verified":true}' ]; then printf %s "$job" > applied; else printf %s "$job" > recorded; printf %s log-fixture; while [ "$SECONDS" -lt 5 ]; do :; done; fi; printf %s '{"verified":true}' > "$NEXUS_RESULT_FILE""#;
    install_process_policy(
        root,
        policy,
        &root.join("workspace"),
        runner,
        FixtureProcess {
            script,
            output_policy: "retain_logs = true\nresult_schema = \"result.json\"",
            input_schema: Some(
                r#"{"type":"object","oneOf":[{"required":["synthetic"],"properties":{"synthetic":{"type":"boolean"}},"additionalProperties":false},{"required":["verified"],"properties":{"verified":{"type":"boolean"}},"additionalProperties":false}]}"#,
            ),
        },
    );
}

fn check_live_output(run: Uuid) {
    let mut store = fixture_store();
    daemon::await_condition(|| {
        let report = store.inspect_execution("allowed", run).unwrap().unwrap();
        let producer = &report.actions[0];
        assert!(matches!(
            producer.state,
            nexus::execution::ExecutionState::Running
        ));
        let attempt = producer.attempt.as_ref().unwrap();
        let logs = store
            .read_execution_logs("allowed", attempt.id, None, Utc::now())
            .unwrap();
        logs.entries
            .first()
            .is_some_and(|entry| entry.chunk.text == "log-fixture")
    });
}

fn approve_followup(root: &Path, policy: &Path, workspace: &Path) {
    let pending = policy.join("pending.json");
    let mut resolved = None;
    daemon::await_condition(|| {
        resolved = fs::read(&pending).ok().filter(|bytes| {
            let lease = serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
            lease["assignment"]["inputs"]["verified"] == true
        });
        resolved.is_some()
    });
    assert!(!workspace.join("applied").exists());
    approve_remote_lease(root, policy, &resolved.unwrap());
    daemon::await_condition(|| !pending.exists());
    assert_eq!(
        fs::read_to_string(workspace.join("applied")).unwrap(),
        r#"{"verified":true}"#
    );
}

fn check_output(run: Uuid, policy: &Path) {
    let reply = super::run(admin().args([
        "execution-inspect",
        "--project-id",
        "allowed",
        &run.to_string(),
    ]));
    let readback: serde_json::Value = serde_json::from_slice(&reply.stdout).unwrap();
    assert_eq!(readback["actions"][1]["state"], "succeeded");
    let attempt = &readback["actions"][0]["attempt"];
    assert_eq!(attempt["evidence"]["output"]["verified"], true);
    let id = attempt["id"].as_str().unwrap();
    let reply = super::run(admin().args(["execution-logs", "--project-id", "allowed", id]));
    let logs: serde_json::Value = serde_json::from_slice(&reply.stdout).unwrap();
    assert_eq!(logs["entries"][0]["text"], "log-fixture");
    assert_eq!(logs["entries"].as_array().unwrap().len(), 1);
    let journal = fs::read_to_string(policy.join(format!("attempt-{id}.json"))).unwrap();
    assert!(!journal.contains("log-fixture"));
    assert!(journal.contains("verified"));
}

fn signed_event(root: &Path, policy: &Path) {
    fs::write(root.join("event.json"), r#"{"type":"object","required":["event_id","synthetic"],"properties":{"event_id":{"type":"string","maxLength":64},"synthetic":{"type":"boolean"}},"additionalProperties":false}"#).unwrap();
    fs::write(
        root.join("hook.toml"),
        r#"
version = 1
id = "record-result"
enabled = true
[trigger]
type = "webhook"
source = "fixture"
schema = "event.json"
idempotency_key = "/event_id"
[[actions]]
capability = "record-result"
project = "workspace"
[actions.inputs]
synthetic = { event = "/synthetic" }
[[actions]]
capability = "record-result"
project = "workspace"
[actions.inputs]
verified = { previous = "/verified" }
"#,
    )
    .unwrap();
    let sources = root.join("sources.toml");
    fs::write(
        &sources,
        format!(
            r#"
[sources.fixture]
manifest = {:?}
policy_dir = {policy:?}
[sources.fixture.signature]
type = "github"
secret = "{FIXTURE_SECRET}"
"#,
            root.join("hook.toml")
        ),
    )
    .unwrap();
    fs::set_permissions(sources, fs::Permissions::from_mode(0o600)).unwrap();
}

fn deliver_event(listener: &str, original: &Path) -> Uuid {
    use ring::hmac;
    let event_id = Uuid::new_v4();
    let body = format!(r#"{{"event_id":"{event_id}","synthetic":true}}"#);
    fs::write(original, &body).unwrap();
    let key = hmac::Key::new(hmac::HMAC_SHA256, FIXTURE_SECRET.as_bytes());
    let tag = hmac::sign(&key, body.as_bytes());
    let tag: String = tag
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let client = reqwest::Client::new();
        let receipt = client
            .post(format!("http://{listener}/v1/hooks/fixture"))
            .header("x-hub-signature-256", format!("sha256={tag}"))
            .body(body)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let receipt: serde_json::Value = receipt.json().await.unwrap();
        receipt["run_id"].as_str().unwrap().parse().unwrap()
    })
}
