# Cognis App Summary and Architecture

Last updated: 2026-06-21

This document summarizes what has been achieved in Cognis so far and how the app is currently structured. The short version: Cognis has grown from a skeleton for a local Perplexity-style answer engine into a working multi-service web app with streaming cited answers, session persistence, image search, cached/vector recall, tiered scraping, and a deep research workflow that produces cited Markdown reports.

## 1. Product We Have Built

Cognis is a local answer engine:

- It runs as a web app, not a desktop app.
- It searches the web through SearXNG.
- It reads pages through a Python scraping sidecar.
- It synthesizes answers through local Ollama models.
- It streams answers token by token to a Next.js UI.
- It stores threads, messages, sources, images, scrape cache, and research state in Postgres.
- It uses Qdrant for vector recall over previously scraped web chunks.
- It has a Deep Research mode that plans, searches, scrapes, indexes, writes, verifies, and assembles a cited Markdown report.

The current app is designed for a local single-user workflow: no auth, no cloud inference dependency in the core flow, and no hosted multi-tenant assumptions.

## 2. Major Capabilities Achieved

### Streaming Answer Engine

The main `/ask/stream` pipeline now supports:

- Multi-turn conversation history from Postgres.
- Query rewriting for conversational follow-ups.
- Live SearXNG search with about 50 source results.
- Parallel image search.
- Postgres document-cache recall.
- Qdrant vector recall from `web_chunks`.
- Parallel scraping through the ML sidecar.
- Live source progress events.
- Hybrid reranking before synthesis.
- Token streaming from Ollama via SSE.
- Server-generated follow-up suggestions.
- Persistence of user message, assistant answer, sources, and images.

### Perplexity-Style Web UI

The web app now includes:

- Home search page.
- Model picker and answer length picker.
- Suggestion chips that create new thread IDs.
- Thread page with streaming answers.
- Source cards with progress indicators.
- Image grid.
- Markdown answer rendering with GitHub-flavored markdown.
- Clickable citation links like `[1]`.
- Citations row below answers.
- Follow-up suggestions that continue in the same thread.
- Sticky follow-up input.
- Stop-generation control.
- Sidebar with thread list, active state, pin, delete, collapse, and Deep Research entry.
- Reloaded threads that restore saved sources, images, and citations instead of regenerating.

### Persistence

Postgres is now used for real product state:

- Sessions and thread metadata.
- User and assistant messages.
- Source lists per assistant answer.
- Image results per assistant answer.
- Cached scraped documents.
- Deep Research runs, steps, chunks, and drafts.
- Session stats through triggers and the `session_list` view.

### Hybrid Retrieval

The retrieval layer combines multiple sources of evidence:

- Fresh SearXNG snippets.
- Cached page text from Postgres.
- Vector hits from Qdrant.
- Full-page scrape text from the ML sidecar.

The answer context is then reranked with a lightweight Rust scorer that considers:

- Query keyword overlap.
- Title keyword overlap.
- Text length.
- Source authority.
- Prior score from the retrieval source.

### Tiered Scraping

The Python ML sidecar has a practical scraping ladder:

- Tier 1: `curl_cffi` with Chrome impersonation plus `trafilatura`.
- Tier 2: `crawl4ai` / Playwright for JavaScript-heavy pages.
- Tier 3: `scrapling` / Playwright fetcher for harder pages.
- YouTube URL short-circuit through transcript extraction.

The Rust core starts with fast scraping and escalates when returned text is too short.

### Deep Research Mode

Deep Research is no longer just a concept. The current implementation includes:

- Clarification-question UI.
- Brief generation from topic plus answers.
- Background research run creation.
- Worker stages:
  - planner
  - search
  - scrape
  - index
  - outline
  - write
  - verify
  - assemble
- Multi-query web search.
- Source deduplication.
- Cached scraping.
- Research chunk storage in Postgres.
- Best-effort Qdrant indexing.
- Per-section writing with section-specific evidence.
- Citation verification pass.
- Final Markdown report assembly.
- UI polling and progress visualization.
- Report rendering and `.md` export.
- Startup cleanup for stale research runs.

