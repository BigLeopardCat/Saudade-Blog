-- Per-user chat sidebar preferences and server-validated HITL tool approval overrides.

CREATE TABLE IF NOT EXISTS user_chat_preferences (
    user_id     INTEGER PRIMARY KEY REFERENCES "user"(id) ON DELETE CASCADE,
    preferences JSONB NOT NULL DEFAULT '{}'::jsonb,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'saudade_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE user_chat_preferences TO saudade_app;
    END IF;
END $$;
