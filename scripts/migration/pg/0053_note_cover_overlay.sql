-- Non-destructive cover text overlay configuration (JSON object or NULL).
ALTER TABLE note ADD COLUMN IF NOT EXISTS cover_overlay text;
