-- Per-user fishing mini-game ledger (user bag vs. Lingyue's stolen stash), daily anti-bot cap, and leaderboard indexes.

CREATE TABLE IF NOT EXISTS user_fishing_stats (
    user_id          INTEGER PRIMARY KEY REFERENCES "user"(id) ON DELETE CASCADE,
    inventory_total  INTEGER NOT NULL DEFAULT 0 CHECK (inventory_total >= 0),
    stolen_total     INTEGER NOT NULL DEFAULT 0 CHECK (stolen_total >= 0),
    lifetime_stolen  INTEGER NOT NULL DEFAULT 0 CHECK (lifetime_stolen >= 0),
    crab_pinches     INTEGER NOT NULL DEFAULT 0 CHECK (crab_pinches >= 0),
    trash_total      INTEGER NOT NULL DEFAULT 0 CHECK (trash_total >= 0),
    inventory_counts JSONB NOT NULL DEFAULT '{}'::jsonb,
    stolen_counts    JSONB NOT NULL DEFAULT '{}'::jsonb,
    discovered_ids   JSONB NOT NULL DEFAULT '[]'::jsonb,
    last_catch_id    TEXT,
    daily_date       DATE NOT NULL DEFAULT CURRENT_DATE,
    daily_catches    INTEGER NOT NULL DEFAULT 0 CHECK (daily_catches >= 0),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

ALTER TABLE user_fishing_stats
    ADD COLUMN IF NOT EXISTS daily_date DATE NOT NULL DEFAULT CURRENT_DATE,
    ADD COLUMN IF NOT EXISTS daily_catches INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_user_fishing_stats_inventory
    ON user_fishing_stats (inventory_total DESC, updated_at ASC);

CREATE INDEX IF NOT EXISTS idx_user_fishing_stats_stolen
    ON user_fishing_stats (lifetime_stolen DESC, updated_at ASC);

CREATE INDEX IF NOT EXISTS idx_user_fishing_stats_crab
    ON user_fishing_stats (crab_pinches DESC, updated_at ASC);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'saudade_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE user_fishing_stats TO saudade_app;
    END IF;
END
$$;
