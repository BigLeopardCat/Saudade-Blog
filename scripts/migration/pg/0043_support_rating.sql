BEGIN;
SET LOCAL lock_timeout = '2s';

ALTER TABLE public.support_case
    ADD COLUMN IF NOT EXISTS rating smallint,
    ADD COLUMN IF NOT EXISTS rating_comment text,
    ADD COLUMN IF NOT EXISTS rated_at timestamptz;

ALTER TABLE public.support_case DROP CONSTRAINT IF EXISTS support_case_rating_check;
ALTER TABLE public.support_case ADD CONSTRAINT support_case_rating_check
    CHECK (rating IS NULL OR (rating BETWEEN 1 AND 5));

ALTER TABLE public.support_case DROP CONSTRAINT IF EXISTS support_case_rating_comment_check;
ALTER TABLE public.support_case ADD CONSTRAINT support_case_rating_comment_check
    CHECK (rating_comment IS NULL OR char_length(rating_comment) <= 500);

ALTER TABLE public.support_event DROP CONSTRAINT IF EXISTS support_event_action_check;
ALTER TABLE public.support_event ADD CONSTRAINT support_event_action_check
    CHECK (action IN ('open_question', 'open_ticket', 'reply', 'escalate', 'resolve', 'reopen', 'rate'));

COMMIT;
