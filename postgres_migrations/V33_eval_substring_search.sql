-- @feature persistence
-- @feature evals
-- @spec docs/features/persistence.md
-- @spec docs/features/evals.md
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- An operator may build this exact index concurrently before upgrading a large store.
CREATE INDEX IF NOT EXISTS eval_records_search_trgm
    ON eval_records USING gin (search_text gin_trgm_ops);

DO $$
BEGIN
    IF NOT (SELECT indisvalid FROM pg_index
            WHERE indexrelid = 'eval_records_search_trgm'::regclass) THEN
        RAISE EXCEPTION 'eval_records_search_trgm is invalid; drop it and retry the migration';
    END IF;
END
$$;
