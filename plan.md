# Cognis — Architecture & Plan

Local Perplexity alternative. Web app (Next.js) → Rust core (axum + tokio) → Postgres/Qdrant/Ollama/SearXNG/ML sidecar.

> Original plan was Tauri desktop. v1 pivoted to a web app for faster iteration. This document reflects the current architecture.

---

## 1. Goals & Non-Goals

**Goals**
- Sub-second perceived latency to first token; full cited answer in <8s on commodity hardware.
- 100% local inference (Ollama). No external API keys for the core flow.
- Citation-first answers — every claim grounded in a retrieved passage.
- Persistent threads, sources, images, follow-ups — re-openable like Perplexity.
- Hybrid retrieval: SearXNG snippets + Postgres cache recall + Qdrant vector recall.
- Survives JS-rendered and bot-protected pages via a 3-tier scraper.
- Deep Research mode that produces a multi-section, cited Markdown report.

**Non-Goals (v1)**
- Mobile clients.
- Multi-user hosting / auth.
- Training or fine-tuning models.
- CAPTCHA bypass at scale.

---

## 2. Stack

| Layer | Choice | Reason |
|-------|--------|--------|
| Frontend | **Next.js 16.2** App Router + React 19 + Tailwind v4 + TS | Streaming UI, App Router server components |
| Streaming | **Server-Sent Events** | Token-by-token, native fetch + ReadableStream |
| Core | **Rust** (axum 0.7 + tokio + reqwest 0.12) | Speed, async, single binary |
| ML sidecar | **Python 3.11+ FastAPI + uvicorn** | Best ecosystem for scraping (curl_cffi, crawl4ai, scrapling) |
| Search | **SearXNG** (external, port 8888) | Aggregates Google/Bing/DDG/Brave; JSON API |
| Vector DB | **Qdrant** (docker, 6333) | Rust-native, payload filtering, hybrid search |
| Relational | **Postgres 16** (docker, 5433) | Sessions, messages, sources, images, research |
| LLM runtime | **Ollama** (host process, 11434+11435) | Local, OpenAI-compatible API, hot model cache |
| Default models | `qwen2.5:1.5b` (synth + planner), `nomic-embed-text` (embed) | Fast, no thinking-mode hangs |
| Reranker | In-process keyword + authority scoring (Rust) | Sub-ms, no GPU |
| Browser scraper | crawl4ai (Playwright) → scrapling (Camoufox) | Tier 2/3 fallback for JS/bot-protected pages |
| YouTube | `youtube-transcript-api` | Transcript instead of HTML for video URLs |
| Migrations | SQL files under `services/migrations/` | Auto-run by docker entrypoint + idempotent at startup |

---

## 3. Architecture

```
┌────────────────────────────────────────────────────────────────┐
│  Next.js 16 web app  (apps/web)                                │
│   - / (search, model+length pickers, suggestion chips)         │
│   - /thread/[id] (live SSE streaming, sources, images)         │
│   - /research (Deep Research clarifier + progress + report)    │
│   - api/ proxies → Rust core                                   │
└──────────────────────────┬─────────────────────────────────────┘
                           │ HTTP / SSE
┌──────────────────────────▼─────────────────────────────────────┐
│  Rust core  (apps/core, axum, port 8080)                       │
│   ┌──────────────┬─────────────┬──────────────┬─────────────┐ │
│   │ Orchestrator │ Retriever   │ Hybrid Rank  │ Synthesizer │ │
│   │ (planner)    │ (search +   │ (kw + auth + │ (Ollama     │ │
│   │              │  scrape +   │  vector +    │  pool, SSE) │ │
│   │              │  cache)     │  prior)      │             │ │
│   └──────────────┴─────────────┴──────────────┴─────────────┘ │
│   ┌──────────────┬─────────────┬──────────────┬─────────────┐ │
│   │ Sessions /   │ Postgres    │ Qdrant       │ ML sidecar  │ │
│   │ Messages /   │ documents   │ web_chunks   │ scrape +    │ │
│   │ Sources /    │ + research  │ + research   │ youtube +   │ │
│   │ Images       │ tables      │ chunks       │ rerank      │ │
│   └──────────────┴─────────────┴──────────────┴─────────────┘ │
└────────┬────────────────────────────────────────────────┬──────┘
         │                                                │
   ┌─────▼──────┐ ┌──────────┐ ┌──────────┐ ┌────────────▼──────┐
   │ SearXNG    │ │ Postgres │ │ Qdrant   │ │ Python ML sidecar │
   │ (extern,   │ │ (5433)   │ │ (6333)   │ │  - curl_cffi      │
   │  8888)     │ │          │ │          │ │  - crawl4ai       │
   │            │ │          │ │          │ │  - scrapling      │
   └────────────┘ └──────────┘ └──────────┘ │  - youtube-transc │
                                            │  - cross-encoder  │
                                            └───────────────────┘
                  ┌──────────────────────┐
                  │ Ollama pool          │
                  │ (host, 11434/11435)  │
                  └──────────────────────┘
```

