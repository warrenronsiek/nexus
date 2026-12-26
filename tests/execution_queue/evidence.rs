// @feature execution
// @spec docs/features/execution.md
// @boundary evidence-fixture: synthetic process output scoped to a disposable attempt.
use super::{action, connect_fixture as connect, offer};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::{
    execution::{
        Completion, ExecutionEvidence, ExecutionFence, ExecutionLogChunk, ExecutionPublication,
        ExecutionStream, QueueDeadline, QueueSubmission,
    },
    persistence::Store,
};
use uuid::Uuid;

#[test]
fn log_cursor_scope_retention_and_completion_replay_are_fenced() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connect(fixture.path());
    let now = Utc::now();
    let (run, fence) = running_fixture(&mut store, now);
    check_receipt_order(&mut store, &fence, now);
    for sequence in 1..11 {
        store
            .publish_execution(&fence, &chunk(sequence), now)
            .unwrap();
    }
    assert_pages(&mut store, &fence, now);
    complete_once(&mut store, &fence, now);
    #[cfg(feature = "sqlite")]
    assert_portable_receipt(&mut store, fixture.path(), run, &fence);
    drop(store);

    let mut store = connect(fixture.path());
    let report = store
        .inspect_execution(&fence.project_id, run)
        .unwrap()
        .unwrap();
    let receipt = report.actions[0]
        .attempt
        .as_ref()
        .unwrap()
        .evidence
        .as_ref()
        .unwrap();
    assert_eq!(receipt.output, Some(serde_json::json!({"verified":true})));
    assert_expiry(&mut store, &fence, now + TimeDelta::hours(24));
}

fn check_receipt_order(store: &mut Store, fence: &ExecutionFence, now: DateTime<Utc>) {
    let mut wrong = fence.clone();
    wrong.runner = "other".into();
    assert!(store.publish_execution(&wrong, &chunk(0), now).is_err());
    assert!(store.publish_execution(fence, &chunk(1), now).is_err());
    store.publish_execution(fence, &chunk(0), now).unwrap();
    store.publish_execution(fence, &chunk(0), now).unwrap();
    let conflicting = ExecutionPublication::Log {
        chunk: ExecutionLogChunk {
            sequence: 0,
            stream: ExecutionStream::Stderr,
            text: "conflict".into(),
        },
    };
    assert!(store.publish_execution(fence, &conflicting, now).is_err());
}

fn assert_pages(store: &mut Store, fence: &ExecutionFence, now: DateTime<Utc>) {
    let first = store
        .read_execution_logs(&fence.project_id, fence.attempt_id, None, now)
        .unwrap();
    assert_eq!(first.entries.len(), 8);
    assert_eq!(first.next_after, Some(7));
    let final_page = store
        .read_execution_logs(&fence.project_id, fence.attempt_id, first.next_after, now)
        .unwrap();
    assert_eq!(final_page.entries.len(), 3);
    assert_eq!(final_page.next_after, None);
    let unrelated = store
        .read_execution_logs("unrelated", fence.attempt_id, None, now)
        .unwrap();
    assert!(unrelated.entries.is_empty());
}

fn complete_once(store: &mut Store, fence: &ExecutionFence, now: DateTime<Utc>) {
    let mut evidence = ExecutionEvidence {
        result: Completion::Succeeded,
        output: Some(serde_json::json!({"verified":true})),
        exit_code: Some(0),
        timed_out: false,
        output_truncated: false,
        result_invalid: false,
    };
    store
        .publish_execution(
            fence,
            &ExecutionPublication::Outcome {
                evidence: evidence.clone(),
            },
            now,
        )
        .unwrap();
    store
        .publish_execution(
            fence,
            &ExecutionPublication::Outcome {
                evidence: evidence.clone(),
            },
            now,
        )
        .unwrap();
    evidence.output = Some(serde_json::json!({"verified":false}));
    assert!(store
        .publish_execution(
            fence,
            &ExecutionPublication::Outcome {
                evidence: evidence.clone()
            },
            now
        )
        .is_err());
    assert!(store.publish_execution(fence, &chunk(12), now).is_err());
    store.publish_execution(fence, &chunk(0), now).unwrap();
}

#[cfg(feature = "sqlite")]
fn assert_portable_receipt(
    store: &mut Store,
    path: &std::path::Path,
    run: Uuid,
    fence: &ExecutionFence,
) {
    let mut bytes = Vec::new();
    store.write_streamed_snapshot(&mut bytes).unwrap();
    let content = std::str::from_utf8(&bytes).unwrap();
    assert!(!content.contains("fixture output"));
    let snapshot = path.join("portable.jsonl");
    std::fs::write(&snapshot, bytes).unwrap();
    let mut restored = Store::open(&path.join("restored.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    let report = restored
        .inspect_execution(&fence.project_id, run)
        .unwrap()
        .unwrap();
    let report = serde_json::to_value(report).unwrap();
    assert_eq!(
        report["actions"][0]["attempt"]["evidence"]["output"]["verified"],
        true
    );
}

fn assert_expiry(store: &mut Store, fence: &ExecutionFence, now: DateTime<Utc>) {
    let expired = store
        .read_execution_logs(&fence.project_id, fence.attempt_id, None, now)
        .unwrap();
    assert!(expired.entries.is_empty());
    assert!(store.purge_execution_logs(now).unwrap() >= 11);
    assert_eq!(store.purge_execution_logs(now).unwrap(), 0);
    assert!(store.publish_execution(fence, &chunk(0), now).is_err());
}

fn chunk(sequence: i32) -> ExecutionPublication {
    ExecutionPublication::Log {
        chunk: ExecutionLogChunk {
            sequence,
            stream: ExecutionStream::Stderr,
            text: format!("fixture output {sequence}"),
        },
    }
}

fn running_fixture(store: &mut Store, now: DateTime<Utc>) -> (Uuid, ExecutionFence) {
    let project_id = format!("execution-evidence-{}", Uuid::new_v4());
    let request = QueueSubmission {
        project_id: project_id.clone(),
        source: "fixture".into(),
        delivery_id: "synthetic".into(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "evidence-fixture".into(),
        hook_revision: "c".repeat(64),
        deadline: QueueDeadline::After { seconds: 90 },
        actions: vec![action("update")],
    };
    let run = store.enqueue_execution(&request, now).unwrap();
    let lease = store
        .lease_execution(&offer("update", &project_id), now)
        .unwrap()
        .unwrap();
    store.start_execution(&lease.fence, now).unwrap();
    (run, lease.fence)
}
