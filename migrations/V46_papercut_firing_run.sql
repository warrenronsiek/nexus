-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE INDEX papercut_hook_firings_run ON papercut_hook_firings(project_id, run_id);
