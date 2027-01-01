-- Per-user chat sidebar preferences and server-validated HITL tool approval overrides.

CREATE TABLE IF NOT EXISTS user_chat_preferences (
    user_id     INTEGER PRIMARY KEY REFERENCES "user"(id) ON DELETE CASCADE,
    preferences JSONB NOT NULL DEFAULT '{}'::jsonb,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