### Diagnostics and Startup

The app now has operational helpers:

- `GET /diagnose` checks SearXNG, Qdrant, ML sidecar, Postgres, and Ollama.
- `start.bat` launches/checks local services on Windows.
- Startup schema repair creates runtime tables/indexes that may be missing.
- Stale Deep Research runs are marked failed on startup if the worker died.

## 3. Repository Layout

```text
cognis/
  apps/
    web/                  Next.js app, UI, API proxies
    core/                 Rust axum backend and orchestration pipeline
    ml/                   Python FastAPI sidecar for scraping/reranking/transcripts
  services/
    migrations/           Postgres schema migrations
    pgadmin/              pgAdmin server config
  system/
    agents/               Internal agent role notes for research system
  docs/                   Project documentation area
  docker-compose.yml      Postgres, Qdrant, pgAdmin, supporting services
  start.bat               Windows startup helper
  README.md               Project quickstart
  SETUP.md                Setup notes
  CONTEXT.md              Session/project state snapshot
  core.md                 Rust core pipeline reference
  plan.md                 Architecture and roadmap
  steps.md                Implementation checklist and research design notes
```

## 4. Service Architecture

```text
                         Browser
                            |
                            v
              +-----------------------------+
              | Next.js web app             |
              | apps/web                    |
              |                             |
              | - home page                 |
              | - thread page               |
              | - research page             |
              | - API proxy routes          |
              +--------------+--------------+
                             |
                             | HTTP / SSE
                             v
              +-----------------------------+
              | Rust core                   |
              | apps/core                   |
              | axum + tokio                |
              |                             |
              | - query planning            |
              | - web search orchestration  |
              | - scrape orchestration      |
              | - reranking                 |
              | - Ollama streaming          |
              | - sessions API              |
              | - research worker           |
              | - diagnostics               |
              +---+---------+------+--------+
                  |         |      |
       search     |         |      | inference / embeddings
                  v         v      v
          +----------+  +-------+  +--------+
          | SearXNG  |  | ML    |  | Ollama |
          | :8888    |  | :8090 |  | :11434 |
          +----------+  +-------+  +--------+
                  |
                  | storage / recall
                  v
          +----------------+     +--------------+
          | Postgres       |     | Qdrant       |
          | :5433          |     | :6333        |
          | sessions/cache |     | web_chunks   |
          +----------------+     +--------------+
```

## 5. Frontend Architecture

The frontend lives in `apps/web`.

### Pages

- `src/app/page.tsx`
  - Home page.
  - Search entry point.
  - Suggestion chips.
  - Deep Research link.

- `src/app/thread/[id]/page.tsx`
  - Thread route shell.
  - Passes the thread ID and optional query to the client component.

- `src/app/thread/[id]/ThreadClient.tsx`
  - Reads the initial query/model/length from `sessionStorage`.
  - Ensures a session exists.
  - Loads existing messages.
  - Hands state to `Conversation`.

- `src/app/research/page.tsx`
  - Deep Research topic entry.
  - Clarification flow.
  - Brief preview.
  - Research run start.
  - Polling progress UI.
  - Final report renderer and export button.

### Core Components

- `SearchBox.tsx`
  - Main search input.
  - Model and length controls.
  - Starts a new thread.

- `Conversation.tsx`
  - Manages historic saved turns and live turns.
  - Appends follow-up turns.
  - Tracks active streaming and stop callback.

- `Turn.tsx`
  - Runs one live streamed answer.
  - Consumes SSE events from `streamAsk`.
  - Renders sources, images, markdown answer, citations, and follow-ups.

- `SavedTurn.tsx`
  - Renders persisted turns after reload.
  - Restores sources, images, markdown answer, and citations.

- `Sidebar.tsx`
  - Lists sessions.
  - Supports pin/delete/collapse.
  - Links to new chat and Deep Research.

