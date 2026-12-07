// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md

diesel::table! {
    ticket_records (project_id, id) {
        project_id -> Text,
        id -> Text,
        title -> Text,
        summary -> Text,
        assignment -> Nullable<Text>,
        actor_json -> Text,
        created_at -> Text,
        content_hash -> Text,
        search_text -> Text,
    }
}
diesel::table! {
    ticket_entries (project_id, ticket_id, id) {
        project_id -> Text,
        ticket_id -> Text,
        id -> Text,
        ordinal -> BigInt,
        kind -> Text,
        body -> Text,
        actor_json -> Text,
        created_at -> Text,
        content_hash -> Text,
        search_text -> Text,
    }
}
diesel::table! {
    ticket_features (project_id, ticket_id, repository, key) {
        project_id -> Text,
        ticket_id -> Text,
        repository -> Text,
        key -> Text,
    }
}
diesel::table! {
    ticket_links (project_id, id) {
        project_id -> Text,
        id -> Text,
        ticket_id -> Text,
        entry_id -> Nullable<Text>,
        target_key -> Text,
        target_json -> Text,
        audit_generated -> Bool,
        actor_json -> Text,
        created_at -> Text,
    }
}
diesel::allow_tables_to_appear_in_same_query!(
    ticket_records,
    ticket_entries,
    ticket_features,
    ticket_links,
);
