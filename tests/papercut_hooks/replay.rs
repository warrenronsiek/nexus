// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @boundary papercut-replay-fixture: synthetic event, operator arguments, and typed evidence reads.
use super::{actor, connector, prepare, report, vote, CONSUMER_FIXTURE};
use chrono::Utc;
use nexus::{
    hooks::{compile_papercut_hook, HookReplayTarget, PapercutHookRegistration},
    persistence::Store,
};
use std::{fs, path::Path, process::Command};
use uuid::Uuid;

#[test]
fn replays_only_the_pinned_transition_against_the_active_condition() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let connect = connector(fixture.path());
    let project = format!("condition-replay-{}", Uuid::new_v4());
    let policy = prepare(fixture.path(), &project);
    let mut store = connect();
    let actor = actor();
    let subject = report(&mut store, &project, &actor, "Replay condition");
    vote(&mut store, &project, &subject, &actor, 8);
    store.install_papercut_hook(&policy.hook).unwrap();
    vote(&mut store, &project, &subject, &actor, 1);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 1);
    let original = store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .unwrap();
    let target = HookReplayTarget {
        project_id: project.clone(),
        original_run: original.run_id,
        operation_id: Uuid::new_v4(),
    };

    assert_replay_restrictions(&mut store, fixture.path(), &policy.hook, &target);
    drop(store);
    let queued = submit_replay(fixture.path(), &target);
    assert_eq!(submit_replay(fixture.path(), &target), queued);

    let mut store = connect();
    let lease = store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .unwrap();
    assert_eq!(lease.run_id, queued);
    assert_ne!(lease.fence.attempt_id, original.fence.attempt_id);
    let assignment = serde_json::to_value(lease.assignment).unwrap();
    assert_eq!(assignment["inputs"]["subject"], subject);
    assert_eq!(assignment["inputs"]["count"], 10);
    assert!(store
        .lease_execution(&policy.offer, Utc::now())
        .unwrap()
        .is_none());
    assert_firing_evidence(&mut store, &target, queued, &subject);

    vote(&mut store, &project, &subject, &actor, 1);
    assert_eq!(store.consume_papercut_hook_batch(Utc::now()).unwrap(), 0);
}

fn assert_replay_restrictions(
    store: &mut Store,
    fixture: &Path,
    hook: &PapercutHookRegistration,
    target: &HookReplayTarget,
) {
    let now = Utc::now();
    assert!(store.replay_papercut_firing(target, hook, now).is_err());
    store
        .cancel_execution(&target.project_id, target.original_run, now)
        .unwrap();
    let other = HookReplayTarget {
        project_id: "different-project".into(),
        original_run: target.original_run,
        operation_id: target.operation_id,
    };
    assert!(store.replay_papercut_firing(&other, hook, now).is_err());

    let path = fixture.join("hook.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    let replace = |old: &str, new: &str| {
        fs::write(&path, manifest.replace(old, new)).unwrap();
        compile_papercut_hook(&path, &fixture.join("state")).unwrap()
    };
    let disabled = replace("enabled = true", "enabled = false");
    store.install_papercut_hook(&disabled).unwrap();
    assert!(store.replay_papercut_firing(target, hook, now).is_err());
    let nonmatching = replace("value = 10", "value = 11");
    store.install_papercut_hook(&nonmatching).unwrap();
    assert!(store
        .replay_papercut_firing(target, &nonmatching, now)
        .is_err());
    let changed = replace(
        "id = \"friction\"",
        "id = \"friction\"\nname = \"Current condition\"",
    );
    store.install_papercut_hook(&changed).unwrap();
    assert!(store.replay_papercut_firing(target, hook, now).is_err());
}

fn assert_firing_evidence(
    store: &mut Store,
    target: &HookReplayTarget,
    queued: Uuid,
    subject: &str,
) {
    let original = store
        .inspect_execution(&target.project_id, target.original_run)
        .unwrap()
        .unwrap();
    let replay = store
        .inspect_execution(&target.project_id, queued)
        .unwrap()
        .unwrap();
    assert_ne!(replay.hook_revision, original.hook_revision);
    assert_eq!(replay.event.unwrap().replay_of, Some(original.id));
    assert_eq!(replay.actions[0].attempt.as_ref().unwrap().started_at, None);
    let firing = replay.papercut_firing.unwrap();
    assert_eq!(firing.subject_id, subject);
    assert_eq!(firing.revision, original.hook_revision);
    assert_eq!(
        (
            firing.previous_count,
            firing.current_count,
            firing.threshold
        ),
        (9, 10, 10)
    );
}

fn submit_replay(fixture: &Path, target: &HookReplayTarget) -> Uuid {
    #[cfg(feature = "sqlite")]
    let mut command = {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nexus"));
        command
            .args(["hooks", "replay", "--database"])
            .arg(fixture.join("hooks.db"));
        command
    };
    #[cfg(feature = "postgres")]
    let mut command = {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nexus-server"));
        command.arg("papercut-hook-replay").env(
            "NEXUS_DATABASE_URL",
            std::env::var_os("NEXUS_TEST_DATABASE_URL").unwrap(),
        );
        command
    };
    let output = command
        .arg(target.original_run.to_string())
        .arg("--project-id")
        .arg(&target.project_id)
        .arg("--operation-id")
        .arg(target.operation_id.to_string())
        .arg("--manifest")
        .arg(fixture.join("hook.toml"))
        .arg("--state-dir")
        .arg(fixture.join("state"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["replay_of"], target.original_run.to_string());
    receipt["run_id"].as_str().unwrap().parse().unwrap()
}
