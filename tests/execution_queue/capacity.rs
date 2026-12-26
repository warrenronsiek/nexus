// @feature execution
// @spec docs/features/execution.md
use super::{action, connect_fixture, offer};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::execution::{Completion, ExecutionLease, QueueDeadline, QueueSubmission};
use nexus::persistence::Store;
use uuid::Uuid;

#[test]
fn active_hook_slots_survive_between_actions_without_blocking_other_hooks() {
    let fixture = tempfile::tempdir().unwrap();
    let connect = || connect_fixture(fixture.path());
    let mut store = connect();
    let project = format!("run-capacity-{}", Uuid::new_v4());
    let start = Utc::now();
    let first = enqueue(&mut store, &project, "hook", "first", start);
    let second = enqueue(
        &mut store,
        &project,
        "hook",
        "second",
        start + TimeDelta::seconds(1),
    );
    let unrelated = enqueue(
        &mut store,
        &project,
        "another-hook",
        "other",
        start + TimeDelta::seconds(2),
    );
    let now = start + TimeDelta::seconds(3);

    let work = offer("update", &project);
    let first_lease = store.lease_execution(&work, now).unwrap().unwrap();
    assert_eq!(first_lease.run_id, first);
    let other_lease = store.lease_execution(&work, now).unwrap().unwrap();
    assert_eq!(other_lease.run_id, unrelated);
    complete(&mut store, &first_lease, now);
    let mut store = restore_capacity_fixture(store, fixture.path());
    assert!(store.lease_execution(&work, now).unwrap().is_none());
    let follower = store
        .lease_execution(&offer("verify", &project), now)
        .unwrap()
        .unwrap();
    assert_eq!(follower.run_id, first);
    complete(&mut store, &follower, now);
    assert_eq!(
        store.lease_execution(&work, now).unwrap().unwrap().run_id,
        second
    );
}

#[test]
fn project_slots_bound_new_runs_across_distinct_hooks() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(fixture.path());
    let project = format!("project-slots-{}", Uuid::new_v4());
    let now = Utc::now();
    let work = offer("update", &project);
    let mut occupied = Vec::new();
    for index in 0..33 {
        let hook = format!("hook-{index}");
        enqueue(&mut store, &project, &hook, "same-delivery", now);
        if let Some(lease) = store.lease_execution(&work, now).unwrap() {
            occupied.push(lease.run_id);
        }
    }
    assert_eq!(occupied.len(), 32);
    assert!(store.lease_execution(&work, now).unwrap().is_none());
    let released = occupied.pop().unwrap();
    store.cancel_execution(&project, released, now).unwrap();
    occupied.push(store.lease_execution(&work, now).unwrap().unwrap().run_id);
    for run in occupied {
        store.cancel_execution(&project, run, now).unwrap();
    }
}

#[test]
fn project_backlog_reopens_when_queued_runs_pass_their_deadline() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(fixture.path());
    let project = format!("project-backlog-{}", Uuid::new_v4());
    let now = Utc::now();
    for index in 0..256 {
        enqueue(&mut store, &project, &format!("hook-{index}"), "event", now);
    }
    let pending = submission(&project, "extra-hook", "event");
    let rejection = store.enqueue_execution(&pending, now).unwrap_err();
    assert!(rejection
        .to_string()
        .contains("project execution queue is full"));
    let other = format!("{project}-other");
    enqueue(&mut store, &other, "extra-hook", "event", now);
    store
        .enqueue_execution(&pending, now + TimeDelta::seconds(180))
        .unwrap();
}

#[cfg(feature = "sqlite")]
fn restore_capacity_fixture(mut store: Store, directory: &std::path::Path) -> Store {
    let snapshot = directory.join("capacity.jsonl");
    store
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();
    let mut restored = Store::open(&directory.join("restored.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    restored
}

#[cfg(feature = "postgres")]
fn restore_capacity_fixture(store: Store, directory: &std::path::Path) -> Store {
    drop(store);
    connect_fixture(directory)
}

fn enqueue(
    store: &mut Store,
    project: &str,
    hook: &str,
    delivery: &str,
    now: DateTime<Utc>,
) -> Uuid {
    store
        .enqueue_execution(&submission(project, hook, delivery), now)
        .unwrap()
}

fn submission(project: &str, hook: &str, delivery: &str) -> QueueSubmission {
    QueueSubmission {
        project_id: project.into(),
        source: "fixture".into(),
        delivery_id: delivery.into(),
        event_fingerprint: None,
        hook_id: hook.into(),
        hook_revision: "c".repeat(64),
        deadline: QueueDeadline::After { seconds: 180 },
        actions: vec![action("update"), action("verify")],
        max_concurrent_runs: Some(1),
        runner: None,
    }
}

fn complete(store: &mut Store, lease: &ExecutionLease, now: DateTime<Utc>) {
    store.start_execution(&lease.fence, now).unwrap();
    store
        .complete_execution(&lease.fence, Completion::Succeeded, now)
        .unwrap();
}
