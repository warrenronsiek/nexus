// @feature execution
// @spec docs/features/execution.md
use super::{action, connect_fixture, offer};
use chrono::{DateTime, Utc};
use nexus::execution::{QueueDeadline, QueueSubmission};
use nexus::persistence::Store;
use uuid::Uuid;

#[test]
fn explicit_replay_checks_scope_current_routes_and_the_original_event() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let now = Utc::now();
    let mut submission = submission();
    let root = store.enqueue_execution(&submission, now).unwrap();
    let request = Uuid::new_v4();
    assert!(store
        .replay_execution(root, request, submission.clone(), now)
        .is_err());
    let original = store
        .lease_execution(&offer("validate", &submission.project_id), now)
        .unwrap()
        .unwrap();
    store
        .cancel_execution(&submission.project_id, root, now)
        .unwrap();
    submission.hook_revision = "b".repeat(64);
    assert_changed_event_and_project_are_denied(&mut store, root, request, &submission, now);

    let receipt = store
        .replay_execution(root, request, submission.clone(), now)
        .unwrap();
    assert_eq!(receipt.replay_of, root);
    assert_ne!(receipt.run_id, root);
    assert_eq!(
        store
            .replay_execution(root, request, submission.clone(), now)
            .unwrap()
            .run_id,
        receipt.run_id
    );
    let fresh = store
        .lease_execution(&offer("validate", &submission.project_id), now)
        .unwrap()
        .unwrap();
    assert_eq!(fresh.run_id, receipt.run_id);
    assert_ne!(fresh.fence.attempt_id, original.fence.attempt_id);
    assert!(store.start_execution(&original.fence, now).is_err());
    let report = store
        .inspect_execution(&submission.project_id, receipt.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(report.event.unwrap().replay_of, Some(root));
    assert_eq!(report.hook_revision, "b".repeat(64));
    #[cfg(feature = "sqlite")]
    assert_portable_receipt(
        &mut store,
        directory.path(),
        &submission.project_id,
        receipt.run_id,
        root,
    );
}

#[cfg(feature = "sqlite")]
fn assert_portable_receipt(
    store: &mut Store,
    dir: &std::path::Path,
    project: &str,
    run: Uuid,
    original: Uuid,
) {
    let snapshot = dir.join("event-receipts.jsonl");
    store
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();
    let mut restored = Store::open(&dir.join("restored.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    let report = restored.inspect_execution(project, run).unwrap().unwrap();
    let evidence = report.event.unwrap();
    assert_eq!(evidence.replay_of, Some(original));
    assert_eq!(evidence.fingerprint, "f1".repeat(32));
}

fn assert_changed_event_and_project_are_denied(
    store: &mut Store,
    root: Uuid,
    operation: Uuid,
    submission: &QueueSubmission,
    now: DateTime<Utc>,
) {
    let mut changed = submission.clone();
    changed.event_fingerprint = Some("f".repeat(64));
    assert!(store
        .replay_execution(root, operation, changed, now)
        .is_err());
    let mut changed = submission.clone();
    changed.project_id = "unrelated".into();
    assert!(store
        .replay_execution(root, operation, changed, now)
        .is_err());
    let mut changed = submission.clone();
    changed.source = "another-source".into();
    assert!(store
        .replay_execution(root, operation, changed, now)
        .is_err());
}

fn submission() -> QueueSubmission {
    QueueSubmission {
        project_id: format!("replay-fixture-{}", Uuid::new_v4()),
        source: "package-alerts".into(),
        delivery_id: "fixture-event".into(),
        event_fingerprint: Some("f1".repeat(32)),
        max_concurrent_runs: None,
        runner: None,
        hook_id: "dependency-update".into(),
        hook_revision: "a".repeat(64),
        deadline: QueueDeadline::After { seconds: 300 },
        actions: vec![action("validate")],
    }
}
