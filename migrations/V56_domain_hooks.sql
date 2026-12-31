-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE papercut_hook_subscriptions
    ADD COLUMN event_kind TEXT NOT NULL DEFAULT 'papercut_upvote_count_changed';
ALTER TABLE papercut_hook_subscriptions ADD COLUMN served_at TEXT;
CREATE INDEX hook_subscriptions_by_event
    ON papercut_hook_subscriptions(project_id, event_kind, enabled);
ALTER TABLE papercut_hook_firings ADD COLUMN evaluation TEXT;

CREATE TABLE hook_timers (
    project_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    event_id BIGINT NOT NULL,
    due_at TEXT NOT NULL,
    PRIMARY KEY (project_id, hook_id, event_id),
    FOREIGN KEY (project_id, hook_id)
        REFERENCES papercut_hook_subscriptions(project_id, hook_id),
    FOREIGN KEY (event_id) REFERENCES events(id)
);
CREATE INDEX hook_timers_due ON hook_timers(project_id, hook_id, due_at, event_id);

CREATE TABLE hook_counters (
    project_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    occurrences BIGINT NOT NULL CHECK (occurrences > 0),
    PRIMARY KEY (project_id, hook_id, subject_id),
    FOREIGN KEY (project_id, hook_id)
        REFERENCES papercut_hook_subscriptions(project_id, hook_id)
);