---

## 4. Request Pipeline (`/ask/stream`)

1. **Plan** — short LLM call rewrites the user query for SERP given prior conversation. Splits into `search_query`, `image_query`, `standalone_question`.
2. **Search (parallel)** — SearXNG snippets (~50) + image search (~16) kicked off concurrently.
3. **Cache recall** — Postgres `documents` ILIKE recall of prior scraped pages whose text overlaps query terms.
4. **Vector recall** — Qdrant `web_chunks` cosine search using a query embedding (Ollama `/api/embed`).
5. **Emit `sources` event** — UI sees URLs/titles immediately.
6. **Image fast-peek (800ms)** — emit images if ready; otherwise defer to after scrape.
7. **Parallel scrape** — JoinSet spawns one task per URL → ML sidecar `/scrape`. 10s budget. Source progress events stream live.
   - Tier 1: curl_cffi + trafilatura. ~60% of pages.
   - Tier 2 (auto-escalate when text <600 chars): crawl4ai (Playwright headless).
   - Tier 3: scrapling (Camoufox stealth Firefox) — Cloudflare-tier sites.
   - YouTube short-circuit: transcript instead of HTML.
8. **Hybrid rerank** — `rank_for_synthesis`: combined keyword overlap + title boost + content length + `source_authority(domain)` + prior score. Picks top 30 for the LLM context window.
9. **Synthesize** — Ollama `/api/chat` with `stream:true`, `think:false`, `num_ctx:16384`, length-driven `num_predict`. Tokens forwarded as SSE.
10. **Persist** — write user msg + assistant msg + sources + images to Postgres.
11. **Follow-ups** — second LLM call generates 5 short follow-up questions, emitted as `followups` event.
12. **Background Qdrant indexing** — top 8 enriched passages embedded + upserted into `web_chunks` for future queries.

Latency budget (qwen2.5:1.5b on CPU, no GPU):
- Plan: ~400ms
- Snippets + cache + vector recall: ~1-2s
- First scrape complete: ~1s (cache hit) / ~3s (live)
- First synthesis token: ~3-4s
- Full answer: ~6-12s

---

## 5. Deep Research Pipeline (`POST /research/start`)

Multi-stage agentic loop that produces a full Markdown report with citations.

```
clarify → start
   │
   ▼
1. Planner    → queries + outline (LLM, JSON)
2. Search     → SearXNG ×N queries → ~120 unique URLs
3. Scrape     → tiered scrape with 14s/url budget, Postgres cache
4. Index      → chunk every source ~900 words, write research_chunks (pg)
                + best 8 embedded into Qdrant web_chunks
5. Outline    → outline already produced by planner; surfaced separately
6. Section writer (per section):
                 - keyword-match scored evidence pack (top 8 sources)
                 - one LLM call per section, 200-450 words, cite [n]
                 - cited_refs persisted in research_drafts (with global IDs)
7. Verify     → scan each section, confirm every [n] is in evidence pack;
                count verified vs unsupported claims
8. Assemble   → executive summary + TOC + sections + queries used
                + verification stats + sources appendix
```

