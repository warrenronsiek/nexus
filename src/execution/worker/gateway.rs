// @feature execution
// @spec docs/features/execution.md
// @boundary agent-egress: an attempt's bearer token authorizes bounded requests to its pinned provider.
#[cfg(target_os = "linux")]
pub(crate) mod bridge;
mod provider_request;
#[cfg(test)]
mod tests;

use super::super::{AgentEgress, Provider};
use crate::private_state;
use anyhow::{ensure, Context, Result};
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::stream;
use provider_request::Route;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::sync::{oneshot, Mutex, OwnedSemaphorePermit, Semaphore};

const REQUEST_BYTES: usize = 1024 * 1024;
const RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const CREDENTIAL_BYTES: u64 = 4096;
const IN_FLIGHT_REQUESTS: usize = 2;

pub(super) struct AgentGateway {
    token: String,
    address: GatewayAddress,
    _shutdown: oneshot::Sender<()>,
}

#[cfg(target_os = "macos")]
type GatewayAddress = std::net::SocketAddr;

#[cfg(target_os = "linux")]
type GatewayAddress = tempfile::TempDir;

struct Upstream {
    provider: Provider,
    model: String,
    token: String,
    credential: HeaderValue,
    requests_left: Mutex<usize>,
    concurrency: Arc<Semaphore>,
    deadline: Instant,
    http: reqwest::Client,
    #[cfg(test)]
    test_upstream: Option<String>,
}

fn load_credential(path: &Path) -> Result<HeaderValue> {
    let bytes = private_state::read(path, CREDENTIAL_BYTES)?
        .context("provider credential file is unavailable")?;
    let value = std::str::from_utf8(&bytes)
        .context("invalid provider credential encoding")?
        .trim();
    ensure!(!value.is_empty(), "provider credential is empty");
    let mut header = HeaderValue::from_str(value).context("invalid provider credential header")?;
    header.set_sensitive(true);
    Ok(header)
}

impl AgentGateway {
    pub(super) fn start(
        provider: Provider,
        config: &AgentEgress,
        private: &Path,
        deadline: Instant,
    ) -> Result<Self> {
        let mut entropy = [0_u8; 32];
        SystemRandom::new()
            .fill(&mut entropy)
            .map_err(|_| anyhow::anyhow!("cannot create provider gateway credential"))?;
        let token = URL_SAFE_NO_PAD.encode(entropy);
        let credential = load_credential(&config.credential_file)?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        let upstream = Arc::new(Upstream {
            provider,
            model: config.model.clone(),
            token: token.clone(),
            credential,
            requests_left: Mutex::new(usize::from(config.request_limit)),
            concurrency: Arc::new(Semaphore::new(IN_FLIGHT_REQUESTS)),
            deadline,
            http,
            #[cfg(test)]
            test_upstream: None,
        });
        let (shutdown, stopped) = oneshot::channel();
        let routes = Router::new().fallback(proxy).with_state(upstream);
        let address = serve(private, routes, stopped)?;
        Ok(Self {
            token,
            address,
            _shutdown: shutdown,
        })
    }
}

async fn proxy(State(upstream): State<Arc<Upstream>>, request: Request) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if !token.is_some_and(|value| value.as_bytes().ct_eq(upstream.token.as_bytes()).into()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(route) = Route::resolve(upstream.provider, request.method(), request.uri()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(permit) = upstream.concurrency.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    match forward(&upstream, route, request).await {
        Ok(response) => bounded_response(response, permit),
        Err(status) => status.into_response(),
    }
}

async fn forward(
    upstream: &Upstream,
    route: Route,
    request: Request,
) -> Result<reqwest::Response, StatusCode> {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, REQUEST_BYTES)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    let input = route
        .input(&bytes, &upstream.model)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if !upstream.reserve().await {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    upstream
        .send(route, parts.uri.query(), &parts.headers, input)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)
}

impl Upstream {
    async fn reserve(&self) -> bool {
        let mut remaining = self.requests_left.lock().await;
        if *remaining == 0 || Instant::now() >= self.deadline {
            return false;
        }
        *remaining -= 1;
        true
    }

