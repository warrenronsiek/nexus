// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint RunnerAuthority::from_pem
// @boundary runner-certificates: parse bounded PKI inputs with maintained libraries.
use crate::{automation_input::valid_name, config::canonical_project_id};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use rcgen::{
    CertificateParams, CertificateSigningRequestParams, DnType, ExtendedKeyUsagePurpose, Issuer,
    KeyPair, KeyUsagePurpose, PublicKeyData, SerialNumber,
};
use rustls::pki_types::{pem::PemObject, CertificateDer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use uuid::Uuid;
use x509_parser::parse_x509_certificate;

mod job_client;
mod jobs;
mod local;
mod local_renewal;
mod tls;
mod transport;
pub use job_client::RunnerQueueClient;
pub(crate) use jobs::{machine_runner, RunnerJobRequest, JOBS_PATH, MAX_POLL_WAIT_MS};
pub use jobs::{
    RunnerAttemptOperation, RunnerJobClaim, RunnerJobOperation, RunnerJobReply, RunnerQueueOffer,
};
pub use local::{check_runner_connection, enroll_runner, prepare_runner_enrollment};
pub use local_renewal::renew_runner_credential;
pub(crate) use tls::enrollment_server_tls;
pub use tls::{runner_server_tls, RunnerPeer};
pub use transport::{write_runner_invitation, ControllerOrigins};
pub(crate) use transport::{
    EnrollmentExchange, RunnerProjectCheck, RunnerRenewalRequest, CHECK_PATH, ENROLL_PATH,
    RENEW_PATH, RUNNER_BODY_LIMIT, RUNNER_PROTOCOL_VERSION,
};

pub(crate) const MAX_PEM_BYTES: usize = 8 * 1024;
const MAX_PROJECTS: usize = 32;
const CERTIFICATE_LIFETIME: TimeDelta = TimeDelta::hours(24);
pub(crate) const INVITATION_LIFETIME: TimeDelta = TimeDelta::hours(24);

pub struct RunnerScope {
    pub name: String,
    pub group: String,
    pub projects: Vec<String>,
}

impl RunnerScope {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            valid_name(&self.name) && valid_name(&self.group),
            "invalid runner name or group"
        );
        ensure!(
            (1..=MAX_PROJECTS).contains(&self.projects.len())
                && self
                    .projects
                    .iter()
                    .all(|id| canonical_project_id(id) == Ok(id.as_str())),
            "invalid runner project scope"
        );
        let unique: BTreeSet<_> = self.projects.iter().collect();
        ensure!(
            unique.len() == self.projects.len(),
            "duplicate runner project"
        );
        Ok(())
    }
}

pub struct RunnerInvitation {
    pub runner_id: Uuid,
    pub expires_at: DateTime<Utc>,
    token: String,
}

