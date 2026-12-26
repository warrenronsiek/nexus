-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_runners (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    runner_group TEXT NOT NULL,
    created_at TEXT NOT NULL,
    revoked_at TEXT
);

CREATE TABLE execution_runner_projects (
    runner_id TEXT NOT NULL REFERENCES execution_runners(id),
    project_id TEXT NOT NULL,
    PRIMARY KEY (runner_id, project_id)
);

CREATE TABLE execution_runner_invites (
    digest TEXT PRIMARY KEY NOT NULL,
    runner_id TEXT NOT NULL UNIQUE REFERENCES execution_runners(id),
    expires_at TEXT NOT NULL,
    consumed_at TEXT
);

CREATE TABLE execution_runner_certificates (
    fingerprint TEXT PRIMARY KEY NOT NULL,
    runner_id TEXT NOT NULL REFERENCES execution_runners(id),
    issued_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    retired_at TEXT
);
CREATE UNIQUE INDEX execution_runner_current_certificate
    ON execution_runner_certificates(runner_id) WHERE retired_at IS NULL;
