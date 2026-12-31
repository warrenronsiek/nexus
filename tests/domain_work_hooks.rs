// @feature hooks
// @feature work-history
// @feature execution
// @spec docs/features/hooks.md
// @spec docs/features/work-history.md
// @spec docs/features/execution.md
// @boundary work-hook-fixture: decode synthetic host observations and inspect the queued assignment.
#![cfg(feature = "sqlite")]

use chrono::{DateTime, TimeDelta, Utc};
use nexus::{
    execution::{check_assignment, install_policy, RunnerOffer},
    hooks::compile_internal_hook,
    persistence::Store,
    runtime::work_capture::host_event,
    work_history::{WorkAction, WorkActor, WorkEvent},
};
use serde_json::{json, Value};
use std::fs;

const PROJECT: &str = "fixture-project";
const THREE_HOURS: i64 = 10_800;
const MANIFEST: &str = r#"
version = 1
id = "investigate-shell"
enabled = true
[trigger]
type = "internal"
event = "work.activity_started"
project = "backend"
[trigger.condition]
type = "elapsed"
seconds = 10800
state = "shell"
[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"
[[actions]]
capability = "investigate"
project = "backend"
[actions.inputs]
subject = { event = "/subject_id" }
record = { event = "/record_id" }
state = { event = "/state" }
transition = { event = "/transition_id" }
project = { event = "/project_id" }
started = { event = "/occurred_at" }
age = { event = "/elapsed_seconds" }
"#;

struct Fixture {
    store: Store,
    directory: tempfile::TempDir,
    offer: RunnerOffer,
    started: DateTime<Utc>,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let policy = root.join("policy.toml");
        fs::write(
            &policy,
            format!(
                r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = "/approved/backend"
project_id = "{PROJECT}"
[capabilities.investigate]
type = "agent"
provider = "codex"
instruction_source = "local_template"
instruction_template = "instruction.txt"
projects = ["backend"]
source_allowlist = ["work.activity_started"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "restricted"
timeout_seconds = 60
"#
            ),
        )
        .unwrap();
        fs::write(root.join("instruction.txt"), "Investigate the activity.").unwrap();
        fs::write(root.join("inputs.json"), r#"{"type":"object"}"#).unwrap();
        let summary = install_policy(&root.join("state"), &policy).unwrap();
        let mut fixture = Self {
            store: Store::open(&root.join("work.db")).unwrap(),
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
            started: Utc::now(),
        };
        fixture.apply(THREE_HOURS);
        fixture
    }

    fn apply(&mut self, seconds: i64) {
        let root = self.directory.path();
        let path = root.join("hook.toml");
        fs::write(&path, MANIFEST.replace("10800", &seconds.to_string())).unwrap();
        let hook = compile_internal_hook(&path, &root.join("state")).unwrap();
        self.store.install_internal_hook(&hook).unwrap();
    }

    fn record(&mut self, action: &WorkAction) {
        let actor = WorkActor {
            agent: "codex".into(),
            session_id: "host".into(),
            config_hash: "fixture".into(),
            model_id: None,
        };
        self.store.work_command(PROJECT, &actor, action).unwrap();
    }

    fn consume(&mut self, seconds: i64) -> usize {
        let now = self.started + TimeDelta::seconds(seconds);
        // One batch can retire a single due timer without queueing a run.
        (0..4)
            .map(|_| self.store.consume_internal_hook_batch(now).unwrap())
            .sum()
    }

    fn lease(&mut self, seconds: i64) -> Option<Value> {
        self.store
            .lease_execution(&self.offer, self.started + TimeDelta::seconds(seconds))
            .unwrap()
            .map(|lease| serde_json::to_value(lease.assignment).unwrap())
    }
}

fn host_event_at(event: &str, subject: &str, name: &str, at: DateTime<Utc>) -> WorkAction {
    let payload = json!({
        "session_id":format!("host-{subject}"), "work_session_id":"shared", "hook_event_name":event,
        "execution_id":subject, "kind":"tool", "name":name, "occurred_at":at
    });
    host_event("codex", &serde_json::to_vec(&payload).unwrap())
        .unwrap()
        .command
}

fn action(subject: &str, id: &str, at: DateTime<Utc>, body: Value) -> WorkAction {
    serde_json::from_value(json!({
        "action":"record", "observations":[{
            "id":id, "subject":{"scope":"activity","id":subject}, "occurred_at":at,
            "producer":{"name":"fixture","version":"1","instance_id":"source"},
            "method":"caller", "body":body
        }]
    }))
    .unwrap()
}

#[test]
fn shell_deadline_survives_replay_same_revision_and_restart_and_requires_approval() {
    let mut fixture = Fixture::new();
    let command = host_event_at(
        "ExecutionStart",
        "call",
        "mcp__host__exec_command",
        fixture.started,
    );
    let WorkAction::Record { observations } = &command else {
        panic!("expected host observations");
    };
    let start = observations
        .iter()
        .find(|item| matches!(item.body, WorkEvent::Started))
        .unwrap();
    fixture.record(&command);
    fixture.record(&command);
    assert_eq!(fixture.consume(0), 0);
    fixture.apply(THREE_HOURS);
    fixture.store = Store::open(&fixture.directory.path().join("work.db")).unwrap();
    assert_eq!(fixture.consume(THREE_HOURS - 1), 0);
    assert!(fixture.lease(THREE_HOURS - 1).is_none());
    assert_eq!(fixture.consume(THREE_HOURS), 1);
    assert_eq!(fixture.consume(THREE_HOURS + 1), 0);
    let assignment = fixture.lease(THREE_HOURS).unwrap();
    assert_eq!(assignment["source"], "work.activity_started");
    let inputs = &assignment["inputs"];
    assert_eq!(inputs["subject"], "call");
    assert_eq!(inputs["record"], start.id);
    assert_eq!(inputs["state"], "shell");
    assert_eq!(inputs["project"], PROJECT);
    assert_eq!(inputs["started"], json!(start.occurred_at));
    assert_eq!(inputs["age"], THREE_HOURS);
    assert!(inputs["transition"].is_string());
    let root = fixture.directory.path();
    let path = root.join("assignment.json");
    fs::write(&path, serde_json::to_vec(&assignment).unwrap()).unwrap();
    let review = check_assignment(&root.join("state"), &path).unwrap();
    assert_eq!(
        serde_json::to_value(review).unwrap()["decision"],
        "approval_required"
    );
}

#[test]
fn queue_wait_and_unrelated_tools_do_not_start_a_shell_timer() {
    let mut fixture = Fixture::new();
    let at = fixture.started;
    fixture.record(&host_event_at("ExecutionQueued", "queued", "Bash", at));
    fixture.record(&host_event_at("ExecutionStart", "read", "Read", at));
    fixture.record(&action(
        "wait",
        "wait-declared",
        at,
        json!({
            "event":"activity_declared", "kind":"shell", "name":"Wait for a child",
            "context":{"labels":{"nexus.accounting.role":"wait"}}
        }),
    ));
    fixture.record(&action(
        "wait",
        "wait-start",
        at,
        json!({"event":"started"}),
    ));
    assert_eq!(fixture.consume(0), 0);
    assert_eq!(fixture.consume(THREE_HOURS), 0);
    assert!(fixture.lease(THREE_HOURS).is_none());
}

#[test]
fn a_finish_host_end_or_conflicting_start_cancels_a_pending_deadline() {
    let mut fixture = Fixture::new();
    let at = fixture.started;
    for subject in ["finished", "host-ended", "conflict"] {
        fixture.record(&host_event_at("ExecutionStart", subject, "Bash", at));
    }
    assert_eq!(fixture.consume(0), 0);
    let later = at + TimeDelta::minutes(1);
    fixture.record(&host_event_at("ExecutionFinish", "finished", "Bash", later));
    fixture.record(&host_event_at("SessionEnd", "host-ended", "Bash", later));
    fixture.record(&action(
        "conflict",
        "second-start",
        later,
        json!({"event":"started"}),
    ));
    assert_eq!(fixture.consume(THREE_HOURS), 0);
    assert!(fixture.lease(THREE_HOURS).is_none());
}

#[test]
fn replacement_revision_applies_to_new_starts_and_late_declarations_keep_start_time() {
    let mut fixture = Fixture::new();
    let at = fixture.started;
    fixture.record(&host_event_at("ExecutionStart", "old", "Bash", at));
    assert_eq!(fixture.consume(0), 0);
    fixture.apply(60);
    let later = at + TimeDelta::seconds(1);
    fixture.record(&action(
        "new",
        "start-first",
        later,
        json!({"event":"started"}),
    ));
    fixture.record(&action(
        "new",
        "declaration-late",
        later + TimeDelta::seconds(10),
        json!({
            "event":"activity_declared", "kind":"command", "name":"scripts/slow.sh"
        }),
    ));
    assert_eq!(fixture.consume(11), 0);
    assert_eq!(fixture.consume(60), 0);
    assert_eq!(fixture.consume(61), 1);
    assert_eq!(fixture.lease(61).unwrap()["inputs"]["subject"], "new");
    assert_eq!(fixture.consume(THREE_HOURS), 0);
}
