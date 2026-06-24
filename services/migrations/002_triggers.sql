-- Auto-update updated_at on sessions and research_runs

CREATE OR REPLACE FUNCTION set_updated_at()
RETURNS TRIGGER AS $$
BEGIN
  NEW.updated_at = now();
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_sessions_updated_at ON sessions;
CREATE TRIGGER trg_sessions_updated_at
  BEFORE UPDATE ON sessions
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

DROP TRIGGER IF EXISTS trg_research_runs_updated_at ON research_runs;
CREATE TRIGGER trg_research_runs_updated_at
  BEFORE UPDATE ON research_runs
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
