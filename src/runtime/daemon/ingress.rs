// @feature runtime
// @spec docs/features/runtime.md
// @feature hooks
// @spec docs/features/hooks.md
use crate::{config::LoadedConfig, runtime::server::WebhookListener, NexusService};
use anyhow::{Context, Result};
use std::{path::Path, sync::Arc};
use tokio::net::UnixListener;

type DaemonListeners = (
    Arc<NexusService>,
    UnixListener,
    Option<tokio::task::JoinHandle<()>>,
);

pub(super) async fn start_listeners(
    loaded: LoadedConfig,
    socket_path: &Path,
) -> Result<DaemonListeners> {
    let webhooks = local_webhook_listener(&loaded).await;
    let mut service = NexusService::new(loaded)?;
    if let Some(listener) = &webhooks {
        service.configure_webhook_registrations(listener.registrations());
    }
    let service = Arc::new(service);
    let unix = UnixListener::bind(socket_path)
        .with_context(|| format!("bind {}", socket_path.display()))?;
    let ingress = webhooks.map(|webhooks| {
        let service = service.clone();
        tokio::spawn(async move {
            if let Err(error) = webhooks.serve(service).await {
                eprintln!("Nexus local webhook listener stopped: {error}");
            }
        })
    });
    Ok((service, unix, ingress))
}

async fn local_webhook_listener(loaded: &LoadedConfig) -> Option<WebhookListener> {
    let settings = loaded.config.runtime.webhook.as_ref()?;
    match WebhookListener::bind(settings.listen, &settings.sources_dir).await {
        Ok(listener) => Some(listener),
        Err(error) => {
            eprintln!("Nexus local webhook ingress stayed disabled: {error}");
            None
        }
    }
}
