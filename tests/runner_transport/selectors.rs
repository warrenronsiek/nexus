// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature execution
// @spec docs/features/execution.md
// @boundary runner-route-fixture: submits controlled queue actions to an enrolled fixture.
use super::*;
use nexus::execution::RunnerSelector;
use uuid::Uuid;

#[test]
fn controller_filters_eligible_jobs_by_registered_group_and_machine() {
    let fixture = EnrolledFixture::start();
    let client = RunnerQueueClient::open(&fixture.state).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut store = fixture_store();
        let revision = "7".repeat(64);
        enqueue_for(
            &mut store,
            &revision,
            RunnerSelector::Group {
                name: "different-group".into(),
            },
        );
        enqueue_for(
            &mut store,
            &revision,
            RunnerSelector::Machine { id: Uuid::new_v4() },
        );
        let by_group = enqueue_for(
            &mut store,
            &revision,
            RunnerSelector::Group {
                name: "fixtures".into(),
            },
        );
        execute_target(&client, &revision, by_group).await;
        let by_machine = enqueue_for(
            &mut store,
            &revision,
            RunnerSelector::Machine {
                id: fixture.runner.parse().unwrap(),
            },
        );
        execute_target(&client, &revision, by_machine).await;
        assert!(matches!(
            client.request(offer(&revision)).await.unwrap(),
            RunnerJobReply::Lease { lease: None }
        ));
    });
}

async fn execute_target(client: &RunnerQueueClient, revision: &str, expected: Uuid) {
    let RunnerJobReply::Lease { lease: Some(lease) } =
        client.request(offer(revision)).await.unwrap()
    else {
        panic!("expected matching enrolled runner");
    };
    assert_eq!(lease.run_id, expected);
    complete_fixture_job(client, &lease).await;
}

fn offer(revision: &str) -> RunnerJobOperation {
    RunnerJobOperation::Poll {
        offer: fixture_offer(revision),
    }
}

fn enqueue_for(store: &mut Store, revision: &str, runner: RunnerSelector) -> Uuid {
    let now = Utc::now();
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: "allowed".into(),
                source: "fixture".into(),
                delivery_id: Uuid::new_v4().to_string(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: Some(runner),
                hook_id: "runner-selection".into(),
                hook_revision: "b".repeat(64),
                deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(2)),
                actions: vec![QueueAction {
                    project: "workspace".into(),
                    capability: "record-result".into(),
                    policy_revision: revision.into(),
                    inputs: serde_json::json!({}),
                    result_mapping: None,
                }],
            },
            now,
        )
        .unwrap()
}
