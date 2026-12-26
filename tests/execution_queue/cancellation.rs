// @feature execution
// @spec docs/features/execution.md
// @boundary test-execution-inputs: deterministic transitions through queued, leased and running cancellation.
use super::{action, connect_fixture as connect, offer};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::{
    execution::{Completion, QueueDeadline, QueueSubmission},
    persistence::Store,
};
use uuid::Uuid;

#[test]
fn cancellation_prevents_unstarted_work_from_running() {
    let root = tempfile::tempdir().unwrap();
    let mut fixture = Fixture::new(root.path());
    let now = Utc::now();
    let queued = fixture.enqueue("queued", now);
    assert!(fixture
        .store
        .cancel_execution("unrelated", queued, now)
        .is_err());
    fixture.cancel(queued, now);
    fixture.assert_actions(queued, ["cancelled", "cancelled"]);

    let leased = fixture.enqueue("leased", now);
    let lease = fixture.lease(now);
    fixture.cancel(leased, now);
    assert!(fixture.store.start_execution(&lease.fence, now).is_err());
    assert!(fixture
        .store
        .unstarted_execution(&lease.fence, now)
        .is_err());
    fixture.assert_actions(leased, ["cancelled", "cancelled"]);
}

#[test]
fn cancellation_waits_for_the_running_owner_and_stops_the_next_action() {
    let root = tempfile::tempdir().unwrap();
    let mut fixture = Fixture::new(root.path());
    let now = Utc::now();
    let run = fixture.enqueue("running", now);
    let lease = fixture.lease(now);
    fixture.store.start_execution(&lease.fence, now).unwrap();
    assert!(fixture
        .store
        .complete_execution(&lease.fence, Completion::Cancelled, now)
        .is_err());
    let requested_at = now + TimeDelta::seconds(3);
    fixture.cancel(run, requested_at);
    fixture.reopen(root.path());
    fixture.assert_actions(run, ["running", "cancelled"]);
    let mut wrong_runner = lease.fence.clone();
    wrong_runner.runner = "other".into();
    assert!(fixture
        .store
        .heartbeat_execution(&wrong_runner, requested_at)
        .is_err());
    let heartbeat = fixture
        .store
        .heartbeat_execution(&lease.fence, requested_at)
        .unwrap();
    assert!(heartbeat.cancel_requested);
    fixture
        .store
        .complete_execution(&lease.fence, Completion::Cancelled, requested_at)
        .unwrap();
    fixture
        .store
        .complete_execution(&lease.fence, Completion::Cancelled, requested_at)
        .unwrap();
    fixture.assert_actions(run, ["cancelled", "cancelled"]);
}

struct Fixture {
    project: String,
    store: Store,
}

impl Fixture {
    fn new(path: &std::path::Path) -> Self {
        Self {
            project: format!("execution-cancel-{}", Uuid::new_v4()),
            store: connect(path),
        }
    }

    fn reopen(&mut self, path: &std::path::Path) {
        self.store = connect(path);
    }

    fn enqueue(&mut self, id: &str, now: DateTime<Utc>) -> Uuid {
        let submission = QueueSubmission {
            project_id: self.project.clone(),
            source: "fixture".into(),
            delivery_id: id.into(),
            event_fingerprint: None,
            max_concurrent_runs: None,
            runner: None,
            hook_id: "cancellation".into(),
            hook_revision: "c".repeat(64),
            deadline: QueueDeadline::After { seconds: 200 },
            actions: vec![action("update"), action("tests")],
        };
        self.store.enqueue_execution(&submission, now).unwrap()
    }

    fn lease(&mut self, now: DateTime<Utc>) -> nexus::execution::ExecutionLease {
        self.store
            .lease_execution(&offer("update", &self.project), now)
            .unwrap()
            .unwrap()
    }

    fn cancel(&mut self, run: Uuid, now: DateTime<Utc>) {
        let first = self
            .store
            .cancel_execution(&self.project, run, now)
            .unwrap();
        let replay = self
            .store
            .cancel_execution(&self.project, run, now + TimeDelta::seconds(1))
            .unwrap();
        assert_eq!(first, replay);
    }

    fn assert_actions(&mut self, run: Uuid, states: [&str; 2]) {
        let report = self
            .store
            .inspect_execution(&self.project, run)
            .unwrap()
            .unwrap();
        let report = serde_json::to_value(report).unwrap();
        for (action, state) in report["actions"].as_array().unwrap().iter().zip(states) {
            assert_eq!(action["state"], state);
        }
    }
}
