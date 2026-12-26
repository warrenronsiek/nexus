// @feature hooks
// @spec docs/features/hooks.md
// @feature papercuts
// @spec docs/features/papercuts.md
// @boundary test-hook-inputs: assert the committed subject reaches the queued assignment.
use chrono::Utc;
use nexus::{
    execution::{install_policy, RunnerOffer},
    hooks::compile_papercut_hook,
    papercuts::PapercutActor,
    persistence::Store,
};
use std::{fs, path::Path};
use uuid::Uuid;

#[path = "papercut_hooks/cooldown.rs"]
mod cooldown;
#[path = "papercut_hooks/pressure.rs"]
mod pressure;
#[path = "papercut_hooks/replay.rs"]
mod replay;
#[path = "papercut_hooks/subscriptions.rs"]
mod subscriptions;

// These fixtures share the service-wide consumer when run against PostgreSQL.
static CONSUMER_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn committed_crossing_queues_once_across_restart_and_project_boundaries() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let connect = connector(fixture.path());
    let project = format!("papercut-hook-{}", Uuid::new_v4());
    let unrelated = format!("{project}-other");
    let policy = prepare(fixture.path(), &project);
    let mut store = connect();
    let actor = actor();
    let subject = report(&mut store, &project, &actor, "Recurring failure");
    vote(&mut store, &project, &subject, &actor, 8);
    store.install_papercut_hook(&policy.hook).unwrap();
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);

    let other_subject = report(&mut store, &unrelated, &actor, "Unrelated failure");
    vote(&mut store, &unrelated, &other_subject, &actor, 10);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
    assert!(store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .is_none());
    vote(&mut store, &project, &subject, &actor, 2);
    drop(store);

    let mut store = connect();
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 1);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
    let lease = store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .unwrap();
    let assignment = serde_json::to_value(lease.assignment).unwrap();
    assert_eq!(assignment["inputs"]["subject"], subject);
    assert_eq!(assignment["inputs"]["count"], 10);
    assert_eq!(assignment["source"], "papercut.upvote_count_changed");
    assert!(store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .is_none());
}

#[test]
fn installing_a_hook_does_not_replay_an_earlier_crossing() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connector(fixture.path())();
    let project = format!("papercut-merge-hook-{}", Uuid::new_v4());
    let actor = actor();
    let policy = prepare(fixture.path(), &project);
    let old = report(&mut store, &project, &actor, "Earlier failure");
    vote(&mut store, &project, &old, &actor, 11);
    store.install_papercut_hook(&policy.hook).unwrap();
    vote(&mut store, &project, &old, &actor, 1);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
    let recent = report(&mut store, &project, &actor, "Later failure");
    vote(&mut store, &project, &recent, &actor, 9);
    store.install_papercut_hook(&policy.hook).unwrap();
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 1);
    let lease = store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .unwrap();
    let assignment = serde_json::to_value(lease.assignment).unwrap();
    assert_eq!(assignment["inputs"]["subject"], recent);
    assert_eq!(assignment["inputs"]["count"], 10);
}

