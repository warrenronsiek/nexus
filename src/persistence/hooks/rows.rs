// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{firings, revisions, subscriptions};
use crate::hooks::InternalHookRegistration;
use crate::persistence::schema::{hook_counters, hook_timers};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = revisions)]
pub(in crate::persistence) struct RevisionRow {
    project_id: String,
    hook_id: String,
    revision: String,
    definition: String,
}

impl RevisionRow {
    pub(super) fn new(hook: &InternalHookRegistration, definition: &str) -> Self {
        Self {
            project_id: hook.project_id.clone(),
            hook_id: hook.hook_id.clone(),
            revision: hook.revision.clone(),
            definition: definition.into(),
        }
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = subscriptions)]
pub(in crate::persistence) struct SubscriptionRow {
    pub(super) project_id: String,
    pub(super) hook_id: String,
    pub(super) revision: String,
    pub(super) enabled: bool,
    pub(super) cursor: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_after: Option<String>,
    #[serde(default = "legacy_kind")]
    pub(super) event_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    served_at: Option<String>,
}

impl SubscriptionRow {
    pub(super) fn due_at(&self, instant: &str) -> bool {
        self.enabled
            && self
                .retry_after
                .as_deref()
                .is_none_or(|retry| retry <= instant)
    }

    pub(super) fn new(hook: &InternalHookRegistration, cursor: i64) -> Self {
        Self {
            project_id: hook.project_id.clone(),
            hook_id: hook.hook_id.clone(),
            revision: hook.revision.clone(),
            enabled: hook.enabled,
            cursor,
            retry_after: None,
            event_kind: hook.event.storage_kind().into(),
            served_at: None,
        }
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = firings)]
pub(in crate::persistence) struct FiringRow {
    project_id: String,
    hook_id: String,
    subject_id: String,
    threshold: i64,
    revision: String,
    event_id: i64,
    run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evaluation: Option<String>,
}

impl FiringRow {
    pub(super) fn new(
        hook: &InternalHookRegistration,
        subject: &str,
        event_id: i64,
        run_id: Uuid,
        evaluation: Option<String>,
    ) -> Self {
        Self {
            project_id: hook.project_id.clone(),
            hook_id: hook.hook_id.clone(),
            subject_id: subject.into(),
            threshold: hook.threshold,
            revision: hook.revision.clone(),
            event_id,
            run_id: run_id.to_string(),
            evaluation,
        }
    }
}

fn legacy_kind() -> String {
    crate::hooks::PAPERCUT_TRANSITION_KIND.into()
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = hook_timers)]
pub(in crate::persistence) struct TimerRow {
    project_id: String,
    hook_id: String,
    event_id: i64,
    due_at: String,
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = hook_counters)]
pub(in crate::persistence) struct CounterRow {
    project_id: String,
    hook_id: String,
    subject_id: String,
    occurrences: i64,
}
