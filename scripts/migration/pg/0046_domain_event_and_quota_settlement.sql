-- Domain event outbox and chat run quota settlement ledger.
-- Replaces runtime DDL previously executed on hot paths.

CREATE TABLE IF NOT EXISTS domain_event (
    seq         BIGSERIAL PRIMARY KEY,
    event_type  TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id   INTEGER NOT NULL,
    actor_uid   INTEGER,
    version     BIGINT NOT NULL DEFAULT 1,
    payload     JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS domain_event_type_seq_idx
    ON domain_event (event_type, seq ASC);

CREATE TABLE IF NOT EXISTS chat_run_quota_settlement (
    run_id          TEXT PRIMARY KEY,
    user_id         INTEGER NOT NULL,
    conversation_id INTEGER NOT NULL DEFAULT 0,
    reserved        BOOLEAN NOT NULL DEFAULT FALSE,
    status          TEXT NOT NULL DEFAULT 'pending',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    settled_at      TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_chat_run_quota_settlement_status_created
    ON chat_run_quota_settlement (status, created_at);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'saudade_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE domain_event TO saudade_app;
        GRANT USAGE, SELECT ON SEQUENCE domain_event_seq_seq TO saudade_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE chat_run_quota_settlement TO saudade_app;
    END IF;
END
$$;
