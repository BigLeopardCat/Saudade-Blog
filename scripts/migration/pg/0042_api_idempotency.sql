-- Unified Idempotency-Key store for /api/v1/ write endpoints.
-- Keys are scoped by (actor_id, method, path, idempotency_key) to prevent cross-user
-- or cross-endpoint collisions and enforce request-body hash consistency.

CREATE TABLE IF NOT EXISTS api_idempotency_key (
    actor_id        INTEGER NOT NULL,
    method          VARCHAR(16) NOT NULL,
    path            VARCHAR(255) NOT NULL,
    idempotency_key VARCHAR(128) NOT NULL,
    request_hash    CHAR(64) NOT NULL,
    status_code     SMALLINT NOT NULL,
    response_body   TEXT NOT NULL,
    created_at      TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (actor_id, method, path, idempotency_key)
);

CREATE INDEX IF NOT EXISTS idx_api_idempotency_key_created_at
    ON api_idempotency_key (created_at);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'saudade_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE api_idempotency_key TO saudade_app;
    END IF;
END $$;
