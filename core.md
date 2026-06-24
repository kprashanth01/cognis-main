# Cognis Core — Request Pipeline Reference

`apps/core` is the Rust service (axum + tokio) that owns the answer pipeline, deep-research worker, sessions CRUD, and dependency probing. Listens on `:8080`.

> Frontend, ML scrapers, Postgres, Qdrant, Ollama, SearXNG — all live elsewhere. This document covers the core service only.

---

## 1. Crate Layout

```
apps/core/
├── Cargo.toml          # axum 0.7, tokio, sqlx 0.8, reqwest 0.12, qdrant-client 1.11
├── src/
│   ├── main.rs         # boots tracing + builds router via full_state()
│   ├── lib.rs          # router, all handlers, ask_stream pipeline, research worker
│   ├── orchestrator/   # planner stub (route classification)
│   ├── retriever/
│   │   ├── mod.rs      # search_snippets, scrape_via_ml, scrape_cached, recall_cached_passages
│   │   └── searxng.rs  # web + image search, RawImage two-pass parser, URL absolutize
│   ├── synth/
│   │   └── mod.rs      # OllamaPool, stream_chat, chat_once, ThinkingStripper
│   └── store/
│       ├── pg.rs       # connect helper
│       └── qdrant.rs   # index_web_chunks, recall_web_chunks (hybrid retrieval)
└── tests/
    ├── config.rs
    ├── health.rs
    ├── searxng.rs
    └── smoke_external.rs
```

Single binary, ~30MB release. First build ~3-5 min (250+ deps).

---

## 2. Configuration (env vars)

Loaded by `Config::from_env()` in `lib.rs`.

| Var | Default | Purpose |
|-----|---------|---------|
| `SEARXNG_URL` | `http://localhost:8888` | SearXNG base. Use `127.0.0.1` on Windows. |
| `OLLAMA_URLS` | `http://127.0.0.1:11434` | Comma-separated pool. Round-robin dispatch. |
| `QDRANT_URL` | `http://localhost:6333` | Qdrant REST endpoint. |
| `QDRANT_API_KEY` | empty | Sent as `api-key` header if non-empty. |
| `DATABASE_URL` | `postgres://cognis:cognis_local@localhost:5433/cognis` | Postgres pool. Persistence disabled if unreachable. |
| `OLLAMA_PLANNER_MODEL` | `qwen2.5:1.5b` | Query rewriter, follow-up generator, research planner. |
| `OLLAMA_SYNTH_MODEL` | `qwen2.5:1.5b` | Streaming synthesis, deep research section writer. |
| `OLLAMA_EMBED_MODEL` | `nomic-embed-text:latest` | Vector recall + indexing. |
| `ML_URL` | `http://localhost:8090` | Python sidecar (scrape, transcript, rerank). |
| `CORE_HOST` | `0.0.0.0` | Bind interface. |
| `CORE_PORT` | `8080` | Bind port. |
| `RUST_LOG` | unset | `info,cognis_core=debug` recommended. |

---

## 3. HTTP API

| Method | Path | Body / Query | Returns |
|--------|------|--------------|---------|
| GET | `/health` | — | `{status, version}` |
| GET | `/diagnose` | — | per-service ok/detail (SearXNG, Qdrant, ML, Postgres, every Ollama URL) |
| POST | `/ask` | `{query, session_id?, model?, length?}` | non-streaming stub (kept for tests) |
| POST | `/ask/stream` | same | **SSE stream** — see §4 |
| POST | `/research/clarify` | `{topic, model?}` | `{questions:[{id,label,question,options[]}]}` |
| POST | `/research/start` | `{topic, brief, answers}` | `{id, status:"running", message}` |
| GET | `/research/{id}` | — | full run state — see §6 |
| GET | `/sessions` | — | session list (pinned + recent) |
| POST | `/sessions` | `{id?, title?}` | `{id, title}` |
| PATCH | `/sessions/{id}` | `{title?, pinned?, archived?}` | `{ok:true}` |
| DELETE | `/sessions/{id}` | — | `{ok:true}` |
| GET | `/sessions/{id}/messages` | — | `[{role, content, sources[], images[]}]` chronological |

---

## 4. SSE Stream Events (`/ask/stream`)

Order in a typical run:

