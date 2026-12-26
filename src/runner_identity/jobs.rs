// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature execution
// @spec docs/features/execution.md
// @boundary runner-job-protocol: versioned typed queue operations carry bounded action inputs.
use crate::execution::{
    Completion, ExecutionFence, ExecutionHeartbeat, ExecutionLease, ExecutionPublication,
    RunnerOffer,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) const JOBS_PATH: &str = "/runner/v1/jobs";
pub(crate) const MAX_POLL_WAIT_MS: u16 = 2_000;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunnerJobRequest {
    pub version: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub wait_ms: u16,
    pub operation: RunnerJobOperation,
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunnerJobOperation {
    Poll {
        offer: RunnerQueueOffer,
    },
    PollWithControl {
        offer: RunnerQueueOffer,
    },
    Attempt {
        claim: RunnerJobClaim,
        action: RunnerAttemptOperation,
    },
}

impl RunnerJobOperation {
    pub(crate) fn is_poll(&self) -> bool {
        matches!(self, Self::Poll { .. } | Self::PollWithControl { .. })
    }

    pub(crate) fn project_id(&self) -> &str {
        match self {
            Self::Poll { offer } | Self::PollWithControl { offer } => &offer.project_id,
            Self::Attempt { claim, .. } => &claim.project_id,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerQueueOffer {
    pub project_id: String,
    pub project: String,
    pub capability: String,
    pub policy_revision: String,
}

impl RunnerQueueOffer {
    pub(crate) fn for_machine(self, machine: Uuid) -> RunnerOffer {
        RunnerOffer {
            runner: machine_runner(machine),
            project_id: self.project_id,
            project: self.project,
            capability: self.capability,
            policy_revision: self.policy_revision,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerJobClaim {
    pub project_id: String,
    pub job_id: Uuid,
    pub attempt_id: Uuid,
}

impl RunnerJobClaim {
    pub(crate) fn for_machine(self, machine: Uuid) -> ExecutionFence {
        ExecutionFence {
            project_id: self.project_id,
            job_id: self.job_id,
            attempt_id: self.attempt_id,
            runner: machine_runner(machine),
        }
    }
}

impl From<&ExecutionFence> for RunnerJobClaim {
    fn from(fence: &ExecutionFence) -> Self {
        Self {
            project_id: fence.project_id.clone(),
            job_id: fence.job_id,
            attempt_id: fence.attempt_id,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunnerAttemptOperation {
    Accept,
    Start,
    PendingHeartbeat,
    RunningHeartbeat,
    ObserveRunning,
    ObserveExecutionEvidence,
    ObserveRunnerControl,
    Publish { publication: ExecutionPublication },
    Complete { result: Completion },
    Reject,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunnerJobReply {
    Lease {
        lease: Option<Box<ExecutionLease>>,
    },
    Expiry {
        expires_at: DateTime<Utc>,
    },
    Heartbeat {
        state: ExecutionHeartbeat,
    },
    RunnerControl {
        state: ExecutionHeartbeat,
        draining_since: Option<DateTime<Utc>>,
    },
    Draining {
        since: DateTime<Utc>,
    },
    Recorded,
}

pub(crate) fn machine_runner(machine: Uuid) -> String {
    format!("machine.{machine}")
}
