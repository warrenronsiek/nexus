// @feature execution
// @spec docs/features/execution.md
// @boundary provider-gateway-fixture: exercise sandbox networking with a disposable credential.
use super::{
    agents::write_agent_manifest, approve_fixture, json_output, queue_fixture_with_inputs,
    run_command, run_lease_command,
};
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

const ADAPTER: &str = r#"
#include <arpa/inet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *key = getenv("NEXUS_PROVIDER_GATEWAY_TOKEN");
    if (key == NULL || getenv("OPENAI_API_KEY") != NULL || getenv("NEXUS_SECRET") != NULL) return 10;
    if (fopen(CREDENTIAL_PATH, "r") != NULL) return 11;
    int port = 0;
    for (int i = 1; i < argc && port == 0; i++) {
        sscanf(argv[i], "model_providers.nexus_gateway.base_url=\"http://127.0.0.1:%d/v1\"", &port);
    }
    if (port <= 0 || port > 65535) return 12;
    int socket_fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in address = { .sin_family = AF_INET, .sin_port = htons(port) };
    inet_pton(AF_INET, "127.0.0.1", &address.sin_addr);
    if (socket_fd < 0 || connect(socket_fd, (struct sockaddr *)&address, sizeof(address)) != 0) return 13;
    char request[512];
    const char *body = "{\"model\":\"forbidden-model\"}";
    int bytes = snprintf(request, sizeof(request),
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer %s\r\n"
        "Content-Type: application/json\r\nConnection: close\r\nContent-Length: %zu\r\n\r\n%s",
        key, strlen(body), body);
    if (bytes < 0 || bytes >= (int)sizeof(request) || write(socket_fd, request, bytes) != bytes) return 14;
    char response[512] = {0};
    int read_bytes = read(socket_fd, response, sizeof(response) - 1);
    close(socket_fd);
    if (read_bytes < 12 || strncmp(response, "HTTP/1.1 400", 12) != 0) return 15;
    FILE *marker = fopen("verified-gateway", "w");
    if (marker == NULL) return 16;
    fputs("wrong-model-denied", marker);
    if (fclose(marker) != 0) return 17;
    fputs("{\"type\":\"turn.completed\"}\n", stdout);
    return 0;
}
"#;

#[test]
#[cfg_attr(
    target_os = "linux",
    ignore = "requires provisioned bubblewrap user namespaces"
)]
fn an_approved_agent_reaches_its_gateway_without_reading_the_provider_credential() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let workspace = root.join("workspace");
    let state = root.join("private");
    let database = root.join("queue.db");
    fs::create_dir(&workspace).unwrap();
    let revision = install_gateway_policy(&root, &workspace, &state);
    let (fence, _) = queue_fixture_with_inputs(
        &database,
        &root,
        &revision,
        json!({"transcript":"Verify the local gateway."}),
    );
    let invoke = || {
        run_lease_command(&state, &database, &fence)
            .output()
            .unwrap()
    };
    let marker = workspace.join("verified-gateway");
    assert!(!invoke().status.success());
    assert!(!marker.exists());
    assert_provider_review(&root, &state);
    approve_fixture(&root, &state);
    let result = json_output(invoke());
    assert_eq!(result["outcome"], "succeeded", "{result}");
    assert_eq!(fs::read_to_string(marker).unwrap(), "wrong-model-denied");
}

fn assert_provider_review(root: &Path, state: &Path) {
    let assignment = root.join("assignment.json");
    let reviewed = run_command(&[
        "check-assignment",
        "--state-dir",
        state.to_str().unwrap(),
        assignment.to_str().unwrap(),
    ]);
    assert_eq!(
        reviewed["provider_egress"],
        json!({"provider": "codex", "model": "local-fixture-model", "request_limit": 1})
    );
}

fn install_gateway_policy(root: &Path, workspace: &Path, state: &Path) -> String {
    let credential = root.join("credential");
    fs::write(&credential, "synthetic-upstream-key-only").unwrap();
    fs::set_permissions(&credential, fs::Permissions::from_mode(0o600)).unwrap();
    let adapter = compile_adapter(root, &credential);
    let manifest = write_agent_manifest(root, workspace, &adapter, "codex", "authenticated_user");
    let mut contents = fs::read_to_string(&manifest).unwrap();
    contents.push_str(&format!(
        r#"
[agent_egress.codex]
model = "local-fixture-model"
credential_file = {credential:?}
request_limit = 1
"#
    ));
    fs::write(&manifest, contents).unwrap();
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

fn compile_adapter(root: &Path, credential: &Path) -> std::path::PathBuf {
    let source = root.join("gateway-probe.c");
    let adapter = root.join("gateway-probe");
    fs::write(&source, ADAPTER).unwrap();
    assert!(Command::new("cc")
        .arg(&source)
        .arg(format!("-DCREDENTIAL_PATH={credential:?}"))
        .arg("-o")
        .arg(&adapter)
        .status()
        .unwrap()
        .success());
    adapter
}
