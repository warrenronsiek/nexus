// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @boundary signed-webhook: operator-pinned sources authenticate original bytes before schema projection.
mod signatures;

use super::{
    local, parse_event,
    result_bindings::{compile_result_mappings, Bindings},
    Action, LoadedHook, Trigger, WebhookRegistrationReport,
};
use crate::{
    automation_input::{valid_name, MAX_MANIFEST_BYTES},
    execution::{LocalPolicyRoutes, QueueSubmission},
    private_state,
};
use anyhow::{ensure, Context, Result};
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use signatures::{SignatureKey, Verifier};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

const MAX_SOURCES: usize = 32;
const MAX_DELIVERIES_PER_MINUTE: u32 = 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    sources: BTreeMap<String, SourceSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceSettings {
    manifest: PathBuf,
    policy_dir: PathBuf,
    signature: SignatureKey,
}

pub(crate) struct WebhookSource {
    hook: LoadedHook,
    project: String,
    policy: LocalPolicyRoutes,
    bindings: Bindings,
    verifier: Verifier,
    rate: Mutex<Rate>,
}

struct Rate {
    from: Instant,
    accepted: u32,
}

impl Settings {
    fn read(directory: &Path) -> Result<Self> {
        let settings =
            private_state::read(&directory.join("sources.toml"), MAX_MANIFEST_BYTES as u64)?
                .context("missing private webhook sources.toml")?;
        toml::from_str(std::str::from_utf8(&settings)?)
            .map_err(|_| anyhow::anyhow!("invalid private webhook sources.toml"))
    }
}

fn check_distinct_secrets(settings: &Settings) -> Result<()> {
    let mut fingerprints = BTreeSet::new();
    for source in settings.sources.values() {
        if let SignatureKey::Github { secret } = &source.signature {
            ensure!(
                fingerprints.insert(blake3::hash(secret.as_bytes()).to_hex().to_string()),
                "GitHub secrets must be distinct on each webhook route"
            );
        }
    }
    Ok(())
}

impl WebhookSource {
    pub(crate) fn load_all(directory: &Path) -> Result<BTreeMap<String, Self>> {
        private_state::check_directory(directory)?;
        let settings = Settings::read(directory)?;
        check_distinct_secrets(&settings)?;
        ensure!(
            (1..=MAX_SOURCES).contains(&settings.sources.len()),
            "configure between 1 and {MAX_SOURCES} webhook sources"
        );
        settings
            .sources
            .into_iter()
            .map(|(source, settings)| Ok((source.clone(), Self::load(&source, settings)?)))
            .collect()
    }

    fn load(source: &str, settings: SourceSettings) -> Result<Self> {
        ensure!(valid_name(source), "invalid configured webhook source");
        ensure!(
            settings.manifest.is_absolute() && settings.policy_dir.is_absolute(),
            "webhook manifest and policy paths must be absolute"
        );
        let hook = LoadedHook::read(&settings.manifest)?;
        ensure!(
            matches!(&hook.manifest.trigger, Trigger::Webhook { source: name, .. } if name == source),
            "webhook source must match an external trigger in its configured manifest"
        );
        let policy = LocalPolicyRoutes::read(&settings.policy_dir)?;
        let project = source_project(&hook, &policy, source)?;
        let bindings = compile_result_mappings(&policy, source, &hook.manifest.actions)?;
        Ok(Self {
            project,
            hook,
            bindings,
            policy,
            verifier: Verifier::new(settings.signature, format!("/v1/hooks/{source}"))?,
            rate: Mutex::new(Rate {
                from: Instant::now(),
                accepted: 0,
            }),
        })
    }

    pub(crate) fn registration(&self, source: &str) -> (String, WebhookRegistrationReport) {
        let authentication = match &self.verifier {
            Verifier::Github(_) => "github_hmac_sha256",
            Verifier::Ed25519(_) => "http_message_signatures_ed25519",
        };
        (
            self.project.clone(),
            WebhookRegistrationReport {
                hook: self.hook.summary(),
                source: source.to_owned(),
                endpoint_path: format!("/v1/hooks/{source}"),
                authentication,
                actions: self
                    .hook
                    .manifest
                    .actions
                    .iter()
                    .map(Action::route)
                    .collect(),
            },
        )
    }

    pub(crate) fn verify(&self, headers: &HeaderMap, body: &[u8], now: DateTime<Utc>) -> bool {
        self.verifier.verify(headers, body, now.timestamp())
    }

    pub(crate) fn admit(&self) -> bool {
        let mut rate = self
            .rate
            .lock()
            .expect("webhook rate lock is never poisoned");
        if rate.from.elapsed() >= Duration::from_secs(60) {
            rate.from = Instant::now();
            rate.accepted = 0;
        }
        if rate.accepted >= MAX_DELIVERIES_PER_MINUTE {
            return false;
        }
        rate.accepted += 1;
        true
    }

    pub(crate) fn submission(&self, body: &[u8]) -> Result<QueueSubmission> {
        local::submission(
            &self.hook,
            parse_event(body)?,
            &self.policy,
            "webhook",
            self.bindings.clone(),
        )
        .map(|(submission, _)| submission)
    }
}

fn source_project(hook: &LoadedHook, policy: &LocalPolicyRoutes, source: &str) -> Result<String> {
    let mut projects = hook.manifest.actions.iter().map(|action| {
        policy.requires_approval(source, &action.capability, &action.project)?;
        policy.project_id(&action.project)
    });
    let first = projects.next().context("webhook must define an action")??;
    for project in projects {
        ensure!(
            project? == first,
            "hook actions must share a canonical project"
        );
    }
    Ok(first.to_owned())
}
