// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-protocol-json: bounded, versioned requests and private invitation files.
use super::{certificate_der, RunnerInvitation};
use crate::private_state;
use anyhow::{ensure, Context, Result};
use reqwest::{Certificate, Client, Identity, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{path::Path, time::Duration};
use uuid::Uuid;

pub(crate) const RUNNER_PROTOCOL_VERSION: u32 = 1;
pub(crate) const RUNNER_BODY_LIMIT: usize = 32 * 1024;
pub(crate) const ENROLL_PATH: &str = "/runner/v1/enroll";
pub(crate) const CHECK_PATH: &str = "/runner/v1/check";
pub(crate) const RENEW_PATH: &str = "/runner/v1/renew";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerOrigins {
    pub enrollment_url: String,
    pub workload_url: String,
    pub server_ca: String,
    pub runner_ca: String,
}

impl ControllerOrigins {
    pub fn from_ca_files(
        enrollment_url: String,
        workload_url: String,
        server_ca: &Path,
        runner_ca: &Path,
    ) -> Result<Self> {
        let result = Self {
            enrollment_url,
            workload_url,
            server_ca: crate::config::read_bounded_config_file(server_ca, super::MAX_PEM_BYTES)?,
            runner_ca: crate::config::read_bounded_config_file(runner_ca, super::MAX_PEM_BYTES)?,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn validate(&self) -> Result<()> {
        let enrollment = origin_url(&self.enrollment_url)?;
        let workload = origin_url(&self.workload_url)?;
        ensure!(
            enrollment != workload,
            "runner enrollment and workload origins must be distinct"
        );
        certificate_der(&self.server_ca)?;
        certificate_der(&self.runner_ca)?;
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InvitationFile {
    pub version: u32,
    pub runner_id: Uuid,
    pub token: String,
    pub controller: ControllerOrigins,
}

pub fn write_runner_invitation(
    path: &Path,
    invite: &RunnerInvitation,
    controller: ControllerOrigins,
) -> Result<()> {
    controller.validate()?;
    let invitation = InvitationFile {
        version: RUNNER_PROTOCOL_VERSION,
        runner_id: invite.runner_id,
        token: invite.token().into(),
        controller,
    };
    persist_invitation(path, &serde_json::to_vec(&invitation)?)
}

fn persist_invitation(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .context("use a pathname in a private invitation directory")?;
    let file = private_state::temporary_in(parent, bytes)?;
    file.persist_noclobber(path)
        .context("create private invitation file")?;
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnrollmentExchange {
    pub version: u32,
    pub token: String,
    pub csr: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunnerProjectCheck {
    pub version: u32,
    pub project_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunnerRenewalRequest {
    pub version: u32,
    pub csr: String,
}

fn origin_url(value: &str) -> Result<Url> {
    ensure!(
        value.len() <= 1024,
        "runner controller origin exceeds its byte limit"
    );
    let url = Url::parse(value).context("parse runner controller origin")?;
    ensure!(
        url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/",
        "runner controller address must be an HTTPS origin"
    );
    Ok(url)
}

pub(super) fn runner_endpoint(origin: &str, path: &str) -> Result<Url> {
    Ok(origin_url(origin)?.join(path)?)
}

pub(super) fn controller_client(ca_pem: &str, identity: Option<Identity>) -> Result<Client> {
    let root = Certificate::from_der(certificate_der(ca_pem)?.as_ref())?;
    let builder = Client::builder()
        .https_only(true)
        .http1_only()
        .min_tls_version(reqwest::tls::Version::TLS_1_3)
        .tls_built_in_root_certs(false)
        .add_root_certificate(root)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15));
    Ok(match identity {
        Some(identity) => builder.identity(identity).build()?,
        None => builder.build()?,
    })
}

pub(super) async fn runner_post<T: DeserializeOwned>(
    client: &Client,
    url: Url,
    input: &impl Serialize,
) -> Result<T> {
    runner_post_with_limit(client, url, input, RUNNER_BODY_LIMIT).await
}

pub(super) async fn runner_post_with_limit<T: DeserializeOwned>(
    client: &Client,
    url: Url,
    input: &impl Serialize,
    limit: usize,
) -> Result<T> {
    let response = client
        .post(url)
        .json(input)
        .send()
        .await
        .context("contact runner controller")?;
    ensure!(
        response.status().is_success(),
        "runner controller rejected the request ({})",
        response.status()
    );
    let bytes = bounded_response(response, limit).await?;
    serde_json::from_slice(&bytes).context("decode runner controller reply")
}

async fn bounded_response(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= limit,
            "runner controller reply exceeds its byte limit"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
