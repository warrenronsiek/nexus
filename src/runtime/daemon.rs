// @feature hooks
// @spec docs/features/hooks.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature runtime
// @feature execution
// @spec docs/features/execution.md
// @feature agent-memory
// @spec docs/features/runtime.md
// @spec docs/features/agent-memory.md
// @entrypoint serve
// @boundary dynamic-json
use crate::config::LoadedConfig;
use crate::coordination::api::{ServiceRequest, ServiceResponse};
use crate::coordination::domain::HookResponse;
use crate::coordination::NexusService;
use crate::coordination::ProjectBinding;
use crate::runtime::mcp::{self, relay, relay::ForwardOutcome};
use crate::runtime::protocol::WireRequest;
use crate::runtime::{bounded_io, daemon_control::DaemonControl, dispatch};
use anyhow::{Context, Result};
use fs2::FileExt;
use serde_json::Value;
use std::fs::OpenOptions;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;

mod ingress;

const MAX_IN_FLIGHT_LOCAL_CONNECTIONS: usize = 64;
const LOCAL_REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn serve(loaded: LoadedConfig) -> Result<()> {
    #[cfg(feature = "sqlite")]
    let execution_config = crate::execution::WorkerSettings::from_config(&loaded.config);
    let mut runtime = start_runtime(loaded).await?;
    #[cfg(feature = "sqlite")]
    let execution_worker = execution_config.map(crate::execution::WorkerSettings::start);
    let memory_scheduler =
        dispatch::PeriodicMaintenance::memory_consolidation(runtime.service.clone());
    let conflict_closure = dispatch::PeriodicMaintenance::conflict_closure(runtime.service.clone());
    let hook_consumer =
        dispatch::PeriodicMaintenance::papercut_hook_consumer(runtime.service.clone());
    let execution_retention =
        dispatch::PeriodicMaintenance::execution_log_retention(runtime.service.clone());
    let execution_expiry = dispatch::PeriodicMaintenance::execution_expiry(runtime.service.clone());
    let model_work = dispatch::ModelWorkScheduler::start(runtime.service.clone());
    let delivery_watcher =
        crate::runtime::delivery_watch::DeliveryWatcher::start(runtime.service.clone());
    let result = run_event_loop(
        &runtime.listener,
        runtime.service.clone(),
        model_work.clone(),
        runtime.reconcile_seconds,
        runtime.control.clone(),
    )
    .await;
    runtime.stop_ingress();
    drop(memory_scheduler);
    drop(conflict_closure);
    drop(hook_consumer);
    drop(execution_retention);
    drop(execution_expiry);
    drop(model_work);
    drop(delivery_watcher);
    #[cfg(feature = "sqlite")]
    if let Some(worker) = execution_worker {
        worker.stop().await;
    }
    while Arc::strong_count(&runtime.service) > 1 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    result
}

struct DaemonRuntime {
    socket_path: std::path::PathBuf,
    _lock: std::fs::File,
    listener: UnixListener,
    ingress: Option<tokio::task::JoinHandle<()>>,
    service: Arc<NexusService>,
    reconcile_seconds: u64,
    control: DaemonControl,
}

impl DaemonRuntime {
    fn stop_ingress(&mut self) {
        if let Some(task) = self.ingress.take() {
            task.abort();
        }
    }
}

