-- Add confidentiality flag to user_notification (title-only for Agent, full content in Web UI).
ALTER TABLE user_notification
    ADD COLUMN IF NOT EXISTS is_sensitive BOOLEAN NOT NULL DEFAULT FALSE;
