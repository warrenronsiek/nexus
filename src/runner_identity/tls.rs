// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-peer-certificate: runner identity originates at the verified TLS handshake.
use super::RunnerCertificateFingerprint;
use crate::persistence::Store;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer},
    server::{danger::ClientCertVerifier, NoServerSessionStorage, WebPkiClientVerifier},
    RootCertStore, ServerConfig, ServerConnection,
};
use std::sync::Arc;
use uuid::Uuid;

pub fn runner_server_tls(
    server_chain: Vec<CertificateDer<'static>>,
    server_key: PrivateKeyDer<'static>,
    runner_ca: CertificateDer<'static>,
) -> Result<ServerConfig> {
    let tls = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(runner_client_verifier(runner_ca)?)
        .with_single_cert(server_chain, server_key)?;
    Ok(one_request_tls(tls))
}

pub(crate) fn enrollment_server_tls(
    server_chain: Vec<CertificateDer<'static>>,
    server_key: PrivateKeyDer<'static>,
) -> Result<ServerConfig> {
    let tls = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(server_chain, server_key)?;
    Ok(one_request_tls(tls))
}

fn one_request_tls(mut tls: ServerConfig) -> ServerConfig {
    tls.session_storage = Arc::new(NoServerSessionStorage {});
    tls.send_tls13_tickets = 0;
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];
    tls
}

pub(super) fn runner_client_verifier(
    runner_ca: CertificateDer<'static>,
) -> Result<Arc<dyn ClientCertVerifier>> {
    let mut roots = RootCertStore::empty();
    roots.add(runner_ca).context("load runner trust root")?;
    Ok(WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider()).build()?)
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    // Match the existing Nexus TLS client backend while keeping the provider explicit.
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

#[derive(Clone)]
pub struct RunnerPeer(Arc<RunnerCertificateFingerprint>);

impl RunnerPeer {
    pub(crate) fn renew_credential(
        &self,
        store: &mut Store,
        authority: &super::RunnerAuthority,
        csr: &str,
        now: DateTime<Utc>,
    ) -> Result<super::RunnerCredential> {
        store.rotate_runner_certificate(authority, &self.0, csr, now)
    }

    pub(crate) fn run_job(
        &self,
        store: &mut Store,
        request: super::RunnerJobOperation,
        now: DateTime<Utc>,
    ) -> Result<super::RunnerJobReply> {
        store.runner_job(&self.0, request, now)
    }

    pub fn from_tls(connection: &ServerConnection) -> Result<Self> {
        anyhow::ensure!(
            !connection.is_handshaking(),
            "runner TLS handshake is incomplete"
        );
        let leaf = connection
            .peer_certificates()
            .and_then(|certificates| certificates.first())
            .context("runner TLS client certificate is missing")?;
        Ok(Self(Arc::new(RunnerCertificateFingerprint::from_der(leaf))))
    }

    pub fn check_project(
        &self,
        store: &mut Store,
        project: &str,
        now: DateTime<Utc>,
    ) -> Result<Uuid> {
        store.check_runner_project(&self.0, project, now)
    }
}