- `ModelPicker.tsx` and `LengthPicker.tsx`
  - Per-query controls for model and response size.

- `ReportRenderer.tsx`
  - Markdown rendering for Deep Research reports.

### Frontend Data Flow

```text
Home SearchBox
  -> creates UUID
  -> stores query/model/length in sessionStorage
  -> navigates to /thread/[id]

ThreadClient
  -> creates session through /api/sessions
  -> loads /api/sessions/[id]/messages
  -> renders Conversation

Conversation
  -> renders saved turns from DB
  -> creates live Turn for new query

Turn
  -> streamAsk()
  -> /api/ask proxy
  -> Rust /ask/stream
  -> handles status/sources/images/source_progress/token/followups/done
```

## 6. Rust Core Architecture

The Rust service lives in `apps/core`.

### Main Modules

- `src/main.rs`
  - Boots tracing.
  - Builds the router from `full_state()`.
  - Listens on the configured host/port.

- `src/lib.rs`
  - Main axum router.
  - HTTP handlers.
  - `/ask/stream` pipeline.
  - Deep Research worker.
  - session CRUD.
  - diagnostics.
  - runtime schema checks.

- `src/retriever/mod.rs`
  - SearXNG snippet search wrapper.
  - ML sidecar scrape calls.
  - YouTube transcript short-circuit.
  - Postgres scrape cache.
  - cached document recall.

- `src/retriever/searxng.rs`
  - Web search.
  - Image search.
  - Browser-like headers.
  - image URL normalization.
  - icon/SVG/logo filtering.

- `src/synth/mod.rs`
  - Ollama pool.
  - round-robin model calls.
  - streaming chat.
  - one-shot chat.
  - `think:false`.
  - `<think>...</think>` stripping.

- `src/store/qdrant.rs`
  - embedding through Ollama.
  - Qdrant collection creation.
  - web chunk upsert.
  - vector recall.

- `src/store/pg.rs`
  - Postgres connection helper.

### Core HTTP API

```text
GET    /health
GET    /diagnose
POST   /ask
POST   /ask/stream

POST   /research/clarify
POST   /research/start
GET    /research/:id

GET    /sessions
POST   /sessions
PATCH  /sessions/:id
DELETE /sessions/:id
GET    /sessions/:id/messages
```

## 7. Main Answer Pipeline

The main user-facing pipeline is `/ask/stream`.

```text
1. Receive query, session_id, model, length
2. Load prior messages from Postgres
3. Plan/rewrite query for standalone search
4. Start image search in parallel
5. Search SearXNG for web results
6. Recall cached documents from Postgres
7. Recall vector chunks from Qdrant
8. Emit sources to the UI
9. Emit images quickly if ready
10. Scrape sources through ML sidecar with progress events
11. Emit deferred images if image search was slow
12. Index best scraped chunks into Qdrant in the background
13. Rerank passages for synthesis
14. Build context block
15. Stream Ollama answer tokens as SSE
16. Persist exchange to Postgres
17. Generate follow-up questions
18. Emit done
```

### SSE Events

The frontend understands these events:

- `status`
- `sources`
- `images`
- `source_progress`
- `token`
- `followups`
- `error`
- `done`

A key bug was fixed in the SSE parser: it strips exactly one leading space after `data:` instead of trimming all whitespace. That preserves token spacing and avoids words being glued together.

## 8. Deep Research Architecture

Deep Research is a separate workflow exposed through `/research`.

### UI Flow

```text
Topic input
  -> /api/research/clarify
  -> clarification questions
  -> answers become a research brief
  -> /api/research/start
  -> background worker starts
  -> UI polls /api/research/[id]
  -> progress tree + final Markdown report
```

### Worker Flow

```text
planner
  -> build queries and outline

search
  -> run several SearXNG searches
  -> dedupe URLs

scrape
  -> read/cache relevant pages

index
  -> write research_chunks to Postgres
  -> upsert selected chunks to Qdrant

outline
  -> surface planner outline as a UI stage

write
  -> draft one report section at a time
  -> use section-specific evidence packs
  -> persist research_drafts

verify
  -> check cited refs against available evidence
  -> count verified and unsupported citations

assemble
  -> produce final report_md
  -> include source appendix and verification stats
```

