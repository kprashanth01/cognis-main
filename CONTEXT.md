# Cognis — Session Context

Snapshot of decisions, structure, and state. Resume from here.

Last updated: 2026-05-03 (deep-research + image fixes pass)

---

## Project Goal

Local Perplexity alternative. Hybrid web search + RAG + local Ollama. Web app (not desktop). Cited streaming answers. Fast. UI like Perplexity.

---

## Key Decisions

| Decision | Choice | Reason |
|---|---|---|
| App type | **Web app** | Browser already does it; no Tauri |
| Frontend | **Next.js 16.2.4** + React 19 + Tailwind v4 + TS | Official `npx create-next-app@latest` |
| Backend | **Rust** (axum + tokio) | Speed, async, single binary |
| ML sidecar | **Python** (FastAPI) | Best scraping ecosystem |
| Search | **SearXNG** (host `:8888`) | External — pre-configured by user |
| Vector DB | **Qdrant** (`:6333`) | In docker-compose, not yet used in pipeline |
| Postgres | `cognis-postgres` (`:5433`) | Sessions, messages, sources all persisted |
| LLM | **Ollama** (host `:11434`) | Local install, NOT docker |
| Default model | **qwen2.5:1.5b** for everything | Fast, no thinking mode |
| Auth | None v1 | Single-user local |

---

## Models Available

- Chat: qwen2.5:1.5b (default), qwen3:1.7b, qwen3max:latest, gemma4:e2b
- Embed: nomic-embed-text:latest, qwen3-embedding:0.6b
- User can switch model per query via dropdown in UI

---

## Services

| Service | Port | Notes |
|---|---|---|
| Next.js web | 3000 | `npm run dev` in apps/web |
| Rust core | 8080 | `cargo run` in apps/core |
| Python ML sidecar | 8090 | uvicorn in apps/ml |
| Postgres | 5433 | docker compose |
| pgAdmin | 5050 | admin@cognis.dev / admin |
| Qdrant | 6333 | docker compose |
| SearXNG | 8888 | external, user-managed |
| Ollama | 11434 | external, user-managed |

---

## What Works (as of 2026-05-03)

### Pipeline
- SearXNG search → 50 results in ~2s
- Postgres cached document recall (keyword ILIKE)
- Qdrant vector recall against `web_chunks` (cosine, embed query via Ollama embed_model)
- Parallel scraping via ML sidecar (10s budget, JoinSet, source_progress events)
- Auto-escalation: tier1 curl_cffi → tier2 crawl4ai → tier3 scrapling/Camoufox when text <600 chars
- YouTube short-circuit: detect youtube/youtu.be URL, fetch transcript via `/youtube/transcript` instead of scrape
- Hybrid reranker for synthesis context: keyword overlap + title boost + content length + source_authority + prior score
- Streaming answer via Ollama `/api/chat` with SSE tokens
- Dedicated follow-up generation (separate `chat_once()` call after main answer)
- Image search in parallel with web search (800ms fast peek, deferred to post-scrape if slow)
- Multi-turn: loads last 10 messages from Postgres as history before synthesis
- Doctor probe at `GET /diagnose` reports SearXNG/Qdrant/ML/Postgres/Ollama health

### UI
- Home page with search box, model picker, length picker, suggestion chips
- Thread page (UUID-based): streams answer, shows sources row, images grid
- Sources row: live progress dots (green=done, yellow=snippet, red=failed), horizontal scroll
- Images grid: 4-col, lazy load, hover overlay with title
- Answer: react-markdown + remark-gfm, citation links [n] → clickable, Citations row below
- Follow-up suggestions: clickable chips → continue conversation in same thread
- Follow-up input: same SearchBox style with model + length pickers per message
- Sidebar: session list, pin/delete, active highlight, collapse/expand
- Animated: fade-in-up for sections, stagger for source cards and image grid, typing cursor while streaming

### Persistence (Postgres)
- Sessions table: id, title, model, pinned, archived, message_count, last_message_at
- Messages table: session_id, role, content
- Sources table: message_id, url, title, snippet, rank, score — saves all 50 sources
- session_list view with computed stats
- update_session_stats trigger on messages INSERT

### start.bat
- Writes temp helper .bat files to %TEMP% for each service (avoids cmd quoting bugs)
- `start "Title" /d "workdir" cmd /k "%TEMP%\file.bat"` pattern — reliable on Windows
- Probes Ollama, waits for Postgres, kills stale cognis-core.exe

---

## Known Config Details

- `think: false` in Ollama body — critical for qwen3/qwen2.5, prevents 4min hangs
- `num_ctx: 16384` for streaming, `8192` for one-shot (followup generation)
- `num_predict` driven by length: short=150 / medium=450 / long=1200
- SearXNG needs `User-Agent: Mozilla/5.0 Chrome/120` + `Accept: application/json` headers (botdetection bypass)
- Postgres port 5433 (not 5432), user/pass = cognis/cognis_local, db = cognis
- `messages` table has NO `model` column — model is on `sessions` only
- `sources.score` column is REAL (f32) — bind as f32, not f64

