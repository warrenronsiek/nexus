// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-fixture: inspect generated enrollment output and portable test records.
use chrono::{TimeDelta, Utc};
use nexus::persistence::Store;
use nexus::runner_identity::{RunnerAuthority, RunnerCertificateFingerprint, RunnerScope};
use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair, KeyUsagePurpose};
use rustls::pki_types::{pem::PemObject, CertificateDer};
use std::{os::unix::fs::PermissionsExt, path::Path, process::Command};

#[test]
fn invitation_and_certificate_are_scoped_and_revocable() {
    let state = tempfile::tempdir().unwrap();
    let mut store = registry(state.path());
    let authority = authority();
    let now = Utc::now();
    let scope = scope();
    let invite = store
        .invite_runner(&scope, now + TimeDelta::minutes(10), now)
        .unwrap();
    let expired = store
        .invite_runner(&scope, now + TimeDelta::seconds(1), now)
        .unwrap();
    let request = csr();
    assert!(store
        .enroll_runner(
            &authority,
            expired.token(),
            &request,
            now + TimeDelta::seconds(1)
        )
        .is_err());
    assert!(store
        .enroll_runner(&authority, invite.token(), "invalid CSR", now)
        .is_err());
    let issued = store
        .enroll_runner(&authority, invite.token(), &request, now)
        .unwrap();
    assert_eq!(issued.runner_id, invite.runner_id);
    assert!(store
        .enroll_runner(&authority, invite.token(), &request, now)
        .is_err());
    assert_membership(&mut store, &authority, issued, now);
}

#[test]
fn concurrent_enrollment_grants_one_client_only_certificate() {
    let fixture = tempfile::tempdir().unwrap();
    let mut first = registry(fixture.path());
    let mut second = registry(fixture.path());
    let authority = authority();
    let now = Utc::now();
    let invite = first
        .invite_runner(&scope(), now + TimeDelta::minutes(1), now)
        .unwrap();
    let request = privileged_request();
    let gate = std::sync::Barrier::new(2);
    let issued = std::thread::scope(|threads| {
        let enroll = |store: &mut Store| {
            gate.wait();
            store.enroll_runner(&authority, invite.token(), &request, now)
        };
        let a = threads.spawn(move || enroll(&mut first));
        let b = threads.spawn(move || enroll(&mut second));
        [a.join().unwrap(), b.join().unwrap()]
    });
    let certificates: Vec<_> = issued.into_iter().filter_map(Result::ok).collect();
    assert_eq!(certificates.len(), 1);
    let der = CertificateDer::from_pem_slice(certificates[0].certificate.as_bytes()).unwrap();
    let (_, leaf) = x509_parser::parse_x509_certificate(der.as_ref()).unwrap();
    assert!(!leaf.is_ca());
    let usage = leaf.extended_key_usage().unwrap().unwrap();
    assert!(usage.value.client_auth && !usage.value.server_auth);
}

#[test]
fn inventory_is_paginated_project_scoped_and_reports_control_state() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store = registry(fixture.path());
    let now = Utc::now();
    let project = format!("runner-inventory-{}", uuid::Uuid::new_v4());
    let mut scoped = scope();
    scoped.projects = vec![project.clone()];
    for _ in 0..22 {
        store
            .invite_runner(&scoped, now + TimeDelta::minutes(1), now)
            .unwrap();
    }

    let first = store.list_project_runners(&project, None, now).unwrap();
    assert_eq!(first.runners.len(), 20);
    let second = store
        .list_project_runners(&project, first.next_after, now)
        .unwrap();
    assert_eq!(second.runners.len(), 2);
    assert!(second.next_after.is_none());
    assert!(first.runners.last().unwrap().runner_id < second.runners[0].runner_id);
    assert!(store
        .list_project_runners("unrelated-inventory", None, now)
        .unwrap()
        .runners
        .is_empty());
    verify_control_state(&mut store, &project, first.runners[0].runner_id, now);
}

fn verify_control_state(
    store: &mut Store,
    project: &str,
    runner: uuid::Uuid,
    now: chrono::DateTime<Utc>,
) {
    use nexus::runner_identity::RunnerState;
    let drain = store.set_runner_draining(runner, true, now).unwrap();
    assert_eq!(
        drain,
        store
            .set_runner_draining(runner, true, now + TimeDelta::seconds(1))
            .unwrap()
    );
    let report = store.list_project_runners(project, None, now).unwrap();
    assert!(matches!(report.runners[0].state, RunnerState::Draining));
    store.revoke_runner(runner, now).unwrap();
    assert!(store.set_runner_draining(runner, false, now).is_err());
    let report = store.list_project_runners(project, None, now).unwrap();
    assert!(matches!(report.runners[0].state, RunnerState::Revoked));
}

fn privileged_request() -> String {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.serialize_request(&key).unwrap().pem().unwrap()
}

