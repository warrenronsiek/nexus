-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
UPDATE execution_jobs
SET inputs_json = '{}'
WHERE status IN ('succeeded', 'failed', 'cancelled', 'interrupted', 'expired')
  AND inputs_json <> '{}';
