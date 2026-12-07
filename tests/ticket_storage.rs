// @feature tickets
// @spec docs/features/tickets.md
#![cfg(feature = "sqlite")]

use nexus::{
    audit::{
        AuditAction, AuditEvent, AuditInput, AuditRun, AuditSubject, ControlDefinition,
        ControlVersion, ResultSchema, RunOutput, RunResult, RunStatus,
    },
    persistence::Store,
    tickets::{
        Ticket, TicketAction, TicketEntry, TicketEntryKind, TicketFeature, TicketLinkTarget,
        TicketResponse,
    },
    work_history::WorkActor,
};

const PROJECT: &str = "ticket-storage-test";

fn actor(session: &str) -> WorkActor {
    WorkActor {
        agent: "codex".into(),
        session_id: session.into(),
        model_id: None,
        config_hash: "test".into(),
    }
}

fn record(store: &mut Store, action: &TicketAction) -> TicketResponse {
    store
        .ticket_command(PROJECT, &actor("first"), action)
        .unwrap()
}

fn feature() -> TicketFeature {
    TicketFeature {
        repository: "owner/nexus".into(),
        key: "ticket-storage".into(),
    }
}

#[test]
fn matching_comment_is_searchable_and_linked_without_mutating_the_request() {
    let temporary = tempfile::tempdir().unwrap();
    let mut store = Store::open(&temporary.path().join("tickets.db")).unwrap();
    let target = TicketLinkTarget::ExternalIssue {
        provider: "github".into(),
        repository: "owner/nexus".into(),
        id: "31".into(),
        url: None,
    };
    let create = TicketAction::Create {
        key: "assignment-89".into(),
        title: "Honor task provenance".into(),
        summary: "Persist the original task assignment.".into(),
        assignment: None,
        features: vec![feature()],
        links: Vec::new(),
    };
    let TicketResponse::Created { ticket } = record(&mut store, &create) else {
        panic!("expected the created ticket");
    };
    let replay = store
        .ticket_command(PROJECT, &actor("retry"), &create)
        .unwrap();
    assert_eq!(
        replay,
        TicketResponse::Created {
            ticket: ticket.clone()
        }
    );

    let TicketResponse::EntryAdded { entry } = record(
        &mut store,
        &TicketAction::Comment {
            ticket_id: ticket.id.clone(),
            key: "resolution-89".into(),
            body: "Recorded acceptance 180%_ from the caller.".into(),
            kind: Some(TicketEntryKind::Resolution),
            links: vec![target.clone()],
        },
    ) else {
        panic!("expected the created entry");
    };
    assert_eq!(entry.links.len(), 1);

    let search = TicketAction::Search {
        query: Some("ACCEPTANCE 180%_".into()),
        feature: Some(feature()),
        target: Some(target.clone()),
        after: None,
        limit: Some(1),
    };
    let TicketResponse::Search { items, next_cursor } = record(&mut store, &search) else {
        panic!("expected search results");
    };
    assert_eq!(next_cursor, None);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].ticket, ticket);
    assert_eq!(items[0].matching_entry.as_ref(), Some(&entry));

    let unrelated = store
        .ticket_command("another-project", &actor("first"), &search)
        .unwrap();
    assert_eq!(
        unrelated,
        TicketResponse::Search {
            items: Vec::new(),
            next_cursor: None
        }
    );

    let TicketResponse::Backlinks { items, .. } = record(
        &mut store,
        &TicketAction::Backlinks {
            target,
            after: None,
            limit: Some(1),
        },
    ) else {
        panic!("expected backlinks");
    };
    assert_eq!(items, entry.links);
}

#[test]
fn snapshot_retains_linked_plan_history_and_discovers_ticket_only_projects() {
    let temporary = tempfile::tempdir().unwrap();
    let mut source = Store::open(&temporary.path().join("source.db")).unwrap();
    let external = TicketLinkTarget::ExternalPullRequest {
        provider: "github".into(),
        repository: "owner/nexus".into(),
        id: "55".into(),
        url: Some("https://github.com/owner/nexus/pull/55".into()),
    };
    let ticket = create_ticket(&mut source, vec![external.clone()]);
    let plans = [
        plan(&mut source, &ticket, "p1", "Initial plan."),
        plan(&mut source, &ticket, "p2", "Revised plan."),
    ];
    let TicketResponse::Linked { link } = record(
        &mut source,
        &TicketAction::Link {
            ticket_id: ticket.id.clone(),
            entry_id: Some(plans[1].id.clone()),
            target: external,
        },
    ) else {
        panic!("expected link");
    };
    let get = TicketAction::Get {
        ticket_id: ticket.id,
        entry_id: Some(plans[1].id.clone()),
        after: None,
        limit: Some(1),
    };
    assert_ticket_project(&mut source);
    let expected = record(&mut source, &get);
    assert_expected_plans(&expected, &plans, link);
    let mut target = import_snapshot(&mut source, temporary.path());
    assert_ticket_project(&mut target);
    assert_eq!(record(&mut target, &get), expected);
}