impl RunnerInvitation {
    pub(crate) fn new(expires_at: DateTime<Utc>) -> Self {
        Self {
            runner_id: Uuid::new_v4(),
            expires_at,
            token: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

pub(crate) fn invitation_digest(token: &str) -> Result<String> {
    ensure!(
        token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid runner invitation"
    );
    Ok(format!("{:x}", Sha256::digest(token.as_bytes())))
}

#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerCredential {
    pub runner_id: Uuid,
    pub certificate: String,
    pub expires_at: DateTime<Utc>,
}

pub struct RunnerCertificateFingerprint(String);

impl RunnerCertificateFingerprint {
    pub fn from_pem(certificate: &str) -> Result<Self> {
        Ok(Self::from_der(&certificate_der(certificate)?))
    }

    pub fn from_der(certificate: &CertificateDer<'_>) -> Self {
        Self(format!("{:x}", Sha256::digest(certificate.as_ref())))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct RunnerAuthority {
    issuer: Issuer<'static, KeyPair>,
    valid_from: DateTime<Utc>,
    valid_until: DateTime<Utc>,
}

impl RunnerAuthority {
    pub fn from_pem(certificate: &str, key: &str) -> Result<Self> {
        ensure!(
            key.len() <= MAX_PEM_BYTES,
            "runner authority key exceeds its byte limit"
        );
        let key = KeyPair::from_pem(key).context("parse runner authority key")?;
        let der = certificate_der(certificate)?;
        let (valid_from, valid_until) = validate_root(&der, &key)?;
        Ok(Self {
            issuer: Issuer::from_ca_cert_der(&der, key)?,
            valid_from,
            valid_until,
        })
    }

    pub(crate) fn issue(
        &self,
        runner_id: Uuid,
        csr: &str,
        now: DateTime<Utc>,
    ) -> Result<(RunnerCredential, RunnerCertificateFingerprint)> {
        ensure!(
            csr.len() <= MAX_PEM_BYTES,
            "runner request exceeds its byte limit"
        );
        let mut request = CertificateSigningRequestParams::from_pem(csr)
            .context("invalid runner certificate request")?;
        let expiry = (now + CERTIFICATE_LIFETIME).min(self.valid_until);
        ensure!(
            now >= self.valid_from && expiry > now,
            "runner authority is outside its validity period"
        );
        request.params = client_params(runner_id, now, expiry)?;
        let client = request.signed_by(&self.issuer)?;
        let fingerprint = RunnerCertificateFingerprint::from_der(client.der());
        let expires_at = timestamp(expiry.timestamp())?;
        Ok((
            RunnerCredential {
                runner_id,
                certificate: client.pem(),
                expires_at,
            },
            fingerprint,
        ))
    }
}

fn certificate_der(certificate: &str) -> Result<CertificateDer<'static>> {
    ensure!(
        certificate.len() <= MAX_PEM_BYTES,
        "runner certificate exceeds its byte limit"
    );
    Ok(CertificateDer::from_pem_slice(certificate.as_bytes())?)
}

fn validate_root(
    der: &CertificateDer<'_>,
    key: &KeyPair,
) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
    let (trailing, cert) =
        parse_x509_certificate(der.as_ref()).context("parse runner authority certificate")?;
    let signing_usage = cert
        .key_usage()?
        .is_some_and(|usage| usage.value.key_cert_sign());
    ensure!(
        trailing.is_empty() && cert.is_ca() && signing_usage && cert.issuer() == cert.subject(),
        "expected a dedicated self-signed runner CA"
    );
    ensure!(
        cert.public_key().raw == key.subject_public_key_info(),
        "runner authority key does not match its certificate"
    );
    cert.verify_signature(None)
        .context("verify runner authority self-signature")?;
    Ok((
        timestamp(cert.validity().not_before.timestamp())?,
        timestamp(cert.validity().not_after.timestamp())?,
    ))
}

fn client_params(
    runner: Uuid,
    now: DateTime<Utc>,
    expiry: DateTime<Utc>,
) -> Result<CertificateParams> {
    let mut params = CertificateParams::default();
    params.not_before = OffsetDateTime::from_unix_timestamp(now.timestamp())?;
    params.not_after = OffsetDateTime::from_unix_timestamp(expiry.timestamp())?;
    params.serial_number = Some(SerialNumber::from_slice(Uuid::new_v4().as_bytes()));
    params
        .distinguished_name
        .push(DnType::CommonName, runner.to_string());
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    Ok(params)
}

fn timestamp(seconds: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp(seconds, 0).context("runner certificate time is out of range")
}
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunnerInventoryQuery {
    #[schemars(with = "Option<String>")]
    pub after: Option<Uuid>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerState {
    AwaitingContact,
    RecentlyObserved,
    Stale,
    Draining,
    Revoked,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerAdvertisement {
    pub project: String,
    pub capability: String,
    pub policy_revision: String,
    pub observed_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct RunnerInventoryEntry {
    pub runner_id: Uuid,
    pub name: String,
    pub group: String,
    pub state: RunnerState,
    pub created_at: DateTime<Utc>,
    pub last_contact_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub draining_since: Option<DateTime<Utc>>,
    pub certificate_expires_at: Option<DateTime<Utc>>,
    pub advertised_routes: Vec<RunnerAdvertisement>,
    pub active_attempt_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct RunnerInventory {
    pub runners: Vec<RunnerInventoryEntry>,
    pub next_after: Option<Uuid>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RunnerDrainStatus {
    pub runner_id: Uuid,
    pub draining_since: Option<DateTime<Utc>>,
}
