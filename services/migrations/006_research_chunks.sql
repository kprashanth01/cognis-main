-- Per-section retrieval requires chunked source content keyed by run.
-- One row per chunk; section_writer keyword-matches against this table.

CREATE TABLE IF NOT EXISTS research_chunks (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id UUID NOT NULL REFERENCES research_runs(id) ON DELETE CASCADE,
    source_idx INT NOT NULL,
    url TEXT NOT NULL,
    title TEXT,
    domain TEXT,
    text TEXT NOT NULL,
    chunk_idx INT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_research_chunks_run ON research_chunks(run_id);
CREATE INDEX IF NOT EXISTS idx_research_chunks_text ON research_chunks USING gin (to_tsvector('english', text));
