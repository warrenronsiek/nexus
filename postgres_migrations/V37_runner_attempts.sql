-- @feature execution
-- @spec docs/features/execution.md
-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
CREATE INDEX execution_runner_open_attempts
    ON execution_attempts(runner, expires_at, id) WHERE result IS NULL;
