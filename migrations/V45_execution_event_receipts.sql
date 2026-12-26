-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_event_receipts (
    project_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    event_fingerprint TEXT NOT NULL,
    replay_of TEXT,
    PRIMARY KEY (project_id, run_id),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id),
    FOREIGN KEY (project_id, replay_of) REFERENCES execution_runs(project_id, id),
    CHECK (length(event_fingerprint) = 64 AND (replay_of IS NULL OR replay_of <> run_id))
);
