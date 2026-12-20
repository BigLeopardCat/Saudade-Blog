-- Add optional extension category to support_case and confidentiality flag to user_message.
ALTER TABLE support_case
    ADD COLUMN IF NOT EXISTS category TEXT;

CREATE INDEX IF NOT EXISTS support_case_category_idx
    ON support_case (category)
    WHERE category IS NOT NULL;

ALTER TABLE user_message
    ADD COLUMN IF NOT EXISTS is_sensitive BOOLEAN NOT NULL DEFAULT FALSE;
