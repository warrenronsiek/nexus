-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE INDEX execution_open_attempt_expiry ON execution_attempts(expires_at, project_id, id)
    WHERE result IS NULL;
CREATE INDEX execution_waiting_job_expiry ON execution_jobs(status, deadline, project_id, id);
