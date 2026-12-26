-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
ALTER TABLE execution_jobs ADD COLUMN result_bindings_json TEXT;
ALTER TABLE execution_jobs ADD COLUMN binding_failure TEXT;