impl Drop for DaemonRuntime {
    fn drop(&mut self) {
        self.stop_ingress();
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

async fn start_runtime(loaded: LoadedConfig) -> Result<DaemonRuntime> {
    let control = DaemonControl::new(&loaded)?;
    let socket_path = loaded.config.runtime.socket_path.clone();
    let lock_path = loaded.config.runtime.lock_path.clone();
    let reconcile_seconds = loaded.config.coordination.reconcile_seconds;
    prepare_runtime_paths(&socket_path, &lock_path).await?;
    let lock = acquire_daemon_lock(&lock_path)?;
    if socket_path.exists() {
        let _ = std::fs::remove_file(&socket_path);
    }
    // Publish the socket only after migrations and service setup have finished.
    // Clients must not spend their lifecycle budget waiting on initialization.
    let (service, listener, ingress) = ingress::start_listeners(loaded, &socket_path).await?;
    Ok(DaemonRuntime {
        socket_path,
        _lock: lock,
        listener,
        ingress,
        service,
        reconcile_seconds,
        control,
    })
}

async fn prepare_runtime_paths(socket_path: &Path, lock_path: &Path) -> Result<()> {
    if let Some(parent) = socket_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    if let Some(parent) = lock_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    Ok(())
}

fn acquire_daemon_lock(lock_path: &Path) -> Result<std::fs::File> {
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path)?;
    lock.try_lock_exclusive()
        .with_context(|| format!("another Nexus daemon owns {}", lock_path.display()))?;
    Ok(lock)
}

async fn run_event_loop(
    listener: &UnixListener,
    service: Arc<NexusService>,
    model_work: dispatch::ModelWorkScheduler,
    reconcile_seconds: u64,
    control: DaemonControl,
) -> Result<()> {
    let mut shutdown = control.subscribe();
    let mut reconcile = reconciliation_interval(reconcile_seconds);
    let connection_slots = Arc::new(Semaphore::new(MAX_IN_FLIGHT_LOCAL_CONNECTIONS));
    let reconciliation_scheduler = ReconciliationScheduler::new();

    loop {
        tokio::select! {
            incoming = listener.accept() => {
                let (stream, _) = incoming?;
                let service = service.clone();
                let model_work = model_work.clone();
                let control=control.clone();
                spawn_admitted_connection(connection_slots.clone(), async move {
                    let _ = handle_connection(stream, service, model_work,control).await;
                });
            }
            _ = reconcile.tick() => {
                let service = service.clone();
                reconciliation_scheduler.schedule(move || {
                    let _ = service.reconcile_all();
                });
            }
            _ = tokio::signal::ctrl_c() => break,
            _ = shutdown.changed() => break,
        }
    }
    // Keep the process/database lock until every admitted connection has exited.
    let _drained = connection_slots
        .acquire_many_owned(MAX_IN_FLIGHT_LOCAL_CONNECTIONS as u32)
        .await?;
    Ok(())
}

#[derive(Clone)]
struct ReconciliationScheduler {
    slot: Arc<Semaphore>,
}

impl ReconciliationScheduler {
    fn new() -> Self {
        Self {
            slot: Arc::new(Semaphore::new(1)),
        }
    }

    fn schedule(&self, work: impl FnOnce() + Send + 'static) -> bool {
        let Ok(permit) = self.slot.clone().try_acquire_owned() else {
            return false;
        };
        drop(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work();
        }));
        true
    }
}

fn spawn_admitted_connection<F>(slots: Arc<Semaphore>, task: F) -> bool
where
    F: Future<Output = ()> + Send + 'static,
{
    let Ok(permit) = slots.try_acquire_owned() else {
        return false;
    };
    tokio::spawn(async move {
        task.await;
        drop(permit);
    });
    true
}

fn reconciliation_interval(seconds: u64) -> tokio::time::Interval {
    let period = Duration::from_secs(seconds);
    let start = tokio::time::Instant::now() + period;
    let mut interval = tokio::time::interval_at(start, period);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval
}

async fn handle_connection(
    stream: UnixStream,
    service: Arc<NexusService>,
    model_work: dispatch::ModelWorkScheduler,
    control: DaemonControl,
) -> Result<()> {
    let peer_uid = stream.peer_cred().ok().map(|credentials| credentials.uid());
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    while let Some(frame) = read_request_frame(&mut reader).await? {
        let request = serde_json::from_slice::<WireRequest>(&frame);
        if reply_to_control(&request, peer_uid, &control, &mut writer).await? {
            return Ok(());
        }
        let reply = connection_reply(request, &service, &model_work).await?;
        write_json_line(&mut writer, &reply).await?;
    }
    Ok(())
}

