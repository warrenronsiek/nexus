// @feature hooks
// @spec docs/features/hooks.md
use super::{actor, connector, prepare, report, vote, CONSUMER_FIXTURE};
use chrono::{TimeDelta, Utc};
use nexus::hooks::compile_papercut_hook;
use std::fs;
use uuid::Uuid;

#[test]
fn cooldown_defers_distinct_subjects_without_consuming_their_crossings() {
    let _guard = CONSUMER_FIXTURE.lock().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let connect = connector(fixture.path());
    let project = format!("hook-cooldown-{}", Uuid::new_v4());
    prepare(fixture.path(), &project);
    let path = fixture.path().join("hook.toml");
    let contents = fs::read_to_string(&path).unwrap().replace(
        "[trigger.firing]",
        "[trigger.firing]\ncooldown_seconds = 30",
    );
    fs::write(&path, contents).unwrap();
    let hook = compile_papercut_hook(&path, &fixture.path().join("state")).unwrap();

    let mut store = connect();
    let actor = actor();
    let first = report(&mut store, &project, &actor, "First repeated failure");
    let second = report(&mut store, &project, &actor, "Second repeated failure");
    vote(&mut store, &project, &first, &actor, 8);
    vote(&mut store, &project, &second, &actor, 8);
    store.install_papercut_hook(&hook).unwrap();
    vote(&mut store, &project, &first, &actor, 1);
    vote(&mut store, &project, &second, &actor, 1);

    let now = Utc::now();
    assert_eq!(store.consume_papercut_hook_batch(now).unwrap(), 1);
    drop(store);

    let mut store = connect();
    assert_eq!(
        store
            .consume_papercut_hook_batch(now + TimeDelta::seconds(29))
            .unwrap(),
        0
    );
    let due = now + TimeDelta::seconds(30);
    assert_eq!(store.consume_papercut_hook_batch(due).unwrap(), 1);
    assert_eq!(store.consume_papercut_hook_batch(due).unwrap(), 0);
}
