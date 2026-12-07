-- @feature tickets
-- @feature persistence
-- @spec docs/features/tickets.md
-- @spec docs/features/persistence.md
CREATE TABLE ticket_records (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    assignment TEXT,
    actor_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    search_text TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE INDEX ticket_created ON ticket_records(project_id, created_at, id);

CREATE TABLE ticket_entries (
    project_id TEXT NOT NULL,
    ticket_id TEXT NOT NULL,
    id TEXT NOT NULL,
    ordinal BIGINT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('plan', 'comment', 'addendum', 'resolution')),
    body TEXT NOT NULL,
    actor_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    search_text TEXT NOT NULL,
    PRIMARY KEY (project_id, ticket_id, id),
    UNIQUE (project_id, ticket_id, ordinal),
    FOREIGN KEY (project_id, ticket_id) REFERENCES ticket_records(project_id, id)
);
CREATE INDEX ticket_entry_kind ON ticket_entries(project_id, ticket_id, kind, ordinal);

CREATE TABLE ticket_features (
    project_id TEXT NOT NULL,
    ticket_id TEXT NOT NULL,
    repository TEXT NOT NULL,
    key TEXT NOT NULL,
    PRIMARY KEY (project_id, ticket_id, repository, key),
    FOREIGN KEY (project_id, ticket_id) REFERENCES ticket_records(project_id, id)
);
CREATE INDEX ticket_feature_lookup ON ticket_features(project_id, repository, key, ticket_id);

CREATE TABLE ticket_links (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    ticket_id TEXT NOT NULL,
    entry_id TEXT,
    target_key TEXT NOT NULL,
    target_json TEXT NOT NULL,
    audit_generated BOOLEAN NOT NULL,
    actor_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id),
    FOREIGN KEY (project_id, ticket_id) REFERENCES ticket_records(project_id, id),
    FOREIGN KEY (project_id, ticket_id, entry_id) REFERENCES ticket_entries(project_id, ticket_id, id)
);
CREATE INDEX ticket_link_source ON ticket_links(project_id, ticket_id, entry_id, audit_generated, created_at, id);
CREATE INDEX ticket_link_target ON ticket_links(project_id, target_key, created_at, id);
