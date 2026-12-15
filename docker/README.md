# Dashboards (Grafana + DuckDB over Parquet)

**Untested**: written without a Docker daemon. Liquibase has no official DuckDB support; it runs through the plain JDBC driver, so the first `up` may need adjustments (see Troubleshooting).

Only Docker is needed.

```sh
cd docker
WAFL_OUT=/abs/path/to/output_dir docker compose up -d   # builds db-init, creates the views, starts Grafana
# open http://localhost:3000: the `WAFL` DuckDB data source (/data/wafl.duckdb) is provisioned by the compose file
docker compose down
```

- `db-init` is Liquibase with the DuckDB JDBC driver (1.5.6.0, same DuckDB as the plugin v0.4.6). It runs `db-init/changelog.sql` (copied into the image, published by CI as `ghcr.io/wafelmolt/faf-wafl_reporting-db-init` with the same tags as the ingester: `docker compose pull db-init`, or `build db-init` when editing it locally) at every start (`runAlways`): one view per Parquet table plus `mem_by_game` (joins `games`: player, host, exclusion). Views over a table with no file yet fail and are skipped (`failOnError:false`) until a game with that data is ingested.
- Schema changes = a new changeset in `db-init/changelog.sql`. `wafl.duckdb` only holds views, so `db-init` deletes and rebuilds it at every start (Liquibase on DuckDB cannot find its own `DATABASECHANGELOG` table again on a second run: checked locally with Liquibase 5.0.5 and `duckdb_jdbc` 1.5.6.0, including with `--default-schema-name`/`--liquibase-schema-name`). Grafana keeps the deleted file open until restarted, so to refresh a running stack use `docker compose up -d --force-recreate db-init grafana` (no full `down` needed; `down` then `up` also works). If you ever need tables that are not recomputable (materialised caches, reference tables), stop deleting the file and switch to versioned SQL migrations with a persistent `schema_migrations` table (option B discussed in the PR #29 thread).
- Grafana downloads the unsigned plugin itself (`GF_INSTALL_PLUGINS`).

## Dashboards
`docker/dashboards/memory.json`: games table, max 32-bit address space per game, address space / RSS / Lua heap / sim speed curves per minute (variable `game` = games to compare), plus the memory trend: address space per GAME minute with the logarithmic fit `addr32_mb = a + b·ln(minute)` (all non-excluded games, from minute 1), the 3800 MB ceiling and a table with `a`, `b`, R² and the game minute at which the fit reaches the ceiling. Views: `mem_game_time`, `mem_trend_fit`, `mem_trend_fit_by_game`, `mem_trend_curve`. Game-minute alignment assumes the fa-mem clock starts with the game log session clock (game time 0 = session time `min(session - game)`); if fa-mem is started later, the curves shift left. Import it in Grafana: Dashboards > New > Import > upload the file (datasource uid `wafl-duckdb`, provisioned by the compose file).

`docker/dashboards/perf.json` (uid `wafl-perf`, same `game` variable): per-game performance summary, sim speed and Lua heap per game minute (view `sim_speed_minute`: speed = game seconds advanced / real seconds, a pause counts as 0), real time per speed band, slowest minutes, log events (`Invalid args to yield`) and a cohort comparison on `group_label`. After the first game, `docker compose up -d --force-recreate db-init grafana`.
`docker/dashboards/audit.json` (uid `wafl-audit`, same `game` variable): LLM Commander audit tables (`audit_*`): per-game LLM/bridge summary (calls, cost, 429s, Lua errors, end reason), findings by severity/code and detail, LLM calls by type, levers applied vs refused with reasons, decisions, ACU losses, order gaps, orders and own vs real enemy units per minute. Audit times (`t`) are in tenths of a second, shown in game minutes. Import it the same way; after the first audited game, `docker compose up -d --force-recreate db-init grafana` so the views read the real files.

`docker/dashboards/groups.json` (uid `wafl-groups`, same `game` variable): land and air group retreats from `audit_repli*` and `audit_levier`: balance per nature, end reasons, refused orders by reason, per-group timeline and counts, sim-side losses before/after, group formation/merge/disappearance (needs the `[groupe]` lines of LLM Commander 0.3). Not tested against Grafana; the SQL was run on DuckDB with empty tables.

`docker/dashboards/exit-03.json` (uid `wafl-exit-03`, same `game` variable): LLM Commander 0.3 release conditions, one row per game (ACU deaths, deaths with OC after `Move:Runa`, first ACU label seen by the sim, log size, non-warning Lua errors, retreats accepted/refused by the sim, max 32-bit address space) plus comparison by LLMC version (`group_label`) and by LLM model (`audit_armee.modele`). Queries tested against the live DuckDB via Grafana.

## Optional ingester

```sh
WAFL_OUT=... WAFL_GAME_LOGS=... WAFL_MEMLOGS=... WAFL_AUDITS=... docker compose --profile ingest up -d --build
```

Uses the image published by CI (`ghcr.io/wafelmolt/faf-wafl_reporting-ingest`, tag `snapshot` by default, `WAFL_INGEST_TAG=X.Y.Z` for a release) and, with `--build`, builds it from source (multi-stage, first build compiles Rust) and runs `wafl-reporting watch`: every `WAFL_INTERVAL_S` (60) seconds it ingests each game in `WAFL_GAME_LOGS` that has no `games/<id>.parquet` yet (written last, so it is the journal; the `ingest_log` view exposes it in DuckDB) and whose `game_<id>.log` has not been written for 2 minutes. `fa-mem-<id>.log` comes from `scripts/fa-mem.sh`, `audit-<id>.xml` from the LLM Commander audit tool. Inputs are mounted read-only; a `wafl_parsers.wasm` in `WAFL_PLUGINS` (default `docker/plugins`) replaces the built-in parsers. Plugins: put `<name>.wasm` in `WAFL_PLUGINS` and enable it with `WAFL_ENABLE_PLUGINS=name1,name2` (a missing file stops the ingester at startup); `WAFL_BRIDGE_DIR` mounts the FOLDER holding the bridge journals read-only (`bridge.log`, read by plugins such as audit, and the per-game `bridge_<id>.log`, ingested into `log_lines` with source `bridge`). It was a single-file mount (`WAFL_BRIDGE_LOG`) until now, which hid the per-game files: set `WAFL_BRIDGE_DIR` to the folder that contains `bridge.log`. Set `WAFL_UID`/`WAFL_GID` to your user (default 1000). Not tested with Docker.

## Optional Grafana MCP server

Lets an MCP client on your machine (for example a local Claude Code session) read dashboards and data sources through Grafana.

1. In Grafana: *Administration > Users and access > Service accounts*, create one with the **Viewer** role, add a token.
2. `GRAFANA_SERVICE_ACCOUNT_TOKEN=<token> docker compose --profile mcp up -d`
3. Point the client at `http://127.0.0.1:8000/mcp` (streamable HTTP; health check `http://127.0.0.1:8000/healthz`).

The server runs without `--disable-write`: that flag also blocks `POST /api/ds/query`, which `grafana_api_request` needs to run dashboard SQL against the DuckDB data source. Nothing is written in practice because the service account stays **Viewer**. It is bound to the loopback and is not reachable from the cloud. **Untested**; also unchecked whether its tools can run queries against the community DuckDB data source (its SQL tools target ClickHouse, PostgreSQL, MySQL...); if not, the client reads the Parquet files directly through DuckDB instead.

Example panel queries:

```sql
SELECT game_id, t_s / 60.0 AS minute, addr32_mb FROM mem_by_game WHERE NOT excluded ORDER BY 1, 2;
SELECT game_id, t_game_s / 60.0 AS minute, heap_mb FROM sim_speed ORDER BY 1, 2;
SELECT game_id, categorie, p_t, nous, ennemis_reels FROM audit_force ORDER BY 1, 3;
```

## Troubleshooting
- Liquibase fails: tell me the log; fallback is plain versioned SQL run by the DuckDB CLI image.
- DuckDB file locked: stop Grafana (`docker compose stop grafana`) before re-running `db-init`.
- Views are created when `db-init` starts. Core tables (`games`, `hosts`, `mem_samples`, `sim_speed`, `log_events`) get an empty typed placeholder if no Parquet file exists yet, so dashboards show "No data" instead of errors. A table that had no file at that time only switches to the real data after `docker compose up -d --force-recreate db-init grafana` (new games of an already-populated table are picked up without restart, the glob is evaluated per query).
- `Cannot open file "/data/wafl.duckdb": Permission denied` in Grafana: the plugin opens the file read-write, so `db-init` ends with `chmod 666` and the `db` volume is mounted read-write in Grafana (`?access_mode=read_only` is not accepted by the plugin).
- `Permission denied` on `/parquet` (SELinux hosts such as Bazzite/Fedora): add `,z` to the bind mounts (`${WAFL_OUT}:/parquet:ro,z`) and make sure your home folder is traversable (`chmod o+x ~`), or keep `output_dir` outside it. Grafana runs as uid 472.
- Deleting the `grafana-data` volume also deletes the Grafana service accounts: recreate the Viewer token of the MCP server.
- SELinux hosts (Fedora, Bazzite): set `WAFL_RO=ro,z` and `WAFL_RW=rw,z` (stack variables) so the containers can read the bind mounts (`ingest`: game logs, memlogs, audits, plugins, output; Grafana: Parquet). Symptom without it: `plugin ... enabled but /plugins/x.wasm not found` although the file exists. Use dedicated folders (the folder is relabelled). The bridge folder (`WAFL_BRIDGE_DIR`) follows `WAFL_RO` like the others.
- Rootless Podman (Bazzite default): the uid inside the container is not your host uid, the ingester then gets `Permission denied` on the output folder. Set `WAFL_UID=0` and `WAFL_GID=0` (container root = your host user in rootless mode) so the Parquet files belong to you.

`docker/dashboards/llm-costs.json` (uid `wafl-llm-costs`, variables `game` multi and `one` single): LLM spend from `audit_llm` and `audit_cout_appel` (one row per call, cost as returned by the API). Per-army panels need games audited with the LLMC `[appel]` line; the curves use the `trend` panel with a `partitionByValues` transform. The SQL was run on DuckDB with synthetic tables, not tested against Grafana.

## Host data (`hosts` table, `games.host_pc`)

`host_pc` comes from a `hw.json`. Do **not** probe inside the container (it reports the container id as `host_pc`): on the host, run `wafl-reporting probe-host > ~/wafl-reporting/hw/hw.json` (add `hw.override.json` next to `config.toml` for values it cannot read, e.g. `{"ram_speed_mhz": 6000}`), then set `WAFL_HW_DIR=~/wafl-reporting/hw` in the stack variables and recreate the `ingest` service. Without it `host_pc` stays null and `hosts` stays empty. The file is machine-wide: re-ingest the games to fill `host_pc` of games already ingested (delete their `games/<id>.parquet`).

## Re-ingesting: keep the source logs

`games/<id>.parquet` is the ingestion journal: deleting it makes `watch` re-ingest that game **from its `game_<id>.log`**. FAF only keeps the most recent game logs, so **never delete `games/*.parquet` of a game whose log is gone**: that game would disappear from `games` and from every dashboard that joins it (e.g. `mem_report_by_game`), while its series stay in `mem_samples`, `sim_speed` and `audit_*`. Back up `<WAFL_OUT>` or copy the game logs before a mass re-ingest. If it happened, the `games` view falls back to a row rebuilt from the series (duration only; `player`, `host_pc` and `group_label` are NULL until the game is ingested again); `games_ingested` is the real journal (`ingest_log` reads it).
