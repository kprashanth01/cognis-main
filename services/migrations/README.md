# Migrations

Run in order in pgAdmin query tool (or psql).

| File | What it does |
|------|-------------|
| `001_init.sql` | Core tables: sessions, messages, sources, searches, documents, research_runs, automations, memory_facts |
| `002_triggers.sql` | Auto `updated_at` trigger on sessions + research_runs |
| `003_session_extras.sql` | Adds `pinned`, `archived`, `message_count`, `last_message_at` to sessions. Creates `session_list` view. Trigger keeps message_count live. |

## Run via pgAdmin
1. Open pgAdmin → http://localhost:5050
2. Connect to "Cognis Local" server (auto-registered)
3. Right-click `cognis` DB → Query Tool
4. Paste each file contents, hit Run (F5)
5. Run 001 → 002 → 003 in order

## Run via psql
```bash
docker exec -i cognis-postgres psql -U cognis -d cognis < services/migrations/001_init.sql
docker exec -i cognis-postgres psql -U cognis -d cognis < services/migrations/002_triggers.sql
docker exec -i cognis-postgres psql -U cognis -d cognis < services/migrations/003_session_extras.sql
```

## Or one-shot (PowerShell)
```powershell
foreach ($f in @("001_init.sql","002_triggers.sql","003_session_extras.sql")) {
  Get-Content "services/migrations/$f" | docker exec -i cognis-postgres psql -U cognis -d cognis
  Write-Host "$f done"
}
```
