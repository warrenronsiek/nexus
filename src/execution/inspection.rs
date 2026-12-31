// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
use super::{Completion, ExecutionEvidence, ResultInputFailure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize)]
pub struct ExecutionRunReport {
    pub id: Uuid,
    pub project_id: String,
    pub hook_id: String,
    pub hook_revision: String,
    pub source: String,
    pub submission_digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<ExecutionEventReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub papercut_firing: Option<crate::hooks::PapercutFiringReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_firing: Option<crate::hooks::DomainFiringReport>,
    pub created_at: DateTime<Utc>,
    pub deadline: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation_requested_at: Option<DateTime<Utc>>,
    pub actions: Vec<ExecutionActionReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<ExecutionTransition>,
    #[serde(skip_serializing_if = "ExecutionWorkEvidence::is_empty")]
    pub work_evidence: ExecutionWorkEvidence,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub delivery_evidence: Vec<ExecutionDeliveryEvidence>,
}

#[derive(Default, Serialize)]
pub struct ExecutionWorkEvidence {
    pub subjects: Vec<crate::work_history::WorkSubject>,
    pub truncated: bool,
}

impl ExecutionWorkEvidence {
    fn is_empty(&self) -> bool {
        self.subjects.is_empty()
    }
}

#[derive(Serialize)]
pub struct ExecutionTransition {
    pub ordinal: i32,
    pub job_id: Option<Uuid>,
    pub attempt_id: Option<Uuid>,
    pub kind: String,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct ExecutionDeliveryEvidence {
    pub subject: crate::delivery::DeliverySubject,
    pub current_state: Option<String>,
    pub linked_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct ExecutionEventReport {
    pub fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_of: Option<Uuid>,
}

#[derive(Serialize)]
pub struct ExecutionActionReport {
    pub id: Uuid,
    pub ordinal: i32,
    pub project: String,
    pub capability: String,
    pub policy_revision: String,
    pub state: ExecutionState,
    pub attempt: Option<ExecutionAttemptReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding_failure: Option<ResultInputFailure>,
}

#[derive(Serialize)]
pub struct ExecutionAttemptReport {
    pub id: Uuid,
    pub runner: String,
    pub leased_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub result: Option<Completion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<ExecutionEvidence>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionState {
    Waiting,
    Queued,
    Leased,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
    Expired,
}

impl ExecutionState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Queued => "queued",
            Self::Leased => "leased",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
            Self::Expired => "expired",
        }
    }
}

impl ExecutionRunReport {
    pub(crate) fn redact_output(&mut self) {
        for evidence in self
            .actions
            .iter_mut()
            .filter_map(|action| action.attempt.as_mut()?.evidence.as_mut())
        {
            evidence.output = None;
        }
    }
}
