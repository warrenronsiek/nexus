-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_transitions (
    project_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    job_id TEXT,
    attempt_id TEXT,
    kind TEXT NOT NULL CHECK (kind IN ('accepted', 'cancellation_requested', 'waiting', 'queued', 'leased', 'running', 'succeeded', 'failed', 'cancelled', 'interrupted', 'expired')),
    occurred_at TEXT NOT NULL,
    PRIMARY KEY (project_id, run_id, ordinal),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id),
    FOREIGN KEY (project_id, job_id) REFERENCES execution_jobs(project_id, id)
);
