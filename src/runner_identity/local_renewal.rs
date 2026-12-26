// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-renewal: a private intent preserves the exact CSR across response loss.
use super::{
    local::{
        certificate_request, lock_enrollment, required_key, verify_credential, workload_identity,
        write_credential, LocalCredential,
    },
    transport::{controller_client, runner_endpoint, runner_post},
    RunnerCertificateFingerprint, RunnerCredential, RunnerRenewalRequest, RENEW_PATH,
    RUNNER_PROTOCOL_VERSION,
};
use crate::private_state;
use anyhow::{ensure, Result};
#[cfg(feature = "sqlite")]
use chrono::{TimeDelta, Utc};
use reqwest::Identity;
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

const RENEWAL_INTENT: &str = "runner-renewal.json";
#[cfg(feature = "sqlite")]
const RENEWAL_WINDOW: TimeDelta = TimeDelta::hours(4);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RenewalIntent {
    previous: String,
    csr: String,
}

pub async fn renew_runner_credential(directory: &Path) -> Result<Uuid> {
    let _lock = lock_enrollment(directory)?;
    let (local, identity) = workload_identity(directory)?;
    Ok(exchange(directory, local, identity)
        .await?
        .credential
        .runner_id)
}

#[cfg(feature = "sqlite")]
pub(super) async fn current_daemon_identity(
    directory: &Path,
    machine: Uuid,
) -> Result<(LocalCredential, Identity)> {
    let (local, identity) = workload_identity(directory)?;
    ensure!(
        local.credential.runner_id == machine,
        "installed policy identifies a different enrolled machine"
    );
    if local.credential.expires_at - Utc::now() > RENEWAL_WINDOW {
        return Ok((local, identity));
    }
    let _lock = lock_enrollment(directory)?;
    let (latest, identity) = workload_identity(directory)?;
    ensure!(
        latest.credential.runner_id == machine,
        "enrolled machine changed during renewal"
    );
    if latest.credential.expires_at - Utc::now() <= RENEWAL_WINDOW {
        exchange(directory, latest, identity).await?;
        workload_identity(directory)
    } else {
        Ok((latest, identity))
    }
}

async fn exchange(
    directory: &Path,
    mut local: LocalCredential,
    identity: Identity,
) -> Result<LocalCredential> {
    let key = required_key(directory)?;
    let intent = prepare_intent(directory, &local, &key)?;
    let renewed = request_renewal(&local, identity, intent.csr).await?;
    ensure!(
        renewed.runner_id == local.credential.runner_id
            && renewed.expires_at >= local.credential.expires_at,
        "runner renewal changed its identity or shortened its validity"
    );
    local.credential = renewed;
    verify_credential(&local, &key)?;
    write_credential(directory, &local)?;
    Ok(local)
}

async fn request_renewal(
    local: &LocalCredential,
    identity: Identity,
    csr: String,
) -> Result<RunnerCredential> {
    let client = controller_client(&local.controller.server_ca, Some(identity))?;
    let endpoint = runner_endpoint(&local.controller.workload_url, RENEW_PATH)?;
    runner_post(
        &client,
        endpoint,
        &RunnerRenewalRequest {
            version: RUNNER_PROTOCOL_VERSION,
            csr,
        },
    )
    .await
}

fn prepare_intent(
    directory: &Path,
    local: &LocalCredential,
    key: &rcgen::KeyPair,
) -> Result<RenewalIntent> {
    let previous = RunnerCertificateFingerprint::from_pem(&local.credential.certificate)?;
    let path = directory.join(RENEWAL_INTENT);
    if let Some(intent) = matching_intent(&path, previous.as_str())? {
        return Ok(intent);
    }
    let intent = RenewalIntent {
        previous: previous.as_str().into(),
        csr: certificate_request(key)?,
    };
    save_intent(&path, &intent)?;
    Ok(intent)
}

fn save_intent(path: &Path, intent: &RenewalIntent) -> Result<()> {
    private_state::write(path, &serde_json::to_vec(intent)?)
}

fn matching_intent(path: &Path, previous: &str) -> Result<Option<RenewalIntent>> {
    let Some(bytes) = private_state::read(path, super::RUNNER_BODY_LIMIT as u64)? else {
        return Ok(None);
    };
    let intent: RenewalIntent = serde_json::from_slice(&bytes)?;
    Ok((intent.previous == previous).then_some(intent))
}
