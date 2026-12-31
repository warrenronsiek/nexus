// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{events, execution_runs, papercuts};

diesel::table! {
    papercut_hook_revisions (project_id, hook_id, revision) {
        project_id -> Text,
        hook_id -> Text,
        revision -> Text,
        definition -> Text,
    }
}

diesel::table! {
    papercut_hook_subscriptions (project_id, hook_id) {
        project_id -> Text,
        hook_id -> Text,
        revision -> Text,
        enabled -> Bool,
        cursor -> BigInt,
        retry_after -> Nullable<Text>,
        event_kind -> Text,
        served_at -> Nullable<Text>,
    }
}

diesel::table! {
    papercut_hook_firings (project_id, hook_id, threshold, subject_id) {
        project_id -> Text,
        hook_id -> Text,
        subject_id -> Text,
        threshold -> BigInt,
        revision -> Text,
        event_id -> BigInt,
        run_id -> Text,
        evaluation -> Nullable<Text>,
    }
}

diesel::table! {
    hook_timers (project_id, hook_id, event_id) {
        project_id -> Text,
        hook_id -> Text,
        event_id -> BigInt,
        due_at -> Text,
    }
}

diesel::table! {
    hook_counters (project_id, hook_id, subject_id) {
        project_id -> Text,
        hook_id -> Text,
        subject_id -> Text,
        occurrences -> BigInt,
    }
}

diesel::allow_tables_to_appear_in_same_query!(events, papercut_hook_subscriptions, hook_timers);
diesel::allow_tables_to_appear_in_same_query!(papercut_hook_subscriptions, papercut_hook_revisions);
diesel::allow_tables_to_appear_in_same_query!(papercuts, papercut_hook_firings);
diesel::allow_tables_to_appear_in_same_query!(execution_runs, papercut_hook_firings);
