-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE execution_runs ADD COLUMN runner_machine TEXT;
ALTER TABLE execution_runs ADD COLUMN runner_group TEXT CHECK (runner_group IS NULL OR runner_machine IS NULL);
