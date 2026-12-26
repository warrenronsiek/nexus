// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
use super::{actor, connector, prepare, report, vote, PolicyFixture, CONSUMER_FIXTURE};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::{
    execution::{QueueAction, QueueDeadline, QueueSubmission},
    persistence::Store,
};
use uuid::Uuid;

#[test]
fn a_full_hook_queue_preserves_committed_crossing_without_delaying_another_project() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let connect = connector(fixture.path());
    let blocked = format!("hook-pressure-{}", Uuid::new_v4());
    let free = format!("{blocked}-free");
    let blocked_policy = prepare(fixture.path(), &blocked);
    let free_files = tempfile::tempdir().unwrap();
    let free_policy = prepare(free_files.path(), &free);
    let mut store = connect();
    add_crossing(&mut store, &blocked, &blocked_policy);
    add_crossing(&mut store, &free, &free_policy);

    let now = Utc::now();
    let held = fill_hook(&mut store, &blocked, now);
    assert_eq!(store.consume_papercut_hook_batch(now).unwrap(), 0);
    assert_eq!(store.consume_papercut_hook_batch(now).unwrap(), 1);
    store.cancel_execution(&blocked, held, now).unwrap();
    drop(store);

    let retry_at = now + TimeDelta::seconds(5);
    let mut store = connect();
    assert_eq!(store.consume_papercut_hook_batch(now).unwrap(), 0);
    assert_eq!(store.consume_papercut_hook_batch(retry_at).unwrap(), 1);
    assert_eq!(store.consume_papercut_hook_batch(retry_at).unwrap(), 0);
}

fn add_crossing(store: &mut Store, project: &str, policy: &PolicyFixture) {
    let actor = actor();
    let subject = report(store, project, &actor, "Repeated");
    vote(store, project, &subject, &actor, 8);
    store.install_papercut_hook(&policy.hook).unwrap();
    vote(store, project, &subject, &actor, 1);
}

fn fill_hook(store: &mut Store, project: &str, now: DateTime<Utc>) -> Uuid {
    let mut request = QueueSubmission {
        project_id: project.into(),
        source: "fixture".into(),
        delivery_id: "held-0".into(),
        event_fingerprint: None,
        hook_id: "friction".into(),
        hook_revision: "a".repeat(64),
        deadline: QueueDeadline::After { seconds: 120 },
        actions: vec![QueueAction {
            project: "backend".into(),
            capability: "held".into(),
            policy_revision: "b".repeat(64),
            inputs: serde_json::json!({}),
            result_mapping: None,
        }],
        max_concurrent_runs: Some(1),
        runner: None,
    };
    let first = store.enqueue_execution(&request, now).unwrap();
    for index in 1..64 {
        request.delivery_id = format!("held-{index}");
        store.enqueue_execution(&request, now).unwrap();
    }
    request.delivery_id = "held-0".into();
    assert_eq!(store.enqueue_execution(&request, now).unwrap(), first);
    request.delivery_id = "overflow".into();
    assert!(store
        .enqueue_execution(&request, now)
        .unwrap_err()
        .to_string()
        .contains("hook execution queue is full"));
    first
}
