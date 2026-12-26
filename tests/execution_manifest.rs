// @feature execution
// @spec docs/features/execution.md
// @boundary test-cli-json: inspect the public JSON response from the CLI.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const COMMAND_MANIFEST: &str = r#"
version = 1

[runner]
name = "fixture"

[projects.backend]
path = "/approved/backend"
project_id = "backend-id"

[capabilities.run-tests]
type = "command"
program = "/does-not-exist"
args = ["test"]
projects = ["backend"]
source_allowlist = ["test-sender"]
input_schema = "inputs.json"
approval = "required"
execution_profile = "restricted-development"
timeout_seconds = 60
"#;

fn validate(manifest: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["--config", "/does-not-exist", "execution", "validate"])
        .arg(manifest)
        .output()
        .unwrap()
}

#[test]
fn execution_manifest_validation_is_offline_and_pins_inputs() {
    let fixture = tempfile::tempdir().unwrap();
    let manifest = fixture.path().join("capabilities.toml");
    let schema = fixture.path().join("inputs.json");
    fs::write(&manifest, COMMAND_MANIFEST).unwrap();
    fs::write(&schema, r#"{"type":"object"}"#).unwrap();
    let first = validate(&manifest);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let summary: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(summary["enabled"], false);
    assert!(summary["revision"].is_string());
    assert_eq!(first.stdout, validate(&manifest).stdout);
    assert!(!String::from_utf8_lossy(&first.stdout).contains("/does-not-exist"));

    fs::write(&schema, r#"{"type":"object","maxProperties":3}"#).unwrap();
    let changed = validate(&manifest);
    assert!(changed.status.success());
    assert_ne!(first.stdout, changed.stdout);

    for invalid in [r#"{"$ref":"file:///etc/passwd"}"#, r#"{"type":"unknown"}"#] {
        fs::write(&schema, invalid).unwrap();
        assert!(!validate(&manifest).status.success(), "accepted {invalid}");
    }
    fs::write(&schema, r#"{"type":"object"}"#).unwrap();
    fs::write(
        &manifest,
        COMMAND_MANIFEST.replace("backend\"]", "other\"]"),
    )
    .unwrap();
    assert!(!validate(&manifest).status.success());
}

#[test]
fn agent_manifests_require_approval_for_user_instructions_or_pin_a_template() {
    let fixture = tempfile::tempdir().unwrap();
    let manifest = fixture.path().join("capabilities.toml");
    fs::write(fixture.path().join("inputs.json"), r#"{"type":"object"}"#).unwrap();
    let agent = COMMAND_MANIFEST.replace(
        "type = \"command\"\nprogram = \"/does-not-exist\"\nargs = [\"test\"]",
        "type = \"agent\"\nprovider = \"codex\"\ninstruction_source = \"authenticated_user\"",
    );
    fs::write(&manifest, &agent).unwrap();
    let valid_agent = validate(&manifest);
    assert!(
        valid_agent.status.success(),
        "{}",
        String::from_utf8_lossy(&valid_agent.stderr)
    );
    fs::write(&manifest, agent.replace("required", "automatic")).unwrap();
    assert!(!validate(&manifest).status.success());

    let template = agent.replace(
        "instruction_source = \"authenticated_user\"",
        "instruction_source = \"local_template\"\ninstruction_template = \"instruction.txt\"",
    );
    fs::write(
        &manifest,
        format!("{template}\nremote_program = \"/bin/sh\""),
    )
    .unwrap();
    assert!(!validate(&manifest).status.success());
    fs::write(&manifest, template).unwrap();
    assert!(!validate(&manifest).status.success());
    let instruction = fixture.path().join("instruction.txt");
    fs::write(&instruction, "Run the relevant tests.").unwrap();
    let pinned = validate(&manifest);
    assert!(pinned.status.success());
    fs::write(&instruction, "Run the lint checks.").unwrap();
    let repinned = validate(&manifest);
    assert!(repinned.status.success());
    assert_ne!(pinned.stdout, repinned.stdout);
}

#[test]
fn provider_egress_requires_a_pinned_adapter_and_exact_approval() {
    let fixture = tempfile::tempdir().unwrap();
    let manifest = fixture.path().join("capabilities.toml");
    fs::write(fixture.path().join("inputs.json"), r#"{"type":"object"}"#).unwrap();
    fs::write(
        fixture.path().join("instruction.txt"),
        "Summarize the approved workspace.",
    )
    .unwrap();
    let agent = COMMAND_MANIFEST.replace(
        "type = \"command\"\nprogram = \"/does-not-exist\"\nargs = [\"test\"]",
        "type = \"agent\"\nprovider = \"codex\"\ninstruction_source = \"local_template\"\ninstruction_template = \"instruction.txt\"",
    );
    let egress = r#"
[agent_adapters]
codex = "/fixture/codex"
[agent_egress.codex]
model = "fixture-model"
credential_file = "/private/runner/provider-key"
request_limit = 3
"#;
    let valid = format!("{agent}\n{egress}");
    fs::write(&manifest, &valid).unwrap();
    let response = validate(&manifest);
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    assert!(!String::from_utf8_lossy(&response.stdout).contains("provider-key"));

    for (original, changed, diagnostic) in [
        (
            "approval = \"required\"",
            "approval = \"automatic\"",
            "requires local approval",
        ),
        (
            "codex = \"/fixture/codex\"",
            "claude = \"/fixture/claude\"",
            "requires an installed agent adapter",
        ),
        (
            "/private/runner/provider-key",
            "relative-provider-key",
            "absolute credential file",
        ),
    ] {
        fs::write(&manifest, valid.replace(original, changed)).unwrap();
        let response = validate(&manifest);
        assert!(!response.status.success());
        assert!(String::from_utf8_lossy(&response.stderr).contains(diagnostic));
    }
}
