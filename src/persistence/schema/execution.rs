// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
diesel::table! {
    execution_runs (project_id, id) {
        project_id -> Text,
        id -> Text,
        source -> Text,
        delivery_id -> Text,
        hook_id -> Text,
        hook_revision -> Text,
        submission_digest -> Text,
        created_at -> Text,
        deadline -> Text,
        max_concurrent_runs -> Nullable<BigInt>,
        runner_machine -> Nullable<Text>,
        runner_group -> Nullable<Text>,
    }
}

diesel::table! {
    execution_event_receipts (project_id, run_id) {
        project_id -> Text,
        run_id -> Text,
        event_fingerprint -> Text,
        replay_of -> Nullable<Text>,
    }
}

diesel::table! {
    execution_cancellations (project_id, run_id) {
        project_id -> Text,
        run_id -> Text,
        requested_at -> Text,
    }
}

diesel::table! {
    execution_logs (project_id, attempt_id, sequence) {
        project_id -> Text,
        attempt_id -> Text,
        sequence -> Integer,
        content -> Text,
        recorded_at -> Text,
        expires_at -> Text,
    }
}

diesel::table! {
    execution_evidence (project_id, attempt_id) {
        project_id -> Text,
        attempt_id -> Text,
        detail -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(
    execution_runs,
    execution_jobs,
    execution_attempts,
    execution_cancellations,
    execution_evidence
);

diesel::table! {
    execution_jobs (project_id, id) {
        project_id -> Text,
        id -> Text,
        run_id -> Text,
        ordinal -> Integer,
        project_alias -> Text,
        capability -> Text,
        policy_revision -> Text,
        inputs_json -> Text,
        result_bindings_json -> Nullable<Text>,
        binding_failure -> Nullable<Text>,
        status -> Text,
        created_at -> Text,
        deadline -> Text,
    }
}

diesel::table! {
    execution_attempts (project_id, id) {
        project_id -> Text,
        id -> Text,
        job_id -> Text,
        runner -> Text,
        leased_at -> Text,
        expires_at -> Text,
        started_at -> Nullable<Text>,
        finished_at -> Nullable<Text>,
        result -> Nullable<Text>,
    }
}

diesel::table! {
    execution_delivery_links (project_id, run_id, delivery_kind, delivery_id) {
        project_id -> Text,
        run_id -> Text,
        delivery_kind -> Text,
        delivery_id -> Text,
        linked_at -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(execution_delivery_links, super::delivery_records);

diesel::table! {
    execution_transitions (project_id, run_id, ordinal) {
        project_id -> Text,
        run_id -> Text,
        ordinal -> Integer,
        job_id -> Nullable<Text>,
        attempt_id -> Nullable<Text>,
        kind -> Text,
        occurred_at -> Text,
    }
}
