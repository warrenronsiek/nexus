// @feature hooks
// @spec docs/features/hooks.md
// @feature runtime
// @feature persistence
// @feature configuration
// @feature analyst
// @spec docs/features/runtime.md
// @spec docs/features/persistence.md
// @spec docs/features/configuration.md
// @spec docs/features/analyst.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
use super::{sqlite_import, Args, ServerMode};
use anyhow::{bail, Context, Result};
use nexus::runtime::server::{
    default_credentials_path, disable_in_process_model_providers, load_or_generate_secret,
    serve_listener, BrowserConfig, RunnerListeners, ServerSecret, WebhookListener,
};
use nexus::{Config, NexusService};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

const HEALTH_READY_FILE_ENV: &str = "NEXUS_HEALTH_READY_FILE";

pub(super) async fn run(args: Args) -> Result<()> {
    match args.mode {
        ServerMode::Import => import_offline(args),
        ServerMode::Export => export_offline(args),
        ServerMode::Serve => PreparedServer::prepare(args).await?.serve().await,
    }
}

fn import_offline(args: Args) -> Result<()> {
    let inputs = StartupInputs::resolve(args)?;
    sqlite_import::run(inputs.import_sqlite, &inputs.database_url)
}

fn export_offline(args: Args) -> Result<()> {
    let inputs = StartupInputs::resolve(args)?;
    let mut store = nexus::persistence::Store::connect(&inputs.database_url)?;
    store.write_streamed_snapshot(std::io::BufWriter::new(std::io::stdout().lock()))?;
    Ok(())
}

pub(super) fn database_url(argument: Option<String>) -> Result<String> {
    let url = argument
        .or_else(|| std::env::var("NEXUS_DATABASE_URL").ok())
        .context("NEXUS_DATABASE_URL or --database-url is required")?;
    if url.trim().is_empty() {
        bail!("PostgreSQL database URL cannot be empty");
    }
    Ok(url)
}

struct StartupInputs {
    listen: SocketAddr,
    database_url: String,
    secret: Option<String>,
    secret_file: Option<PathBuf>,
    allowed_origins: Vec<String>,
    web_credentials_file: PathBuf,
    web_origin: Option<String>,
    config: Option<PathBuf>,
    import_sqlite: Option<PathBuf>,
}

impl StartupInputs {
    fn resolve(args: Args) -> Result<Self> {
        let database_url = database_url(args.database_url)?;
        Ok(Self {
            listen: args.listen,
            database_url,
            secret: args.secret.or_else(|| std::env::var("NEXUS_SECRET").ok()),
            secret_file: args
                .secret_file
                .or_else(|| std::env::var_os("NEXUS_SECRET_FILE").map(PathBuf::from)),
            allowed_origins: args.allowed_origins,
            web_credentials_file: args
                .web_credentials_file
                .or_else(|| std::env::var_os("NEXUS_WEB_CREDENTIALS_FILE").map(PathBuf::from))
                .map(Ok)
                .unwrap_or_else(default_credentials_path)?,
            web_origin: args
                .web_origin
                .or_else(|| std::env::var("NEXUS_WEB_ORIGIN").ok())
                .filter(|value| !value.is_empty()),
            config: args.config,
            import_sqlite: args.import_sqlite,
        })
    }

    async fn open_for_serving(self, webhooks: Option<WebhookListener>) -> Result<PreparedServer> {
        sqlite_import::run(self.import_sqlite.clone(), &self.database_url)?;
        self.bind(webhooks).await
    }

    async fn bind(self, webhooks: Option<WebhookListener>) -> Result<PreparedServer> {
        let loaded_secret =
            load_or_generate_secret(self.secret.as_deref(), self.secret_file.as_deref())?;
        if loaded_secret.was_generated() {
            let path = self
                .secret_file
                .as_deref()
                .expect("generated server credentials always have a secret file");
            eprintln!("generated Nexus bearer secret at {}", path.display());
        }
        let browser = BrowserConfig::load(&self.web_credentials_file, self.web_origin.as_deref())?;
        if !browser.configured() {
            eprintln!(
                "Browser login is disabled until credentials are configured with nexus setup"
            );
        }
        let loaded = Config::load(self.config.as_deref(), None)?;
        let mut service = NexusService::connect(loaded, &self.database_url)?;
        if let Some(listener) = &webhooks {
            service.configure_webhook_registrations(listener.registrations());
        }
        let service = Arc::new(service);
        let listener = tokio::net::TcpListener::bind(self.listen)
            .await
            .with_context(|| format!("bind Nexus service at {}", self.listen))?;
        eprintln!("Nexus service listening on {}", listener.local_addr()?);
        Ok(PreparedServer {
            listener,
            service,
            secret: loaded_secret.verifier(),
            allowed_origins: self.allowed_origins,
            browser,
            runner: None,
            webhooks,
        })
    }
}

