-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE INDEX hook_events_project_kind_id ON events(project_id, kind, id);

CREATE TABLE papercut_hook_revisions (
    project_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    definition TEXT NOT NULL,
    PRIMARY KEY (project_id, hook_id, revision)
);

CREATE TABLE papercut_hook_subscriptions (
    project_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    enabled BOOLEAN NOT NULL,
    cursor BIGINT NOT NULL,
    PRIMARY KEY (project_id, hook_id),
    FOREIGN KEY (project_id, hook_id, revision)
        REFERENCES papercut_hook_revisions(project_id, hook_id, revision)
);
CREATE INDEX papercut_hooks_enabled ON papercut_hook_subscriptions(project_id, enabled);

CREATE TABLE papercut_hook_firings (
    project_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    threshold BIGINT NOT NULL,
    revision TEXT NOT NULL,
    event_id BIGINT NOT NULL,
    run_id TEXT NOT NULL,
    PRIMARY KEY (project_id, hook_id, threshold, subject_id),
    FOREIGN KEY (project_id, hook_id, revision)
        REFERENCES papercut_hook_revisions(project_id, hook_id, revision),
    FOREIGN KEY (project_id, run_id)
        REFERENCES execution_runs(project_id, id),
    FOREIGN KEY (event_id) REFERENCES events(id)
);
