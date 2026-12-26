// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @boundary action-result-fixture: deterministic prior output and schema-bound inputs.
use super::{action, connect_fixture, offer};
use chrono::{DateTime, Utc};
use nexus::{
    execution::{
        Completion, ExecutionEvidence, ExecutionFence, ExecutionPublication, QueueDeadline,
        QueueSubmission,
    },
    persistence::Store,
};
use serde_json::{json, Value};
use uuid::Uuid;

#[test]
fn result_bound_jobs_wait_and_validate_their_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let now = Utc::now();
    let (run, predecessor) = enqueue(&mut store, now);
    let target = offer("publish", &predecessor.project_id);
    assert!(store.lease_execution(&target, now).unwrap().is_none());

    publish(
        &mut store,
        &predecessor,
        Some(json!({"verified": true})),
        now,
    );
    let mut store = connect_fixture(directory.path());
    let lease = store.lease_execution(&target, now).unwrap().unwrap();
    let value = serde_json::to_value(&lease.assignment).unwrap();
    assert_eq!(value["inputs"], json!({"verified":true}));
    assert_eq!(lease.run_id, run);
    assert!(store.lease_execution(&target, now).unwrap().is_none());
    publish(
        &mut store,
        &predecessor,
        Some(json!({"verified": true})),
        now,
    );
    assert_eq!(
        readback(&mut store, run, &predecessor)["actions"][1]["state"],
        "leased"
    );
}

#[cfg(feature = "sqlite")]
#[test]
fn portable_snapshot_restores_a_waiting_result_binding() {
    let directory = tempfile::tempdir().unwrap();
    let mut source = connect_fixture(directory.path());
    let now = Utc::now();
    let (run, predecessor) = enqueue(&mut source, now);
    let snapshot = directory.path().join("waiting.jsonl");
    source
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();

    let mut restored = Store::open(&directory.path().join("restored.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    let follower = offer("publish", &predecessor.project_id);
    assert!(restored.lease_execution(&follower, now).unwrap().is_none());
    publish(
        &mut restored,
        &predecessor,
        Some(json!({"verified":true})),
        now,
    );
    let lease = restored.lease_execution(&follower, now).unwrap().unwrap();
    assert_eq!(lease.run_id, run);
    let assignment = serde_json::to_value(&lease.assignment).unwrap();
    assert_eq!(assignment["inputs"], json!({"verified":true}));
}

#[test]
fn unresolved_results_fail_the_target_and_cancel_following_actions() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let now = Utc::now();
    for (output, reason) in [
        (Some(json!({"verified": "true"})), "invalid_resolved_inputs"),
        (Some(json!({"unknown": true})), "missing_result_field"),
        (None, "missing_previous_result"),
    ] {
        let (run, predecessor) = enqueue(&mut store, now);
        publish(&mut store, &predecessor, output, now);
        assert_stopped(&mut store, run, &predecessor, reason, now);
    }
}

fn assert_stopped(
    store: &mut Store,
    run: Uuid,
    predecessor: &ExecutionFence,
    reason: &str,
    now: DateTime<Utc>,
) {
    let report = readback(store, run, predecessor);
    assert_eq!(report["actions"][0]["state"], "succeeded");
    assert_eq!(report["actions"][1]["state"], "failed");
    assert_eq!(report["actions"][1]["binding_failure"], reason);
    assert_eq!(report["actions"][2]["state"], "cancelled");
    for capability in ["publish", "notify"] {
        let result = store
            .lease_execution(&offer(capability, &predecessor.project_id), now)
            .unwrap();
        assert!(result.is_none());
    }
}

fn enqueue(store: &mut Store, now: DateTime<Utc>) -> (Uuid, ExecutionFence) {
    let project_id = format!("execution-result-bindings-{}", Uuid::new_v4());
    let mut bound = action("publish");
    bound.inputs = json!({});
    bound.result_mapping = Some(serde_json::from_value(json!({
        "fields": {"verified": "/verified"},
        "input_schema": r#"{"type":"object","required":["verified"],"properties":{"verified":{"type":"boolean"}},"additionalProperties":false}"#,
    })).unwrap());
    let submission = QueueSubmission {
        project_id: project_id.clone(),
        source: "fixture".into(),
        delivery_id: "fixture".into(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "result-bindings".into(),
        hook_revision: "a".repeat(64),
        deadline: QueueDeadline::After { seconds: 120 },
        actions: vec![action("produce"), bound, action("notify")],
    };
    let run = store.enqueue_execution(&submission, now).unwrap();
    let lease = store
        .lease_execution(&offer("produce", &project_id), now)
        .unwrap()
        .unwrap();
    store.start_execution(&lease.fence, now).unwrap();
    (run, lease.fence)
}

fn publish(store: &mut Store, fence: &ExecutionFence, output: Option<Value>, now: DateTime<Utc>) {
    let receipt = ExecutionPublication::Outcome {
        evidence: ExecutionEvidence {
            result: Completion::Succeeded,
            output,
            exit_code: Some(0),
            timed_out: false,
            output_truncated: false,
            result_invalid: false,
        },
    };
    store.publish_execution(fence, &receipt, now).unwrap();
}

fn readback(store: &mut Store, run: Uuid, fence: &ExecutionFence) -> Value {
    let report = store
        .inspect_execution(&fence.project_id, run)
        .unwrap()
        .unwrap();
    serde_json::to_value(report).unwrap()
}
