-- Append-only fishing audit ledger (economy/token pre-research) and daily bait supply (20/day, cap 25).

ALTER TABLE user_fishing_stats
    ADD COLUMN IF NOT EXISTS bait_count INTEGER NOT NULL DEFAULT 20,
    ADD COLUMN IF NOT EXISTS bait_refreshed_date DATE NOT NULL DEFAULT CURRENT_DATE;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_user_fishing_stats_bait_range'
    ) THEN
        ALTER TABLE user_fishing_stats
            ADD CONSTRAINT chk_user_fishing_stats_bait_range
            CHECK (bait_count >= 0 AND bait_count <= 25);
    END IF;
END
$$;

CREATE TABLE IF NOT EXISTS fishing_ledger (
    id              BIGSERIAL PRIMARY KEY,
    user_id         INTEGER NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    cast_id         TEXT UNIQUE,
    event_type      TEXT NOT NULL,
    catch_id        TEXT,
    inventory_delta JSONB NOT NULL DEFAULT '{}'::jsonb,
    stolen_delta    JSONB NOT NULL DEFAULT '{}'::jsonb,
    bait_delta      INTEGER NOT NULL DEFAULT 0,
    meta            JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_fishing_ledger_user_created
    ON fishing_ledger (user_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fishing_ledger_event_created
    ON fishing_ledger (event_type, created_at DESC);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'saudade_app') THEN
        GRANT SELECT, INSERT ON TABLE fishing_ledger TO saudade_app;
        GRANT USAGE, SELECT ON SEQUENCE fishing_ledger_id_seq TO saudade_app;
    END IF;
END
$$;
