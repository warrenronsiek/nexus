// @feature execution
// @spec docs/features/execution.md
use super::ExecutionState;
use crate::automation_input::valid_name;
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecutionRunCursor {
    pub created_at: DateTime<Utc>,
    #[schemars(with = "String")]
    pub id: Uuid,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecutionRunFilter {
    pub before: Option<ExecutionRunCursor>,
    #[schemars(
        length(min = 1, max = 128),
        regex(pattern = "^[a-zA-Z0-9][a-zA-Z0-9_.-]*$")
    )]
    pub hook: Option<String>,
    #[schemars(
        length(min = 1, max = 128),
        regex(pattern = "^[a-zA-Z0-9][a-zA-Z0-9_.-]*$")
    )]
    pub source: Option<String>,
    pub action_state: Option<ExecutionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub runner_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
}

impl ExecutionRunFilter {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.hook.as_deref().is_none_or(valid_name),
            "invalid hook filter"
        );
        ensure!(
            self.source.as_deref().is_none_or(valid_name),
            "invalid source filter"
        );
        if let Some((from, until)) = self.from.zip(self.until) {
            ensure!(from < until, "invalid execution run time range");
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct ExecutionRunListItem {
    pub id: Uuid,
    pub hook_id: String,
    pub hook_revision: String,
    pub source: String,
    pub created_at: DateTime<Utc>,
    pub deadline: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct ExecutionRunPage {
    pub runs: Vec<ExecutionRunListItem>,
    pub next_before: Option<ExecutionRunCursor>,
}
