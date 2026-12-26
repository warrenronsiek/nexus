-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_runs (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    source TEXT NOT NULL,
    delivery_id TEXT NOT NULL,
    hook_id TEXT NOT NULL,
    hook_revision TEXT NOT NULL,
    submission_digest TEXT NOT NULL,
    created_at TEXT NOT NULL,
    deadline TEXT NOT NULL,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, hook_id, source, delivery_id)
);

CREATE TABLE execution_jobs (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    project_alias TEXT NOT NULL,
    capability TEXT NOT NULL,
    policy_revision TEXT NOT NULL,
    inputs_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('waiting','queued','leased','running','succeeded','failed','cancelled','interrupted','expired')),
    created_at TEXT NOT NULL,
    deadline TEXT NOT NULL,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, run_id, ordinal),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id)
);
CREATE INDEX execution_job_ready ON execution_jobs(project_id, status, project_alias, capability, policy_revision, created_at, id);

CREATE TABLE execution_attempts (
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    runner TEXT NOT NULL,
    leased_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    result TEXT CHECK (result IN ('succeeded','failed','interrupted')),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, job_id),
    FOREIGN KEY (project_id, job_id) REFERENCES execution_jobs(project_id, id)
);
