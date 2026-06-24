@echo off
setlocal enabledelayedexpansion
title Cognis — Starting All Services

set "ROOT=%~dp0"
set "CARGO=%USERPROFILE%\.cargo\bin\cargo.exe"
if not exist "%CARGO%" set "CARGO=cargo"
set "OLLAMA_INSTANCE_PORTS=11434,11435"
set "OLLAMA_URLS=http://127.0.0.1:11434,http://127.0.0.1:11435"
set "OLLAMA_NUM_PARALLEL=2"
set "OLLAMA_MAX_LOADED_MODELS=2"
set "OLLAMA_MAX_QUEUE=512"
set "OLLAMA_KEEP_ALIVE=24h"

echo.
echo ============================================================
echo   COGNIS — Local Perplexity
echo ============================================================
echo.

:: ── 0. Stop any stale cognis-core process ──────────────────────
taskkill /IM cognis-core.exe /F >nul 2>&1

:: ── 1. Docker services ─────────────────────────────────────────
echo [1/6] Starting Docker ^(postgres, pgadmin, qdrant^)...
cd /d "%ROOT%"
docker compose up -d postgres pgadmin qdrant
if errorlevel 1 (
    echo [ERROR] Docker failed. Is Docker Desktop running?
    pause & exit /b 1
)
echo       Postgres  -^> localhost:5433
echo       pgAdmin   -^> http://localhost:5050  ^(admin@cognis.dev / admin^)
echo       Qdrant    -^> http://localhost:6333
echo.

:: ── 2. Wait for Postgres healthy ───────────────────────────────
echo [2/6] Waiting for Postgres...
:waitpg
docker exec cognis-postgres pg_isready -U cognis >nul 2>&1
if errorlevel 1 (
    timeout /t 2 /nobreak >nul
    goto waitpg
)
echo       Postgres ready.
echo.

:: ── 3. Ollama — auto-start if not running ───────────────────────
echo [3/6] Starting Ollama pool...
for %%P in (%OLLAMA_INSTANCE_PORTS%) do (
    curl -s -o nul -w "%%{http_code}" --max-time 2 http://127.0.0.1:%%P/api/tags > "%TEMP%\ollama_check_%%P.txt" 2>nul
    set /p OLLAMA_CHECK=<"%TEMP%\ollama_check_%%P.txt"
    if "!OLLAMA_CHECK!"=="200" (
        echo       Ollama %%P already running.
    ) else (
        echo       Starting ollama serve on port %%P...
        (
        echo @echo off
        echo title Ollama Server %%P
        echo set OLLAMA_HOST=127.0.0.1:%%P
        echo set OLLAMA_NUM_PARALLEL=%OLLAMA_NUM_PARALLEL%
        echo set OLLAMA_MAX_LOADED_MODELS=%OLLAMA_MAX_LOADED_MODELS%
        echo set OLLAMA_MAX_QUEUE=%OLLAMA_MAX_QUEUE%
        echo set OLLAMA_KEEP_ALIVE=%OLLAMA_KEEP_ALIVE%
        echo ollama serve
        ) > "%TEMP%\cognis_ollama_%%P.bat"
        start "Ollama %%P" cmd /k "%TEMP%\cognis_ollama_%%P.bat"
    )
)
echo       Waiting 5s for Ollama pool to boot...
timeout /t 5 /nobreak >nul
echo.

:: ── 4. Rust core — write helper bat to avoid cmd quoting hell ───
echo [4/6] Starting Rust core ^(port 8080^)...
(
echo @echo off
echo title Cognis-Core
echo set RUST_LOG=info,cognis_core=debug
echo set DATABASE_URL=postgres://cognis:cognis_local@127.0.0.1:5433/cognis
echo set SEARXNG_URL=http://127.0.0.1:8888
echo set QDRANT_URL=http://127.0.0.1:6333
echo set QDRANT_API_KEY=change-me-local
echo set OLLAMA_URLS=%OLLAMA_URLS%
echo set OLLAMA_PLANNER_MODEL=qwen2.5:1.5b
echo set OLLAMA_SYNTH_MODEL=qwen2.5:1.5b
echo set OLLAMA_EMBED_MODEL=nomic-embed-text:latest
echo set ML_URL=http://127.0.0.1:8090
echo %CARGO% run
) > "%TEMP%\cognis_core.bat"
start "Cognis Core" /d "%ROOT%apps\core" cmd /k "%TEMP%\cognis_core.bat"
echo       Started in new window. First build takes ~60s.
echo.

:: ── 5. Python ML sidecar ───────────────────────────────────────
echo [5/6] Starting Python ML sidecar ^(port 8090^)...
if not exist "%ROOT%apps\ml\.venv\Scripts\activate.bat" (
    echo       [SKIP] .venv not found. Run: cd apps\ml ^&^& uv venv ^&^& uv pip install -e .
    goto skipml
)
(
echo @echo off
echo title Cognis-ML
echo call "%ROOT%apps\ml\.venv\Scripts\activate.bat"
echo uvicorn app.main:app --host 0.0.0.0 --port 8090 --reload
) > "%TEMP%\cognis_ml.bat"
start "Cognis ML" /d "%ROOT%apps\ml" cmd /k "%TEMP%\cognis_ml.bat"
echo       Started in new window.
:skipml
echo.

:: ── 6. Next.js web ─────────────────────────────────────────────
echo [6/6] Starting Next.js web ^(port 3000^)...
if not exist "%ROOT%apps\web\node_modules" (
    echo       [SKIP] node_modules missing. Run: cd apps\web ^&^& npm install
    goto skipweb
)
(
echo @echo off
echo title Cognis-Web
echo set CORE_URL=http://127.0.0.1:8080
echo set OLLAMA_URLS=%OLLAMA_URLS%
echo npm run dev
) > "%TEMP%\cognis_web.bat"
start "Cognis Web" /d "%ROOT%apps\web" cmd /k "%TEMP%\cognis_web.bat"
echo       Started in new window.
:skipweb
echo.

:: ── Summary ─────────────────────────────────────────────────────
echo ============================================================
echo   All services started!
echo.
echo   Web UI     -^> http://localhost:3000
echo   Rust Core  -^> http://localhost:8080/health
echo   ML Sidecar -^> http://localhost:8090/health
echo   pgAdmin    -^> http://localhost:5050
echo                 Login: admin@cognis.dev / admin
echo                 Server: cognis_local
echo   Qdrant     -^> http://localhost:6333/healthz
echo   SearXNG    -^> http://localhost:8888  ^(external^)
echo   Ollama     -^> %OLLAMA_URLS%
echo.
echo   Default model: qwen2.5:1.5b ^(fast, no thinking mode^)
echo.
echo   Close the opened windows to stop individual services.
echo   To stop Docker: docker compose down
echo ============================================================
echo.

timeout /t 4 /nobreak >nul
start http://localhost:3000

endlocal
pause
