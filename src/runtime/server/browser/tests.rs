// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature runtime
// @feature observability-ui
// @spec docs/features/runtime.md
// @spec docs/features/observability-ui.md
// @boundary browser-read-fixture: JSON envelopes exercise the closed browser read decoder.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

#[test]
fn credentials_store_only_a_salted_private_verifier() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("credentials.json");
    let password = b"an independent long password";
    configure_credentials(&path, "viewer", password).unwrap();
    let first = std::fs::read_to_string(&path).unwrap();
    assert!(!first.contains(std::str::from_utf8(password).unwrap()));
    assert!(first.contains("argon2id"));
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    configure_credentials(&path, "viewer", password).unwrap();
    assert_ne!(
        first,
        std::fs::read_to_string(&path).unwrap(),
        "password salts were reused"
    );
    assert!(credentials::Credentials::load(&path)
        .unwrap()
        .unwrap()
        .verifies("viewer", password));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(BrowserConfig::load(&path, None).is_err());
}

#[test]
fn credentials_reject_symlinks_and_password_file_overexposure() {
    let temporary = tempfile::tempdir().unwrap();
    let target = temporary.path().join("credentials.json");
    configure_credentials(&target, "viewer", b"an independent long password").unwrap();
    let link = temporary.path().join("link.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(configure_credentials(&link, "viewer", b"a replacement long password").is_err());
    assert!(BrowserConfig::load(&link, None).is_err());
    let password = temporary.path().join("password");
    std::fs::write(&password, b"an independent long password\r\n").unwrap();
    std::fs::set_permissions(&password, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        read_password_file(&password).unwrap(),
        b"an independent long password"
    );
    std::fs::set_permissions(&password, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read_password_file(&password).is_err());
}

#[test]
fn sessions_expire_revoke_and_remain_bounded() {
    let auth = auth::Auth::new(None);
    let now = Instant::now();
    let token = auth.create_session(now).unwrap();
    assert!(auth.authenticated(Some(&token), now));
    auth.revoke(Some(&token));
    assert!(!auth.authenticated(Some(&token), now));
    let token = auth.create_session(now).unwrap();
    assert!(!auth.authenticated(
        Some(&token),
        now + Duration::from_secs(auth::SESSION_SECONDS)
    ));
    for _ in 0..256 {
        assert!(auth.create_session(now).is_some());
    }
    assert!(auth.create_session(now).is_none());
    assert!(auth
        .create_session(now + Duration::from_secs(auth::SESSION_SECONDS))
        .is_some());
}

#[test]
fn login_hash_admission_and_attempt_history_are_bounded() {
    let auth = auth::Auth::new(None);
    let now = Instant::now();
    let one = auth.admit_login(now).unwrap();
    let two = auth.admit_login(now).unwrap();
    assert!(auth.admit_login(now).is_none());
    drop((one, two));
    for _ in 0..10 {
        drop(auth.admit_login(now).unwrap());
    }
    assert!(auth.admit_login(now).is_none());
    assert!(auth.admit_login(now + Duration::from_secs(60)).is_some());
}

#[test]
fn production_origin_requires_https_and_has_no_forwarded_configuration() {
    for origin in [
        "http://nexus.example",
        "https://user:password@nexus.example",
        "https://nexus.example/path",
        "https://nexus.example?q=yes",
    ] {
        assert!(
            origin::BrowserOrigin::parse(Some(origin)).is_err(),
            "accepted {origin}"
        );
    }
    let temporary = tempfile::tempdir().unwrap();
    assert!(!BrowserConfig::load(&temporary.path().join("absent"), None)
        .unwrap()
        .configured());
}

#[test]
fn browser_credential_and_password_files_reject_owner_execute_permissions() {
    let temporary = tempfile::tempdir().unwrap();
    let credentials = temporary.path().join("credentials.json");
    configure_credentials(&credentials, "viewer", b"a private browser password").unwrap();
    std::fs::set_permissions(&credentials, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        BrowserConfig::load(&credentials, None).is_err(),
        "verifier permissions exceeded 0600"
    );
    let password = temporary.path().join("password");
    std::fs::write(&password, b"a private browser password").unwrap();
    std::fs::set_permissions(&password, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        read_password_file(&password).is_err(),
        "password permissions exceeded 0600"
    );
}

#[test]
fn session_history_reads_are_closed_project_scoped_browser_kinds() {
    let prepare = |envelope: serde_json::Value| {
        serde_json::from_value::<read::ReadEnvelope>(envelope)
            .map_err(anyhow::Error::from)
            .and_then(|envelope| envelope.prepare(ContentPolicy::default()))
    };
    let (timeline, project) = prepare(serde_json::json!({
        "project_id": " project-a ",
        "query": {"kind": "coordination_session_timeline", "session_id": "session-1"}
    }))
    .unwrap();
    assert_eq!(project.as_deref(), Some("project-a"));
    assert!(matches!(
        timeline,
        ServiceRequest::SessionTimeline(query)
            if query.session_id == "session-1" && query.project_id.as_deref() == Some("project-a")
    ));
    let (index, _) = prepare(serde_json::json!({
        "project_id": "project-a",
        "query": {"kind": "coordination_session_index"}
    }))
    .unwrap();
    assert!(matches!(
        index,
        ServiceRequest::SessionIndex(query) if query.project_id.as_deref() == Some("project-a")
    ));

    for rejected in [
        serde_json::json!({"query": {"kind": "coordination_session_index"}}),
        serde_json::json!({"query": {"kind": "coordination_session_timeline", "session_id": "s"}}),
        serde_json::json!({"project_id": "p", "query": {"kind": "coordination_session_timeline"}}),
        serde_json::json!({"project_id": "p", "query": {"kind": "coordination_session_timeline", "session_id": ""}}),
        serde_json::json!({"project_id": "p", "query": {"kind": "coordination_session_index", "limit": 5}}),
    ] {
        assert!(prepare(rejected.clone()).is_err(), "{rejected}");
    }
}

#[test]
fn application_trace_reads_are_closed_project_scoped_and_content_is_opt_in() {
    use crate::agent_traces::TraceQuery;

    let prepare = |project, query, trace_content| {
        serde_json::from_value::<read::ReadEnvelope>(
            serde_json::json!({"project_id": project, "query": query}),
        )
        .map_err(anyhow::Error::from)
        .and_then(|envelope| {
            envelope.prepare(ContentPolicy {
                traces: trace_content,
                ..ContentPolicy::default()
            })
        })
    };
    let query = serde_json::json!({
        "kind": "trace_get", "application_id": "mail", "environment": "production",
        "trace_id": "conversation-1", "event_id": "event-1", "include_payload": true
    });
    for allowed in [false, true] {
        let (request, project) = prepare(Some("project-a"), query.clone(), allowed).unwrap();
        assert_eq!(project.as_deref(), Some("project-a"));
        assert!(matches!(request, ServiceRequest::Traces(read)
            if matches!(read.query, TraceQuery::Get { include_payload, event_id: Some(ref event_id), .. }
                if include_payload == allowed && event_id == "event-1")));
    }
    assert!(prepare(None, query.clone(), true).is_err());
    let mut injected = query;
    injected["project_id"] = serde_json::json!("other-project");
    assert!(prepare(Some("project-a"), injected, true).is_err());
    assert!(prepare(
        Some("project-a"),
        serde_json::json!({"kind":"trace_ingest"}),
        true
    )
    .is_err());
}

fn prepare_read(
    query: serde_json::Value,
    project: Option<&str>,
) -> Result<(ServiceRequest, Option<String>), serde_json::Error> {
    serde_json::from_value::<read::ReadEnvelope>(
        serde_json::json!({"project_id":project,"query":query}),
    )
    .and_then(|request| {
        request
            .prepare(ContentPolicy::default())
            .map_err(serde::de::Error::custom)
    })
}

#[test]
fn browser_execution_content_requires_an_explicit_server_opt_in() {
    let attempt_id = uuid::Uuid::new_v4();
    let input = serde_json::json!({"kind":"execution_logs", "attempt_id":attempt_id, "after":2});
    assert!(prepare_read(input.clone(), Some("project-a")).is_err());
    assert!(prepare_read(serde_json::json!({"kind":"execution_runs"}), None).is_err());
    assert!(prepare_read(
        serde_json::json!({"kind":"execution_cancel"}),
        Some("project-a")
    )
    .is_err());
    let envelope = serde_json::from_value::<read::ReadEnvelope>(serde_json::json!({
        "project_id":"project-a", "query":input
    }))
    .unwrap();
    let (request, project) = envelope
        .prepare(ContentPolicy {
            execution: true,
            ..ContentPolicy::default()
        })
        .unwrap();
    assert_eq!(project.as_deref(), Some("project-a"));
    assert!(
        matches!(request, ServiceRequest::Execution(read) if matches!(read.query,
        crate::coordination::api::ExecutionQuery::Logs { attempt_id: id, after: Some(2) } if id == attempt_id))
    );
}

#[test]
fn hook_subscriptions_require_a_project_and_reject_mutation_selectors() {
    let query = serde_json::json!({"kind":"hook_subscriptions","after":"fixture"});
    assert!(prepare_read(query.clone(), Some("project-a")).is_ok());
    assert!(prepare_read(query, None).is_err());
    let injected =
        serde_json::json!({"kind":"hook_subscriptions","after":"fixture","enabled":false});
    assert!(prepare_read(injected, Some("project-a")).is_err());
    assert!(prepare_read(serde_json::json!({"kind":"hook_apply"}), Some("project-a")).is_err());
}

#[test]
fn audit_browser_reads_are_scoped_and_closed() {
    assert!(prepare_read(
        serde_json::json!({"kind":"audit_list","filter":{"control_key":"review"}}),
        Some("audit")
    )
    .is_ok());
    assert!(prepare_read(
        serde_json::json!({"kind":"audit_get","run_id":"run-1","cutoff":12}),
        Some("audit")
    )
    .is_ok());
    assert!(prepare_read(serde_json::json!({"kind":"audit_list"}), None).is_err());
    assert!(prepare_read(
        serde_json::json!({"kind":"audit_append","record":{}}),
        Some("audit")
    )
    .is_err());
}

#[test]
fn runner_inventory_is_project_scoped_and_has_no_browser_mutations() {
    let cursor = "1a08944b-1678-461e-a1be-7c225e1b2322";
    let query = serde_json::json!({"kind":"runner_inventory","after":cursor});
    let (request, project) = prepare_read(query.clone(), Some("project-a")).unwrap();
    assert_eq!(project.as_deref(), Some("project-a"));
    assert!(
        matches!(request, ServiceRequest::Runners(query) if query.after.unwrap().to_string() == cursor)
    );
    assert!(prepare_read(query, None).is_err());
    for query in [
        serde_json::json!({"kind":"runner_inventory", "after":"invalid"}),
        serde_json::json!({"kind":"runner_inventory", "project_id":"unrelated"}),
        serde_json::json!({"kind":"runner_drain", "runner_id":cursor}),
    ] {
        assert!(prepare_read(query, Some("project-a")).is_err());
    }
}

#[test]
fn ticket_browser_reads_are_project_scoped_and_closed() {
    assert!(prepare_read(
        serde_json::json!({"kind":"ticket_search","filter":{"query":"receipt"}}),
        Some("project-a")
    )
    .is_ok());
    assert!(prepare_read(
        serde_json::json!({"kind":"ticket_get","ticket_id":"ticket-a","entry_id":"entry-a"}),
        Some("project-a")
    )
    .is_ok());
    assert!(prepare_read(
        serde_json::json!({"kind":"ticket_backlinks","target":{"kind":"audit_run","id":"run-a"}}),
        Some("project-a")
    )
    .is_ok());
    for rejected in [
        serde_json::json!({"kind":"ticket_search","filter":{"project_id":"other"}}),
        serde_json::json!({"kind":"ticket_create","title":"Write attempt"}),
        serde_json::json!({"kind":"ticket_get","ticket_id":""}),
    ] {
        assert!(prepare_read(rejected, Some("project-a")).is_err());
    }
    assert!(prepare_read(serde_json::json!({"kind":"ticket_search"}), None).is_err());
}
