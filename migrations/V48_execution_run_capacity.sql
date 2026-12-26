-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE execution_runs ADD COLUMN max_concurrent_runs BIGINT
    CHECK (max_concurrent_runs BETWEEN 1 AND 128);
CREATE INDEX execution_jobs_project_occupancy
    ON execution_jobs(status, ordinal, project_id, run_id);