```
event: status         data: Rephrasing with conversation context
event: status         data: Searching: rust 1.85 release
event: status         data: Searching the web
event: sources        data: [{id,url,title,domain,snippet}, ...]
event: images         data: [{url,title,thumbnail,source}, ...]   (fast-peek path)
event: status         data: Reading 50 sources
event: source_progress data: {id, domain, url, phase, chars, completed, total}
event: source_progress data: ...                                  (one per scrape result)
event: images         data: [...]                                 (deferred path, if slow)
event: status         data: Synthesizing with qwen2.5:1.5b from 50 sources
event: token          data: <token>
event: token          data: ...
event: followups      data: ["Q1", "Q2", "Q3", "Q4", "Q5"]
event: done           data: [DONE]
```

Errors come through as `event: error` followed by `event: done`. The frontend SSE parser strips ONE leading space from `data:` per spec to preserve token whitespace.

---

## 5. Pipeline Internals (`ask_stream`)

```
plan_query             ── (Ollama planner, JSON, ~400ms)
   │
   ├──> search_query, image_query, standalone_question
   │
   ├──> spawn search_images task (parallel)
   │
   ├──> search_snippets ── SearXNG, ~1.5s, 50 results
   │
   ├──> recall_cached_passages (Postgres documents ILIKE)
   │
   ├──> store::qdrant::recall_web_chunks (cosine, 4s budget)
   │
   ├──> emit "sources"
   │
   ├──> tokio::time::timeout(800ms, image_handle).await
   │       success → emit "images"
   │       slow    → defer to after scrape
   │
   ├──> tokio::task::JoinSet for scrape (10s deadline)
   │       per result → emit "source_progress"
   │       updates passages[idx].text in place
   │
   ├──> if image_handle still pending: timeout(3s) + emit "images"
   │
   ├──> background spawn: store::qdrant::index_web_chunks (top 8)
   │
   ├──> rank_for_synthesis (kw + title + length + authority + prior, top 30)
   │
   ├──> build_context (per-passage cap, ~42k char budget)
   │
   ├──> OllamaPool::stream_chat (think:false, num_ctx:16384)
   │       per token → emit "token"
   │
   ├──> persist_exchange (sessions, messages, sources, images)
   │
   └──> chat_once for follow-ups → emit "followups", emit "done"
```

Time budget on CPU + qwen2.5:1.5b:
- `plan_query`: ~400ms
- snippets + cache + vector: ~1.5–2s
- first scrape: ~1s (cache hit) / ~3s (live tier1)
- first synth token: ~3–4s
- complete answer: ~6–12s

---

## 6. Deep Research Worker

`POST /research/start` writes a `research_runs` row, returns `id`, then spawns `run_research_worker` (fire-and-forget).

Stages (each writes to `research_steps` with status running/done/failed):

| # | Step | Function | Output |
|---|------|----------|--------|
| 1 | `planner` | `build_research_plan` | `{queries[], outline[]}` from JSON LLM |
| 2 | `search` | `collect_research_results` | up to 120 deduped URLs across 5–8 queries |
| 3 | `scrape` | `scrape_research_sources` | tiered scrape with 14s/url budget, Postgres cache hits |
| 4 | `index` | `index_research_chunks_in_pg` + `index_research_sources` | research_chunks (per-section retrieval) + Qdrant web_chunks |
| 5 | `outline` | already from planner — surfaced here for UI clarity | sections[] |
| 6 | `write` | `write_research_sections` | one LLM call per outline section, 200-450 words, cite global `[n]` |
| 7 | `verify` | `verify_research_drafts` | counts verified vs unsupported `[n]` markers |
| 8 | `assemble` | `assemble_research_report` | exec summary + TOC + sections + queries + verification + sources |

Final report stored in `research_runs.report_md`. UI polls `GET /research/{id}` every 2.5s while not done.

**Crash recovery**: `ensure_runtime_schema` on startup marks any `research_runs` left in `running`/`clarified` with `updated_at` >2 min as `failed`. Workers don't survive process restarts; a future iteration would add a real job queue.

---

## 7. Synthesis (`OllamaPool`)

- Round-robin over `OLLAMA_URLS` (`AtomicUsize` counter). One pool instance per request.
- Streaming: POST `/api/chat` with `stream:true`, NDJSON line parser. Each chunk → `cleaned = ThinkingStripper.strip_chunk(content)` → yielded.
- Non-streaming `chat_once`: same endpoint with `stream:false`.
- Both retry once with 3s sleep on connection failure (Ollama warming up a model).
- Body always sets `think: false` to suppress Qwen3 reasoning blocks. `<think>...</think>` is also stripped at the chunk level if the model ignores the flag.
- Stream defaults: `temperature:0.3`, `num_ctx:16384`, length-driven `num_predict` (short=300, medium=900, long=1800).
- Chat-once defaults: `temperature:0.4`, `num_ctx:8192`.

