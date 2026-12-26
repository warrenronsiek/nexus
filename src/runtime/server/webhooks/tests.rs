// @feature hooks
// @spec docs/features/hooks.md
// @boundary test-webhooks: verify authenticated raw HTTP bytes produce one durable scoped receipt.
use super::*;
use crate::{
    execution::{check_assignment, install_policy, RunnerOffer},
    persistence::Store,
    Config,
};
use axum::http::HeaderMap;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    digest, hmac,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{fs, path::PathBuf};
use uuid::Uuid;

const SECRET: &str = "fixture-test-secret-unique-to-this-integration";
const EVENT: &str = r#"{"event_id":"fixture","project":"outside","text":"review the task"}"#;

#[tokio::test]
async fn exact_retries_survive_listener_restart_and_respect_queue_quota() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    let (url, server) = fixture.start(fixture.service()).await;
    let client = reqwest::Client::new();
    let send = |body: &'static str, headers| client.post(&url).headers(headers).body(body).send();

    let unsigned = client
        .post(&url)
        .bearer_auth("fixture-admin")
        .body(EVENT)
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
    let wrong = send(EVENT, github("{}")).await.unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let mut retried_headers = github(EVENT);
    retried_headers.insert("x-github-delivery", "unsigned-identifier".parse().unwrap());
    let (first, retry) = tokio::join!(send(EVENT, github(EVENT)), send(EVENT, retried_headers));
    let receipt = check_duplicate_receipts(first.unwrap(), retry.unwrap()).await;
    assert_invalid_github(&client, &url).await;
    assert_scoped_run(&fixture, receipt);
    fill_queue(&client, &url).await;
    assert_eq!(
        accepted(send(EVENT, github(EVENT)).await.unwrap()).await,
        receipt
    );
    server.abort();

    let (url, server) = fixture.start(fixture.service()).await;
    let retried = client
        .post(url)
        .headers(github(EVENT))
        .body(EVENT)
        .send()
        .await
        .unwrap();
    assert_eq!(accepted(retried).await, receipt);
    server.abort();
    assert_retarget_denied(&fixture, &client).await;
}

async fn assert_retarget_denied(fixture: &Fixture, client: &reqwest::Client) {
    let path = fixture.root.join("hook.toml");
    let manifest = fs::read_to_string(&path)
        .unwrap()
        .replace("id = \"fixture\"", "id = \"new-hook\"");
    fs::write(path, manifest).unwrap();
    let (url, server) = fixture.start(fixture.service()).await;
    let reply = client
        .post(url)
        .headers(github(EVENT))
        .body(EVENT)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::CONFLICT);
    server.abort();
}

