# Cognis — Local Setup (Windows)

End-to-end install for the current stack: Next.js web + Rust core + Python ML sidecar + Postgres + Qdrant + Ollama + SearXNG.

> Old Tauri/desktop instructions are removed. v1 is a web app served on `http://localhost:3000`.

---

## 0. Prerequisites

| Tool | Version | Install |
|------|---------|---------|
| Docker Desktop | latest | https://www.docker.com/products/docker-desktop |
| Rust toolchain | 1.78+ stable | https://rustup.rs |
| Node.js | 20 LTS or 22 | https://nodejs.org |
| Python | 3.11+ | https://www.python.org/downloads/ |
| `uv` (Python pkg mgr) | latest | `pip install uv` |
| Ollama | latest | https://ollama.com/download |
| Visual C++ Build Tools | 2022 | required by some Rust crates |

Optional but recommended:
- **WSL2** for Docker (`wsl --install` then reboot)
- **pnpm** if you prefer over npm

Verify after install:
```powershell
rustc --version
cargo --version
node --version
docker --version
ollama --version
python --version
uv --version
```

---

## 1. Clone & enter repo

```powershell
cd C:\Users\<you>\Documents
git clone <your-repo-url> cognis
cd cognis
```

---

## 2. Pull required Ollama models

Ollama runs natively on Windows (not in Docker for this setup). Default models:

```powershell
ollama pull qwen2.5:1.5b           # synth + planner default
ollama pull nomic-embed-text       # embeddings (Qdrant indexing)
ollama pull qwen3:1.7b             # optional alt
```

Model files land in `%USERPROFILE%\.ollama\models`. `qwen2.5:1.5b` ≈ 1 GB.

`start.bat` boots two Ollama processes on `127.0.0.1:11434` and `127.0.0.1:11435`. Both share the same model cache.

---

## 3. Start Docker services

Postgres (5433) + pgAdmin (5050) + Qdrant (6333). SearXNG runs separately (see step 4).

```powershell
docker compose up -d postgres pgadmin qdrant
```

Verify:
```powershell
docker ps                                              # 3 cognis-* containers
docker exec -it cognis-postgres psql -U cognis -d cognis -c "\dt"
curl http://localhost:6333/healthz
```

Postgres migrations in `services/migrations/` auto-run on first boot via `docker-entrypoint-initdb.d`. If you change them later, drop and recreate the container:

```powershell
docker compose down -v postgres
docker compose up -d postgres
```

---

## 4. SearXNG (run separately)

Cognis expects a SearXNG instance with **JSON format enabled** at `http://127.0.0.1:8888`.

Quick run:
```powershell
docker run -d --name searxng -p 8888:8080 ^
  -v %CD%\services\searxng:/etc/searxng:rw ^
  searxng/searxng:latest
```

`settings.yml` must include:
```yaml
search:
  formats:
    - html
    - json
server:
  limiter: false
```

Test:
```powershell
curl "http://localhost:8888/search?q=test&format=json"
```

---

## 5. Build & run the Rust core

```powershell
cd apps\core
cargo build           # ~3-5 min first time
```

Run standalone (or let `start.bat` do it):
```powershell
$env:DATABASE_URL = "postgres://cognis:cognis_local@127.0.0.1:5433/cognis"
$env:SEARXNG_URL = "http://127.0.0.1:8888"
$env:QDRANT_URL = "http://127.0.0.1:6333"
$env:OLLAMA_URLS = "http://127.0.0.1:11434,http://127.0.0.1:11435"
$env:ML_URL = "http://127.0.0.1:8090"
cargo run
```

Should listen on `:8080`. Test:
```powershell
curl http://localhost:8080/health
curl http://localhost:8080/diagnose       # ping every dependency
```

> **Always use `127.0.0.1`, never `localhost`.** Windows resolves `localhost` to IPv6 first; Ollama/SearXNG bind IPv4 only by default → `ECONNREFUSED`.

---

## 6. Python ML sidecar

Tiered scraper (curl_cffi → crawl4ai → scrapling) + reranker + YouTube transcript.

```powershell
cd apps\ml
uv venv
.venv\Scripts\activate
uv pip install -e .
playwright install chromium      # tier 2 needs a browser
```

Run:
```powershell
uvicorn app.main:app --host 0.0.0.0 --port 8090 --reload
```

Test:
```powershell
curl http://localhost:8090/health
```

---

## 7. Next.js web app

```powershell
cd apps\web
npm install
npm run dev
```

Visit `http://localhost:3000`. Sidebar lists threads, `/research` opens Deep Research.

---

## 8. One-shot bootstrap

```powershell
.\start.bat
```

Opens 5-6 terminal windows: Docker (already running), 2× Ollama, Rust core, ML sidecar, Next.js web. Auto-opens browser at `http://localhost:3000` after 4s.

---

## 9. Doctor probe

After everything is up:

```powershell
curl http://localhost:8080/diagnose
```

Returns JSON with `ok`/`detail` per service: SearXNG, Qdrant, ML sidecar, Postgres, every Ollama URL.

---

## 10. Troubleshooting

| Symptom | Likely cause | Fix |
|---------|--------------|-----|
| `ECONNREFUSED 127.0.0.1:11434` from Rust | Ollama not running OR using `localhost` | `ollama serve`; check env vars use `127.0.0.1` |
| `SearXNG returned non-JSON` | `formats: [json]` missing in settings.yml | Add it, restart SearXNG container |
| Postgres `42P01: relation "research_runs" does not exist` | Migrations didn't run | `docker compose down -v postgres && docker compose up -d postgres` |
| `cargo run` hangs at first build | Compiling 250+ crates | Wait. Use `cargo build --release` only when shipping |
| Model picker shows fallback list only | `/api/models` can't reach Ollama | Check `OLLAMA_URLS` env var; `curl http://127.0.0.1:11434/api/tags` |
| Images never render | SearXNG image engines disabled OR bot detection | Enable image engines in settings.yml; core sends Chrome UA + Accept-Language |
| Research run stuck on "running" forever | Worker crashed / process restarted | Stale runs >2 min auto-marked failed on next core startup; trigger by restarting core |
| `start.bat` "Not enough memory" | PATH var too long inside `cmd /k` quote | Already fixed: helper `.bat` files in `%TEMP%` avoid this |

---

## 11. Common ports

| Service | Port | Notes |
|---------|------|-------|
| Next.js web | 3000 | UI |
| Rust core | 8080 | SSE + REST |
| ML sidecar | 8090 | scrape + transcripts |
| Postgres | 5433 | not 5432 — avoids host clash |
| pgAdmin | 5050 | admin@cognis.dev / admin |
| Qdrant | 6333 / 6334 | REST / gRPC |
| Ollama #1 | 11434 | primary |
| Ollama #2 | 11435 | parallelism |
| SearXNG | 8888 | external |

---

## 12. Stop everything

```powershell
docker compose down                                            # stops Postgres/pgAdmin/Qdrant
taskkill /IM cognis-core.exe /F                                # kills Rust core
taskkill /IM ollama.exe /F                                     # kills both Ollama instances
:: close the remaining cmd windows manually (web + ml)
```

To wipe state too:
```powershell
docker compose down -v                                         # nukes Postgres + Qdrant volumes
```

---

See `plan.md` for architecture decisions and `core.md` for the request/response pipeline inside the Rust core.