#[test]
fn concurrent_consumers_advance_one_receipt() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let connect = connector(fixture.path());
    let mut store = connect();
    let project = format!("papercut-concurrent-{}", Uuid::new_v4());
    let actor = actor();
    let policy = prepare(fixture.path(), &project);
    let subject = report(&mut store, &project, &actor, "Concurrent crossing");
    vote(&mut store, &project, &subject, &actor, 8);
    store.install_papercut_hook(&policy.hook).unwrap();
    vote(&mut store, &project, &subject, &actor, 1);

    let gate = std::sync::Barrier::new(2);
    let counts = std::thread::scope(|scope| {
        let consume = || {
            let mut connection = connect();
            gate.wait();
            connection.consume_papercut_hook_batch(Utc::now()).unwrap()
        };
        let first = scope.spawn(consume);
        let second = scope.spawn(consume);
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(counts.iter().sum::<usize>(), 1);
}

#[test]
fn disabled_subscription_discards_unconsumed_crossings() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let mut store = connector(fixture.path())();
    let project = format!("papercut-paused-{}", Uuid::new_v4());
    let actor = actor();
    let policy = prepare(fixture.path(), &project);
    let subject = report(&mut store, &project, &actor, "Unconsumed crossing");
    vote(&mut store, &project, &subject, &actor, 8);
    store.install_papercut_hook(&policy.hook).unwrap();
    vote(&mut store, &project, &subject, &actor, 1);

    let path = fixture.path().join("hook.toml");
    let disabled = fs::read_to_string(&path)
        .unwrap()
        .replace("enabled = true", "enabled = false");
    fs::write(&path, disabled).unwrap();
    let disabled = compile_papercut_hook(&path, &fixture.path().join("state")).unwrap();
    store.install_papercut_hook(&disabled).unwrap();
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
    store.install_papercut_hook(&policy.hook).unwrap();
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
}

struct PolicyFixture {
    hook: nexus::hooks::PapercutHookRegistration,
    offer: RunnerOffer,
}

fn prepare(path: &Path, project: &str) -> PolicyFixture {
    let manifest = path.join("capabilities.toml");
    let policy = path.join("state");
    fs::write(path.join("inputs.json"), r#"{"type":"object","required":["subject","count"],"properties":{"subject":{"type":"string"},"count":{"type":"integer"}},"additionalProperties":false}"#).unwrap();
    fs::write(
        &manifest,
        format!(
            r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = "/approved/backend"
project_id = "{project}"
[capabilities.remediate]
type = "command"
program = "/bin/echo"
projects = ["backend"]
source_allowlist = ["papercut.upvote_count_changed"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "restricted"
timeout_seconds = 10
"#
        ),
    )
    .unwrap();
    let summary = serde_json::to_value(install_policy(&policy, &manifest).unwrap()).unwrap();
    let hook = path.join("hook.toml");
    fs::write(
        &hook,
        r#"
version = 1
id = "friction"
enabled = true
[trigger]
type = "internal"
event = "papercut.upvote_count_changed"
project = "backend"
[trigger.condition]
type = "threshold_crossing"
field = "/upvote_count"
operator = "reaches"
value = 10
[trigger.firing]
policy = "once_per_subject"
subject = "/papercut_id"
[[actions]]
capability = "remediate"
project = "backend"
[actions.inputs]
subject = { event = "/papercut_id" }
count = { event = "/upvote_count" }
"#,
    )
    .unwrap();
    PolicyFixture {
        hook: compile_papercut_hook(&hook, &policy).unwrap(),
        offer: RunnerOffer {
            runner: "fixture".into(),
            project_id: project.into(),
            project: "backend".into(),
            capability: "remediate".into(),
            policy_revision: summary["revision"].as_str().unwrap().into(),
        },
    }
}

fn actor() -> PapercutActor {
    PapercutActor {
        agent: "fixture".into(),
        session_id: "fixture".into(),
        model_id: None,
        config_hash: "fixture".into(),
    }
}

fn report(store: &mut Store, project: &str, actor: &PapercutActor, title: &str) -> String {
    store
        .report_papercut(project, title, "Observed developer friction", actor)
        .unwrap()
        .papercut
        .id
}

fn vote(store: &mut Store, project: &str, id: &str, actor: &PapercutActor, count: usize) {
    for _ in 0..count {
        store.upvote_papercut(project, id, None, actor).unwrap();
    }
}

fn connector(path: &Path) -> impl Fn() -> Store + Sync {
    #[cfg(feature = "sqlite")]
    let database = path.join("hooks.db");
    #[cfg(feature = "sqlite")]
    return move || Store::open(&database).unwrap();
    #[cfg(feature = "postgres")]
    {
        let _ = path;
        let url = std::env::var("NEXUS_TEST_DATABASE_URL").unwrap();
        move || Store::connect(&url).unwrap()
    }
}
