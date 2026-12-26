// @feature execution
// @spec docs/features/execution.md
// @boundary test-execution-inputs: construct synthetic typed job payloads.
#[path = "execution_queue/cancellation.rs"]
mod cancellation;
#[path = "execution_queue/capacity.rs"]
mod capacity;
#[path = "execution_queue/delivery.rs"]
mod delivery;
#[path = "execution_queue/evidence.rs"]
mod evidence;
#[path = "execution_queue/expiry.rs"]
mod expiry;
#[path = "execution_queue/privacy.rs"]
mod privacy;
#[path = "execution_queue/replay.rs"]
mod replay;
#[path = "execution_queue/result_inputs.rs"]
mod result_inputs;
#[path = "execution_queue/run_history.rs"]
mod run_history;
#[path = "execution_queue/work_links.rs"]
mod work_links;

use chrono::{TimeDelta, Utc};
use nexus::execution::{Completion, QueueAction, QueueDeadline, QueueSubmission, RunnerOffer};
use nexus::persistence::Store;
use serde_json::json;
use uuid::Uuid;

fn connect_fixture(path: &std::path::Path) -> Store {
    #[cfg(feature = "sqlite")]
    return Store::open(&path.join("queue.db")).unwrap();
    #[cfg(feature = "postgres")]
    {
        let _ = path;
        Store::connect(&std::env::var("NEXUS_TEST_DATABASE_URL").unwrap()).unwrap()
    }
}

#[test]
fn queued_actions_survive_restart_and_advance_with_the_current_fence() {
    #[cfg(feature = "sqlite")]
    let root = tempfile::tempdir().unwrap();
    #[cfg(feature = "sqlite")]
    let connect = || Store::open(&root.path().join("queue.db")).unwrap();
    #[cfg(feature = "postgres")]
    let connect = || Store::connect(&std::env::var("NEXUS_TEST_DATABASE_URL").unwrap()).unwrap();
    let project_id = format!("execution-test-{}", Uuid::new_v4());
    exercise_queue(connect, &project_id);
}

