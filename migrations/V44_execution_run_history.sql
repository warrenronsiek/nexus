-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE INDEX execution_history_project ON execution_runs (project_id, created_at, id);
CREATE INDEX execution_history_hook ON execution_runs (project_id, hook_id, created_at, id);
CREATE INDEX execution_history_source ON execution_runs (project_id, source, created_at, id);
