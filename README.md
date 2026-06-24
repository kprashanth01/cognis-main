# Cognis

Cognis is a local-first research and answer engine. It combines metasearch,
page scraping, cached/vector recall, local Ollama models, and a Next.js
interface to produce streaming answers with sources.

Think of it as a hackable, self-hosted Perplexity-style system: the same broad
shape of "ask a question, search the web, cite sources," but built so the
retrieval, storage, prompts, models, and research workflow are visible and
modifiable.

## What Cognis Does

- Streams cited answers in a browser UI.
- Searches the web through SearXNG.
- Scrapes and extracts source pages through a Python sidecar.
- Synthesizes answers with local Ollama models.
- Stores sessions, messages, sources, images, scrape cache, and research state
  in Postgres.
- Stores semantic web chunks in Qdrant for recall across future questions.
- Supports a Deep Research flow that plans, searches, scrapes, writes, verifies,
  and assembles a cited Markdown report.

## How It Is Different From Regular Perplexity

Perplexity is a hosted, polished product. Cognis is a local research stack you
can inspect and modify.

The main differences:

- **Local-first inference:** Cognis uses Ollama for local chat and embeddings,
  so the default answer path does not depend on a hosted model API.
- **Inspectable architecture:** search, scraping, reranking, synthesis,
  persistence, and research workers are separate services/modules instead of a
  closed product pipeline.
- **Private persistent memory:** Postgres and Qdrant keep your threads, cached
  source text, and vector chunks locally.
- **Custom research workflow:** Deep Research is implemented as explicit
  planner/search/scrape/index/write/verify/assemble stages that can be changed.
- **Self-hosted search:** Cognis uses your SearXNG instance rather than a
  vendor-controlled search backend.

That does not mean Cognis is better in every way. Perplexity will usually be
more polished, easier to use, and more reliable out of the box. Cognis is better
when you care about local control, privacy, hackability, and understanding how
the answer engine works internally.

## Internal App Architecture

```text
Browser
  |
  v
Next.js web app (apps/web)
  - home, thread, and research pages
  - API proxy routes
  - SSE client for streamed answers
  |
  | HTTP / SSE
  v
Rust core (apps/core)
  - request orchestration
  - query rewriting
  - web search coordination
  - scrape coordination
  - cached and vector recall
  - reranking
  - Ollama streaming
  - session persistence
  - Deep Research worker
  |
  +--> SearXNG :8888      web and image search
  +--> Python ML :8090    scraping, transcripts, rerank endpoint
  +--> Ollama :11434      local chat and embeddings
  +--> Postgres :5433     sessions, messages, sources, cache, research state
  +--> Qdrant :6333       vector recall over web chunks
```

## Repository Layout

```text
cognis/
  apps/
    web/                  Next.js UI and API proxy routes
    core/                 Rust axum backend and orchestration pipeline
    ml/                   Python FastAPI sidecar for scraping and ML helpers
  services/
    migrations/           Postgres schema migrations
    pgadmin/              pgAdmin config
  system/
    agents/               Internal role notes for research stages
  docker-compose.yml      Postgres, Qdrant, pgAdmin, and Ollama services
  start.bat               Windows startup helper
  .env.example            Local configuration template
```

## Main Answer Flow

```text
1. User asks a question in the Next.js UI.
2. Web app sends the request to Rust over /ask/stream.
3. Rust loads thread history from Postgres.
4. Rust rewrites/plans the query when needed.
5. SearXNG returns web results and image results.
6. Postgres and Qdrant provide cached/vector recall.
7. The Python sidecar scrapes pages and extracts readable text.
8. Rust reranks evidence and builds the answer context.
9. Ollama streams answer tokens back through SSE.
10. Rust stores the answer, sources, images, and follow-ups in Postgres.
```

## Deep Research Flow

```text
clarify -> planner -> search -> scrape -> index -> outline -> write -> verify -> assemble
```

Deep Research creates a structured run, searches multiple angles, caches
evidence, writes report sections with citations, checks citation support, and
exports a final Markdown report.

## Prerequisites

- Windows, macOS, or Linux
- Git
- Docker Desktop
- Node.js 20+
- Rust stable toolchain
- Python 3.11+
- Ollama, if you prefer running it outside Docker
- A running SearXNG instance at `http://localhost:8888`

## Install And Run

Clone the repository:

```powershell
git clone https://github.com/<your-username>/cognis.git
cd cognis
```

Create local config:

```powershell
copy .env.example .env
```

Start backing services:

```powershell
docker compose up -d
```

Pull local models:

```powershell
docker exec -it cognis-ollama-1 ollama pull qwen2.5:1.5b
docker exec -it cognis-ollama-1 ollama pull nomic-embed-text
```

Run the Rust core:

```powershell
cd apps/core
cargo run
```

Run the Python ML sidecar in a second terminal:

```powershell
cd apps/ml
python -m venv .venv
.venv\Scripts\activate
pip install -e .
playwright install chromium
uvicorn app.main:app --reload --host 0.0.0.0 --port 8090
```

Run the web app in a third terminal:

```powershell
cd apps/web
npm install
npm run dev
```

Open:

```text
http://localhost:3000
```

## Windows Shortcut

The repository also includes `start.bat`, which is intended to help start/check
the local Cognis services on Windows. Review `.env` first, then run:

```powershell
.\start.bat
```

## Useful Health Checks

```powershell
curl http://localhost:8080/health
curl http://localhost:8080/diagnose
curl http://localhost:6333/healthz
curl "http://localhost:8888/search?q=test&format=json"
curl http://localhost:11434/api/tags
```

## Configuration

The most important settings live in `.env`:

```text
SEARXNG_URL=http://localhost:8888
OLLAMA_URLS=http://localhost:11434,http://localhost:11435
QDRANT_URL=http://localhost:6333
QDRANT_API_KEY=change-me-local
DATABASE_URL=postgres://cognis:cognis_local@localhost:5433/cognis
OLLAMA_PLANNER_MODEL=qwen2.5:1.5b
OLLAMA_SYNTH_MODEL=qwen2.5:1.5b
OLLAMA_EMBED_MODEL=nomic-embed-text:latest
ML_URL=http://localhost:8090
CORE_URL=http://localhost:8080
```

## Current Limitations

- No authentication or multi-user support yet.
- Research workers are not durable across process restarts.
- No uploaded-file workspace yet.
- Reranking is currently mostly heuristic in the Rust core.
- SearXNG is expected to run separately.
- The project is still a local developer stack, not a packaged desktop app.

## More Documentation

- `cognis architecture.md` - detailed architecture and progress notes
- `SETUP.md` - setup notes
- `core.md` - Rust core reference
- `plan.md` - roadmap and design notes
- `steps.md` - implementation checklist
