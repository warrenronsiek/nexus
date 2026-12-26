// @feature execution
// @spec docs/features/execution.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
use super::{action, connect_fixture};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::{
    delivery::{
        DeliveryAction, DeliveryEvent, DeliveryKind, DeliveryObservationInput, DeliverySubject,
        Deployment, DeploymentOutcome,
    },
    execution::{ExecutionDeliveryEvidence, QueueDeadline, QueueSubmission},
    persistence::Store,
    work_history::{GitRevision, WorkActor},
};
use uuid::Uuid;

#[test]
fn execution_links_only_existing_delivery_evidence_in_the_same_project() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(directory.path());
    let project = format!("run-delivery-{}", Uuid::new_v4());
    let other = format!("{project}-other");
    let now = Utc::now();
    let run = queue(&mut store, &project, now);
    let subject = DeliverySubject {
        kind: DeliveryKind::Deployment,
        id: "fixture-deployment".into(),
    };
    record(
        &mut store,
        &other,
        "other-deployment",
        deployment(&subject),
        now,
    );
    assert!(store
        .link_execution_delivery(&project, run, &subject, now)
        .is_err());
    record(
        &mut store,
        &project,
        "local-deployment",
        deployment(&subject),
        now,
    );
    assert!(store
        .link_execution_delivery(&other, run, &subject, now)
        .is_err());
    assert_link_readback(&mut store, &project, run, &subject, now);
    assert_operator_receipt(directory.path(), &project, run, &subject, now);
    #[cfg(feature = "sqlite")]
    assert_snapshot_retains_delivery_links(&mut store, directory.path(), &project, run);
}

fn assert_link_readback(
    store: &mut Store,
    project: &str,
    run: Uuid,
    subject: &DeliverySubject,
    now: DateTime<Utc>,
) {
    let linked = store
        .link_execution_delivery(project, run, subject, now)
        .unwrap();
    assert_eq!(linked.current_state.as_deref(), Some("running"));
    let after = now + TimeDelta::seconds(1);
    let finish = DeliveryEvent::DeploymentFinished {
        deployment_id: subject.id.clone(),
        expected_outcome: DeploymentOutcome::Running,
        outcome: DeploymentOutcome::Succeeded,
    };
    record(store, project, "verified-deployment", finish, after);
    let retry = store
        .link_execution_delivery(project, run, subject, after)
        .unwrap();
    assert_eq!(retry.linked_at, now);
    let receipt = store.inspect_execution(project, run).unwrap().unwrap();
    assert_eq!(receipt.delivery_evidence.len(), 1);
    assert_eq!(receipt.delivery_evidence[0].subject, *subject);
    assert_eq!(
        receipt.delivery_evidence[0].current_state.as_deref(),
        Some("succeeded")
    );
    assert!(matches!(
        receipt.actions[0].state,
        nexus::execution::ExecutionState::Queued
    ));
}

fn queue(store: &mut Store, project: &str, now: DateTime<Utc>) -> Uuid {
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: project.into(),
                source: "fixture".into(),
                delivery_id: "remediation".into(),
                event_fingerprint: None,
                hook_id: "papercut".into(),
                hook_revision: "a".repeat(64),
                deadline: QueueDeadline::After { seconds: 300 },
                actions: vec![action("verify")],
                max_concurrent_runs: Some(1),
                runner: None,
            },
            now,
        )
        .unwrap()
}

fn record(
    store: &mut Store,
    project: &str,
    id: &str,
    body: DeliveryEvent,
    occurred_at: DateTime<Utc>,
) {
    let actor = WorkActor {
        agent: "fixture".into(),
        session_id: "deployment-evidence".into(),
        model_id: None,
        config_hash: "fixture".into(),
    };
    let action = DeliveryAction::Record {
        observations: vec![DeliveryObservationInput {
            id: id.into(),
            occurred_at,
            body,
        }],
    };
    store.delivery_command(project, &actor, &action).unwrap();
}

fn deployment(subject: &DeliverySubject) -> DeliveryEvent {
    DeliveryEvent::DeploymentRecorded {
        deployment: Deployment {
            id: subject.id.clone(),
            repository: "fixture".into(),
            rollout_id: "fixture-rollout".into(),
            environment: "staging".into(),
            revision: GitRevision {
                repository: "fixture".into(),
                object_format: "sha1".into(),
                commit: "c".repeat(40),
            },
            artifact_digest: None,
            attempt: 1,
            outcome: DeploymentOutcome::Running,
            activity_id: None,
            external_url: None,
            rollback_of: None,
        },
    }
}

#[cfg(feature = "sqlite")]
fn assert_snapshot_retains_delivery_links(
    store: &mut Store,
    directory: &std::path::Path,
    project: &str,
    run: Uuid,
) {
    let snapshot = directory.join("delivery.jsonl");
    store
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();
    let mut restored = Store::open(&directory.join("restored.db")).unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    let report = restored.inspect_execution(project, run).unwrap().unwrap();
    assert_eq!(report.delivery_evidence.len(), 1);
    assert_eq!(
        report.delivery_evidence[0].current_state.as_deref(),
        Some("succeeded")
    );
}

fn assert_operator_receipt(
    directory: &std::path::Path,
    project: &str,
    run: Uuid,
    subject: &DeliverySubject,
    linked_at: DateTime<Utc>,
) {
    let output = link_command(directory)
        .arg(run.to_string())
        .args([
            "--project-id",
            project,
            "--kind",
            subject.kind.as_str(),
            "--delivery-id",
            &subject.id,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let evidence: ExecutionDeliveryEvidence = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(evidence.linked_at, linked_at);
    assert_eq!(evidence.current_state.as_deref(), Some("succeeded"));
}

#[cfg(feature = "sqlite")]
fn link_command(directory: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_nexus"));
    command
        .args(["execution", "link-delivery", "--database"])
        .arg(directory.join("queue.db"));
    command
}

#[cfg(feature = "postgres")]
fn link_command(_directory: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_nexus-server"));
    command.arg("execution-link-delivery").env(
        "NEXUS_DATABASE_URL",
        std::env::var("NEXUS_TEST_DATABASE_URL").unwrap(),
    );
    command
}
