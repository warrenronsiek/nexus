// @feature hooks
// @spec docs/features/hooks.md
use super::{connector, prepare};
use nexus::hooks::compile_papercut_hook;
use std::fs;
use uuid::Uuid;

#[test]
fn installed_hook_definitions_are_project_scoped_and_paged() {
    let files = tempfile::tempdir().unwrap();
    let project = format!("hook-registry-{}", Uuid::new_v4());
    let state = files.path().join("state");
    prepare(files.path(), &project);
    let manifest = files.path().join("hook.toml");
    let fixture = fs::read_to_string(&manifest).unwrap();
    let mut store = connector(files.path())();
    for index in 0..21 {
        let id = format!("friction-{index:02}");
        let edited = fixture.replace("\"friction\"", &format!("\"{id}\""));
        let edited = if index == 20 {
            edited.replace("enabled = true", "enabled = false")
        } else {
            edited
        };
        fs::write(&manifest, edited).unwrap();
        let compiled = compile_papercut_hook(&manifest, &state).unwrap();
        store.install_papercut_hook(&compiled).unwrap();
    }
    let unrelated = format!("{project}-other");
    assert!(store
        .list_papercut_hook_subscriptions(&unrelated, None)
        .unwrap()
        .subscriptions
        .is_empty());
    check_pages(&mut store, &project);
}

fn check_pages(store: &mut nexus::persistence::Store, project: &str) {
    let first = store
        .list_papercut_hook_subscriptions(project, None)
        .unwrap();
    assert_eq!(first.subscriptions.len(), 20);
    assert_eq!(first.subscriptions[0].id, "friction-00");
    assert_eq!(first.next_after.as_deref(), Some("friction-19"));
    let last = store
        .list_papercut_hook_subscriptions(project, first.next_after.as_deref())
        .unwrap();
    assert!(last.next_after.is_none());
    assert_eq!(last.subscriptions.len(), 1);
    assert_eq!(last.subscriptions[0].id, "friction-20");
    assert!(!last.subscriptions[0].enabled);
    assert_eq!(last.subscriptions[0].threshold, 10);
}
