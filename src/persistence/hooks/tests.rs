// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @boundary hook-fixtures: exercise operator manifest parsing and inspect synthetic assignments.
#![cfg(feature = "sqlite")]

use crate::{
    execution::{install_policy, ExecutionLease, RunnerOffer},
    hooks::{compile_internal_hook, HookReplayTarget, InternalHookRegistration},
    persistence::{test_support::actor, SosTriageApply, Store},
    sos::{SosMetadata, SosReportDraft, SosTriageDecision},
    tickets::{Ticket, TicketAction, TicketEntryKind, TicketResponse},
    work_history::WorkActor,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use std::{fs, path::Path};
use uuid::Uuid;

const PROJECT: &str = "project-a";
const POLICY: &str = r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = "/approved/backend"
project_id = "project-a"
[capabilities.investigate]
type = "command"
program = "/bin/echo"
projects = ["backend"]
source_allowlist = ["sos.issue_report_count_changed", "ticket.opened", "ticket.entry_added"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "restricted"
timeout_seconds = 10
"#;

struct Fixture {
    directory: tempfile::TempDir,
    offer: RunnerOffer,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        fs::write(path.join("inputs.json"), r#"{"type":"object"}"#).unwrap();
        let manifest = path.join("policy.toml");
        fs::write(&manifest, POLICY).unwrap();
        let summary = install_policy(&path.join("state"), &manifest).unwrap();
        Self {
            directory,
            offer: RunnerOffer {
                runner: "fixture".into(),
                project_id: PROJECT.into(),
                project: "backend".into(),
                capability: "investigate".into(),
                policy_revision: serde_json::to_value(summary).unwrap()["revision"]
                    .as_str()
                    .unwrap()
                    .into(),
            },
        }
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn open(&self) -> Store {
        Store::open(&self.path().join("hooks.db")).unwrap()
    }

    fn install(
        &self,
        store: &mut Store,
        definition: &str,
        inputs: &str,
    ) -> InternalHookRegistration {
        let manifest = self.path().join("hook.toml");
        fs::write(
            &manifest,
            format!(
                r#"
version = 1
enabled = true
{definition}
[[actions]]
capability = "investigate"
project = "backend"
[actions.inputs]
subject = {{ event = "/subject_id" }}
record = {{ event = "/record_id" }}
state = {{ event = "/state" }}
{inputs}
"#
            ),
        )
        .unwrap();
        let hook = compile_internal_hook(&manifest, &self.path().join("state")).unwrap();
        store.install_internal_hook(&hook).unwrap();
        hook
    }

    fn lease(&self, store: &mut Store, now: DateTime<Utc>) -> ExecutionLease {
        store.lease_execution(&self.offer, now).unwrap().unwrap()
    }
}

fn consume(store: &mut Store, now: DateTime<Utc>) -> usize {
    // A batch may advance a cursor or schedule a deadline without firing.
    (0..4)
        .map(|_| store.consume_internal_hook_batch(now).unwrap())
        .sum()
}

fn link_report(store: &mut Store, issue: Option<&str>) -> (String, String) {
    let report = store
        .record_sos_report(
            PROJECT,
            SosReportDraft {
                message: "Private symptom".into(),
                kind: "bug".into(),
                environment: "ci".into(),
                version: "1".into(),
                model: "fixture".into(),
                trace: "Private trace".into(),
                trace_ref: None,
                metadata: SosMetadata::try_from(json!({})).unwrap(),
            },
            &actor("reporter"),
        )
        .unwrap();
    let decision = match issue {
        None => SosTriageDecision::Create {
            title: "Failure".into(),
            summary: "Repeated failure".into(),
            rationale: "New issue".into(),
        },
        Some(id) => SosTriageDecision::Link {
            issue_id: id.into(),
            title: "Failure".into(),
            summary: "Repeated failure".into(),
            rationale: "Same issue".into(),
        },
    };
    let triage = |store: &mut Store| {
        store
            .apply_sos_triage(SosTriageApply {
                project_id: PROJECT,
                report_id: &report.id,
                decision: &decision,
                provider: "codex",
                model_id: None,
                config_hash: "fixture",
            })
            .unwrap()
    };
    let first = triage(store);
    assert_eq!(triage(store), first);
    (first.id, report.id)
}

#[test]
fn eleventh_linked_report_fires_once_per_issue_and_replays_the_original_crossing() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let hook = fixture.install(
        &mut store,
        r#"
id = "repeated-bug"
[trigger]
type = "internal"
event = "sos.issue_report_count_changed"
project = "backend"
[trigger.condition]
type = "threshold_crossing"
field = "/report_count"
operator = "exceeds"
value = 10
[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"
"#,
        r#"
previous = { event = "/previous_count" }
current = { event = "/report_count" }
"#,
    );
    let (issue, _) = link_report(&mut store, None);
    for _ in 1..10 {
        link_report(&mut store, Some(&issue));
    }
    link_report(&mut store, None);
    assert_eq!(consume(&mut store, Utc::now()), 0);

    let (_, crossing) = link_report(&mut store, Some(&issue));
    link_report(&mut store, Some(&issue));
    drop(store);
    let mut store = fixture.open();
    let now = Utc::now();
    assert_eq!(consume(&mut store, now), 1);
    let lease = fixture.lease(&mut store, now);
    assert_eq!(
        lease.assignment.inputs,
        json!({"subject":issue, "record":crossing, "state":"linked", "previous":10, "current":11})
    );
    let target = HookReplayTarget {
        project_id: PROJECT.into(),
        original_run: lease.run_id,
        operation_id: Uuid::new_v4(),
    };
    store.cancel_execution(PROJECT, lease.run_id, now).unwrap();
    let replay = store.replay_internal_firing(&target, &hook, now).unwrap();
    assert_eq!(
        store
            .replay_internal_firing(&target, &hook, now)
            .unwrap()
            .run_id,
        replay.run_id
    );
    assert_eq!(
        fixture.lease(&mut store, now).assignment.inputs,
        lease.assignment.inputs
    );
    assert_eq!(consume(&mut store, now), 0);
}

fn ticket(store: &mut Store, project: &str, action: &TicketAction) -> TicketResponse {
    let actor = WorkActor {
        agent: "codex".into(),
        session_id: "fixture".into(),
        model_id: None,
        config_hash: "fixture".into(),
    };
    let result = store.ticket_command(project, &actor, action).unwrap();
    assert_eq!(
        store.ticket_command(project, &actor, action).unwrap(),
        result
    );
    result
}

fn open_ticket(store: &mut Store, project: &str, key: &str) -> Ticket {
    let TicketResponse::Created { ticket } = ticket(
        store,
        project,
        &TicketAction::Create {
            key: key.into(),
            title: "Investigate".into(),
            summary: "Private assignment".into(),
            assignment: None,
            features: Vec::new(),
            links: Vec::new(),
        },
    ) else {
        panic!("expected ticket")
    };
    ticket
}

fn note(store: &mut Store, ticket_id: &str, kind: TicketEntryKind, key: &str) {
    let action = match kind {
        TicketEntryKind::Plan => TicketAction::SetPlan {
            ticket_id: ticket_id.into(),
            key: key.into(),
            body: "Private plan".into(),
        },
        _ => TicketAction::Comment {
            ticket_id: ticket_id.into(),
            key: key.into(),
            body: "Private note".into(),
            kind: Some(kind),
            links: Vec::new(),
        },
    };
    ticket(store, PROJECT, &action);
}

#[test]
fn open_ticket_deadlines_survive_restart_and_transfer_but_resolution_cancels_investigation() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let hook = fixture.install(
        &mut store,
        r#"
id = "overdue"
[trigger]
type = "internal"
event = "ticket.opened"
project = "backend"
[trigger.condition]
type = "elapsed"
seconds = 604800
state = "open"
[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"
"#,
        r#"age = { event = "/elapsed_seconds" }"#,
    );
    let closed = open_ticket(&mut store, PROJECT, "closed");
    let open = open_ticket(&mut store, PROJECT, "open");
    open_ticket(&mut store, "project-b", "open");
    assert_eq!(consume(&mut store, Utc::now()), 0);
    note(
        &mut store,
        &closed.id,
        TicketEntryKind::Resolution,
        "resolved",
    );
    note(
        &mut store,
        &closed.id,
        TicketEntryKind::Comment,
        "follow-up",
    );
    note(&mut store, &open.id, TicketEntryKind::Comment, "progress");
    store.install_internal_hook(&hook).unwrap();
    drop(store);

    let mut store = fixture.open();
    let due = open.created_at + TimeDelta::days(7);
    assert_eq!(consume(&mut store, due - TimeDelta::seconds(1)), 0);
    let snapshot = fixture.path().join("pending.jsonl");
    store
        .write_streamed_snapshot(fs::File::create(&snapshot).unwrap())
        .unwrap();
    let mut restored = Store::open_memory().unwrap();
    restored.import_streamed_snapshot(&snapshot).unwrap();
    for mut database in [store, restored] {
        assert_eq!(consume(&mut database, due), 1);
        assert_eq!(consume(&mut database, due + TimeDelta::days(1)), 0);
        let lease = fixture.lease(&mut database, due);
        assert_eq!(lease.assignment.inputs["subject"], open.id);
        assert_eq!(lease.assignment.inputs["age"], 604800);
        assert!(database
            .inspect_execution("project-b", lease.run_id)
            .unwrap()
            .is_none());
    }
}

#[test]
fn immediate_and_count_hooks_consume_the_same_ticket_entries_independently() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    for (id, condition) in [
        (
            "plans",
            r#"
type = "event"
state = "plan"
[trigger.firing]
policy = "per_event"
"#,
        ),
        (
            "comments",
            r#"
type = "threshold_crossing"
field = "/count"
operator = "reaches"
value = 2
state = "comment"
[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"
"#,
        ),
    ] {
        fixture.install(
            &mut store,
            &format!(
                r#"
id = "{id}"
[trigger]
type = "internal"
event = "ticket.entry_added"
project = "backend"
[trigger.condition]
{condition}
"#
            ),
            "",
        );
    }
    let first = open_ticket(&mut store, PROJECT, "first");
    let other = open_ticket(&mut store, PROJECT, "other");
    note(&mut store, &first.id, TicketEntryKind::Plan, "plan-a");
    note(&mut store, &first.id, TicketEntryKind::Comment, "comment-a");
    note(&mut store, &other.id, TicketEntryKind::Comment, "comment-b");
    assert_eq!(consume(&mut store, Utc::now()), 1);
    note(&mut store, &first.id, TicketEntryKind::Plan, "plan-b");
    note(&mut store, &first.id, TicketEntryKind::Comment, "comment-c");
    assert_eq!(consume(&mut store, Utc::now()), 2);
    assert_eq!(consume(&mut store, Utc::now()), 0);
    let subscriptions = store
        .list_internal_hook_subscriptions(PROJECT, None)
        .unwrap();
    assert_eq!(subscriptions.subscriptions.len(), 2);
    assert!(store
        .list_internal_hook_subscriptions("project-b", None)
        .unwrap()
        .subscriptions
        .is_empty());
}
