-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE execution_runners ADD COLUMN draining_since TEXT;
ALTER TABLE execution_runners ADD COLUMN last_contact_at TEXT;
CREATE INDEX execution_runner_project_inventory ON execution_runner_projects(project_id, runner_id);
