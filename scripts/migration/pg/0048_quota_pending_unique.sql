-- Enforce at most one pending (status = 0) quota reset request per user, closing concurrent TOCTOU races.
DELETE FROM quota_request a
USING quota_request b
WHERE a.status = 0
  AND b.status = 0
  AND a.user_id = b.user_id
  AND a.id < b.id;

CREATE UNIQUE INDEX IF NOT EXISTS idx_quota_request_one_pending_per_user
    ON quota_request (user_id)
    WHERE status = 0;
