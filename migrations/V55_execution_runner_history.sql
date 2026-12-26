-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE INDEX execution_attempts_runner_history ON execution_attempts(project_id, runner, job_id);
