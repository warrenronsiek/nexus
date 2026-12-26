// @feature execution
// @spec docs/features/execution.md
// @boundary execution-queue: job inputs are bounded schema-governed JSON values.
use crate::{
    automation_input::{valid_name, MAX_EVENT_BYTES},
    config::canonical_project_id,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub(crate) const MAX_RUN_ACTIONS: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueSubmission {
    pub project_id: String,
    pub source: String,
    pub delivery_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_fingerprint: Option<String>,
    pub hook_id: String,
    pub hook_revision: String,
    /// Scheduling metadata pinned by the hook revision. Preserve delivery digests
    /// for events accepted before this metadata was enforced.
    #[serde(skip)]
    pub max_concurrent_runs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<RunnerSelector>,
    pub deadline: QueueDeadline,
    pub actions: Vec<QueueAction>,
}

#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunnerSelector {
    Machine {
        #[schemars(with = "String")]
        id: Uuid,
    },
    Group {
        name: String,
    },
}

impl RunnerSelector {
    pub(crate) fn validate(&self) -> bool {
        match self {
            Self::Machine { id } => !id.is_nil(),
            Self::Group { name } => valid_name(name),
        }
    }

    pub(crate) fn route(&self) -> (Option<String>, Option<String>) {
        match self {
            Self::Machine { id } => (Some(crate::runner_identity::machine_runner(*id)), None),
            Self::Group { name } => (None, Some(name.clone())),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum QueueDeadline {
    Absolute(DateTime<Utc>),
    After { seconds: u32 },
}

impl QueueDeadline {
    pub(crate) fn deadline_at(&self, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
        let deadline = match self {
            Self::Absolute(deadline) => *deadline,
            Self::After { seconds } => now + TimeDelta::seconds(i64::from(*seconds)),
        };
        ensure!(
            deadline > now && deadline <= now + TimeDelta::days(7),
            "invalid execution queue deadline"
        );
        Ok(deadline)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueAction {
    pub project: String,
    pub capability: String,
    pub policy_revision: String,
    pub inputs: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_mapping: Option<super::ResultInputMapping>,
}

pub struct RunnerOffer {
    pub runner: String,
    pub project_id: String,
    pub project: String,
    pub capability: String,
    pub policy_revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionFence {
    pub project_id: String,
    pub job_id: Uuid,
    pub attempt_id: Uuid,
    pub runner: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionLease {
    pub run_id: Uuid,
    pub fence: ExecutionFence,
    pub expires_at: DateTime<Utc>,
    pub assignment: super::Assignment,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionCancellation {
    pub run_id: Uuid,
    pub requested_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct ExecutionReplay {
    pub run_id: Uuid,
    pub replay_of: Uuid,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionHeartbeat {
    pub expires_at: DateTime<Utc>,
    pub cancel_requested: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completion {
    Succeeded,
    Failed,
    Interrupted,
    Cancelled,
}

impl Completion {
    pub(crate) fn status(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Cancelled => "cancelled",
        }
    }
}

impl QueueSubmission {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.max_concurrent_runs
                .is_none_or(|limit| (1..=128).contains(&limit))
                && self.runner.as_ref().is_none_or(RunnerSelector::validate),
            "invalid execution routing or run concurrency"
        );
        ensure!(
            canonical_project(&self.project_id)
                && valid_name(&self.hook_id)
                && valid_name(&self.source)
                && revision(&self.hook_revision),
            "invalid execution submission scope or revision"
        );
        ensure!(
            (1..=128).contains(&self.delivery_id.len())
                && !self.delivery_id.chars().any(char::is_control)
                && self.event_fingerprint.as_deref().is_none_or(revision)
                && (1..=MAX_RUN_ACTIONS).contains(&self.actions.len()),
            "invalid delivery identity or action count"
        );
        ensure!(
            self.actions[0].result_mapping.is_none(),
            "the first action cannot consume a previous result"
        );
        self.actions.iter().try_for_each(QueueAction::validate)
    }
}

impl QueueAction {
    fn validate(&self) -> Result<()> {
        ensure!(
            valid_name(&self.project)
                && valid_name(&self.capability)
                && revision(&self.policy_revision),
            "invalid queued action scope or revision"
        );
        ensure!(
            serde_json::to_vec(&self.inputs)?.len() <= MAX_EVENT_BYTES,
            "queued inputs exceed their byte limit"
        );
        if let Some(mapping) = &self.result_mapping {
            mapping.validate(&self.inputs)?;
        }
        Ok(())
    }
}

impl RunnerOffer {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            valid_name(&self.runner)
                && canonical_project(&self.project_id)
                && valid_name(&self.project)
                && valid_name(&self.capability)
                && revision(&self.policy_revision),
            "invalid runner offer"
        );
        Ok(())
    }
}

fn canonical_project(value: &str) -> bool {
    canonical_project_id(value) == Ok(value)
}

fn revision(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