async fn assert_invalid_github(client: &reqwest::Client, url: &str) {
    let conflict = r#"{"event_id":"fixture","text":"other instruction"}"#;
    assert_eq!(
        client
            .post(url)
            .headers(github(conflict))
            .body(conflict)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        client
            .post(url)
            .headers(github("{}"))
            .body("{}")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let service = reqwest::Url::parse(url).unwrap();
    let response = client
        .post(service.join("/v1/runner/jobs").unwrap())
        .headers(github(EVENT))
        .body(EVENT)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

fn assert_scoped_run(fixture: &Fixture, receipt: Uuid) {
    let stored = fixture
        .store()
        .inspect_execution(&fixture.project, receipt)
        .unwrap()
        .unwrap();
    assert_eq!(stored.actions.len(), 1);
    assert_exact_approval(fixture, &stored.actions[0].policy_revision);
    assert!(fixture
        .store()
        .inspect_execution("outside", receipt)
        .unwrap()
        .is_none());
}

fn assert_exact_approval(fixture: &Fixture, revision: &str) {
    let offer = RunnerOffer {
        runner: "fixture".into(),
        project_id: fixture.project.clone(),
        project: "backend".into(),
        capability: "review".into(),
        policy_revision: revision.into(),
    };
    let assignment = fixture
        .store()
        .lease_execution(&offer, Utc::now())
        .unwrap()
        .unwrap()
        .assignment;
    let input = fixture.root.join("assignment.json");
    fs::write(&input, serde_json::to_vec(&assignment).unwrap()).unwrap();
    let review = check_assignment(&fixture.root.join("policy"), &input).unwrap();
    let view = serde_json::to_value(review).unwrap();
    assert_eq!(view["decision"], "approval_required");
    assert_eq!(view["assignment"]["inputs"]["text"], "review the task");
    assert_eq!(view["assignment"]["project"], "backend");
}

async fn fill_queue(client: &reqwest::Client, url: &str) {
    for ordinal in 0..32 {
        let body = EVENT.replace("fixture", &format!("queued-{ordinal}"));
        let reply = client
            .post(url)
            .headers(github(&body))
            .body(body)
            .send()
            .await
            .unwrap();
        let expected = if ordinal < 31 {
            StatusCode::ACCEPTED
        } else {
            StatusCode::TOO_MANY_REQUESTS
        };
        assert_eq!(reply.status(), expected);
    }
}

#[tokio::test]
async fn signed_http_profile_binds_target_content_and_time() {
    let key = Ed25519KeyPair::from_seed_unchecked(&[27; 32]).unwrap();
    let fixture = Fixture::new(
        "ed25519",
        &format!(
            "key_id = \"fixture-key\"\npublic_key = \"{}\"\nauthority = \"hooks.example.test\"",
            STANDARD.encode(key.public_key().as_ref())
        ),
    );
    let (url, server) = fixture.start(fixture.service()).await;
    let client = reqwest::Client::new();
    let now = Utc::now().timestamp();
    let path = fixture.request_path();
    let accepted_headers = signed(&key, EVENT, &path, now, now + 240);
    let send = |headers, body: &'static str| client.post(&url).headers(headers).body(body).send();
    let first = send(accepted_headers.clone(), EVENT).await.unwrap();
    let receipt = accepted(first).await;
    let repeat = send(accepted_headers.clone(), EVENT).await.unwrap();
    assert_eq!(accepted(repeat).await, receipt);
    assert_eq!(
        send(accepted_headers.clone(), "{}").await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_invalid_ed25519(&client, &url, &key, now, accepted_headers).await;
    server.abort();
}

async fn assert_invalid_ed25519(
    client: &reqwest::Client,
    url: &str,
    key: &Ed25519KeyPair,
    now: i64,
    accepted_headers: HeaderMap,
) {
    let path = reqwest::Url::parse(url).unwrap();
    let path = path.path();
    let invalid = [
        signed(key, EVENT, "/v1/hooks/another", now, now + 240),
        signed(key, EVENT, path, now - 300, now - 1),
        signed(key, EVENT, path, now + 120, now + 240),
        signed(key, EVENT, path, now, now + 600),
    ];
    for headers in invalid {
        assert_eq!(
            client
                .post(url)
                .headers(headers)
                .body(EVENT)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let mut wrong_host = accepted_headers;
    wrong_host.insert(header::HOST, "other.example.test".parse().unwrap());
    assert_eq!(
        client
            .post(url)
            .headers(wrong_host)
            .body(EVENT)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn disabled_manifest_and_oversized_body_do_not_enqueue() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    let path = fixture.root.join("hook.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(path, manifest.replace("enabled = true", "enabled = false")).unwrap();
    let (url, server) = fixture.start(fixture.service()).await;
    let client = reqwest::Client::new();
    let oversized = "x".repeat(MAX_EVENT_BYTES + 1);
    for (body, expected) in [
        (EVENT, StatusCode::UNPROCESSABLE_ENTITY),
        (oversized.as_str(), StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let reply = client
            .post(&url)
            .headers(github(body))
            .body(body.to_owned())
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), expected);
    }
    server.abort();
}

#[tokio::test]
async fn webhook_denials_hide_unconfigured_sources_and_reject_non_json_media() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    let (configured, listener) = fixture.start(fixture.service()).await;
    let unconfigured = reqwest::Url::parse(&configured)
        .unwrap()
        .join("/v1/hooks/unconfigured")
        .unwrap();
    let client = reqwest::Client::new();
    for url in [&configured, unconfigured.as_str()] {
        let response = client.post(url).body(EVENT).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let response = client
            .post(url)
            .headers(github(EVENT))
            .header(header::CONTENT_TYPE, "text/plain")
            .body(EVENT)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    listener.abort();
}

#[tokio::test]
async fn public_ingress_rejects_automatic_capabilities_at_startup() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    fixture.install("automatic");
    let result = WebhookListener::bind("127.0.0.1:0".parse().unwrap(), &fixture.root).await;
    assert!(matches!(result, Err(error) if error.to_string().contains("require local approval")));
}

async fn check_duplicate_receipts(first: reqwest::Response, retry: reqwest::Response) -> Uuid {
    let first = receipt(first).await;
    let retry = receipt(retry).await;
    assert_eq!(first["run_id"], retry["run_id"]);
    assert_ne!(first["duplicate"], retry["duplicate"]);
    first["run_id"].as_str().unwrap().parse().unwrap()
}

async fn receipt(reply: reqwest::Response) -> serde_json::Value {
    assert_eq!(reply.status(), StatusCode::ACCEPTED);
    reply.json().await.unwrap()
}

async fn accepted(reply: reqwest::Response) -> Uuid {
    assert_eq!(reply.status(), StatusCode::ACCEPTED);
    let body: serde_json::Value = reply.json().await.unwrap();
    body["run_id"].as_str().unwrap().parse().unwrap()
}

fn github(body: &str) -> HeaderMap {
    let key = hmac::Key::new(hmac::HMAC_SHA256, SECRET.as_bytes());
    let tag = hmac::sign(&key, body.as_bytes());
    let hex: String = tag
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-hub-signature-256",
        format!("sha256={hex}").parse().unwrap(),
    );
    headers
}

fn signed(key: &Ed25519KeyPair, body: &str, path: &str, created: i64, expires: i64) -> HeaderMap {
    let authority = "hooks.example.test";
    let encoded = STANDARD.encode(digest::digest(&digest::SHA256, body.as_bytes()));
    let content_digest = format!("sha-256=:{encoded}:");
    let components = r#"("@method" "@authority" "@path" "content-digest")"#;
    let params = format!(
        "{components};created={created};expires={expires};keyid=\"fixture-key\";alg=\"ed25519\""
    );
    let base = format!(
        "\"@method\": POST\n\"@authority\": {authority}\n\"@path\": {path}\n\"content-digest\": {content_digest}\n\"@signature-params\": {params}"
    );
    let signature = STANDARD.encode(key.sign(base.as_bytes()).as_ref());
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, authority.parse().unwrap());
    headers.insert("content-digest", content_digest.parse().unwrap());
    headers.insert("signature-input", format!("sig1={params}").parse().unwrap());
    headers.insert("signature", format!("sig1=:{signature}:").parse().unwrap());
    headers
}

struct Fixture {
    _directory: tempfile::TempDir,
    root: PathBuf,
    project: String,
}

impl Fixture {
    fn new(scheme: &str, settings: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap().join("ingress");
        crate::private_state::directory_at(&root).unwrap();
        let project = format!("webhook-{}", Uuid::new_v4());
        let fixture = Self {
            _directory: directory,
            root,
            project,
        };
        fixture.write_settings(scheme, settings);
        fixture.install("required");
        fixture
    }

    fn request_path(&self) -> String {
        format!("/v1/hooks/{}", self.project)
    }

    fn write_settings(&self, scheme: &str, settings: &str) {
        fs::write(self.root.join("event.json"), r#"{"type":"object","required":["event_id","text"],"properties":{"event_id":{"type":"string","maxLength":128},"text":{"type":"string","maxLength":200},"project":{"type":"string","maxLength":100}},"additionalProperties":false}"#).unwrap();
        fs::write(self.root.join("action.json"), r#"{"type":"object","required":["text"],"properties":{"text":{"type":"string","maxLength":200}},"additionalProperties":false}"#).unwrap();
        fs::write(
            self.root.join("hook.toml"),
            r#"
version = 1
id = "fixture"
enabled = true
[trigger]
type = "webhook"
source = "{source}"
schema = "./event.json"
idempotency_key = "/event_id"
[[actions]]
capability = "review"
project = "backend"
[actions.inputs]
text = { event = "/text" }
"#
            .replace("{source}", &self.project),
        )
        .unwrap();
        let content = format!(
            "[sources.{}]\nmanifest = {:?}\npolicy_dir = {:?}\n[sources.{}.signature]\ntype = \"{scheme}\"\n{settings}\n",
            self.project,
            self.root.join("hook.toml"),
            self.root.join("policy"),
            self.project,
        );
        crate::private_state::write(&self.root.join("sources.toml"), content.as_bytes()).unwrap();
    }

    fn install(&self, approval: &str) {
        let policy = self.root.join("capabilities.toml");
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
project_id = "{}"
[capabilities.review]
type = "command"
program = "/bin/echo"
projects = ["backend"]
source_allowlist = ["{}"]
input_schema = "action.json"
approval = "{approval}"
execution_profile = "restricted"
timeout_seconds = 10
"#,
                self.project, self.project
            ),
        )
        .unwrap();
        install_policy(&self.root.join("policy"), &policy).unwrap();
    }

    async fn start(
        &self,
        service: Arc<NexusService>,
    ) -> (String, tokio::task::JoinHandle<Result<()>>) {
        let listener = WebhookListener::bind("127.0.0.1:0".parse().unwrap(), &self.root)
            .await
            .unwrap();
        let address = listener.socket.local_addr().unwrap();
        (
            format!("http://{address}{}", self.request_path()),
            tokio::spawn(listener.serve(service)),
        )
    }

    fn service(&self) -> Arc<NexusService> {
        let mut loaded = Config::load(None, None).unwrap();
        loaded.config.storage.database_path = self.root.join("test.db");
        #[cfg(feature = "sqlite")]
        let service = NexusService::new(loaded).unwrap();
        #[cfg(feature = "postgres")]
        let service = NexusService::connect(loaded, &fixture_url()).unwrap();
        Arc::new(service)
    }

    fn store(&self) -> Store {
        #[cfg(feature = "sqlite")]
        let store = Store::open(&self.root.join("test.db")).unwrap();
        #[cfg(feature = "postgres")]
        let store = Store::connect(&fixture_url()).unwrap();
        store
    }
}

#[cfg(feature = "postgres")]
fn fixture_url() -> String {
    std::env::var("NEXUS_TEST_DATABASE_URL").expect("disposable PostgreSQL test database")
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn local_daemon_accepts_signed_webhooks_into_its_sqlite_queue() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = reserve.local_addr().unwrap();
    drop(reserve);
    let daemon = local_daemon(&fixture, address).await;
    let request = reqwest::Client::new()
        .post(format!("http://{address}{}", fixture.request_path()))
        .headers(github(EVENT))
        .body(EVENT)
        .send()
        .await
        .unwrap();
    let run = accepted(request).await;
    assert!(fixture
        .store()
        .inspect_execution(&fixture.project, run)
        .unwrap()
        .is_some());
    daemon.abort();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn unavailable_local_ingress_leaves_unix_coordination_available() {
    let fixture = Fixture::new("github", &format!("secret = \"{SECRET}\""));
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let daemon = local_daemon(&fixture, occupied.local_addr().unwrap()).await;
    let status = crate::runtime::daemon::request(
        &fixture.root.join("daemon.sock"),
        &crate::coordination::api::ServiceRequest::Status,
    )
    .await
    .unwrap();
    assert_eq!(status["ok"], true);
    daemon.abort();
}

#[cfg(feature = "sqlite")]
async fn local_daemon(
    fixture: &Fixture,
    listen: SocketAddr,
) -> tokio::task::JoinHandle<Result<()>> {
    let path = fixture.root.join("daemon.toml");
    let socket = fixture.root.join("daemon.sock");
    fs::write(
        &path,
        format!(
            r#"
[storage]
database_path = {:?}

[runtime]
socket_path = {socket:?}
lock_path = {:?}

[runtime.webhook]
listen = "{listen}"
sources_dir = {:?}
"#,
            fixture.root.join("test.db"),
            fixture.root.join("daemon.lock"),
            fixture.root
        ),
    )
    .unwrap();
    let config = Config::load(Some(&path), None).unwrap();
    let daemon = tokio::spawn(crate::runtime::daemon::serve(config));
    tokio::time::timeout(Duration::from_secs(5), async {
        while tokio::net::UnixStream::connect(&socket).await.is_err() {
            assert!(
                !daemon.is_finished(),
                "fixture daemon stopped before publishing the socket"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    daemon
}
