// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-drain-fixture: synthetic mTLS workflow against a disposable controller.
use super::*;
use serde_json::Value;

#[test]
fn draining_blocks_new_leases_while_running_attempt_still_completes() {
    let fixture = EnrolledFixture::start();
    let mut store = fixture_store();
    let revision = "a".repeat(64);
    let first = enqueue(&mut store, &revision);
    let queued = enqueue(&mut store, &revision);
    let client = RunnerQueueClient::open(&fixture.state).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(exercise_drain(
        &client,
        &fixture.runner,
        &revision,
        first,
        queued,
    ));
}

async fn exercise_drain(
    client: &RunnerQueueClient,
    runner: &str,
    revision: &str,
    first: uuid::Uuid,
    queued: uuid::Uuid,
) {
    let lease = poll(client, revision).await;
    assert_eq!(lease.run_id, first);
    assert_inventory(runner, "recently_observed", lease.fence.attempt_id);
    client
        .request(operation(&lease, RunnerAttemptOperation::Start))
        .await
        .unwrap();
    let drain = drain_runner(runner, false);
    assert!(drain["draining_since"].is_string());
    assert_eq!(drain, drain_runner(runner, false));
    assert_inventory(runner, "draining", lease.fence.attempt_id);
    assert_draining_heartbeat(client, &lease).await;
    client
        .request(operation(
            &lease,
            RunnerAttemptOperation::Complete {
                result: Completion::Succeeded,
            },
        ))
        .await
        .unwrap();
    assert!(matches!(
        client.request(offer(revision)).await.unwrap(),
        RunnerJobReply::Draining { .. }
    ));
    assert!(drain_runner(runner, true)["draining_since"].is_null());
    assert_eq!(poll(client, revision).await.run_id, queued);
}

async fn assert_draining_heartbeat(client: &RunnerQueueClient, lease: &ExecutionLease) {
    let reply = client
        .request(operation(
            lease,
            RunnerAttemptOperation::ObserveRunnerControl,
        ))
        .await
        .unwrap();
    assert!(matches!(
        reply,
        RunnerJobReply::RunnerControl {
            draining_since: Some(_),
            ..
        }
    ));
}

fn assert_inventory(runner: &str, state: &str, attempt: uuid::Uuid) {
    let reply = run(admin().args(["runner-list", "--project-id", "allowed"]));
    let inventory: Value = serde_json::from_slice(&reply.stdout).unwrap();
    let entry = inventory["runners"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["runner_id"] == runner)
        .unwrap();
    assert_eq!(entry["state"], state);
    assert!(entry["last_contact_at"].is_string());
    assert!(entry["certificate_expires_at"].is_string());
    assert!(entry.get("fingerprint").is_none());
    assert_eq!(entry["active_attempt_id"], attempt.to_string());
    let route = &entry["advertised_routes"][0];
    assert_eq!(route["project"], "workspace");
    assert_eq!(route["capability"], "record-result");
    assert_eq!(route["policy_revision"], "a".repeat(64));
    assert!(route["observed_at"].is_string());
    let other = run(admin().args(["runner-list", "--project-id", "unrelated"]));
    let other: Value = serde_json::from_slice(&other.stdout).unwrap();
    assert_eq!(other["runners"], serde_json::json!([]));
}

fn drain_runner(runner: &str, resume: bool) -> Value {
    let mut command = admin();
    command.args(["runner-drain", runner]);
    if resume {
        command.arg("--resume");
    }
    serde_json::from_slice(&run(&mut command).stdout).unwrap()
}

fn offer(revision: &str) -> RunnerJobOperation {
    RunnerJobOperation::PollWithControl {
        offer: fixture_offer(revision),
    }
}

async fn poll(client: &RunnerQueueClient, revision: &str) -> ExecutionLease {
    let RunnerJobReply::Lease { lease: Some(lease) } =
        client.request(offer(revision)).await.unwrap()
    else {
        panic!("the fixture expected a lease");
    };
    *lease
}
