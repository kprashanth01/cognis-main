-- Session metadata: pinning, archiving, message count summary

ALTER TABLE sessions
  ADD COLUMN IF NOT EXISTS pinned BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS archived BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS message_count INT NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS last_message_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_pinned  ON sessions(pinned) WHERE pinned = true;

-- View for sidebar: one row per session, most recent first
CREATE OR REPLACE VIEW session_list AS
SELECT
    s.id,
    s.title,
    s.pinned,
    s.archived,
    s.message_count,
    s.model,
    s.last_message_at,
    s.created_at,
    s.updated_at
FROM sessions s
WHERE s.archived = false
ORDER BY s.pinned DESC, s.updated_at DESC;

-- Trigger to keep message_count + last_message_at current on sessions
CREATE OR REPLACE FUNCTION update_session_stats()
RETURNS TRIGGER AS $$
BEGIN
  IF (TG_OP = 'INSERT') THEN
    UPDATE sessions
      SET message_count = message_count + 1,
          last_message_at = NEW.created_at
    WHERE id = NEW.session_id;
  ELSIF (TG_OP = 'DELETE') THEN
    UPDATE sessions
      SET message_count = GREATEST(message_count - 1, 0)
    WHERE id = OLD.session_id;
  END IF;
  RETURN NULL;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_messages_session_stats ON messages;
CREATE TRIGGER trg_messages_session_stats
  AFTER INSERT OR DELETE ON messages
  FOR EACH ROW EXECUTE FUNCTION update_session_stats();
