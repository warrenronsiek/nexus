// @feature execution
// @spec docs/features/execution.md
// @boundary execution-retention-fixture: uses synthetic input text only.
use super::{
    action, connect_fixture, offer, Completion, QueueDeadline, QueueSubmission, TimeDelta, Utc,
    Uuid,
};
use std::fs;

#[test]
fn terminal_actions_drop_their_inputs_from_portable_snapshots() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(folder.path());
    let project = format!("execution-privacy-{}", Uuid::new_v4());
    let now = Utc::now();
    let marker = format!("fixture-transcript-{}", Uuid::new_v4());
    let mut review = action("review");
    review.inputs = serde_json::json!({"transcript":marker});
    let run = store
        .enqueue_execution(
            &QueueSubmission {
                project_id: project.clone(),
                source: "fixture-voice".into(),
                delivery_id: Uuid::new_v4().to_string(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: None,
                hook_id: "fixture-transcript-check".into(),
                hook_revision: "c".repeat(64),
                deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(2)),
                actions: vec![review],
            },
            now,
        )
        .unwrap();
    assert!(snapshot_contains(&mut store, folder.path(), &marker));
    let lease = store
        .lease_execution(&offer("review", &project), now)
        .unwrap()
        .unwrap();
    assert_eq!(lease.run_id, run);
    store.start_execution(&lease.fence, now).unwrap();
    store
        .complete_execution(&lease.fence, Completion::Succeeded, now)
        .unwrap();
    assert!(!snapshot_contains(&mut store, folder.path(), &marker));
    let evidence = store.inspect_execution(&project, run).unwrap().unwrap();
    assert_eq!(evidence.transitions.last().unwrap().kind, "succeeded");
}

fn snapshot_contains(
    store: &mut nexus::persistence::Store,
    root: &std::path::Path,
    marker: &str,
) -> bool {
    let snapshot = root.join("snapshot.ndjson");
    store
        .write_streamed_snapshot(fs::File::create(&snapshot).unwrap())
        .unwrap();
    fs::read_to_string(snapshot).unwrap().contains(marker)
}
