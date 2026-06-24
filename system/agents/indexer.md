# Indexer Agent

Purpose: build the research memory palace.

Responsibilities:
- Chunk documents into retrieval-sized passages.
- Embed chunks.
- Upsert chunks into Qdrant.
- Store chunk metadata in Postgres.
- Support semantic and keyword recall by section.

Rules:
- Memory lives in stores, not in the model context.
- Keep chunk provenance traceable to URL and source rank.
- Prefer recall precision over dumping large context.
