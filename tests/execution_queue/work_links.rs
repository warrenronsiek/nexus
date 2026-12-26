// @feature execution
// @spec docs/features/execution.md
// @feature work-history
// @spec docs/features/work-history.md
use super::{action, connect_fixture, QueueDeadline, QueueSubmission, TimeDelta, Utc, Uuid};
use nexus::tickets::{TicketAction, TicketLinkTarget, TicketResponse};
use nexus::work_history::{
    WorkAction, WorkActor, WorkEvent, WorkObservationInput, WorkProducer, WorkReference,
    WorkRelation, WorkSubject,
};

#[test]
fn work_links_are_read_back_only_in_the_execution_project() {
    let root = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(root.path());
    let project = format!("run-work-link-{}", Uuid::new_v4());
    let unrelated = format!("{project}-unrelated");
    let run = create_run(&mut store, &project);
    let expected = link_work(&mut store, &project, run);
    link_work(&mut store, &unrelated, run);
    let execution = store.inspect_execution(&project, run).unwrap().unwrap();
    assert_eq!(execution.work_evidence.subjects, vec![expected]);
    assert!(!execution.work_evidence.truncated);
    assert!(store.inspect_execution(&unrelated, run).unwrap().is_none());
}

#[test]
fn tickets_can_link_only_to_existing_runs_in_their_project() {
    let root = tempfile::tempdir().unwrap();
    let mut store = connect_fixture(root.path());
    let project = format!("run-ticket-link-{}", Uuid::new_v4());
    let unrelated = format!("{project}-unrelated");
    let target = TicketLinkTarget::ExecutionRun {
        id: create_run(&mut store, &project),
    };
    let actor = actor();
    let draft = TicketAction::Create {
        key: "run-ticket-link".into(),
        title: "Record verification run".into(),
        summary: "A fixture ticket records a durable execution receipt.".into(),
        assignment: None,
        features: Vec::new(),
        links: vec![target.clone()],
    };
    assert!(store.ticket_command(&unrelated, &actor, &draft).is_err());
    let created = store.ticket_command(&project, &actor, &draft).unwrap();
    let TicketResponse::Created { ticket } = created else {
        panic!("ticket was not created");
    };
    let query = TicketAction::Backlinks {
        target,
        after: None,
        limit: None,
    };
    let response = store.ticket_command(&project, &actor, &query).unwrap();
    let TicketResponse::Backlinks { items, .. } = response else {
        panic!("ticket links were not returned");
    };
    assert_eq!(items[0].ticket_id, ticket.id);
}

fn actor() -> WorkActor {
    WorkActor {
        agent: "operator".into(),
        session_id: "observed-fixture".into(),
        model_id: None,
        config_hash: "fixture".into(),
    }
}

fn create_run(store: &mut nexus::persistence::Store, project: &str) -> Uuid {
    let now = Utc::now();
    store
        .enqueue_execution(
            &QueueSubmission {
                project_id: project.into(),
                source: "fixture".into(),
                delivery_id: "recorded-work".into(),
                event_fingerprint: None,
                max_concurrent_runs: None,
                runner: None,
                hook_id: "work-related-run".into(),
                hook_revision: "c".repeat(64),
                deadline: QueueDeadline::Absolute(now + TimeDelta::minutes(2)),
                actions: vec![action("review")],
            },
            now,
        )
        .unwrap()
}

fn link_work(store: &mut nexus::persistence::Store, project: &str, run: Uuid) -> WorkSubject {
    let subject = WorkSubject::Session {
        id: Uuid::new_v4().to_string(),
    };
    let producer = WorkProducer {
        name: "fixture".into(),
        version: "1".into(),
        instance_id: "work-fixture".into(),
    };
    let actor = actor();
    let observations = [
        WorkEvent::SessionOpened {
            title: "Record fixture verification".into(),
            context: Default::default(),
        },
        WorkEvent::Linked {
            relation: WorkRelation::Evidence,
            target: WorkReference::ExecutionRun { id: run },
        },
    ]
    .into_iter()
    .map(|body| WorkObservationInput {
        id: Uuid::new_v4().to_string(),
        subject: subject.clone(),
        occurred_at: Utc::now(),
        source_clock: None,
        producer: producer.clone(),
        method: "fixture".into(),
        body,
        correction: None,
    })
    .collect();
    store
        .work_command(project, &actor, &WorkAction::Record { observations })
        .unwrap();
    subject
}
