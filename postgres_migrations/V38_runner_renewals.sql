-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
-- @feature persistence
-- @spec docs/features/persistence.md
CREATE TABLE execution_runner_renewals (
    previous_fingerprint TEXT PRIMARY KEY NOT NULL REFERENCES execution_runner_certificates(fingerprint),
    fingerprint TEXT NOT NULL UNIQUE REFERENCES execution_runner_certificates(fingerprint),
    request_digest TEXT NOT NULL,
    public_certificate TEXT NOT NULL
);
