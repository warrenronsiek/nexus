// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @boundary runner-test-pki: generated TLS fixtures are scoped to localhost.
use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use nexus::persistence::Store;
use nexus::runner_identity::{runner_server_tls, RunnerAuthority, RunnerPeer, RunnerScope};
use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair, KeyUsagePurpose};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivatePkcs8KeyDer, ServerName},
    ClientConfig, RootCertStore,
};
use std::net::SocketAddr;
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

#[tokio::test]
async fn only_tls_verified_registered_peers_have_project_access() {
    #[cfg(feature = "sqlite")]
    let state = tempfile::tempdir().unwrap();
    #[cfg(feature = "sqlite")]
    let mut store = Store::open(&state.path().join("runners.db")).unwrap();
    #[cfg(feature = "postgres")]
    let mut store = Store::connect(&std::env::var("NEXUS_TEST_DATABASE_URL").unwrap()).unwrap();
    let fixture = TlsFixture::new();
    let now = Utc::now();
    let member = issue(&mut store, &fixture.authority, now);
    let peer = fixture.connect(Some(&member)).await.unwrap();
    let runner = peer
        .check_project(&mut store, "assigned-project", Utc::now())
        .unwrap();
    assert!(peer
        .check_project(&mut store, "different-project", Utc::now())
        .is_err());

    store.revoke_runner(runner, Utc::now()).unwrap();
    assert!(peer
        .check_project(&mut store, "assigned-project", Utc::now())
        .is_err());
    assert!(fixture.connect(None).await.is_err());
    let foreign = issue(&mut store, &authority().1, now);
    assert!(fixture.connect(Some(&foreign)).await.is_err());
    let expired = issue(&mut store, &fixture.authority, now - TimeDelta::hours(25));
    assert!(fixture.connect(Some(&expired)).await.is_err());
}

struct FixtureMember {
    certificate: CertificateDer<'static>,
    key: KeyPair,
}

fn issue(store: &mut Store, authority: &RunnerAuthority, now: DateTime<Utc>) -> FixtureMember {
    let scope = RunnerScope {
        name: "fixture".into(),
        group: "integration".into(),
        projects: vec!["assigned-project".into()],
    };
    let invite = store
        .invite_runner(&scope, now + TimeDelta::minutes(1), now)
        .unwrap();
    let key = KeyPair::generate().unwrap();
    let csr = CertificateParams::default()
        .serialize_request(&key)
        .unwrap()
        .pem()
        .unwrap();
    let issued = store
        .enroll_runner(authority, invite.token(), &csr, now)
        .unwrap();
    FixtureMember {
        certificate: CertificateDer::from_pem_slice(issued.certificate.as_bytes()).unwrap(),
        key,
    }
}

struct TlsFixture {
    authority: RunnerAuthority,
    acceptor: TlsAcceptor,
    server_certificate: CertificateDer<'static>,
}

impl TlsFixture {
    fn new() -> Self {
        let server = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let server_certificate = server.cert.der().clone();
        let (ca, authority) = authority();
        let server_config = runner_server_tls(
            vec![server_certificate.clone()],
            PrivatePkcs8KeyDer::from(server.signing_key.serialize_der()).into(),
            ca,
        )
        .unwrap();
        Self {
            authority,
            acceptor: TlsAcceptor::from(Arc::new(server_config)),
            server_certificate,
        }
    }

    async fn connect(&self, member: Option<&FixtureMember>) -> Result<RunnerPeer> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let connector = self.connector(member)?;
        let server = admit(&self.acceptor, listener);
        let client = acknowledgment(connector, address);
        let (peer, acknowledged) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(server, client)
        })
        .await?;
        acknowledged?;
        peer
    }

    fn connector(&self, member: Option<&FixtureMember>) -> Result<TlsConnector> {
        let mut trust = RootCertStore::empty();
        trust.add(self.server_certificate.clone())?;
        let builder = ClientConfig::builder().with_root_certificates(trust);
        let config = match member {
            Some(member) => builder.with_client_auth_cert(
                vec![member.certificate.clone()],
                PrivatePkcs8KeyDer::from(member.key.serialize_der()).into(),
            )?,
            None => builder.with_no_client_auth(),
        };
        Ok(TlsConnector::from(Arc::new(config)))
    }
}

async fn admit(acceptor: &TlsAcceptor, listener: TcpListener) -> Result<RunnerPeer> {
    let (socket, _) = listener.accept().await?;
    let mut tls = acceptor.accept(socket).await?;
    let peer = RunnerPeer::from_tls(tls.get_ref().1)?;
    tls.write_u8(1).await?;
    Ok(peer)
}

async fn acknowledgment(connector: TlsConnector, address: SocketAddr) -> Result<u8> {
    let socket = TcpStream::connect(address).await?;
    let mut stream = connector
        .connect(ServerName::try_from("localhost")?, socket)
        .await?;
    stream
        .read_u8()
        .await
        .context("read runner admission acknowledgment")
}

fn authority() -> (CertificateDer<'static>, RunnerAuthority) {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let root = params.self_signed(&key).unwrap();
    let issuer = RunnerAuthority::from_pem(&root.pem(), &key.serialize_pem()).unwrap();
    (root.der().clone(), issuer)
}
