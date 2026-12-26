// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint prepare_runner_enrollment
use super::{
    certificate_der,
    tls::runner_client_verifier,
    transport::{controller_client, runner_endpoint, runner_post, InvitationFile},
    ControllerOrigins, EnrollmentExchange, RunnerCredential, RunnerProjectCheck, CHECK_PATH,
    ENROLL_PATH, RUNNER_BODY_LIMIT, RUNNER_PROTOCOL_VERSION,
};
use crate::private_state;
use anyhow::{ensure, Context, Result};
use rcgen::{CertificateParams, KeyPair, PublicKeyData};
use rustls::pki_types::UnixTime;
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

const KEY_FILE: &str = "runner-key.pem";
const CREDENTIAL_FILE: &str = "runner-credential.json";
const ENROLLMENT_LOCK: &str = "runner-enrollment.lock";

#[derive(Serialize)]
pub struct RunnerEnrollmentRequest {
    pub csr: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalCredential {
    pub(super) controller: ControllerOrigins,
    pub(super) credential: RunnerCredential,
}

pub async fn enroll_runner(directory: &Path, invitation_file: &Path) -> Result<Uuid> {
    let invite = read_invitation(invitation_file)?;
    let _lock = lock_enrollment(directory)?;
    let key = enrollment_key(directory)?;
    let local = exchange_invitation(&key, invite).await?;
    write_credential(directory, &local)?;
    Ok(local.credential.runner_id)
}

fn read_invitation(invitation_file: &Path) -> Result<InvitationFile> {
    let invite: InvitationFile = read_private_json(invitation_file)?;
    ensure!(
        invite.version == RUNNER_PROTOCOL_VERSION,
        "unsupported runner invitation version"
    );
    invite.controller.validate()?;
    super::invitation_digest(&invite.token)?;
    Ok(invite)
}

pub(super) fn lock_enrollment(directory: &Path) -> Result<std::fs::File> {
    private_state::directory_at(directory)?;
    private_state::lock_file(directory, ENROLLMENT_LOCK)
}

fn enrollment_key(directory: &Path) -> Result<KeyPair> {
    let path = directory.join(CREDENTIAL_FILE);
    ensure!(
        private_state::read(&path, RUNNER_BODY_LIMIT as u64)?.is_none(),
        "runner already has a credential"
    );
    load_or_create_key(&directory.join(KEY_FILE))
}

pub(super) fn write_credential(directory: &Path, local: &LocalCredential) -> Result<()> {
    private_state::write(
        &directory.join(CREDENTIAL_FILE),
        &serde_json::to_vec(local)?,
    )
}

async fn exchange_invitation(key: &KeyPair, invite: InvitationFile) -> Result<LocalCredential> {
    let client = controller_client(&invite.controller.server_ca, None)?;
    let endpoint = runner_endpoint(&invite.controller.enrollment_url, ENROLL_PATH)?;
    let exchange = EnrollmentExchange {
        version: RUNNER_PROTOCOL_VERSION,
        token: invite.token,
        csr: certificate_request(key)?,
    };
    let credential: RunnerCredential = runner_post(&client, endpoint, &exchange).await?;
    ensure!(
        credential.runner_id == invite.runner_id,
        "unexpected runner identity in enrollment reply"
    );
    let local = LocalCredential {
        controller: invite.controller,
        credential,
    };
    verify_credential(&local, key)?;
    Ok(local)
}

pub async fn check_runner_connection(directory: &Path, project_id: String) -> Result<Uuid> {
    let (local, identity) = workload_identity(directory)?;
    let client = controller_client(&local.controller.server_ca, Some(identity))?;
    let request = RunnerProjectCheck {
        version: RUNNER_PROTOCOL_VERSION,
        project_id,
    };
    let endpoint = runner_endpoint(&local.controller.workload_url, CHECK_PATH)?;
    let runner: Uuid = runner_post(&client, endpoint, &request).await?;
    ensure!(
        runner == local.credential.runner_id,
        "unexpected runner identity in workload reply"
    );
    Ok(runner)
}

pub(super) fn workload_identity(directory: &Path) -> Result<(LocalCredential, reqwest::Identity)> {
    private_state::check_directory(directory)?;
    let local: LocalCredential = read_private_json(&directory.join(CREDENTIAL_FILE))?;
    let key = required_key(directory)?;
    verify_credential(&local, &key)?;
    let pem = format!("{}\n{}", local.credential.certificate, key.serialize_pem());
    let identity = reqwest::Identity::from_pem(pem.as_bytes())?;
    Ok((local, identity))
}

pub(super) fn required_key(directory: &Path) -> Result<KeyPair> {
    read_key(&directory.join(KEY_FILE))?.context("private runner key is missing")
}

pub(super) fn verify_credential(local: &LocalCredential, key: &KeyPair) -> Result<()> {
    let certificate = certificate_der(&local.credential.certificate)?;
    let verifier = runner_client_verifier(certificate_der(&local.controller.runner_ca)?)?;
    verifier
        .verify_client_cert(&certificate, &[], UnixTime::now())
        .context("verify issued runner certificate")?;
    let (remaining, leaf) = x509_parser::parse_x509_certificate(certificate.as_ref())
        .context("parse issued runner certificate")?;
    ensure!(
        remaining.is_empty() && leaf.public_key().raw == key.subject_public_key_info(),
        "runner certificate does not match the local key"
    );
    let runner = local.credential.runner_id.to_string();
    ensure!(
        leaf.subject()
            .iter_common_name()
            .next()
            .and_then(|name| name.as_str().ok())
            == Some(runner.as_str())
            && leaf.validity().not_after.timestamp() == local.credential.expires_at.timestamp(),
        "runner certificate identity or expiry differs from its receipt"
    );
    Ok(())
}

fn read_private_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = private_state::read(path, RUNNER_BODY_LIMIT as u64)?
        .context("private runner file is missing")?;
    serde_json::from_slice(&bytes).context("decode private runner file")
}

pub fn prepare_runner_enrollment(directory: &Path) -> Result<RunnerEnrollmentRequest> {
    let _lock = lock_enrollment(directory)?;
    let key = load_or_create_key(&directory.join(KEY_FILE))?;
    Ok(RunnerEnrollmentRequest {
        csr: certificate_request(&key)?,
    })
}

pub(super) fn certificate_request(key: &KeyPair) -> Result<String> {
    Ok(CertificateParams::default().serialize_request(key)?.pem()?)
}

fn load_or_create_key(path: &Path) -> Result<KeyPair> {
    if let Some(key) = read_key(path)? {
        return Ok(key);
    }
    let key = KeyPair::generate()?;
    private_state::write(path, key.serialize_pem().as_bytes())?;
    Ok(key)
}

fn read_key(path: &Path) -> Result<Option<KeyPair>> {
    private_state::read(path, super::MAX_PEM_BYTES as u64)?
        .map(|bytes| {
            KeyPair::from_pem(std::str::from_utf8(&bytes)?).context("read private runner key")
        })
        .transpose()
}
