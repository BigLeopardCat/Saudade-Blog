-- Add per-user importance/star flag to notifications and private messages.
ALTER TABLE user_notification
    ADD COLUMN IF NOT EXISTS is_important BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE user_message
    ADD COLUMN IF NOT EXISTS is_important BOOLEAN NOT NULL DEFAULT FALSE;