State is persisted as the worker progresses:
- `research_runs(id, status, plan, report_md, ...)` — top level
- `research_steps(run_id, name, status, message, payload)` — every stage
- `research_chunks(run_id, source_idx, url, text, chunk_idx)` — section retrieval
- `research_drafts(run_id, section_idx, body_md, cited_refs)` — per-section output

**Crash recovery**: on core startup, any `research_runs` left in `running`/`clarified` state >2min are marked `failed`. Workers are not durable across restarts.

**UI**: `/research` polls `GET /research/{id}` every 2.5s while not done. Progress shows planner queries (chips), outline (numbered list), per-stage status badges, then renders the final report with a "Export .md" button.

---

## 6. UI

Stack: React 19 + Tailwind v4 (CSS variables for theming) + react-markdown + remark-gfm.

Pages:
- **/** — Search box (model + length pickers, autofocus), suggestion chips, Deep Research entry button.
- **/thread/[id]** — Per-turn `Turn` component renders sources row, image grid, streaming answer with `[n]` citation chips, follow-ups. Stop button replaces Send while streaming. Sticky FollowupInput at bottom with same model/length pickers.
- **/research** — Topic box → 3-5 clarification questions one at a time → Brief → Start Research → live progress tree → Markdown report.

Design system:
- Dark theme, accent teal/cyan, surface/border CSS vars.
- Animations: `anim-fade-in-up`, `anim-scale-in`, staggered delays for source cards + image grid, blinking cursor while streaming.
- Sidebar: thread list with pin/delete, Deep Research link, collapse button.

---

## 7. Reranking

`source_authority(domain)` weights:
- 1.00 — `wikipedia.org`
- 0.95 — `.gov` family
- 0.90 — `.edu`/`.ac.*`
- 0.85 — Nature, Science, arXiv, IEEE, ACM, NIH, WHO, Reuters, AP, BBC, NYT, WaPo, Guardian, FT, MDN, GitHub, Stack Overflow
- 0.55 — Medium, Substack, Reddit, Quora, dev.to, YouTube
- 0.50 — default

Combined score = `1.4·kw + 0.6·title_kw + 0.4·length_norm + 0.5·authority + 0.3·prior_score`.

Top-K (default 30 for synth, 8 per section in research) preserves original SERP order within the selected subset to keep citation IDs stable.

---

## 8. Persistence

Postgres tables (see `services/migrations/`):
- `sessions(id, title, model, pinned, archived, message_count, last_message_at, created_at, updated_at)`
- `messages(id, session_id, role, content, created_at)`
- `sources(id, message_id, url, title, snippet, rank, score)`
- `images(id, message_id, url, title, thumbnail, source, rank)`
- `documents(id, hash, url, title, content_md, chunks_count, fetched_at)` — scrape cache
- `research_runs(id, plan, status, report_md, created_at, updated_at)`
- `research_steps(run_id, name, status, message, payload, ...)` — UNIQUE (run_id, name)
- `research_chunks(run_id, source_idx, url, title, domain, text, chunk_idx)`
- `research_drafts(run_id, section_idx, section_title, body_md, cited_refs)` — UNIQUE (run_id, section_idx)
- `searches`, `automations`, `memory_facts` — placeholder tables for future features

Qdrant collections:
- `web_chunks` — embedded scraped passages, payload `{url, title, domain, text, rank}`. Cosine.

---

## 9. Performance

- **Concurrency** — `tokio::join!` for fan-out; SearXNG, image search, vector recall, scrape JoinSet all overlap.
- **Speculative streaming** — sources event emits before scrape completes; first synthesis token appears alongside scrape progress.
- **Cache hierarchy** — Postgres documents (URL hash) → Qdrant vector recall → live SearXNG. URL-normalized hash (lowercase, strip `#fragment`, trim trailing `/`).
- **Pre-warmed Ollama** — `OLLAMA_KEEP_ALIVE=24h`. Two instances for parallel synth + planner.
- **Bounded budgets** — scrape 10s total, image 8s, vector recall 4s, planner 12s.
- **Retry policy** — 1 retry + 3s sleep on Ollama connection failure (model cold-start).