fn exercise_queue(connect: impl Fn() -> Store, project_id: &str) {
    let mut store = connect();
    let now = Utc::now();
    let mut submission = QueueSubmission {
        project_id: project_id.into(),
        source: "alerts".into(),
        delivery_id: "event-42".into(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "dependency-update".into(),
        hook_revision: "c".repeat(64),
        deadline: QueueDeadline::Absolute(now + TimeDelta::seconds(100)),
        actions: vec![action("update"), action("tests")],
    };
    let run = store.enqueue_execution(&submission, now).unwrap();
    assert_eq!(store.enqueue_execution(&submission, now).unwrap(), run);
    submission.actions[0].inputs = json!({"package":"changed"});
    assert!(store.enqueue_execution(&submission, now).is_err());
    drop(store);

    let mut store = connect();
    let first = exercise_first_action(&mut store, project_id, run, now);
    finish_second_action(&mut store, project_id, &first, now + TimeDelta::seconds(62));
    assert_execution_receipt(&mut store, project_id, run);
}

fn assert_execution_receipt(store: &mut Store, project_id: &str, run: Uuid) {
    assert!(store.inspect_execution("unrelated", run).unwrap().is_none());
    let receipt = store.inspect_execution(project_id, run).unwrap().unwrap();
    assert_recorded_timeline(&receipt);
    let receipt = serde_json::to_value(receipt).unwrap();
    assert_eq!(receipt["id"], run.to_string());
    assert_eq!(receipt["project_id"], project_id);
    assert_eq!(receipt["hook_id"], "dependency-update");
    let actions = receipt["actions"].as_array().unwrap();
    assert_eq!(actions[0]["state"], "succeeded");
    assert_eq!(actions[1]["state"], "failed");
    assert_eq!(actions[1]["attempt"]["runner"], "fixture");
    assert!(actions[1]["attempt"]["finished_at"].is_string());
    assert!(actions[0].get("inputs").is_none());
}

fn assert_recorded_timeline(receipt: &nexus::execution::ExecutionRunReport) {
    let transitions = &receipt.transitions;
    let states: Vec<_> = transitions
        .iter()
        .map(|entry| entry.kind.as_str())
        .collect();
    assert_eq!(
        states,
        [
            "accepted",
            "queued",
            "waiting",
            "leased",
            "running",
            "succeeded",
            "queued",
            "leased",
            "running",
            "failed",
        ]
    );
    assert!(transitions
        .windows(2)
        .all(|pair| pair[0].ordinal + 1 == pair[1].ordinal));
    assert_eq!(transitions[9].job_id, Some(receipt.actions[1].id));
    assert_eq!(
        transitions[9].attempt_id,
        receipt.actions[1]
            .attempt
            .as_ref()
            .map(|attempt| attempt.id)
    );
}

fn exercise_first_action(
    store: &mut Store,
    project_id: &str,
    run: Uuid,
    now: chrono::DateTime<Utc>,
) -> nexus::execution::ExecutionLease {
    assert!(store
        .lease_execution(&offer("tests", project_id), now)
        .unwrap()
        .is_none());
    assert!(store
        .lease_execution(&offer("update", "other"), now)
        .unwrap()
        .is_none());
    let first = store
        .lease_execution(&offer("update", project_id), now)
        .unwrap()
        .unwrap();
    assert_eq!(first.run_id, run);
    assert!(store
        .lease_execution(&offer("update", project_id), now)
        .unwrap()
        .is_none());
    let mut stale = first.fence.clone();
    stale.attempt_id = Uuid::new_v4();
    assert!(store.start_execution(&stale, now).is_err());
    assert!(store
        .complete_execution(&first.fence, Completion::Succeeded, now)
        .is_err());
    store.start_execution(&first.fence, now).unwrap();
    let later = exercise_renewal(store, &first, now);
    store
        .complete_execution(&first.fence, Completion::Succeeded, later)
        .unwrap();
    store
        .complete_execution(&first.fence, Completion::Succeeded, later)
        .unwrap();
    assert!(store
        .complete_execution(&first.fence, Completion::Failed, later)
        .is_err());
    first
}

fn exercise_renewal(
    store: &mut Store,
    lease: &nexus::execution::ExecutionLease,
    now: chrono::DateTime<Utc>,
) -> chrono::DateTime<Utc> {
    let heartbeat_at = now + TimeDelta::seconds(50);
    let mut wrong_runner = lease.fence.clone();
    wrong_runner.runner = "other".into();
    assert!(store.renew_execution(&wrong_runner, heartbeat_at).is_err());
    let renewed = store.renew_execution(&lease.fence, heartbeat_at).unwrap();
    assert!(renewed > lease.expires_at);
    assert_eq!(renewed, now + TimeDelta::seconds(100));
    assert!(store
        .renew_unstarted_execution(&lease.fence, heartbeat_at)
        .is_err());
    assert!(store.renew_execution(&lease.fence, renewed).is_err());
    lease.expires_at + TimeDelta::seconds(1)
}

fn finish_second_action(
    store: &mut Store,
    project_id: &str,
    first: &nexus::execution::ExecutionLease,
    now: chrono::DateTime<Utc>,
) {
    let second = store
        .lease_execution(&offer("tests", project_id), now)
        .unwrap()
        .unwrap();
    assert_eq!(second.run_id, first.run_id);
    assert_ne!(first.fence, second.fence);
    assert!(store.renew_execution(&second.fence, now).is_err());
    assert_eq!(
        store.renew_unstarted_execution(&second.fence, now).unwrap(),
        second.expires_at
    );
    store.start_execution(&second.fence, now).unwrap();
    store
        .complete_execution(&second.fence, Completion::Failed, now)
        .unwrap();
    assert!(store
        .lease_execution(&offer("tests", project_id), now)
        .unwrap()
        .is_none());
}

fn action(capability: &str) -> QueueAction {
    QueueAction {
        project: "backend".into(),
        capability: capability.into(),
        policy_revision: "b".repeat(64),
        inputs: json!({"package":"example"}),
        result_mapping: None,
    }
}

fn offer(capability: &str, project_id: &str) -> RunnerOffer {
    RunnerOffer {
        runner: "fixture".into(),
        project_id: project_id.into(),
        project: "backend".into(),
        capability: capability.into(),
        policy_revision: "b".repeat(64),
    }
}

#[test]
#[cfg(feature = "sqlite")]
fn portable_queue_retains_occupied_work_and_rejects_a_late_completion() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source.db");
    let snapshot = root.path().join("snapshot.jsonl");
    let mut store = Store::open(&path).unwrap();
    let now = Utc::now();
    let submission = QueueSubmission {
        project_id: "backend-id".into(),
        source: "alerts".into(),
        delivery_id: "event-43".into(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "dependency-update".into(),
        hook_revision: "c".repeat(64),
        deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(10)),
        actions: vec![action("update")],
    };
    let run = store.enqueue_execution(&submission, now).unwrap();
    let offered = offer("update", "backend-id");
    let lease = store.lease_execution(&offered, now).unwrap().unwrap();
    store.start_execution(&lease.fence, now).unwrap();
    store
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();

    let mut restored = Store::open(&root.path().join("target.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    assert_eq!(restored.enqueue_execution(&submission, now).unwrap(), run);
    let later = now + TimeDelta::seconds(61);
    assert!(restored
        .complete_execution(&lease.fence, Completion::Succeeded, later)
        .is_err());
    assert!(restored.lease_execution(&offered, later).unwrap().is_none());
}
