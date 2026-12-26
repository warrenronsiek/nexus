-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE papercut_hook_subscriptions ADD COLUMN retry_after TEXT;
CREATE INDEX execution_runs_open_deadline ON execution_runs(deadline, project_id, hook_id);
CREATE INDEX execution_runs_project_open_deadline ON execution_runs(project_id, deadline, hook_id);
