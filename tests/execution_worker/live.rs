// @feature execution
// @spec docs/features/execution.md
// @boundary live-command-fixture: controlled stdout and a database scoped to a temporary runner.
use super::*;

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn running_command_logs_are_visible_in_sqlite_before_completion() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let project = root.join("project");
    let state = root.join("private");
    let database = root.join("queue.db");
    let outside = root.join("outside");
    fs::create_dir(&project).unwrap();
    fs::write(&outside, "fixture marker").unwrap();
    let revision = install_configured_probe(
        &root,
        &project,
        &state,
        &outside,
        ProbeOptions {
            delay: "printf first; while [ \"$SECONDS\" -lt 5 ]; do :; done;",
            retain_logs: true,
        },
    );
    let (fence, run) = queue_approved_fixture(&database, &root, &revision);
    approve_fixture(&root, &state);
    let child = run_lease_command(&state, &database, &fence)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    assert_live_then_complete(child, &database, run);
}

fn assert_live_then_complete(child: std::process::Child, database: &Path, run: uuid::Uuid) {
    let mut store = Store::open(database).unwrap();
    let attempt = wait_for_first_log(&mut store, run);
    let result = json_output(child.wait_with_output().unwrap());
    assert_eq!(result["outcome"], "succeeded");
    let entries = store
        .read_execution_logs("backend-id", attempt, None, Utc::now())
        .unwrap()
        .entries;
    let stdout = entries
        .into_iter()
        .filter(|entry| entry.chunk.stream == nexus::execution::ExecutionStream::Stdout)
        .map(|entry| entry.chunk.text)
        .collect::<String>();
    assert_eq!(stdout, "firstisolated");
}

fn wait_for_first_log(store: &mut Store, run: uuid::Uuid) -> uuid::Uuid {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "live log was never observed"
        );
        let report = store.inspect_execution("backend-id", run).unwrap().unwrap();
        let action = &report.actions[0];
        let id = action.attempt.as_ref().unwrap().id;
        let logs = store
            .read_execution_logs("backend-id", id, None, Utc::now())
            .unwrap();
        if let Some(entry) = logs
            .entries
            .iter()
            .find(|entry| entry.chunk.stream == nexus::execution::ExecutionStream::Stdout)
        {
            assert_eq!(entry.chunk.text, "first");
            assert!(matches!(
                action.state,
                nexus::execution::ExecutionState::Running
            ));
            return id;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
