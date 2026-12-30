-- Performance & full-text/trigram search indexes for public, personal, and admin queries.
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- Trigram GIN indexes accelerating ILIKE '%...%' across articles, talks, comments, accounts, chat, and gallery.
CREATE INDEX IF NOT EXISTS idx_note_title_trgm
    ON note USING gin (title gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_note_description_trgm
    ON note USING gin (description gin_trgm_ops)
    WHERE description IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_note_content_trgm
    ON note USING gin (content gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_talk_title_trgm
    ON talk USING gin (title gin_trgm_ops)
    WHERE title IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_talk_content_trgm
    ON talk USING gin (content gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_talk_author_trgm
    ON talk USING gin (author gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_note_comment_content_trgm
    ON note_comment USING gin (content gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_announcement_title_trgm
    ON announcement USING gin (title gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_announcement_content_trgm
    ON announcement USING gin (content gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_user_username_trgm
    ON "user" USING gin (username gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_user_nickname_trgm
    ON "user" USING gin (nickname gin_trgm_ops)
    WHERE nickname IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_chat_history_content_trgm
    ON chat_history USING gin (content gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_image_metadata_display_name_trgm
    ON image_metadata USING gin (display_name gin_trgm_ops)
    WHERE display_name IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_image_metadata_description_trgm
    ON image_metadata USING gin (description gin_trgm_ops)
    WHERE description IS NOT NULL;

-- Composite & partial B-tree indexes covering hot listing, inbox, outbox, and stats paths.
CREATE INDEX IF NOT EXISTS idx_note_public_top_created
    ON note (is_top DESC, created_at DESC, id DESC)
    WHERE is_public = true AND status IN ('public', 'published') AND draft_of IS NULL;
CREATE INDEX IF NOT EXISTS idx_note_public_cat_top_created
    ON note (category_id, is_top DESC, created_at DESC, id DESC)
    WHERE is_public = true AND status IN ('public', 'published') AND draft_of IS NULL;
CREATE INDEX IF NOT EXISTS idx_note_admin_updated
    ON note (updated_at DESC, id DESC)
    WHERE draft_of IS NULL;
CREATE INDEX IF NOT EXISTS idx_user_favorite_user_created
    ON user_favorite (user_id, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_notification_user_active_created
    ON user_notification (user_id, created_at DESC, id DESC)
    WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_notification_user_active_read
    ON user_notification (user_id, is_read, created_at DESC, id DESC)
    WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_message_to_active_created
    ON user_message (to_user_id, created_at DESC, id DESC)
    WHERE recipient_deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_message_to_active_read
    ON user_message (to_user_id, is_read, created_at DESC, id DESC)
    WHERE recipient_deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_message_from_active_created
    ON user_message (from_user_id, created_at DESC, id DESC)
    WHERE sender_deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_note_comment_note_visible
    ON note_comment (note_id)
    WHERE approved = 1 AND is_deleted = 0;
CREATE INDEX IF NOT EXISTS idx_talk_src_id_desc
    ON talk (src, id DESC);
CREATE INDEX IF NOT EXISTS idx_images_url
    ON images (image_url);