---

## 10. Differentiating Features (current vs planned)

| Feature | Status |
|---------|--------|
| Cited streaming answers | ✅ Shipped |
| Image carousel per query | ✅ Shipped |
| Follow-up suggestions | ✅ Shipped (server-generated) |
| Multi-turn with history | ✅ Shipped (last 10 messages) |
| Source progress dots | ✅ Shipped |
| Threads sidebar (pin/delete) | ✅ Shipped |
| Deep Research multi-stage | ✅ Shipped (planner → search → scrape → index → outline → section writer → verify → assemble) |
| Markdown export | ✅ Shipped (UI download button) |
| Stop generation button | ✅ Shipped |
| Hybrid retrieval (cache + vector) | ✅ Shipped |
| Browser fallback scrape | ✅ Shipped (auto-escalation tier1→tier3) |
| YouTube transcript | ✅ Shipped |
| Doctor probe | ✅ Shipped (`/diagnose`) |
| NotebookLM-style local files | ⏳ Planned |
| Ollama VLM image upload | ⏳ Planned |
| Parallel multi-agent search | ⏳ Planned |
| Tool harness / model context registry | ⏳ Planned |
| Workflow / automation graphs | ⏳ Planned |
| Voice in/out | ⏳ Planned |

---

## 11. Risks

| Risk | Mitigation |
|------|-----------|
| Scraping breaks on protected sites | Tiered fallback (curl → crawl4ai → scrapling); user-visible failure dot |
| Ollama latency spikes (model swap) | KEEP_ALIVE 24h; two-instance pool; round-robin dispatch |
| Citation hallucination | Verifier maps every `[n]` to evidence pack; unsupported count surfaced in report |
| Disk usage from scrape cache + vector store | TTL via `fetched_at`; manual prune via `docker compose down -v` |
| SearXNG bot detection | Chrome/120 UA + Accept-Language for both web + image search |
| Worker crash mid-research | Stale runs marked failed on restart; partial drafts persisted in `research_drafts` |
| Localhost IPv6 ECONNREFUSED on Windows | All env vars use `127.0.0.1`; documented in SETUP.md |

---

## 12. Roadmap

**M0–M5 (done)** — Skeleton, search+synth, vector+Postgres, hybrid retrieval, Perplexity-style UI, Ollama pool.

**M6 — Deep Research v1 (done)** — Plan → search → scrape → index → outline → section writer → verifier → assemble. Markdown export.

**M7 — NotebookLM mode (next)**
- File upload (PDF, MD, TXT)
- Per-source ingestion + chunk + embed into `documents` collection
- Doc-scoped answer mode (LLM sees only Spaces sources)

**M8 — Tool harness**
- Tool definitions (function-calling style)
- Model context registry per route (planner, synth, embed, vlm)
- Basic harness for: web search, calculator, scratchpad

**M9 — Multi-agent search**
- Planner decomposes query into N sub-queries
- Parallel search agents fan-out
- Aggregator merges + dedups

**M10 — Voice I/O + extras**
- Whisper.cpp / Piper integration
- Browser capture extension
- Time Machine (re-run query against today's web; diff)

---

## 13. Open Questions

- **Reranker hosting**: keep in-process Rust scoring vs swap to ONNX cross-encoder via ML sidecar. Rust is sub-ms, cross-encoder is more accurate but adds 100-300ms.
- **Migration strategy**: SQL files via docker-entrypoint vs sqlx-migrate vs Rust-side `ensure_runtime_schema`. Currently all three coexist — should consolidate.
- **Auth**: deferred. v1 is single-user local.
- **Packaging**: Tauri desktop wrapper vs PWA install. Current: web app only.

---

See `core.md` for the request/response pipeline and `SETUP.md` for install instructions.