/// Answers one local request: forwarded MCP frames run the daemon's own tool protocol, and
/// lifecycle replies carry the hook text the daemon composed for MCP companions.
async fn connection_reply(
    request: std::result::Result<WireRequest, serde_json::Error>,
    service: &Arc<NexusService>,
    model_work: &dispatch::ModelWorkScheduler,
) -> Result<Value> {
    match request {
        Ok(request) if request.method == relay::MCP_FRAME_METHOD => {
            forwarded_reply(request, service, model_work).await
        }
        Ok(request) => service_reply(request, service, model_work).await,
        Err(error) => Ok(serde_json::to_value(ServiceResponse::error(format!(
            "invalid request: {error}"
        )))?),
    }
}

async fn forwarded_reply(
    request: WireRequest,
    service: &Arc<NexusService>,
    model_work: &dispatch::ModelWorkScheduler,
) -> Result<Value> {
    let binding = match request_binding(&request) {
        Ok(binding) => binding,
        Err(error) => return Ok(serde_json::to_value(ServiceResponse::error(error))?),
    };
    let invoker = DaemonInvoker {
        service: service.clone(),
        model_work,
        binding,
    };
    Ok(relay::respond_forwarded(&invoker, request.params).await)
}

async fn service_reply(
    request: WireRequest,
    service: &Arc<NexusService>,
    model_work: &dispatch::ModelWorkScheduler,
) -> Result<Value> {
    let method = request.method.clone();
    let response = match decode_bound_request(request) {
        Ok((request, project)) => {
            dispatch::handle(service.clone(), model_work, request, project).await
        }
        Err(error) if ServiceRequest::is_lifecycle_method(&method) => {
            ServiceResponse::Hook(HookResponse::fail_open(error))
        }
        Err(error) => ServiceResponse::error(error),
    };
    let mut reply = serde_json::to_value(&response)?;
    mcp::attach_service_hook_output(&method, &mut reply);
    Ok(reply)
}

fn decode_bound_request(request: WireRequest) -> Result<(ServiceRequest, ProjectBinding)> {
    let binding = request_binding(&request)?;
    Ok((
        ServiceRequest::decode(&request.method, request.params)?,
        binding,
    ))
}

fn request_binding(request: &WireRequest) -> Result<ProjectBinding> {
    let project = request
        .project_id
        .as_deref()
        .map(crate::config::canonical_project_id)
        .transpose()
        .map_err(|_| anyhow::anyhow!("invalid request project_id"))?
        .map(str::to_owned);
    Ok(request.binding(project))
}

/// Answers forwarded MCP frames inside the daemon, which owns the current tool protocol.
struct DaemonInvoker<'a> {
    service: Arc<NexusService>,
    model_work: &'a dispatch::ModelWorkScheduler,
    binding: ProjectBinding,
}

#[async_trait::async_trait]
impl mcp::ServiceInvoker for DaemonInvoker<'_> {
    async fn invoke(&self, request: ServiceRequest, _lifecycle: bool) -> Result<Value> {
        Ok(dispatch::handle(
            self.service.clone(),
            self.model_work,
            request,
            self.binding.clone(),
        )
        .await
        .to_json())
    }
}

async fn reply_to_control(
    request: &std::result::Result<WireRequest, serde_json::Error>,
    peer_uid: Option<u32>,
    control: &DaemonControl,
    writer: &mut (impl AsyncWrite + Unpin),
) -> Result<bool> {
    let response = request
        .as_ref()
        .ok()
        .and_then(|request| control.response(request, peer_uid));
    let Some(response) = response else {
        return Ok(false);
    };
    write_json_line(writer, &response).await?;
    Ok(true)
}

pub(super) async fn write_json_line(
    writer: &mut (impl AsyncWrite + Unpin),
    value: &impl serde::Serialize,
) -> Result<()> {
    writer.write_all(&serde_json::to_vec(value)?).await?;
    writer.write_all(b"\n").await?;
    Ok(())
}

async fn read_request_frame<R>(reader: &mut R) -> Result<Option<Vec<u8>>>
where
    R: AsyncBufRead + Unpin,
{
    read_request_frame_with_timeout(reader, LOCAL_REQUEST_READ_TIMEOUT).await
}

async fn read_request_frame_with_timeout<R>(
    reader: &mut R,
    timeout: Duration,
) -> Result<Option<Vec<u8>>>
where
    R: AsyncBufRead + Unpin,
{
    tokio::time::timeout(timeout, bounded_io::read_json_line(reader))
        .await
        .context("local daemon request read timed out")?
        .context("read local daemon request")
}

