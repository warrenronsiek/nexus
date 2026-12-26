// @feature execution
// @spec docs/features/execution.md
use super::{action, connect_fixture, offer};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::execution::{Completion, QueueDeadline, QueueSubmission};
use nexus::persistence::Store;
use uuid::Uuid;

#[test]
fn idle_queue_reconciliation_expires_claims_and_offline_work_without_rerunning() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(fixture.path());
    let project = format!("expiry-{}", Uuid::new_v4());
    let now = "2024-01-01T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let offline = enqueue(&mut store, &project, "offline", now, 40);
    let running = enqueue(&mut store, &project, "in-progress", now, 120);
    let awaiting = enqueue(&mut store, &project, "approval", now, 120);
    let future = enqueue(&mut store, &project, "later", now, 180);
    let started = store
        .lease_execution(&offer("in-progress", &project), now)
        .unwrap()
        .unwrap();
    let leased = store
        .lease_execution(&offer("approval", &project), now)
        .unwrap()
        .unwrap();
    store.start_execution(&started.fence, now).unwrap();

    let later = now + TimeDelta::seconds(60);
    assert_eq!(store.reconcile_execution_expiry(later).unwrap(), 4);
    assert_eq!(store.reconcile_execution_expiry(later).unwrap(), 0);
    assert_eq!(
        states(&mut store, &project, offline),
        ["expired", "expired"]
    );
    assert_eq!(
        states(&mut store, &project, running),
        ["interrupted", "cancelled"]
    );
    assert_eq!(
        states(&mut store, &project, awaiting),
        ["interrupted", "cancelled"]
    );
    assert_eq!(states(&mut store, &project, future), ["queued", "waiting"]);
    assert!(store
        .complete_execution(&started.fence, Completion::Succeeded, later)
        .is_err());
    assert!(store.start_execution(&leased.fence, later).is_err());
}

fn enqueue(
    store: &mut Store,
    project: &str,
    capability: &str,
    now: DateTime<Utc>,
    seconds: u32,
) -> Uuid {
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: project.into(),
                source: "fixture".into(),
                delivery_id: capability.into(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: None,
                hook_id: "dependency-update".into(),
                hook_revision: "c".repeat(64),
                deadline: QueueDeadline::After { seconds },
                actions: vec![action(capability), action("follower")],
            },
            now,
        )
        .unwrap()
}

fn states(store: &mut Store, project: &str, run: Uuid) -> Vec<String> {
    store
        .inspect_execution(project, run)
        .unwrap()
        .unwrap()
        .actions
        .into_iter()
        .map(|action| {
            serde_json::to_value(action.state)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}
