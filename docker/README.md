# Dashboards (Grafana + DuckDB over Parquet)

**Untested**: written without a Docker daemon; the datasource keys are not provisioned because the plugin's provisioning schema could not be checked.

1. `pip install duckdb && python3 docker/make-db.py "$WAFL_OUT" docker/wafl.duckdb` (views over the Parquet; re-run only when a new table appears, new games are picked up by the globs).
2. Download the plugin zip from the [plugin releases](https://github.com/motherduckdb/grafana-duckdb-datasource/releases) and unzip it into `docker/plugins/motherduck-duckdb-datasource/`.
3. `WAFL_OUT=/abs/path/to/out docker compose -f docker/docker-compose.yml up -d`, open http://localhost:3000.
4. Add a *DuckDB* data source with Path `/data/wafl.duckdb`.

Example panel queries (table panel or time series with `t_s` as X):

```sql
SELECT game_id, t_s / 60.0 AS minute, addr32_mb FROM mem_by_game WHERE NOT excluded ORDER BY 1, 2;
SELECT game_id, t_game_s / 60.0 AS minute, heap_mb FROM sim_speed ORDER BY 1, 2;
SELECT game_id, categorie, p_t, nous, ennemis_reels FROM audit_force ORDER BY 1, 3;
```