pub async fn request(socket_path: &Path, request: &ServiceRequest) -> Result<Value> {
    send(socket_path, WireRequest::from_service(request, None)?).await
}

/// Browser reads inspect a selected project without recording activity there.
pub(crate) async fn inspect_in_project(
    socket_path: &Path,
    request: &ServiceRequest,
    project_id: Option<&str>,
) -> Result<Value> {
    send(
        socket_path,
        WireRequest::from_service(request, project_id)?.inspecting(),
    )
    .await
}

async fn send(socket_path: &Path, request: WireRequest) -> Result<Value> {
    let stream = UnixStream::connect(socket_path)
        .await
        .with_context(|| format!("connect {}", socket_path.display()))?;
    exchange(stream, &request).await
}

/// Writes one request on an open daemon connection and reads its one-line reply.
async fn exchange(mut stream: UnixStream, request: &WireRequest) -> Result<Value> {
    write_json_line(&mut stream, request).await?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).await?;
    serde_json::from_str(&line).context("decode daemon response")
}

/// Starts the local daemon and waits until its socket accepts connections.
async fn start_and_connect(
    loaded: &LoadedConfig,
    explicit_config: Option<&Path>,
) -> Result<UnixStream> {
    start_daemon(explicit_config)?;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(stream) = UnixStream::connect(&loaded.config.runtime.socket_path).await {
            return Ok(stream);
        }
    }
    anyhow::bail!(
        "Nexus daemon did not become ready at {}",
        loaded.config.runtime.socket_path.display()
    )
}

pub async fn ensure_and_request(
    loaded: &LoadedConfig,
    explicit_config: Option<&Path>,
    request_value: &ServiceRequest,
) -> Result<Value> {
    if let Ok(response) = request(&loaded.config.runtime.socket_path, request_value).await {
        return Ok(response);
    }
    let stream = start_and_connect(loaded, explicit_config).await?;
    exchange(stream, &WireRequest::from_service(request_value, None)?).await
}

/// Offers a host MCP frame to the local daemon, starting it when absent. A frame counts as
/// unhandled only when no connection was made; once written, the daemon may have acted on it.
pub(crate) async fn forward(
    loaded: &LoadedConfig,
    explicit_config: Option<&Path>,
    request: WireRequest,
) -> ForwardOutcome {
    let stream = match UnixStream::connect(&loaded.config.runtime.socket_path).await {
        Ok(stream) => stream,
        Err(_) => match start_and_connect(loaded, explicit_config).await {
            Ok(stream) => stream,
            Err(_) => return ForwardOutcome::NotHandled,
        },
    };
    match exchange(stream, &request).await {
        Ok(reply) => relay::classify_service_reply(reply),
        Err(error) => ForwardOutcome::Failed(format!("local Nexus daemon: {error:#}")),
    }
}

