# Cognis Implementation Steps

## In progress

- [x] Query rewrite before web search using previous conversation context.
- [x] Answer synthesis receives original question, standalone question, prior chat, and fresh search context.
- [x] Postgres scrape cache: reuse scraped pages by URL and store fresh scrapes in `documents`.
- [x] Cached document recall: add relevant cached pages back into answer context.
- [x] Best-effort Qdrant indexing hook: embed top scraped passages and upsert into `web_chunks` in the background.
- [x] Image query split from web query, with icon/SVG filtering.
- [x] Ollama pool startup: `start.bat` can launch/check multiple local Ollama ports and pass `OLLAMA_URLS` to core/web.
- [x] Internal agent workspace files under `system/agents/*.md`.
- [x] Deep Research clarification UI with mandatory 5-question context gate.
- [x] Image rendering hardened: full SearXNG headers, two-pass RawImage parser, URL absolutization, 800ms fast peek + post-scrape deferral.
- [x] Reloaded threads restore sources, images, and citations via SavedTurn parity with live Turn.
- [x] Deep Research worker reliability: stuck-run sweep on startup, error message persisted to report_md, empty-search bail-out, relaxed clarify-options threshold.

## Next

- [x] Qdrant vector search before/alongside SearXNG results (`store::qdrant::recall_web_chunks`, hybrid in `ask_stream`).
- [x] Better reranking: combine keyword score, title boost, length, source authority, and prior score (`source_authority` + new `rank_for_synthesis`).
- [x] YouTube transcript extraction when YouTube links appear in results (`/youtube/transcript` ML endpoint + `is_youtube_url` short-circuit in `scrape_via_ml`).
- [x] Blocked-site scraping fallback with browser/Playwright sidecar (`scrape_via_ml` auto-escalates to `render_js=true` → tier2 crawl4ai → tier3 scrapling/Camoufox).
- [x] Easier installation: doctor probe (`GET /diagnose` core route + `/api/diagnose` web proxy reports SearXNG/Qdrant/ML/Postgres/Ollama).
- [ ] Deep Research mode with multi-query planning, progress tree, and final report — basic version shipped; outline writer + section writer + verifier still pending.
- [ ] NotebookLM-style workspace: file ingestion, local document indexing, and doc-scoped answers.
- [ ] Read local files as private context for web-search prompting.
- [ ] Ollama VLM support for image uploads.
- [ ] Parallel web-search agents for multi-angle queries.
- [ ] Tool definitions, model context registry, and basic tool harness.

## Deep Research System Design

Goal: produce a cited `.md` research report from 200-300 candidate links without relying on one giant prompt. The model should work through a controlled harness with explicit memory, tool calls, section plans, evidence packs, and verification.

### Core idea

Do not feed everything to the model at once. Treat the model as a repeated reasoning worker operating over indexed memory:

1. Plan the research task.
2. Search many angles in parallel.
3. Scrape/cache as many links as possible.
4. Chunk and index all useful text.
5. Build an outline before writing.
6. Retrieve a small evidence pack per section.
7. Draft one section at a time.
8. Verify claims against citations.
9. Assemble a formatted markdown report.

### Memory palace

- `research_runs`: one row per deep research job.
- `research_steps`: planner/search/scrape/index/write/verify events for progress UI.
- `documents`: cached raw page text by URL hash.
- `research_chunks`: chunk metadata, source id, section relevance, quality score.
- `Qdrant web_chunks`: vector memory for semantic recall.
- `research_notes`: model-written summaries of groups of sources, not final prose.
- `research_outline`: report structure with sections and expected evidence needs.
- `research_drafts`: generated section drafts with citations.

### Harness agents

These are roles, not separate model instances:

- `Planner`: converts user query into research questions, search queries, inclusion/exclusion rules, and expected report format.
- `SearchAgent`: runs 10-30 search queries, dedupes URLs, and ranks candidates.
- `ScrapeAgent`: scrapes 200-300 URLs with timeouts, cache checks, and blocked-site fallback.
- `Indexer`: chunks documents, embeds chunks, upserts to Qdrant, records metadata in Postgres.
- `SourceSummarizer`: summarizes clusters of related sources into compact notes.
- `OutlineWriter`: writes the report outline before drafting.
- `SectionWriter`: writes one section at a time using only that section's evidence pack.
- `Verifier`: checks every paragraph/citation pair against retrieved evidence.
- `Assembler`: produces the final `.md` file with TOC, sections, citations, source appendix, and uncertainty notes.

### Model memory management

- Keep one Ollama model warm, but make many small calls.
- Every call has a strict input contract and output JSON/markdown contract.
- The model never sees all sources at once.
- The model sees:
  - task brief
  - relevant outline node
  - 8-20 retrieved chunks
  - prior section summaries when needed
- Long-term memory lives in Postgres/Qdrant, not in the model context window.

### Deep Research pipeline

1. `POST /research/start`
   - input: query, depth, model, max_links, report_style
   - output: run_id

2. Planner creates:
   - clarified research question
   - report outline draft
   - search query list
   - source requirements
   - freshness rules

3. Search stage:
   - run 10-30 SearXNG queries
   - collect 200-300 candidate URLs
   - dedupe by canonical URL
   - keep source diversity

4. Scrape stage:
   - check Postgres cache first
   - scrape uncached URLs in parallel
   - extract readable text
   - mark failures and blocked pages
   - store all successful documents

5. Index stage:
   - chunk text around 500-900 tokens
   - embed chunks
   - upsert to Qdrant
   - store chunk metadata in Postgres

6. Outline stage:
   - retrieve broad evidence
   - finalize markdown report structure
   - create section-level evidence goals

7. Draft stage:
   - for each section:
     - retrieve evidence pack
     - write section
     - cite every claim
     - store draft

8. Verify stage:
   - scan draft claims
   - check citation support
   - flag weak claims
   - revise section if needed

9. Export stage:
   - write `research_runs/{run_id}/report.md`
   - include source appendix
   - include uncertainty / source conflict notes

### Markdown report format

```md
# Title

## Executive Summary

## Key Findings

## Background

## Analysis

## Evidence Table

| Claim | Evidence | Source |
|---|---|---|

## Open Questions / Uncertainty

## Conclusion

## Sources

1. Source title - URL
```

### Implementation milestones

- [ ] Add research tables/migration.
- [ ] Add `POST /research/start` and `GET /research/{id}`.
- [ ] Add background research worker.
- [x] Add mandatory clarification UI before research starts.
- [x] Add internal agent role memory files.
- [x] Add Ollama multi-instance startup support.
- [x] Add planner JSON prompt and parser.
- [x] Add multi-query search collector.
- [x] Add high-volume scrape queue with cache-first behavior.
- [x] Add chunk metadata table and Qdrant vector search (web_chunks collection + recall_web_chunks).
- [ ] Add outline writer (currently inlined into single planner call — split into dedicated stage).
- [ ] Add section writer (current writer renders whole report in one pass — switch to per-section drafting with retrieval).
- [ ] Add verifier/reviser.
- [x] Add markdown exporter (worker writes report to `research_runs.report_md`; UI shows it via `/research/{id}`).
- [x] Add UI progress view and report viewer (`apps/web/src/app/research/page.tsx` polls steps + report).