fn assert_expected_plans(
    expected: &TicketResponse,
    plans: &[TicketEntry; 2],
    link: nexus::tickets::TicketLink,
) {
    let TicketResponse::Detail {
        entries,
        plan,
        selected_entry,
        next_cursor,
        ..
    } = &expected
    else {
        panic!("expected ticket detail");
    };
    assert_eq!(entries, &plans[..1]);
    assert_eq!(plan.as_ref().unwrap().id, plans[1].id);
    assert_eq!(selected_entry.as_ref().unwrap().links, [link]);
    assert!(next_cursor.is_some());
}

fn import_snapshot(source: &mut Store, directory: &std::path::Path) -> Store {
    let snapshot = directory.join("tickets.jsonl");
    source
        .write_streamed_snapshot(std::fs::File::create(&snapshot).unwrap())
        .unwrap();
    let mut target = Store::open(&directory.join("target.db")).unwrap();
    target.import_streamed_snapshot(&snapshot).unwrap();
    target
}

fn assert_ticket_project(store: &mut Store) {
    assert!(store
        .list_projects()
        .unwrap()
        .iter()
        .any(|project| project.project_id == PROJECT));
}

fn create_ticket(store: &mut Store, links: Vec<TicketLinkTarget>) -> Ticket {
    let TicketResponse::Created { ticket } = record(
        store,
        &TicketAction::Create {
            key: "task-55".into(),
            title: "Preserve requests".into(),
            summary: "Create durable records.".into(),
            assignment: Some("task-run-55".into()),
            features: vec![feature()],
            links,
        },
    ) else {
        panic!("expected created ticket");
    };
    ticket
}

fn plan(store: &mut Store, ticket: &Ticket, key: &str, body: &str) -> TicketEntry {
    let TicketResponse::EntryAdded { entry } = record(
        store,
        &TicketAction::SetPlan {
            ticket_id: ticket.id.clone(),
            key: key.into(),
            body: body.into(),
        },
    ) else {
        panic!("expected plan entry");
    };
    entry
}

#[test]
fn full_manual_links_cannot_block_audit_records() {
    let temporary = tempfile::tempdir().unwrap();
    let mut store = Store::open(&temporary.path().join("tickets.db")).unwrap();
    let manual = (0..12)
        .map(|n| TicketLinkTarget::ExternalIssue {
            provider: "github".into(),
            repository: "owner/nexus".into(),
            id: n.to_string(),
            url: None,
        })
        .collect();
    let ticket = create_ticket(&mut store, manual);
    define_audit(&mut store);
    for n in 0..13 {
        record_audit(&mut store, &ticket.id, &format!("audit-{n}"));
    }
    let target = TicketLinkTarget::AuditRun {
        id: "audit-0".into(),
    };
    let TicketResponse::Backlinks { items, .. } = record(
        &mut store,
        &TicketAction::Backlinks {
            target,
            after: None,
            limit: Some(1),
        },
    ) else {
        panic!("expected audit backlinks");
    };
    assert_eq!(items[0].ticket_id, ticket.id);
    assert_forward_links_disclose_the_limit(&mut store, ticket.id);
}

fn assert_forward_links_disclose_the_limit(store: &mut Store, ticket_id: String) {
    let action = TicketAction::Get {
        ticket_id,
        entry_id: None,
        after: None,
        limit: None,
    };
    let TicketResponse::Detail {
        links, more_links, ..
    } = record(store, &action)
    else {
        panic!("expected ticket detail");
    };
    assert!(more_links);
    assert_eq!(
        links
            .iter()
            .filter(|link| matches!(link.target, TicketLinkTarget::ExternalIssue { .. }))
            .count(),
        12
    );
}

fn control() -> ControlVersion {
    ControlVersion {
        key: "ticket-test".into(),
        version: 1,
    }
}

fn define_audit(store: &mut Store) {
    let definition = ControlDefinition {
        owner: "Engineering".into(),
        objective: "Review ticket evidence".into(),
        scope: "Ticket tests".into(),
        trigger: "Review request".into(),
        procedure: "Record a narrative review".into(),
        effective_at: chrono::Utc::now(),
        reason: "Verify ticket links".into(),
        results: ResultSchema::Narrative,
        finding_categories: Vec::new(),
        framework_references: Vec::new(),
    };
    append_audit(
        store,
        "define-ticket-test",
        AuditEvent::Define {
            control: control(),
            previous: None,
            definition,
        },
    );
}

fn record_audit(store: &mut Store, ticket_id: &str, id: &str) {
    let run = AuditRun {
        subject: AuditSubject::Ticket {
            ticket_id: ticket_id.into(),
            entry_id: None,
        },
        executor: "test executor".into(),
        duration_ms: Some(1),
        retry_of: None,
        result: RunResult {
            status: RunStatus::Completed,
            output: Some(RunOutput::Narrative("Reviewed request".into())),
            summary: None,
            findings: Vec::new(),
            evidence: Vec::new(),
            review_passes: Vec::new(),
        },
    };
    append_audit(
        store,
        id,
        AuditEvent::Run {
            control: control(),
            run,
        },
    );
}

fn append_audit(store: &mut Store, id: &str, event: AuditEvent) {
    let action = AuditAction::Append {
        record: Box::new(AuditInput {
            id: id.into(),
            occurred_at: chrono::Utc::now(),
            event,
        }),
        expected_project: Some(PROJECT.into()),
    };
    store
        .audit_command(PROJECT, &actor("auditor"), &action)
        .unwrap();
}
