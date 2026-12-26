// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @entrypoint RunnerListeners::bind
// @boundary runner-https: explicit TLS listeners only decode size-bounded versioned requests.
use super::listener::{serve_runner_tls, Transport};
use crate::runner_identity::{
    enrollment_server_tls, runner_server_tls, EnrollmentExchange, RunnerAuthority,
    RunnerCredential, RunnerJobReply, RunnerJobRequest, RunnerPeer, RunnerProjectCheck,
    RunnerRenewalRequest, CHECK_PATH, ENROLL_PATH, JOBS_PATH, MAX_POLL_WAIT_MS, RENEW_PATH,
    RUNNER_BODY_LIMIT, RUNNER_PROTOCOL_VERSION,
};
use crate::{config::read_bounded_config_file, private_state, NexusService};
use anyhow::{ensure, Context, Result};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::post,
    Extension, Json, Router,
};
use chrono::Utc;
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

const TLS_FILE_LIMIT: usize = 32 * 1024;

pub struct RunnerListeners {
    enrollment: RunnerEndpoint,
    workload: RunnerEndpoint,
    authority: Arc<RunnerAuthority>,
}

struct RunnerEndpoint {
    socket: TcpListener,
    transport: Transport,
}

impl RunnerListeners {
    pub async fn bind(enroll: SocketAddr, workload: SocketAddr, directory: &Path) -> Result<Self> {
        let credentials = ControllerTlsFiles::read(directory)?;
        let (enrollment_tls, workload_tls) = credentials.transports()?;
        let enrollment = RunnerEndpoint::bind(enroll, enrollment_tls).await?;
        let workload = RunnerEndpoint::bind(workload, workload_tls).await?;
        Ok(Self {
            enrollment,
            workload,
            authority: Arc::new(credentials.authority),
        })
    }

    pub async fn serve(self, service: Arc<NexusService>) -> Result<()> {
        let workload = RunnerService {
            service,
            gate: Arc::new(Semaphore::new(4)),
        };
        let enrollment = EnrollmentService {
            runner: workload.clone(),
            authority: self.authority,
        };
        let enrollment_router = Router::new()
            .route(ENROLL_PATH, post(enroll))
            .with_state(enrollment.clone());
        let workload_router = Router::new()
            .route(CHECK_PATH, post(check_project))
            .route(JOBS_PATH, post(run_job))
            .with_state(workload)
            .merge(
                Router::new()
                    .route(RENEW_PATH, post(renew))
                    .with_state(enrollment),
            );
        tokio::try_join!(
            self.enrollment.serve(enrollment_router),
            self.workload.serve(workload_router)
        )?;
        Ok(())
    }
}

async fn renew(
    State(state): State<EnrollmentService>,
    Extension(peer): Extension<RunnerPeer>,
    Json(input): Json<RunnerRenewalRequest>,
) -> Result<Json<RunnerCredential>, StatusCode> {
    protocol_version(input.version)?;
    state
        .runner
        .dispatch(move |store| {
            peer.renew_credential(store, &state.authority, &input.csr, Utc::now())
        })
        .await
}