---

## File Map

```
apps/
  core/
    src/
      lib.rs              — router, ask_stream pipeline, sessions CRUD, persist_exchange
      retriever/
        mod.rs            — search_snippets, scrape_via_ml, enrich_with_scrape
        searxng.rs        — SearXNG client + image search
      synth/
        mod.rs            — OllamaPool, stream_chat, chat_once
      store/              — (placeholder, Qdrant wiring future)
  ml/
    app/main.py           — FastAPI scraper: curl_cffi → trafilatura post-process
  web/
    src/
      app/
        globals.css       — dark theme, animations (fade-in-up, scale-in, cursor-blink, shimmer skeleton)
        layout.tsx        — sidebar + main layout, suppressHydrationWarning
        page.tsx          — home with search + suggestion chips (UUID-based nav)
        thread/[id]/
          page.tsx        — server component, passes q param
          ThreadClient.tsx — loads sessionStorage, creates session, renders Conversation
        api/
          ask/route.ts    — proxy to Rust core /ask/stream
          sessions/       — CRUD proxy to Rust core
          models/route.ts — fetches Ollama /api/tags, filters embed models
      components/
        Turn.tsx          — single Q+A: sources, images, streaming answer, citations, followups
        Conversation.tsx  — multi-turn manager, per-turn model/length
        FollowupInput.tsx — sticky bottom bar with model + length pickers (same as SearchBox)
        SearchBox.tsx     — home search with model + length pickers
        SourceCard.tsx    — source link card with favicon
        Sidebar.tsx       — session list, pin/delete/collapse
        ModelPicker.tsx   — Ollama model dropdown
        LengthPicker.tsx  — short/medium/long pill buttons
      lib/
        sse.ts            — SSE parser, streamAsk() generator
        types.ts          — Source, StreamEvent, Session, LengthMode, etc.
services/
  migrations/
    001_init.sql          — 8 tables
    002_triggers.sql      — update_session_stats trigger
    003_session_extras.sql — pinned, archived columns
```

---

## Critical Bugs Fixed (history)

| Bug | Fix |
|---|---|
| SSE tokens concatenated ("Rust1.85introduces") | `.trim()` killed leading space. SSE spec: strip ONE space only |
| Qwen3 4-min hang | `think: false` in Ollama body |
| SearXNG 0 results from Rust | Added Chrome/120 User-Agent + Accept headers |
| React StrictMode double-mount | Removed startedRef, use abort+cancelled pattern |
| Two scrollbars | `html, body { overflow: hidden }` |
| start.bat terminals not running commands | Was using `;` as cmd separator (invalid). Now uses temp .bat files |
| start.bat "filename syntax incorrect" | Unescaped `->` in echo = redirect. Fixed with `-^>` |
| start.bat "not enough memory" | PATH expansion too long. Removed inline PATH set |
| LLM citing only 5-6/50 sources | num_ctx=32768 too large for 1.5B model. Now: rank top 20 for LLM, show 50 in UI |
| Postgres: messages.model column | Schema has no model on messages. Model stored on sessions only |
| sources.score f64 cast | Bind as f32 to match REAL column type |
| Suggestion chips all using id="new" | Now generate UUID on click, store in sessionStorage |
| Images never rendered | search_images missing Accept-Language → SearXNG bot detection returned HTML → JSON parse silently failed |
| Image await blocked scrape progress | image_handle.await blocked SSE stream up to 8s before scrape progress fired. Now: 800ms fast peek, defer to after scrape if slow |
| Image src absolute URL | thumbnail_src may be `//host/...` or `/path` — added absolutize_image_url with priority thumbnail_src > thumbnail > img_src |
| Reloaded threads lost sources/images | SavedTurn now renders Sources row + Images grid + citations from DB-backed messages |
| Research worker stuck on restart | ensure_runtime_schema marks status='running'/'clarified' older than 2min as 'failed' on startup |
| Research worker silent failures | run_research_worker writes failure as report_md and an 'error' step row so the UI surfaces the cause |
| Research clarify rejected valid LLM JSON | Required >=3 options per question; relaxed to >=1 to keep model output usable |
| Research search returned 0 sources | Now bails with explicit message instead of silently producing an empty report |

---

## Next / Possible Work

- RAG pipeline: embed scraped passages → Qdrant → hybrid BM25 + vector retrieval
- Streaming faster: start streaming before all sources scraped (pipeline already does this for snippets)
- Better relevance: use embedding similarity for top-20 selection instead of keyword overlap
- Mobile responsive: sidebar collapse on small screens
- Save/export conversation as markdown
- Search history / re-run queries
