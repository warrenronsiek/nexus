// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @boundary execution-read: closed, bounded run, attempt and page selectors.
use crate::execution::{
    ExecutionLogPage, ExecutionRunFilter, ExecutionRunPage, ExecutionRunReport,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionReadRequest {
    pub query: ExecutionQuery,
    pub project_root: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExecutionQuery {
    HookEvents,
    HookSchemas,
    HookDraft {
        draft: crate::hooks::HookDraft,
    },
    HookSubscriptions {
        after: Option<String>,
    },
    #[serde(rename = "execution_runs")]
    Runs {
        #[serde(default)]
        filter: ExecutionRunFilter,
    },
    #[serde(rename = "execution_run")]
    Run {
        #[schemars(with = "String")]
        run_id: Uuid,
        #[serde(default)]
        include_output: bool,
    },
    #[serde(rename = "execution_logs")]
    Logs {
        #[schemars(with = "String")]
        attempt_id: Uuid,
        #[schemars(range(min = 0, max = 17))]
        after: Option<i32>,
    },
}

#[derive(Serialize)]
pub struct ExecutionReadResponse {
    pub ok: bool,
    #[serde(flatten)]
    pub data: ExecutionReadData,
}

impl std::fmt::Debug for ExecutionReadResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExecutionReadResponse")
            .field("ok", &self.ok)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ExecutionReadData {
    HookEvents(crate::hooks::DomainEventCatalog),
    HookSchemas(crate::hooks::HookSchemas),
    HookDraft(crate::hooks::HookDraftReport),
    HookSubscriptions(crate::hooks::HookSubscriptionPage),
    Runs(ExecutionRunPage),
    Run {
        run: Option<Box<ExecutionRunReport>>,
    },
    Logs(ExecutionLogPage),
}