### Research Persistence

Deep Research uses:

- `research_runs`
  - top-level run state, plan, status, and final report.

- `research_steps`
  - progress records for each stage.

- `research_chunks`
  - chunked source text for section retrieval.

- `research_drafts`
  - per-section generated Markdown and cited references.

The worker is currently fire-and-forget. It does not survive process restarts, but startup cleanup marks stale running/clarified jobs as failed so the UI does not hang forever.

## 9. ML Sidecar Architecture

The Python sidecar lives in `apps/ml`.

### Routes

```text
GET  /health
POST /scrape
POST /scrape/batch
POST /youtube/transcript
POST /rerank
```

### Responsibilities

- Fetch pages with realistic browser headers/fingerprints.
- Extract readable text.
- Escalate to browser rendering when needed.
- Fetch YouTube transcripts.
- Provide a cross-encoder rerank fallback route.

### Scraping Strategy

```text
Rust core
  -> POST /scrape render_js=false
       -> curl_cffi + trafilatura
  -> if text too short
       -> POST /scrape render_js=true
            -> crawl4ai
            -> scrapling fallback
```

This keeps the normal path fast while still giving the app a way to handle JavaScript-heavy pages.

## 10. Data Architecture

### Postgres Tables

Core tables:

- `sessions`
- `messages`
- `sources`
- `images`
- `searches`
- `documents`

Research tables:

- `research_runs`
- `research_steps`
- `research_chunks`
- `research_drafts`

Future/placeholder tables:

- `automations`
- `memory_facts`

### Postgres Views and Triggers

The schema includes session stats support:

- `session_list` view.
- `update_session_stats` trigger.
- pinned and archived session fields.

These support the sidebar and thread ordering.

### Qdrant

Qdrant stores the `web_chunks` collection.

Payload shape:

```json
{
  "url": "...",
  "title": "...",
  "text": "...",
  "domain": "...",
  "rank": 1
}
```

Usage:

- After a normal answer, selected scraped passages are embedded and upserted.
- Before a future answer, the query is embedded and searched against `web_chunks`.
- Vector hits are folded into the passage set with scores scaled so they help without drowning fresh web results.

## 11. Configuration

Important environment variables:

```text
SEARXNG_URL=http://localhost:8888
OLLAMA_URLS=http://127.0.0.1:11434
QDRANT_URL=http://localhost:6333
QDRANT_API_KEY=
DATABASE_URL=postgres://cognis:cognis_local@localhost:5433/cognis
OLLAMA_PLANNER_MODEL=qwen2.5:1.5b
OLLAMA_SYNTH_MODEL=qwen2.5:1.5b
OLLAMA_EMBED_MODEL=nomic-embed-text:latest
ML_URL=http://localhost:8090
CORE_HOST=0.0.0.0
CORE_PORT=8080
```

## 12. Operational Architecture

### Local Services

Expected local ports:

```text
Next.js web       3000
Rust core         8080
Python ML         8090
Postgres          5433
pgAdmin           5050
Qdrant            6333
SearXNG           8888
Ollama            11434
```

### Startup Script

`start.bat` has been improved to handle Windows quirks:

- creates helper `.bat` files in `%TEMP%`;
- starts each service in its own terminal;
- probes Ollama;
- waits for Postgres;
- kills stale `cognis-core.exe`;
- avoids broken inline quoting and command separator problems.

### Diagnose Route

`GET /diagnose` provides a single backend probe for:

- SearXNG;
- Qdrant;
- ML sidecar;
- Postgres;
- each configured Ollama URL.

## 13. Tests and Verification Hooks

The Rust core has tests under `apps/core/tests`:

- `config.rs`
- `health.rs`
- `searxng.rs`
- `smoke_external.rs`

