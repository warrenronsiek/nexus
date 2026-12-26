// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
diesel::table! {
    execution_runners (id) {
        id -> Text,
        name -> Text,
        runner_group -> Text,
        created_at -> Text,
        revoked_at -> Nullable<Text>,
        draining_since -> Nullable<Text>,
        last_contact_at -> Nullable<Text>,
    }
}

diesel::table! {
    execution_runner_projects (runner_id, project_id) {
        runner_id -> Text,
        project_id -> Text,
        advertised_routes -> Text,
    }
}

diesel::table! {
    execution_runner_invites (digest) {
        digest -> Text,
        runner_id -> Text,
        expires_at -> Text,
        consumed_at -> Nullable<Text>,
    }
}

diesel::table! {
    execution_runner_certificates (fingerprint) {
        fingerprint -> Text,
        runner_id -> Text,
        issued_at -> Text,
        expires_at -> Text,
        retired_at -> Nullable<Text>,
    }
}

diesel::joinable!(execution_runner_projects -> execution_runners (runner_id));
diesel::joinable!(execution_runner_invites -> execution_runners (runner_id));
diesel::joinable!(execution_runner_certificates -> execution_runners (runner_id));
diesel::allow_tables_to_appear_in_same_query!(
    execution_runner_projects,
    execution_runner_invites,
    execution_runner_certificates,
    execution_runner_renewals,
    execution_runners
);

diesel::table! {
    execution_runner_renewals (previous_fingerprint) {
        previous_fingerprint -> Text,
        fingerprint -> Text,
        request_digest -> Text,
        public_certificate -> Text,
    }
}
