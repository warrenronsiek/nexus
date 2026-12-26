// @feature configuration
// @spec docs/features/configuration.md
// @feature runtime
// @spec docs/features/runtime.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature hooks
// @spec docs/features/hooks.md
use super::default_state_dir;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub socket_path: PathBuf,
    pub lock_path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_state_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_enrollment_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook: Option<LocalWebhookConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalWebhookConfig {
    pub listen: SocketAddr,
    pub sources_dir: PathBuf,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        let state = default_state_dir();
        Self {
            socket_path: state.join("nexus.sock"),
            lock_path: state.join("nexus.lock"),
            execution_state_dir: None,
            execution_enrollment_dir: None,
            webhook: None,
        }
    }
}

impl RuntimeConfig {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.execution_state_dir
                .as_ref()
                .is_none_or(|path| path.is_absolute()),
            "runtime.execution_state_dir must be an absolute path"
        );
        if let Some(enrollment) = &self.execution_enrollment_dir {
            ensure!(
                enrollment.is_absolute(),
                "runtime.execution_enrollment_dir must be an absolute path"
            );
            ensure!(
                self.execution_state_dir.is_some(),
                "runtime.execution_enrollment_dir requires runtime.execution_state_dir"
            );
        }
        if let Some(webhook) = &self.webhook {
            webhook.validate(self.execution_enrollment_dir.is_some())?;
        }
        Ok(())
    }
}

impl LocalWebhookConfig {
    fn validate(&self, enrolled: bool) -> Result<()> {
        ensure!(
            self.listen.ip().is_loopback(),
            "runtime.webhook.listen must use loopback"
        );
        ensure!(
            self.sources_dir.is_absolute(),
            "runtime.webhook.sources_dir must be an absolute path"
        );
        ensure!(
            !enrolled,
            "local webhook ingress requires a local execution queue"
        );
        Ok(())
    }
}
