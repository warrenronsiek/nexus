// @feature execution
// @spec docs/features/execution.md
use super::{action, connect_fixture, offer};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::execution::{ExecutionRunFilter, ExecutionState, QueueDeadline, QueueSubmission};
use nexus::persistence::Store;
use uuid::Uuid;

#[test]
fn run_history_pages_same_timestamp_and_applies_filters_before_the_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let project = format!("run-history-{}", Uuid::new_v4());
    let now = "2026-12-25T12:30:00Z".parse::<DateTime<Utc>>().unwrap();
    let mut submission = fixture(&project);
    let expected_ids = seed_same_timestamp(&mut store, &mut submission, now);
    let filter = ExecutionRunFilter {
        hook: Some(submission.hook_id.clone()),
        source: Some(submission.source.clone()),
        from: Some(now),
        until: Some(now + TimeDelta::seconds(1)),
        ..ExecutionRunFilter::default()
    };
    submission.source = "other-source".into();
    store.enqueue_execution(&submission, now).unwrap();
    submission.source = "history-source".into();
    submission.hook_id = "other-hook".into();
    store.enqueue_execution(&submission, now).unwrap();
    submission.project_id = format!("another-{}", Uuid::new_v4());
    submission.hook_id = "history-hook".into();
    store.enqueue_execution(&submission, now).unwrap();

    assert_pages(&mut store, &project, filter, expected_ids);
    let lease = store
        .lease_execution(&offer("history", &project), now)
        .unwrap()
        .unwrap();
    assert_running_filter(&mut store, &project, now, lease.run_id, &lease.fence);
}

fn fixture(project: &str) -> QueueSubmission {
    QueueSubmission {
        project_id: project.into(),
        source: "history-source".into(),
        delivery_id: String::new(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "history-hook".into(),
        hook_revision: "c".repeat(64),
        deadline: QueueDeadline::After { seconds: 600 },
        actions: vec![action("history")],
    }
}

fn seed_same_timestamp(
    store: &mut Store,
    submission: &mut QueueSubmission,
    now: DateTime<Utc>,
) -> Vec<Uuid> {
    let mut ids = (0..22)
        .map(|index| {
            submission.delivery_id = format!("event-{index}");
            store.enqueue_execution(submission, now).unwrap()
        })
        .collect::<Vec<_>>();
    ids.sort_unstable_by(|left, right| right.cmp(left));
    submission.delivery_id = "outside-range".into();
    store
        .enqueue_execution(submission, now + TimeDelta::seconds(1))
        .unwrap();
    ids
}

fn assert_pages(
    store: &mut Store,
    project: &str,
    mut filter: ExecutionRunFilter,
    expected: Vec<Uuid>,
) {
    let first = store.list_execution_runs(project, filter.clone()).unwrap();
    assert_eq!(first.runs.len(), 20);
    filter.before = Some(first.next_before.unwrap());
    let remainder = store.list_execution_runs(project, filter).unwrap();
    assert!(remainder.next_before.is_none());
    let all = first
        .runs
        .into_iter()
        .chain(remainder.runs)
        .map(|run| run.id)
        .collect::<Vec<_>>();
    assert_eq!(all, expected);
}

fn assert_running_filter(
    store: &mut Store,
    project: &str,
    now: DateTime<Utc>,
    run: Uuid,
    fence: &nexus::execution::ExecutionFence,
) {
    store.start_execution(fence, now).unwrap();
    let page = store
        .list_execution_runs(
            project,
            ExecutionRunFilter {
                action_state: Some(ExecutionState::Running),
                ..ExecutionRunFilter::default()
            },
        )
        .unwrap();
    assert_eq!(page.runs.len(), 1);
    assert_eq!(page.runs[0].id, run);
}

#[test]
fn runner_history_includes_only_matching_attempts_in_the_selected_project() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let project = format!("runner-history-{}", Uuid::new_v4());
    let machine = Uuid::new_v4();
    let now = Utc::now();
    let mut submission = fixture(&project);
    submission.delivery_id = "runner-history-event".into();
    let attempted = store.enqueue_execution(&submission, now).unwrap();
    assert!(store
        .list_execution_runs(&project, runner_filter(machine))
        .unwrap()
        .runs
        .is_empty());
    let mut worker = offer("history", &project);
    worker.runner = format!("machine.{machine}");
    let lease = store.lease_execution(&worker, now).unwrap().unwrap();
    assert_eq!(lease.run_id, attempted);
    let history = store
        .list_execution_runs(&project, runner_filter(machine))
        .unwrap();
    assert_eq!(
        history
            .runs
            .into_iter()
            .map(|run| run.id)
            .collect::<Vec<_>>(),
        vec![attempted]
    );
    assert!(store
        .list_execution_runs("unrelated", runner_filter(machine))
        .unwrap()
        .runs
        .is_empty());
    assert!(store
        .list_execution_runs(&project, runner_filter(Uuid::new_v4()))
        .unwrap()
        .runs
        .is_empty());
}

fn runner_filter(machine: Uuid) -> ExecutionRunFilter {
    ExecutionRunFilter {
        runner_id: Some(machine),
        ..ExecutionRunFilter::default()
    }
}
