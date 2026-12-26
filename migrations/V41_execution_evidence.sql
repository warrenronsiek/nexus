-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_logs (
    project_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK (sequence >= 0 AND sequence < 18),
    content TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    PRIMARY KEY (project_id, attempt_id, sequence),
    FOREIGN KEY (project_id, attempt_id) REFERENCES execution_attempts(project_id, id)
);
CREATE INDEX execution_log_content_expiry ON execution_logs(expires_at);

CREATE TABLE execution_evidence (
    project_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    detail TEXT NOT NULL,
    PRIMARY KEY (project_id, attempt_id),
    FOREIGN KEY (project_id, attempt_id) REFERENCES execution_attempts(project_id, id)
);
