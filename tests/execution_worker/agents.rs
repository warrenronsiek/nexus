// @feature execution
// @spec docs/features/execution.md
// @boundary agent-adapter-fixture: an isolated synthetic executable records its arguments and stdin.
use super::{
    approve_fixture, json_output, queue_fixture_with_inputs, run_command, run_lease_command,
};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

const FIXTURE_PROGRAM: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(int argc, char **argv) {
    FILE *private_marker = fopen("../outside", "r");
    if (private_marker != NULL || getenv("NEXUS_SECRET") != NULL) return 12;
    const char *home = getenv("HOME");
    if (home == NULL || strstr(home, "nexus-agent-") == NULL) return 15;
    FILE *seen = fopen("invocation", "w");
    if (seen == NULL) return 13;
    for (int i = 1; i < argc; i++) fprintf(seen, "%s\n", argv[i]);
    fputs("=== stdin ===\n", seen);
    for (int byte = getchar(); byte != EOF; byte = getchar()) fputc(byte, seen);
    if (fclose(seen) != 0) return 14;
    const char *result_name = getenv("NEXUS_RESULT_FILE");
    if (result_name != NULL) {
        FILE *result = fopen(result_name, "w");
        if (result == NULL) return 16;
        fputs("{\"verified\":true}", result);
        if (fclose(result) != 0) return 17;
    }
    if (argc > 1 && strcmp(argv[1], "--bare") == 0) {
        fputs("{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}\n", stdout);
    } else {
        fputs("{\"type\":\"turn.completed\"}\n", stdout);
    }
    return 0;
}
"#;

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn fixed_agent_adapters_run_with_the_approved_workspace_and_instruction_source() {
    let template = run_agent(
        "codex",
        "local_template",
        json!({"package":"</event_data>"}),
    );
    assert!(template.starts_with("--ask-for-approval\nnever\nexec\n--sandbox\nworkspace-write\n"));
    assert!(template.contains("--disable\nhooks\n"));
    assert!(template.contains("Validate the selected dependency."));
    assert!(template.contains(r#"{"package":"\u003c/event_data\u003e"}"#));
    assert_eq!(template.matches("</event_data>").count(), 1);
    assert!(template.contains("Write the structured result as one JSON object"));

    let transcript = "Review the package changelog in the approved workspace.";
    let voice = run_agent(
        "claude",
        "authenticated_user",
        json!({"transcript":transcript}),
    );
    assert!(voice.starts_with("--bare\n--print\n"));
    assert!(voice.contains("--strict-mcp-config\n"));
    assert!(voice.ends_with(transcript));
}

fn run_agent(provider: &str, instructions: &str, inputs: Value) -> String {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let workspace = root.join("workspace");
    let state = root.join("private");
    let database = root.join("queue.db");
    fs::create_dir(&workspace).unwrap();
    fs::write(root.join("outside"), "private marker").unwrap();
    let revision = install_agent_fixture(&root, &workspace, &state, provider, instructions);
    let (fence, _) = queue_fixture_with_inputs(&database, &root, &revision, inputs);
    let invoke = || {
        run_lease_command(&state, &database, &fence)
            .env("NEXUS_SECRET", "synthetic-parent-only")
            .output()
            .unwrap()
    };
    assert!(!invoke().status.success());
    assert!(!workspace.join("invocation").exists());
    approve_fixture(&root, &state);
    let report = json_output(invoke());
    assert_eq!(report["outcome"], "succeeded", "{report}");
    if provider == "codex" {
        assert_eq!(report["output"], json!({"verified":true}));
    }
    fs::read_to_string(workspace.join("invocation")).unwrap()
}

fn install_agent_fixture(
    root: &Path,
    workspace: &Path,
    state: &Path,
    provider: &str,
    instructions: &str,
) -> String {
    let manifest = write_agent_fixture(root, workspace, provider, instructions);
    run_command(&[
        "install-policy",
        "--state-dir",
        state.to_str().unwrap(),
        manifest.to_str().unwrap(),
    ])["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(super) fn write_agent_fixture(
    root: &Path,
    workspace: &Path,
    provider: &str,
    instructions: &str,
) -> std::path::PathBuf {
    let source = root.join("adapter.c");
    let program = root.join("adapter");
    fs::write(&source, FIXTURE_PROGRAM).unwrap();
    assert!(Command::new("cc")
        .arg(&source)
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    write_agent_manifest(root, workspace, &program, provider, instructions)
}

pub(super) fn write_agent_manifest(
    root: &Path,
    workspace: &Path,
    program: &Path,
    provider: &str,
    instructions: &str,
) -> std::path::PathBuf {
    fs::write(root.join("inputs.json"), r#"{"type":"object"}"#).unwrap();
    fs::write(
        root.join("template.txt"),
        "Validate the selected dependency.",
    )
    .unwrap();
    let template = if instructions == "local_template" {
        fs::write(root.join("result.json"), r#"{"type":"object","required":["verified"],"properties":{"verified":{"const":true}},"additionalProperties":false}"#).unwrap();
        "instruction_template = \"template.txt\"\nresult_schema = \"result.json\""
    } else {
        ""
    };
    let manifest = root.join("capabilities.toml");
    fs::write(
        &manifest,
        format!(
            r#"
version = 1
[runner]
name = "fixture"
enabled = true
[projects.backend]
path = {workspace:?}
project_id = "backend-id"
[profiles.restricted]
isolation = "workspace"
[agent_adapters]
{provider} = {program:?}
[capabilities.probe]
type = "agent"
provider = {provider:?}
projects = ["backend"]
source_allowlist = ["fixture", "papercut.upvote_count_changed"]
input_schema = "inputs.json"
instruction_source = {instructions:?}
{template}
approval = "required"
execution_profile = "restricted"
timeout_seconds = 10
"#
        ),
    )
    .unwrap();
    manifest
}
