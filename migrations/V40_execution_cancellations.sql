-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_cancellations (
    project_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    PRIMARY KEY (project_id, run_id),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id)
);

-- SQLite cannot extend a CHECK constraint in place.
ALTER TABLE execution_attempts RENAME TO execution_attempts_before_cancellation;
CREATE TABLE execution_attempts (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    runner TEXT NOT NULL,
    leased_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    result TEXT CHECK (result IN ('succeeded','failed','interrupted','cancelled')),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, job_id),
    FOREIGN KEY (project_id, job_id) REFERENCES execution_jobs(project_id, id)
);
INSERT INTO execution_attempts (
    project_id, id, job_id, runner, leased_at, expires_at, started_at, finished_at, result
)
SELECT project_id, id, job_id, runner, leased_at, expires_at, started_at, finished_at, result
FROM execution_attempts_before_cancellation;
DROP TABLE execution_attempts_before_cancellation;
CREATE INDEX execution_runner_open_attempts
    ON execution_attempts(runner, expires_at, id) WHERE result IS NULL;