fn start_daemon(explicit_config: Option<&Path>) -> Result<()> {
    let executable = std::env::current_exe()?;
    let mut command = tokio::process::Command::new(executable);
    if let Some(path) = explicit_config {
        command.arg("--config").arg(path);
    }
    command
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command.spawn().context("start Nexus daemon")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::{oneshot, Semaphore};

    #[tokio::test]
    async fn failed_service_initialization_does_not_publish_a_daemon_socket() {
        let temporary = tempfile::tempdir().unwrap();
        let socket = temporary.path().join("nexus.sock");
        let mut config = crate::config::Config::default();
        config.runtime.socket_path = socket.clone();
        config.runtime.lock_path = temporary.path().join("nexus.lock");
        // A directory cannot be opened as the SQLite database. Initialization
        // must fail before clients can mistake a bound socket for readiness.
        config.storage.database_path = temporary.path().to_owned();
        let loaded = LoadedConfig {
            config,
            sources: Vec::new(),
            hash: "startup-readiness-test".into(),
        };

        assert!(start_runtime(loaded).await.is_err());
        assert!(
            !socket.exists(),
            "daemon socket was published before service initialization succeeded"
        );
    }

    #[tokio::test]
    async fn the_daemon_answers_forwarded_frames_and_composes_lifecycle_hook_output() {
        let temporary = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.runtime.socket_path = temporary.path().join("nexus.sock");
        config.runtime.lock_path = temporary.path().join("nexus.lock");
        config.storage.database_path = temporary.path().join("nexus.db");
        let loaded = LoadedConfig {
            config,
            sources: Vec::new(),
            hash: "frame-relay-test".into(),
        };
        let daemon = tokio::spawn(serve(loaded.clone()));
        let socket = loaded.config.runtime.socket_path.clone();
        for _ in 0..200 {
            if UnixStream::connect(&socket).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let context =
            mcp::McpInvocationContext::remote("host".into(), None, "codex".into()).unwrap();
        let frame = relay::ForwardedMcpFrame::new(
            serde_json::json!({"jsonrpc":"2.0","id":11,"method":"tools/call",
                "params":{"name":"nexus_status","arguments":{}}}),
            &context,
        );

        let outcome = forward(
            &loaded,
            None,
            WireRequest::forwarded_mcp(None, serde_json::to_value(&frame).unwrap()),
        )
        .await;

        let ForwardOutcome::Answered(reply) = outcome else {
            panic!("the daemon did not answer the forwarded frame");
        };
        assert_eq!(reply["id"], 11, "{reply}");
        assert_eq!(reply["result"]["isError"], false, "{reply}");

        let hook = ServiceRequest::decode(
            "pre_tool_use",
            serde_json::json!({"session_id":"s","agent":"codex","project_root":temporary.path(),
                "tool_use_id":"t","tool_name":"Read","tool_input":{"file_path":"a.rs"}}),
        )
        .unwrap();
        let lifecycle = request(&socket, &hook).await.unwrap();
        assert!(lifecycle.get("mcp_hook_output").is_some(), "{lifecycle}");
        daemon.abort();
    }

    #[tokio::test]
    async fn oversized_nonterminated_local_request_is_rejected_at_the_sentinel() {
        let input = vec![b'x'; crate::runtime::bounded_io::MAX_JSON_FRAME_BYTES + 2];
        let mut reader = BufReader::new(std::io::Cursor::new(input));

        let error = read_request_frame_with_timeout(&mut reader, Duration::from_secs(1))
            .await
            .unwrap_err();

        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn silent_local_peer_is_disconnected_after_the_read_deadline() {
        let (_writer, reader) = tokio::io::duplex(64);
        let mut reader = BufReader::new(reader);

        let error = read_request_frame_with_timeout(&mut reader, Duration::from_millis(20))
            .await
            .unwrap_err();

        assert!(error.to_string().contains("timed out"), "{error:#}");
    }

    #[tokio::test]
    async fn local_connection_permit_is_owned_until_its_task_exits() {
        let slots = Arc::new(Semaphore::new(1));
        let (release, released) = oneshot::channel();

        assert!(spawn_admitted_connection(slots.clone(), async move {
            let _ = released.await;
        }));
        assert!(!spawn_admitted_connection(slots.clone(), async {}));

        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while slots.available_permits() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(slots.available_permits(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reconciliation_scheduler_skips_overlapping_work_without_blocking_the_runtime() {
        let scheduler = ReconciliationScheduler::new();
        let (started_sender, started_receiver) = std::sync::mpsc::channel();
        let (release_sender, release_receiver) = std::sync::mpsc::channel();
        assert!(scheduler.schedule(move || {
            started_sender.send(()).unwrap();
            release_receiver.recv().unwrap();
        }));
        started_receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("the first reconciliation worker must start");

        let overlapping_started = Arc::new(AtomicBool::new(false));
        let overlapping_started_in_worker = overlapping_started.clone();
        let scheduled_at = std::time::Instant::now();
        assert!(!scheduler.schedule(move || {
            overlapping_started_in_worker.store(true, Ordering::SeqCst);
        }));
        assert!(scheduled_at.elapsed() < Duration::from_millis(100));
        assert!(!overlapping_started.load(Ordering::SeqCst));

        release_sender.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !scheduler.schedule(|| {}) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("reconciliation capacity must return when the worker exits");
    }
}
