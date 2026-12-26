// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @boundary execution-rows: translate typed action inputs from portable JSON storage.
use super::{attempts, jobs, runs, timestamp, DbConnection};
use crate::execution::{Assignment, ExecutionFence, ExecutionLease, QueueAction, QueueSubmission};
use anyhow::Result;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = runs)]
pub(in crate::persistence) struct RunRow {
    pub(super) project_id: String,
    pub(super) id: String,
    source: String,
    delivery_id: String,
    hook_id: String,
    hook_revision: String,
    submission_digest: String,
    created_at: String,
    deadline: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_concurrent_runs: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runner_machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runner_group: Option<String>,
}

impl RunRow {
    pub(super) fn new(
        submission: &QueueSubmission,
        id: Uuid,
        digest: &str,
        now: DateTime<Utc>,
        deadline: DateTime<Utc>,
    ) -> Self {
        let (runner_machine, runner_group) = submission
            .runner
            .as_ref()
            .map_or_else(Default::default, crate::execution::RunnerSelector::route);
        Self {
            project_id: submission.project_id.clone(),
            id: id.to_string(),
            source: submission.source.clone(),
            delivery_id: submission.delivery_id.clone(),
            hook_id: submission.hook_id.clone(),
            hook_revision: submission.hook_revision.clone(),
            submission_digest: digest.into(),
            created_at: timestamp(now),
            deadline: timestamp(deadline),
            max_concurrent_runs: submission.max_concurrent_runs.map(i64::from),
            runner_machine,
            runner_group,
        }
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = jobs)]
pub(in crate::persistence) struct JobRow {
    pub(super) project_id: String,
    pub(super) id: String,
    run_id: String,
    ordinal: i32,
    project_alias: String,
    capability: String,
    policy_revision: String,
    inputs_json: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result_bindings_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binding_failure: Option<String>,
    pub(super) status: String,
    created_at: String,
    pub(super) deadline: String,
}

impl JobRow {
    pub(super) fn from_submission(run: &RunRow, actions: &[QueueAction]) -> Result<Vec<Self>> {
        actions
            .iter()
            .enumerate()
            .map(|(ordinal, action)| {
                Ok(Self {
                    project_id: run.project_id.clone(),
                    id: Uuid::new_v4().to_string(),
                    run_id: run.id.clone(),
                    ordinal: i32::try_from(ordinal)?,
                    project_alias: action.project.clone(),
                    capability: action.capability.clone(),
                    policy_revision: action.policy_revision.clone(),
                    inputs_json: serde_json::to_string(&action.inputs)?,
                    result_bindings_json: action
                        .result_mapping
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?,
                    binding_failure: None,
                    status: if ordinal == 0 { "queued" } else { "waiting" }.into(),
                    created_at: run.created_at.clone(),
                    deadline: run.deadline.clone(),
                })
            })
            .collect()
    }

    pub(super) fn into_lease(
        self,
        fence: ExecutionFence,
        deadline: DateTime<Utc>,
        expires_at: DateTime<Utc>,
        connection: &mut DbConnection,
    ) -> Result<ExecutionLease> {
        let source = runs::table
            .find((&self.project_id, &self.run_id))
            .select(runs::source)
            .first(connection)?;
        let assignment = Assignment {
            attempt_id: fence.attempt_id,
            job_id: fence.job_id,
            runner: fence.runner.clone(),
            project: self.project_alias,
            project_id: self.project_id,
            capability: self.capability,
            policy_revision: self.policy_revision,
            source,
            deadline,
            inputs: serde_json::from_str(&self.inputs_json)?,
        };
        Ok(ExecutionLease {
            run_id: self.run_id.parse()?,
            fence,
            expires_at,
            assignment,
        })
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = attempts)]
pub(in crate::persistence) struct AttemptRow {
    project_id: String,
    id: String,
    job_id: String,
    runner: String,
    leased_at: String,
    pub(super) expires_at: String,
    pub(super) started_at: Option<String>,
    finished_at: Option<String>,
    pub(super) result: Option<String>,
}

impl AttemptRow {
    pub(super) fn fence(&self) -> Result<ExecutionFence> {
        Ok(ExecutionFence {
            project_id: self.project_id.clone(),
            job_id: self.job_id.parse()?,
            attempt_id: self.id.parse()?,
            runner: self.runner.clone(),
        })
    }

    pub(super) fn new(lease: &ExecutionLease, now: DateTime<Utc>) -> Self {
        Self {
            project_id: lease.fence.project_id.clone(),
            id: lease.fence.attempt_id.to_string(),
            job_id: lease.fence.job_id.to_string(),
            runner: lease.fence.runner.clone(),
            leased_at: timestamp(now),
            expires_at: timestamp(lease.expires_at),
            started_at: None,
            finished_at: None,
            result: None,
        }
    }
}
