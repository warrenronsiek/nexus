-- @feature execution
-- @spec docs/features/execution.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_cancellations (
    project_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    PRIMARY KEY (project_id, run_id),
    FOREIGN KEY (project_id, run_id) REFERENCES execution_runs(project_id, id)
);

ALTER TABLE execution_attempts DROP CONSTRAINT execution_attempts_result_check;
ALTER TABLE execution_attempts ADD CONSTRAINT execution_attempts_result_check
    CHECK (result IN ('succeeded','failed','interrupted','cancelled'));
