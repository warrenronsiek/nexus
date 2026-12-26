// @feature hooks
// @spec docs/features/hooks.md
// @feature runtime
// @spec docs/features/runtime.md
// @entrypoint WebhookListener::bind
// @boundary dedicated-webhook-listener: bound and authenticated external HTTP delivery only.
use super::listener;
use crate::{
    automation_input::MAX_EVENT_BYTES,
    hooks::ingress::WebhookSource,
    persistence::{ConflictingExecutionDelivery, ExecutionEnqueueReceipt, ExecutionQueueFull},
    NexusService,
};
use anyhow::{ensure, Result};
use axum::{
    body::{to_bytes, Bytes},
    extract::{Path, Request, State},
    http::{header, HeaderMap, StatusCode, Uri},
    routing::post,
    Json, Router,
};
use chrono::{DateTime, Utc};
use std::{
    collections::BTreeMap, net::SocketAddr, path::Path as FilePath, sync::Arc, time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore};

pub struct WebhookListener {
    socket: TcpListener,
    sources: Arc<BTreeMap<String, WebhookSource>>,
}

#[derive(Clone)]
struct Ingress {
    sources: Arc<BTreeMap<String, WebhookSource>>,
    service: Arc<NexusService>,
    slots: Arc<Semaphore>,
}

impl WebhookListener {
    pub async fn bind(address: SocketAddr, directory: &FilePath) -> Result<Self> {
        ensure!(
            address.ip().is_loopback(),
            "the webhook proxy listener must use loopback"
        );
        let sources = Arc::new(WebhookSource::load_all(directory)?);
        let socket = TcpListener::bind(address).await?;
        eprintln!("Nexus webhook proxy listener on {}", socket.local_addr()?);
        Ok(Self { socket, sources })
    }

    pub fn registrations(&self) -> Vec<(String, crate::hooks::WebhookRegistrationReport)> {
        self.sources
            .iter()
            .map(|(source, hook)| hook.registration(source))
            .collect()
    }

    pub async fn serve(self, service: Arc<NexusService>) -> Result<()> {
        let router = self.router(service);
        listener::serve(self.socket, router).await
    }

    fn router(&self, service: Arc<NexusService>) -> Router {
        Router::new()
            .route("/v1/hooks/{source}", post(receive))
            .with_state(Ingress {
                sources: Arc::clone(&self.sources),
                service,
                slots: Arc::new(Semaphore::new(8)),
            })
    }
}

async fn receive(
    State(state): State<Ingress>,
    Path(source): Path<String>,
    request: Request,
) -> Result<(StatusCode, Json<ExecutionEnqueueReceipt>), StatusCode> {
    let config = state.source(&source, request.uri());
    let slot = state
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let (body, now) = authenticated_body(config, request).await?;
    let receipt = state.dispatch(source, body, now, slot).await?;
    Ok((StatusCode::ACCEPTED, Json(receipt)))
}

async fn authenticated_body(
    config: Option<&WebhookSource>,
    request: Request,
) -> Result<(Bytes, DateTime<Utc>), StatusCode> {
    let (parts, body) = request.into_parts();
    if !accepts_json(&parts.headers) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let body = read_body(body).await?;
    let now = Utc::now();
    let verified = config
        .filter(|config| config.verify(&parts.headers, &body, now))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !verified.admit() {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    Ok((body, now))
}

fn accepts_json(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::CONTENT_ENCODING)
        && headers.get(header::CONTENT_TYPE).is_none_or(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.split(';').next())
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        })
}

async fn read_body(body: axum::body::Body) -> Result<Bytes, StatusCode> {
    tokio::time::timeout(Duration::from_secs(5), to_bytes(body, MAX_EVENT_BYTES))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)
}

impl Ingress {
    fn source(&self, source: &str, uri: &Uri) -> Option<&WebhookSource> {
        let path = format!("/v1/hooks/{source}");
        if uri.authority().is_some()
            || uri.path_and_query().map(|part| part.as_str()) != Some(path.as_str())
        {
            return None;
        }
        self.sources.get(source)
    }

    async fn dispatch(
        self,
        source: String,
        body: Bytes,
        now: DateTime<Utc>,
        slot: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<ExecutionEnqueueReceipt, StatusCode> {
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            self.enqueue(&source, &body, now)
        })
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    }

    fn enqueue(
        &self,
        source: &str,
        body: &[u8],
        now: DateTime<Utc>,
    ) -> Result<ExecutionEnqueueReceipt, StatusCode> {
        let submission = self.sources[source]
            .submission(body)
            .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
        self.service
            .with_execution_store(|store| store.enqueue_execution_receipt(&submission, now))
            .map_err(|error| {
                if error.is::<ConflictingExecutionDelivery>() {
                    eprintln!("Nexus webhook delivery ID conflict for source {source}");
                    StatusCode::CONFLICT
                } else if error.is::<ExecutionQueueFull>() {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            })
    }
}

#[cfg(test)]
mod tests;