There are also module-level tests for:

- URL cache normalization.
- chunk counting.
- query term filtering.
- stable Qdrant point IDs.

The external smoke test is ignored by default because it requires running services.

## 14. Important Bugs Fixed

Several meaningful issues have already been found and fixed:

- SSE token whitespace was being trimmed too aggressively.
- Qwen thinking mode caused long hangs, fixed with `think:false` and stripping.
- SearXNG JSON requests needed browser-like headers.
- React StrictMode double mount caused duplicate work.
- Two-scrollbar layout issue fixed.
- Windows `start.bat` quoting and separator issues fixed.
- `sources.score` was bound as the wrong float type.
- model column confusion resolved: model lives on `sessions`, not `messages`.
- image search returned bad/non-JSON responses until headers and parser handling were hardened.
- image URLs now handle absolute, protocol-relative, and root-relative cases.
- image search no longer blocks scrape progress because it has a fast-peek/deferred path.
- reloaded threads now restore sources/images/citations.
- stale research runs are marked failed at startup.
- research worker failures are persisted into the report field so the UI surfaces the cause.
- empty research search results now fail explicitly instead of silently generating an empty report.

## 15. Current Strengths

Cognis now has a strong local-first architecture:

- The latency-sensitive orchestration path is in Rust.
- The browser/scraping ecosystem lives in Python where the libraries are best.
- The frontend is a normal web app and can iterate quickly.
- Postgres stores durable product state.
- Qdrant adds semantic memory over previously scraped sources.
- Ollama keeps inference local and model-switchable.
- SSE gives a responsive answer experience.

The app is also nicely modular: search, scraping, synthesis, storage, UI, and research runs are separated enough that each can be improved independently.

## 16. Current Limitations

Known limitations:

- No authentication or multi-user support yet.
- Workers are not durable across process restarts.
- Qdrant is used for web chunks, but there is no full NotebookLM-style uploaded-file workspace yet.
- The orchestrator module is still lightweight; multi-agent decomposition is not fully built.
- The ML sidecar has a `/rerank` endpoint, but main answer reranking is currently the in-process Rust heuristic.
- No local file upload/ingestion mode yet.
- No VLM/image-upload question answering yet.
- No packaged desktop/PWA install path yet.
- No robust migration strategy consolidation yet; SQL migrations and runtime schema repair both exist.

## 17. Roadmap From Here

Likely next milestones:

1. NotebookLM-style workspace
   - Upload PDFs, Markdown, text, and other local docs.
   - Chunk and embed files.
   - Add doc-scoped Q&A mode.

2. More durable Deep Research
   - Replace fire-and-forget background worker with a resumable job queue.
   - Add retry/revision loops.
   - Improve verification beyond citation presence.

3. Better reranking
   - Optionally use the ML sidecar cross-encoder for top candidates.
   - Blend vector similarity, source authority, and freshness more cleanly.

4. Multi-agent search
   - Planner decomposes complex questions.
   - Parallel search agents explore sub-questions.
   - Aggregator dedupes and merges evidence.

5. Tool harness
   - Add structured tools for calculator, web search, scratchpad, file lookup, and maybe browser capture.

6. UX polish
   - Better mobile layout.
   - Export conversations as Markdown.
   - Search/re-run history.
   - Better report library for Deep Research outputs.

## 18. Mental Model

Cognis is best understood as four cooperating systems:

```text
1. UI shell
   Next.js app for asking, reading, researching, and navigating history.

2. Orchestration core
   Rust service that coordinates search, recall, scraping, reranking, LLM calls,
   persistence, diagnostics, and research workers.

3. Retrieval memory
   Postgres for durable structured state and scrape cache.
   Qdrant for semantic recall over web chunks.

4. Capability sidecars
   SearXNG for metasearch.
   Python ML for scraping/transcripts/reranking.
   Ollama for local chat and embeddings.
```

That architecture is the main achievement so far: the app now has the shape of a real local research engine, not just a chat UI wrapped around a model.

