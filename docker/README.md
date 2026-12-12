# Dashboards (Grafana + DuckDB over Parquet)

**Untested**: written without a Docker daemon. Liquibase has no official DuckDB support; it runs through the plain JDBC driver, so the first `up` may need adjustments (see Troubleshooting).

Only Docker is needed.

```sh
cd docker
WAFL_OUT=/abs/path/to/output_dir docker compose up -d   # builds db-init, creates the views, starts Grafana
# open http://localhost:3000, add a DuckDB data source with Path /data/wafl.duckdb
docker compose down
```

- `db-init` is Liquibase with the DuckDB JDBC driver (1.5.6.0, same DuckDB as the plugin v0.4.6). It runs `db-init/changelog.sql` at every start (`runAlways`): one view per Parquet table plus `mem_by_game` (joins `games`: player, host, exclusion). Views over a table with no file yet fail and are skipped (`failOnError:false`) until a game with that data is ingested.
- Schema changes = a new changeset in `db-init/changelog.sql`.
- Grafana downloads the unsigned plugin itself (`GF_INSTALL_PLUGINS`).

## Optional ingester

```sh
WAFL_OUT=... WAFL_GAME_LOGS=... WAFL_MEMLOGS=... WAFL_AUDITS=... docker compose --profile ingest up -d --build
```

Builds the `wafl-reporting` image from source (multi-stage, the first build takes ~15 min because of the embedded DuckDB) and runs `wafl-reporting watch`: every `WAFL_INTERVAL_S` (60) seconds it ingests each game in `WAFL_GAME_LOGS` that is not in the journal `ingest.duckdb` (in the output folder, owned by the ingester only: DuckDB allows one writer, so it is not the file Grafana reads) and whose `game_<id>.log` has not been written for 2 minutes. `fa-mem-<id>.log` comes from `scripts/fa-mem.sh`, `audit-<id>.xml` from the LLM Commander audit tool. Inputs are mounted read-only; a `wafl_parsers.wasm` in `WAFL_PLUGINS` (default `docker/plugins`) replaces the built-in parsers. Set `WAFL_UID`/`WAFL_GID` to your user (default 1000). Not tested with Docker.

Example panel queries:

```sql
SELECT game_id, t_s / 60.0 AS minute, addr32_mb FROM mem_by_game WHERE NOT excluded ORDER BY 1, 2;
SELECT game_id, t_game_s / 60.0 AS minute, heap_mb FROM sim_speed ORDER BY 1, 2;
SELECT game_id, categorie, p_t, nous, ennemis_reels FROM audit_force ORDER BY 1, 3;
```

## Troubleshooting
- Liquibase fails creating `DATABASECHANGELOG`/lock table: tell me the log; fallback is plain versioned SQL run by the DuckDB CLI image.
- DuckDB file locked: stop Grafana (`docker compose stop grafana`) before re-running `db-init`.
