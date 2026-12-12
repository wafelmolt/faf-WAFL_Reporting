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

Example panel queries:

```sql
SELECT game_id, t_s / 60.0 AS minute, addr32_mb FROM mem_by_game WHERE NOT excluded ORDER BY 1, 2;
SELECT game_id, t_game_s / 60.0 AS minute, heap_mb FROM sim_speed ORDER BY 1, 2;
SELECT game_id, categorie, p_t, nous, ennemis_reels FROM audit_force ORDER BY 1, 3;
```

## Troubleshooting
- Liquibase fails creating `DATABASECHANGELOG`/lock table: tell me the log; fallback is plain versioned SQL run by the DuckDB CLI image.
- DuckDB file locked: stop Grafana (`docker compose stop grafana`) before re-running `db-init`.
