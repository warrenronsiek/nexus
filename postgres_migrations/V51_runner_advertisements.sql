-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE execution_runner_projects ADD COLUMN advertised_routes TEXT NOT NULL DEFAULT '[]';
