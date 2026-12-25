-- Relax bait_count check constraint to non-negative so admin/event/test grants can exceed the 25 daily-refresh cap.
ALTER TABLE user_fishing_stats
    DROP CONSTRAINT IF EXISTS chk_user_fishing_stats_bait_range;

ALTER TABLE user_fishing_stats
    ADD CONSTRAINT chk_user_fishing_stats_bait_range
    CHECK (bait_count >= 0);
