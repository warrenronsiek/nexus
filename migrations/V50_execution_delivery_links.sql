-- @feature execution
-- @spec docs/features/execution.md
-- @feature delivery-coordination
-- @spec docs/features/delivery-coordination.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_delivery_links (
    project_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    delivery_kind TEXT NOT NULL CHECK (delivery_kind IN ('pull_request', 'rollout', 'deployment')),
    delivery_id TEXT NOT NULL,
    linked_at TEXT NOT NULL,
    PRIMARY KEY (project_id, run_id, delivery_kind, delivery_id),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id)
);