fn scope() -> RunnerScope {
    RunnerScope {
        name: "build-machine".into(),
        group: "development".into(),
        projects: vec!["repository-a".into()],
    }
}

fn registry(path: &Path) -> Store {
    #[cfg(feature = "sqlite")]
    return Store::open(&path.join("registry.db")).unwrap();
    #[cfg(feature = "postgres")]
    {
        // Fresh databases share Flyway setup across test threads. The enrollment
        // assertions start their competing transactions after these opens finish.
        static CONNECTION_SETUP: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _setup = CONNECTION_SETUP.lock().unwrap();
        let _ = path;
        Store::connect(&std::env::var("NEXUS_TEST_DATABASE_URL").unwrap()).unwrap()
    }
}

fn assert_membership(
    store: &mut Store,
    authority: &RunnerAuthority,
    issued: nexus::runner_identity::RunnerCredential,
    now: chrono::DateTime<Utc>,
) {
    let fingerprint = RunnerCertificateFingerprint::from_pem(&issued.certificate).unwrap();
    assert_eq!(
        store
            .check_runner_project(&fingerprint, "repository-a", now)
            .unwrap(),
        issued.runner_id
    );
    assert!(store
        .check_runner_project(&fingerprint, "repository-b", now)
        .is_err());
    assert!(store
        .check_runner_project(&fingerprint, "repository-a", issued.expires_at)
        .is_err());

    let request = csr();
    let rotated = store
        .rotate_runner_certificate(authority, &fingerprint, &request, now)
        .unwrap();
    assert_eq!(rotated.runner_id, issued.runner_id);
    let replacement = RunnerCertificateFingerprint::from_pem(&rotated.certificate).unwrap();
    assert!(store
        .check_runner_project(&fingerprint, "repository-a", now)
        .is_err());
    assert!(store
        .check_runner_project(&replacement, "repository-a", now)
        .is_ok());
    let replay = store
        .rotate_runner_certificate(authority, &fingerprint, &request, now)
        .unwrap();
    assert_eq!(replay.certificate, rotated.certificate);
    assert!(store
        .rotate_runner_certificate(authority, &fingerprint, &csr(), now)
        .is_err());
    store.revoke_runner(issued.runner_id, now).unwrap();
    assert!(store
        .check_runner_project(&replacement, "repository-a", now)
        .is_err());
    assert!(store
        .rotate_runner_certificate(authority, &replacement, &csr(), now)
        .is_err());
}

fn authority() -> RunnerAuthority {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let root = params.self_signed(&key).unwrap();
    RunnerAuthority::from_pem(&root.pem(), &key.serialize_pem()).unwrap()
}

fn csr() -> String {
    let key = KeyPair::generate().unwrap();
    CertificateParams::default()
        .serialize_request(&key)
        .unwrap()
        .pem()
        .unwrap()
}

#[test]
fn cli_prepares_and_reuses_its_private_key() {
    let fixture = tempfile::tempdir().unwrap();
    let state = fixture.path().join("identity");
    let first = prepare(&state);
    let second = prepare(&state);
    assert_eq!(first.public_key, second.public_key);
    let key = state.join("runner-key.pem");
    assert_eq!(key.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

fn prepare(state: &Path) -> rcgen::CertificateSigningRequestParams {
    let result = Command::new(env!("CARGO_BIN_EXE_nexus"))
        .args(["runner", "prepare-enrollment", "--state-dir"])
        .arg(state)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!String::from_utf8_lossy(&result.stdout).contains("PRIVATE KEY"));
    let result: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    rcgen::CertificateSigningRequestParams::from_pem(result["csr"].as_str().unwrap()).unwrap()
}

#[test]
#[cfg(feature = "sqlite")]
fn portable_snapshot_leaves_controller_identity_behind() {
    let fixture = tempfile::tempdir().unwrap();
    let mut source = Store::open(&fixture.path().join("source.db")).unwrap();
    let now = Utc::now();
    let scope = RunnerScope {
        name: "private-machine-metadata".into(),
        group: "fixture".into(),
        projects: vec!["repository-a".into()],
    };
    let invitation = source
        .invite_runner(&scope, now + TimeDelta::minutes(1), now)
        .unwrap();
    let stream = fixture.path().join("transfer.jsonl");
    source
        .write_streamed_snapshot(std::fs::File::create(&stream).unwrap())
        .unwrap();
    let records = std::fs::read_to_string(&stream).unwrap();
    assert!(!records.contains("private-machine-metadata"));
    assert!(!records.contains(invitation.token()));
    assert!(source.import_streamed_snapshot(&stream).is_err());
    let mut destination = Store::open(&fixture.path().join("destination.db")).unwrap();
    destination.import_streamed_snapshot(&stream).unwrap();
    assert!(destination
        .enroll_runner(&authority(), invitation.token(), &csr(), now)
        .is_err());
}