---

## 8. Retrieval Helpers

**`search_snippets`** (`retriever::mod`)
- Wraps `searxng::search` with 10s timeout.
- 50 results per query.
- Returns `Vec<Passage>` with `id` (1-based), URL, title, snippet, domain, score=1.0.

**`recall_cached_passages`** (Postgres)
- Tokenizes query, filters short/stopword tokens.
- ILIKE OR-joined query against `documents.content_md`.
- Returns up to `limit` recent passages with score=0.75.

**`store::qdrant::recall_web_chunks`**
- Embeds query via Ollama `/api/embed`.
- Cosine search against `web_chunks` collection (4s timeout, returns empty on any failure).
- Score scaled to `[0.5, 0.9]` so vector hits don't dominate fresh SERP.

**`scrape_via_ml`**
- YouTube short-circuit: detect youtube/youtu.be → POST `/youtube/transcript`.
- Tier 1: POST `/scrape` with `render_js:false`, 10s timeout.
- Auto-escalation: if tier 1 returns <600 chars, POST `/scrape` with `render_js:true`, 22s timeout (crawl4ai then scrapling on Python side).
- Returns Some(text) only if final text length >150 chars.

**`scrape_cached`**
- Postgres documents lookup by `document_hash(url)` (DefaultHasher over normalized URL).
- On miss: scrape + upsert into documents.

---

## 9. Hybrid Reranker (`rank_for_synthesis`)

Combined score per passage:
```
1.4 × keyword_overlap_in_full_text
0.6 × keyword_overlap_in_title
0.4 × min(text_len / 1500, 1.0)
0.5 × source_authority(domain)        // see authority table
0.3 × prior_score                     // SearXNG=1.0, vector=0.5-0.9, cache=0.75
```
Sort desc; preserve original order within ties to keep citation IDs stable.

`source_authority`:
- 1.00 — `wikipedia.org`
- 0.95 — `.gov` family
- 0.90 — `.edu`/`.ac.*`
- 0.85 — major reference (Nature, arXiv, BBC, Reuters, MDN, Stack Overflow, GitHub, ...)
- 0.55 — community (Medium, Substack, Reddit, Quora, dev.to, YouTube)
- 0.50 — other

---

## 10. Persistence (`persist_exchange`)

After streaming finishes:
1. Insert session if missing (UPSERT title).
2. Insert user message.
3. Insert assistant message → returns `asst_id`.
4. UPDATE sessions.model.
5. INSERT every passage into `sources(message_id, url, title, snippet, rank, score)`.
6. INSERT every image into `images(message_id, url, title, thumbnail, source, rank)`.

Schema notes:
- `messages` has NO `model` column — model lives on `sessions` only.
- `sources.score` is REAL — bind as `f32`.
- `update_session_stats` trigger keeps `messages_count` + `last_message_at` current.

---

## 11. Error Handling

- **Ollama unreachable** → `event: error` with hint to start Ollama and pull model.
- **SearXNG zero results / non-JSON** → `event: error` with hint to enable JSON format.
- **Scrape failure per URL** → swallowed, `phase:"failed"` in source_progress.
- **Vector recall failure** → silent no-op, log at debug.
- **Postgres unreachable at startup** → persistence disabled (db=None), pipeline still works.
- **Research worker error** → step row + `report_md` written with the error string.

---

## 12. Tests

| File | Purpose | Default |
|------|---------|---------|
| `tests/config.rs` | env var parsing | run on `cargo test` |
| `tests/health.rs` | router health endpoint via tower | run on `cargo test` |
| `tests/searxng.rs` | wiremock SearXNG fixture | run on `cargo test` |
| `tests/smoke_external.rs` | live SearXNG/Qdrant/Ollama/Postgres pings | `--ignored`, run with services up |

```bash
cd apps/core
cargo test                                                    # unit + integration with mocks
cargo test --test smoke_external -- --ignored --test-threads=1 # against running services
```

---

## 13. Limitations

- Orchestrator is a stub — always SingleSearch route. Multi-agent fan-out planned for M9.
- No auth, single-user.
- Image search is best-effort: SearXNG + thumbnail filter; no local storage of full-res images.
- Research worker is fire-and-forget; not durable across crashes (mitigated by stale-run sweep).
- VLM image upload not yet wired (planned).
- No per-request rate limiting; assume local single user.