    async fn send(
        &self,
        route: Route,
        query: Option<&str>,
        incoming: &HeaderMap,
        input: serde_json::Map<String, serde_json::Value>,
    ) -> Result<reqwest::Response> {
        #[cfg(not(test))]
        let url = route.upstream(query).to_owned();
        #[cfg(test)]
        let url = self
            .test_upstream
            .clone()
            .unwrap_or_else(|| route.upstream(query).to_owned());
        let request = self
            .http
            .post(url)
            .timeout(self.deadline.saturating_duration_since(Instant::now()))
            .header(header::ACCEPT_ENCODING, "identity")
            .json(&input);
        let request = match self.provider {
            Provider::Codex => {
                let key = self
                    .credential
                    .to_str()
                    .context("invalid OpenAI credential")?;
                request.bearer_auth(key)
            }
            Provider::Claude => {
                let request = request
                    .header("x-api-key", self.credential.clone())
                    .header("anthropic-version", "2023-06-01");
                forward_beta(request, incoming)?
            }
        };
        Ok(request.send().await?.error_for_status()?)
    }
}

fn forward_beta(
    request: reqwest::RequestBuilder,
    headers: &HeaderMap,
) -> Result<reqwest::RequestBuilder> {
    let Some(beta) = headers.get("anthropic-beta") else {
        return Ok(request);
    };
    let beta = beta.to_str().context("invalid provider beta header")?;
    ensure!(
        beta.len() <= 256
            && beta
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"-, ".contains(&ch)),
        "invalid provider beta header"
    );
    Ok(request.header("anthropic-beta", beta))
}

fn bounded_response(response: reqwest::Response, permit: OwnedSemaphorePermit) -> Response {
    let kind = response.headers().get(header::CONTENT_TYPE).cloned();
    let Some(kind) = kind.filter(|kind| {
        kind.to_str().is_ok_and(|value| {
            let mime = value.split(';').next().unwrap_or_default().trim();
            matches!(mime, "application/json" | "text/event-stream")
        })
    }) else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let bytes = stream::try_unfold(
        (response, 0usize, permit),
        |(mut response, seen, permit)| async move {
            let chunk = response
                .chunk()
                .await
                .map_err(|_| io::Error::other("provider stream failed"))?;
            let Some(chunk) = chunk else {
                return Ok::<_, io::Error>(None);
            };
            let size = seen + chunk.len();
            if size > RESPONSE_BYTES {
                return Err(io::Error::other("provider response too large"));
            }
            Ok(Some((chunk, (response, size, permit))))
        },
    );
    ([(header::CONTENT_TYPE, kind)], Body::from_stream(bytes)).into_response()
}

impl AgentGateway {
    pub(super) fn token(&self) -> &str {
        &self.token
    }

    #[cfg(target_os = "macos")]
    pub(super) fn port(&self) -> u16 {
        self.address.port()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn port(&self) -> u16 {
        bridge::PORT
    }

    #[cfg(target_os = "linux")]
    pub(super) fn socket_path(&self) -> std::path::PathBuf {
        self.address.path().join("gateway.sock")
    }
}

#[cfg(target_os = "macos")]
fn serve(
    _private: &Path,
    routes: Router,
    stopped: oneshot::Receiver<()>,
) -> Result<GatewayAddress> {
    let socket = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let address = socket.local_addr()?;
    socket.set_nonblocking(true)?;
    start_listener(
        move || tokio::net::TcpListener::from_std(socket),
        routes,
        stopped,
    )?;
    Ok(address)
}

#[cfg(target_os = "linux")]
fn serve(private: &Path, routes: Router, stopped: oneshot::Receiver<()>) -> Result<GatewayAddress> {
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};

    let directory = tempfile::Builder::new()
        .prefix("provider-gateway-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(private)?;
    let path = directory.path().join("gateway.sock");
    let socket = UnixListener::bind(&path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    socket.set_nonblocking(true)?;
    start_listener(
        move || tokio::net::UnixListener::from_std(socket),
        routes,
        stopped,
    )?;
    Ok(directory)
}

fn start_listener<L, Prepare>(
    prepare: Prepare,
    routes: Router,
    stopped: oneshot::Receiver<()>,
) -> Result<()>
where
    L: axum::serve::Listener,
    Prepare: FnOnce() -> io::Result<L> + Send + 'static,
    axum::serve::Serve<L, Router, Router>: std::future::IntoFuture<Output = io::Result<()>>,
{
    let (ready, startup) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("nexus-provider-gateway".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            runtime.block_on(async move {
                let listener = match prepare() {
                    Ok(listener) => listener,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(())).is_ok() {
                    tokio::select! {
                        _ = stopped => {},
                        _ = axum::serve(listener, routes) => {},
                    }
                }
            });
            runtime.shutdown_background();
        })?;
    startup
        .recv_timeout(Duration::from_secs(2))
        .context("provider gateway did not start")??;
    Ok(())
}
