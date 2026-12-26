-- @feature hooks
-- @spec docs/features/hooks.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE UNIQUE INDEX execution_webhook_delivery
    ON execution_runs(source, delivery_id)
    WHERE delivery_id LIKE 'webhook:%';