struct PreparedServer {
    listener: tokio::net::TcpListener,
    service: Arc<NexusService>,
    secret: ServerSecret,
    allowed_origins: Vec<String>,
    browser: BrowserConfig,
    runner: Option<RunnerListeners>,
    webhooks: Option<WebhookListener>,
}

impl PreparedServer {
    async fn prepare(args: Args) -> Result<Self> {
        configure_provider_access(args.allow_local_providers);
        clear_health_readiness_marker()?;
        let runner = bind_runners(&args).await?;
        let webhooks = bind_webhooks(&args).await?;
        let mut server = StartupInputs::resolve(args)?
            .open_for_serving(webhooks)
            .await?;
        server.runner = runner;
        Ok(server)
    }

    async fn serve(self) -> Result<()> {
        mark_health_ready()?;
        let runner_service = self.service.clone();
        let webhook_service = self.service.clone();
        let runner = self
            .runner
            .map(|listener| async move { listener.serve(runner_service).await });
        let webhooks = self
            .webhooks
            .map(|listener| async move { listener.serve(webhook_service).await });
        tokio::select! {
            result = serve_listener(
                self.listener,
                self.service,
                self.secret,
                self.allowed_origins,
                self.browser,
            ) => result,
            result = serve_optional(runner) => result,
            result = serve_optional(webhooks) => result,
            result = termination_signal() => {
                result?;
                eprintln!("Nexus service received a termination signal");
                std::process::exit(0);
            }
        }
    }
}

async fn bind_runners(args: &Args) -> Result<Option<RunnerListeners>> {
    match (
        args.runner_enrollment_listen,
        args.runner_workload_listen,
        &args.runner_tls_dir,
    ) {
        (Some(enrollment), Some(workload), Some(directory)) => {
            RunnerListeners::bind(enrollment, workload, directory)
                .await
                .map(Some)
        }
        _ => Ok(None),
    }
}

async fn bind_webhooks(args: &Args) -> Result<Option<WebhookListener>> {
    match (args.webhook_listen, &args.webhook_sources_dir) {
        (Some(address), Some(directory)) => {
            WebhookListener::bind(address, directory).await.map(Some)
        }
        _ => Ok(None),
    }
}

async fn serve_optional(
    listener: Option<impl std::future::Future<Output = Result<()>>>,
) -> Result<()> {
    match listener {
        Some(listener) => listener.await,
        None => std::future::pending().await,
    }
}

fn configure_provider_access(allow_local_providers: bool) {
    if allow_local_providers {
        eprintln!(
            "WARNING: local model providers can read nexus-server files and process state; use only with external OS isolation"
        );
    } else {
        disable_in_process_model_providers();
    }
}

fn health_readiness_marker() -> Option<PathBuf> {
    std::env::var_os(HEALTH_READY_FILE_ENV).map(PathBuf::from)
}

fn clear_health_readiness_marker() -> Result<()> {
    let Some(path) = health_readiness_marker() else {
        return Ok(());
    };
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("clear {}", path.display())),
    }
}

fn mark_health_ready() -> Result<()> {
    let Some(path) = health_readiness_marker() else {
        return Ok(());
    };
    std::fs::write(&path, format!("{}\n", std::process::id()))
        .with_context(|| format!("write {}", path.display()))
}

async fn termination_signal() -> Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .context("install SIGTERM handler")?;
    tokio::select! {
        _ = terminate.recv() => Ok(()),
        result = tokio::signal::ctrl_c() => result.context("install Ctrl-C handler"),
    }
}
