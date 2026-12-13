# Changelog

## [Unreleased]
- Table/view `log_lines` (source, line, game_s, level, repeat, text): the whole game log for text search, consecutive near-identical lines folded (`repeat`), text cut at 500 chars, 150000 rows per game at most. New parser kind `LogLines` (5); a module built before it yields no table. Always filter by `game_id` and `LIMIT`. Bridge log not ingested yet (the file holds many games; per-game cut pending). Re-ingest games to fill it.
- `llmc_log` gains `line` (log line number) and `raw` (the whole `[WAFL LLM]` line, untruncated), and the audit dashboard a filterable table of raw lines (variables `llmc_kind`, `llmc_text`), so diagnosis no longer needs the game log sent by hand. Re-ingest games to fill the columns.
- `games.log_bytes` (size of `game_<id>.log`) and a perf dashboard panel with a 20 MB warning threshold (a Lua error flood gave a 127 MB log instead of ~5 MB); the log is now read once per game. Re-ingest games to fill the column.
- Table/view `lua_errors` (game minute, level, normalised signature, count): the `warning:`/`error:` headlines of the game log, numbers and addresses normalised, stack frames and `Invalid args to yield` left out, at most 200 signatures per game (rest `(other)`). New parser kind `LuaErrors` (4); a module built before it yields no table. Perf dashboard: table, per-minute trend and per-game bar.
- Audit dashboard: 5 panels over `llmc_log` (POI markers per army over time, markers received, per-game POI/ACU-label summary, ACU label models, probes without a label).
- Table/view `llmc_log`: the `[WAFL LLM]` lines of the game log (POI marker counts per army and visible markers, ACU label ids/models/probes/drawing, imposed phases; unknown lines as kind `other`). New parser kind `LlmcLog` (3) in the parsers module; a module built before it yields no table. Re-ingest games (delete `games/<id>.parquet`) to fill it.
- `mcp-grafana`: drop `--disable-write` so `grafana_api_request` can `POST /api/ds/query` (run dashboard SQL); the service account stays Viewer.
- Dashboard `docker/dashboards/perf.json` (sim speed and Lua heap per game) and view `sim_speed_minute` (speed and Lua heap per game minute): per-game summary (average/worst speed, minutes below 0.8x and 0.5x, Lua heap growth, `Invalid args to yield`), speed and heap curves, real time per speed band, slowest minutes, log events, cohort comparison.
- Dashboard `docker/dashboards/audit.json` (LLM Commander audit per game): LLM calls and bridge summary, findings by severity/code/detail, LLM calls by type, levers applied vs refused (and refusal reasons), decisions, ACU losses, order gaps, orders, own vs real enemy units per minute. Typed empty placeholder views for the audit tables it reads (`audit_llm`, `_pont`, `_performance`, `_constat`, `_appel`, `_levier`, `_decision`, `_mort`, `_creux`, `_ordre`, `_force`).
- `meta.json` generated at ingestion into `meta_dir` (default `<output_dir>/meta`, `<id>.json`): `group_label` inferred from the LLMC version in the game log, `player` from config; existing files are never overwritten. Also read in the raw-folder layout (`watch`), which had no meta at all.
- Fix `mem_trend_fit_by_group`: `ln()` of loading-phase game minutes (<= 0) raised "cannot take logarithm of a negative number" (the FILTER clause does not prevent evaluation).
- CI also builds and publishes the `db-init` image (GHCR, same tags as the ingester) and the compose file pulls it, so view changes no longer need a local build. The GHCR package must be made public like the ingester one.
- View `mem_report_by_game` + dashboard table: per-game linear slope, last-10-min slope, log fit R² and projections at 45/90/120 min, minutes to 3800 MB (port of `memlog_regression.py` / `wafl_regression.py` tables, on game minutes).
- `triage` subcommand and `wafl-triage` crate: port of `wafl_tri.py` + `wafl_decode.py` (base 52, LZ, state packets). Byte-identical to the Python reports on 10 real games (header line aside).
- `group_label` in `meta.json` and `games`; view `mem_trend_fit_by_group` (log fit, linear slope from minute 10, max per cohort) and dashboard table.
- Port of `wafl_regression.py` grouping (fits per cohort) into DuckDB views.
- Memory trend: views `mem_game_time` (samples on game time), `mem_trend_fit` / `mem_trend_fit_by_game` (log model, R², minutes to the 3800 MB ceiling) and `mem_trend_curve`; two dashboard panels.
- Fix: game log heap `Heap: 1.125G` was parsed as 0 (only the `M` suffix was handled); `K`/`M`/`G` now supported. Re-ingest games to refresh `sim_speed`.
- Versioned plugin contract ABI 1.0 (`contract/plugin-abi/`): JSON Schemas, `vendor`/`provides`/`abi` in `meta`, host-supplied `now`, error codes with a per-plugin registry, per-plugin and global limits, `plugin-check` conformance command. Breaking for plugins of #19 (`meta` fields, registry).
- WASM plugin middlewares (`--plugins`, `WAFL_ENABLE_PLUGINS`), `Middleware` port, example plugin, `bridge_log` input.
- Audit XML ingested as one Parquet table per element (`audit_*`), parsed in the WASM module (`roxmltree`).
- Hexagonal Rust workspace (`wafl-core`, `wafl-parsers`, `wafl-adapters`, `wafl-reporting`).
- WASM parsers module: `fa-mem.log`, game log speed/heap lines, `Invalid args to yield` per game minute.
- Parquet store, user-space TOML config, host probe (`hw.json`).
