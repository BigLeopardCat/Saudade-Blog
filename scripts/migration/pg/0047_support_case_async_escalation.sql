-- ADR-0043 Phase 2: Non-blocking Async Operator Escalation columns on `support_case`.
-- Reuses `support_case` + `support_event` + `domain_event` so admin dashboard & MCP
-- share one unified ticket workflow without extra tables.

ALTER TABLE support_case
    ADD COLUMN IF NOT EXISTS conversation_id INTEGER,
    ADD COLUMN IF NOT EXISTS source_trace_id VARCHAR(64),
    ADD COLUMN IF NOT EXISTS escalation_mode VARCHAR(24) NOT NULL DEFAULT 'manual',
    ADD COLUMN IF NOT EXISTS expires_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS context_injected_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_support_case_async_pending_inject
    ON support_case (owner_id, conversation_id, updated_at DESC)
    WHERE escalation_mode = 'async_chat' AND context_injected_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_support_case_async_active_conv
    ON support_case (owner_id, conversation_id)
    WHERE escalation_mode = 'async_chat' AND status = 'waiting_staff';