async fn run_job(
    State(state): State<RunnerService>,
    Extension(peer): Extension<RunnerPeer>,
    Json(input): Json<RunnerJobRequest>,
) -> Result<Json<RunnerJobReply>, StatusCode> {
    protocol_version(input.version)?;
    if input.wait_ms > MAX_POLL_WAIT_MS || (input.wait_ms != 0 && !input.operation.is_poll()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let deadline = tokio::time::Instant::now() + Duration::from_millis(u64::from(input.wait_ms));
    loop {
        let (peer, operation) = (peer.clone(), input.operation.clone());
        let reply = state
            .clone()
            .dispatch(move |store| peer.run_job(store, operation, Utc::now()))
            .await?;
        if !matches!(&reply.0, RunnerJobReply::Lease { lease: None })
            || tokio::time::Instant::now() >= deadline
        {
            return Ok(reply);
        }
        tokio::time::sleep_until(
            (tokio::time::Instant::now() + Duration::from_millis(250)).min(deadline),
        )
        .await;
    }
}

impl RunnerEndpoint {
    async fn bind(address: SocketAddr, transport: Transport) -> Result<Self> {
        let socket = TcpListener::bind(address)
            .await
            .context("bind dedicated runner listener")?;
        Ok(Self { socket, transport })
    }

    async fn serve(self, router: Router) -> Result<()> {
        let router = router.layer(DefaultBodyLimit::max(RUNNER_BODY_LIMIT));
        serve_runner_tls(self.socket, router, self.transport).await
    }
}

struct ControllerTlsFiles {
    chain: Vec<CertificateDer<'static>>,
    server_key: PrivateKeyDer<'static>,
    runner_ca: CertificateDer<'static>,
    authority: RunnerAuthority,
}

impl ControllerTlsFiles {
    fn read(directory: &Path) -> Result<Self> {
        private_state::check_directory(directory)?;
        let server = read_bounded_config_file(&directory.join("server.pem"), TLS_FILE_LIMIT)?;
        let key = required_private_file(&directory.join("server-key.pem"))?;
        let ca = read_bounded_config_file(&directory.join("runner-ca.pem"), TLS_FILE_LIMIT)?;
        let ca_key = required_private_file(&directory.join("runner-ca-key.pem"))?;
        Self::parse(&server, &key, &ca, &ca_key)
    }

    fn parse(server: &str, key: &[u8], ca: &str, ca_key: &[u8]) -> Result<Self> {
        let chain = CertificateDer::pem_slice_iter(server.as_bytes())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        ensure!(
            (1..=4).contains(&chain.len()),
            "expected one server certificate and at most three intermediates"
        );
        Ok(Self {
            chain,
            server_key: PrivateKeyDer::from_pem_slice(key)?,
            runner_ca: CertificateDer::from_pem_slice(ca.as_bytes())?,
            authority: RunnerAuthority::from_pem(ca, std::str::from_utf8(ca_key)?)?,
        })
    }

    fn transports(&self) -> Result<(Transport, Transport)> {
        let enrollment = enrollment_server_tls(self.chain.clone(), self.server_key.clone_key())?;
        let workload = runner_server_tls(
            self.chain.clone(),
            self.server_key.clone_key(),
            self.runner_ca.clone(),
        )?;
        Ok((
            Transport::Enrollment(TlsAcceptor::from(Arc::new(enrollment))),
            Transport::Runner(TlsAcceptor::from(Arc::new(workload))),
        ))
    }
}

fn required_private_file(path: &Path) -> Result<Vec<u8>> {
    private_state::read(path, TLS_FILE_LIMIT as u64)?
        .with_context(|| format!("missing private runner TLS file {}", path.display()))
}

#[derive(Clone)]
struct EnrollmentService {
    runner: RunnerService,
    authority: Arc<RunnerAuthority>,
}

#[derive(Clone)]
struct RunnerService {
    service: Arc<NexusService>,
    gate: Arc<Semaphore>,
}

async fn enroll(
    State(state): State<EnrollmentService>,
    Json(input): Json<EnrollmentExchange>,
) -> Result<Json<RunnerCredential>, StatusCode> {
    protocol_version(input.version)?;
    state
        .runner
        .dispatch(move |store| {
            store.enroll_runner(&state.authority, &input.token, &input.csr, Utc::now())
        })
        .await
}

async fn check_project(
    State(state): State<RunnerService>,
    Extension(peer): Extension<RunnerPeer>,
    Json(input): Json<RunnerProjectCheck>,
) -> Result<Json<Uuid>, StatusCode> {
    protocol_version(input.version)?;
    state
        .dispatch(move |store| peer.check_project(store, &input.project_id, Utc::now()))
        .await
}

fn protocol_version(version: u32) -> Result<(), StatusCode> {
    if version == RUNNER_PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(StatusCode::BAD_REQUEST)
    }
}

impl RunnerService {
    async fn dispatch<T: Send + 'static>(
        self,
        operation: impl FnOnce(&mut crate::persistence::Store) -> Result<T> + Send + 'static,
    ) -> Result<Json<T>, StatusCode> {
        let slot = self
            .gate
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            self.service.with_execution_store(operation)
        })
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(Json)
        .map_err(|_| StatusCode::FORBIDDEN)
    }
}
