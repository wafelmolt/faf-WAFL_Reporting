# faf-WAFL_Reporting

Cold-analysis reporting for [WAFL] FAF mod test games: ingests game logs into Parquet so they can be queried (DuckDB) and charted, instead of regenerating stats by hand after each game.

## Architecture (hexagonal)

| Crate | Role |
|---|---|
| `wafl-core` | Domain model, ports (`LogParser`, `GameSource`, `SeriesStore`, `HostProbe`) and use cases (`ingest_game`). No I/O. |
| `wafl-parsers` | Pure log parsers. Built natively for tests and as a **WASM module** (`wasm32-unknown-unknown`) loaded by the host. |
| `wafl-adapters` | Port implementations: wasmtime parser host, filesystem source, Parquet store (zstd), TOML user config, sysinfo host probe. |
| `wafl-triage` | Pure end-of-game triage (game log lines -> Markdown per project thread) and the `WAFLLLM` base-52 / state-packet decoder. |
| `wafl-reporting` | Single CLI binary wiring the adapters. |

## Build

```sh
cargo build --release
cargo build --release -p wafl-parsers --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/wafl_parsers.wasm target/release/
```

`wafl_parsers.wasm` is looked up next to the executable unless `parsers_wasm` is set in the config.

## Usage

```sh
wafl-reporting probe-host [GAME_ID|latest]   # hw.json (OS, CPU, cores, RAM, GPU) in the game folder, or printed
wafl-reporting ingest [GAME_ID|latest ...]   # no id = every game folder; latest = highest game id
wafl-reporting triage GAME_ID|game.log[.gz] [-o report.md]   # per-thread Markdown triage (port of wafl_tri.py); id = <input_dir>/<id>/game_<id>.log, report tri_game_<id>.md next to it
wafl-reporting config-path
```

User config (created on first run): `~/.config/wafl-reporting/config.toml` on Linux, `%APPDATA%\wafl-reporting\config\config.toml` on Windows.

```toml
input_dir  = "/home/me/wafl-reporting/games"   # <id>/game_<id>.log, fa-mem.log, hw.json, meta.json
output_dir = "/home/me/wafl-reporting/out"
```

`hw.override.json` next to `config.toml` (optional, per machine) overrides probed values, e.g. `{"ram_speed_mhz": 6000}`; RAM speed is read automatically on Windows (CIM) and on Linux only with root (`dmidecode`).

`meta.json` (optional): `{"player": "...", "exclude_reason": "...", "group_label": "LLMC 0.3"}` (`group_label` = cohort used by the per-group memory trend).

Generated meta: a game without meta gets `<meta_dir>/<id>.json` (`meta_dir` / `WAFL_META_DIR`, default `<output_dir>/meta`, must be writable; input folders stay read-only). `group_label` is inferred from the LLM Commander uid in the game log's mod list (`cv0-X-Y` → `LLMC 0.X`, `cvN` → `LLMC <= v14`, mod absent → `without LLMC`), `player` is read from the game log (`LOBBY: starting with local uid of <uid> [<nick>]`, so each player's own log names that player), with `player` / `WAFL_PLAYER` only as fallback when the log has no such line, `exclude_reason` is never generated. An existing file (`<id>/meta.json` in the folder layout first, then `<meta_dir>/<id>.json`) is never overwritten; one without `group_label` only gets the inferred label for that ingestion. Cohorts such as `config tests` stay manual: edit the generated file and re-ingest.

## Parquet layout

`games/<id>.parquet`, `hosts/<host_pc>.parquet`, and `mem_samples|sim_speed|log_events|audit_<element>/game_id=<id>/data.parquet`.

Whole game log and per-game bridge journal `bridge_<id>.log` (text search, filter by `game_id`, use `LIMIT`): table `log_lines` (`source`, `line`, `game_s`, `level`, `repeat`, `text`).

Game log LLM lines: table `llmc_log` (`game_s`, `t_s`, `kind`, `army`, `value`, `previous`, `text`, `detail`, `line`, `raw` = the untruncated log line), kinds `poi_markers_change`, `poi_markers_received`, `poi_visible`, `acu_label_army`, `acu_label_model`, `acu_label_drawn`, `acu_label_probe_missing`, `acu_label_visible`, `acu_label_active`, `phase_imposed`, `other`.

Lua warnings/errors: table `lua_errors` (`game_minute`, `level`, `signature`, `count`), signature = the headline with digit runs replaced by `N` and hex addresses by `H`, cut at 160 characters; at most 200 signatures per game, the rest as `(other)`.

Audit (`audit-<id>.xml`, schema `urn:wafl:llmcommander:audit:1`, `schemaVersion` 1.x, XSD in faf-WAFL_LLMCommander `tools/audit-1.1.xsd`): one table per element (`audit_armee`, `audit_echantillon`, `audit_pont`, `audit_llm`, `audit_appel`, `audit_cout_appel` (one row per LLM call: army, model, type, game second, tokens, cost), `audit_levier`, `audit_ordre`, `audit_creux`, `audit_menace`, `audit_decision`, `audit_force` = units per category and army side, `audit_constat`, `audit_mort`, `audit_acu`, `audit_amelioration`, `audit_vu`, and for retreats `audit_repli` = one row per `[repli]`/`[groupe]` bridge line with `seq` (journal order, no tick), `audit_repli_bilan`, `audit_repli_sim`). Columns are the element attributes in snake_case, types inferred (bool/int/float/text); the parent element's attributes are added as `p_<attr>` (e.g. `audit_force.p_t`, `p_ia`). Query with `union_by_name=true`. The XSD itself is not validated at ingest, only the root and `schemaVersion`.

Strategic score (`llm_strategic_score`, v1): per LLM army and game, `score` = 100 × (0.35 accepted levers + 0.30 retreats accepted by the sim and followed by fewer own losses + 0.20 ACU survival (`min(1, death time / game duration)`, 1 if alive) + 0.15 loss exchange after orders (`Σ enemy / (Σ enemy + Σ own)`, 0.5 = neutral)). Each component is shrunk toward the pool mean with weight 10 (`(n·c + 10·μ)/(n + 10)`; 0.5 for the exchange), so small samples do not decide. `cout_par_point` = API cost / score (NULL before `audit_cout_appel` existed). Deterministic, no noise. Limits: few games per model, positions/teams/opponents uncontrolled, an accepted lever is not proof of a useful one; never rank below 3 games per model.
Audit (`audit-<id>.xml`, schema `urn:wafl:llmcommander:audit:1`, `schemaVersion` 1.x, XSD in faf-WAFL_LLMCommander `tools/audit-1.1.xsd`): one table per element (`audit_armee`, `audit_echantillon`, `audit_pont`, `audit_llm`, `audit_appel`, `audit_levier`, `audit_ordre`, `audit_creux`, `audit_menace`, `audit_decision`, `audit_force` = units per category and army side, `audit_constat`, `audit_mort`, `audit_acu`, `audit_amelioration`, `audit_vu`, `audit_trace` = last 60 s of each dead ACU). Columns are the element attributes in snake_case, types inferred (bool/int/float/text); the parent element's attributes are added as `p_<attr>` (e.g. `audit_force.p_t`, `p_ia`). Query with `union_by_name=true`. The XSD itself is not validated at ingest, only the root and `schemaVersion`.

```sql
SELECT game_id, max(addr32_mb) FROM read_parquet('out/mem_samples/*/*.parquet', hive_partitioning=true) GROUP BY 1;
```

## Status

Done: `fa-mem.log`, `Session time / Game time` lines, `Invalid args to yield` counts, host probe, LLM Commander audit XML. Base-52 `WAFLLLM` lines are already decoded by the audit generator, so they are not re-decoded. Next: dashboards (Docker + bind-mounted Parquet).

License: MIT.

## Watch mode

`wafl-reporting watch` ingests, every `interval_s`, each game of `game_log_dir` (`game_<id>.log`; optional `memlog_dir` with `fa-mem-<id>.log`, `audit_dir` with `audit-<id>.xml`, `hw_json`) that has no `games/<id>.parquet` yet (written last: it is the journal) and is idle for `settle_s` seconds (default 120). Config keys can be overridden by `WAFL_*` environment variables (see `config.rs`). A `wafl_parsers.wasm` in `plugins_dir` overrides the default parsers. The Docker image and compose service are in `docker/`.

**Archive.** `watch` also keeps a gzip copy of each game's raw documents (`game_<id>.log`, `fa-mem-<id>.log`, `audit-<id>.xml`, `bridge_<id>.log`, `hw.json`, and the slice of the general `bridge.log` that covers the game, stored as `bridge-slice.log`) in `<output_dir>/archive/<id>/<file>.gz`, written before `games/<id>.parquet` and never overwritten. When the original is gone (FAF purges its logs), the archive is read instead and the game is still listed: **to re-ingest a game (new parser, new table), delete its `games/<id>.parquet`**, `watch` rebuilds it from the archive. `hw.json` is read from the archive first (it describes the machine the game was played on). `archive_keep` / `WAFL_ARCHIVE_KEEP` = number of most recent games whose archive is kept, 0 (default) = keep all; a gzip copy is roughly a tenth of the log (logs are 0.3 to 127 MB). Games ingested before the archive existed have none: archive them while their logs still exist (delete their parquet once, with the logs mounted).

## Plugins (WASM middlewares)

`ingest` and `watch` accept `--plugins a,b` (or `plugins = [...]` in the config, `WAFL_ENABLE_PLUGINS=a,b`): each name is loaded from `<plugins_dir>/<name>.wasm` (default `plugins/` next to `config.toml`, `WAFL_PLUGINS_DIR`); a missing file is an error at startup. A plugin runs between reading a game's raw files and parsing them: it reads the files it declares in `needs` (`{id}` = game id; `bridge.log` comes from `bridge_log` / `WAFL_BRIDGE_LOG`) and returns documents to add or replace, e.g. `audit-<id>.xml`, which then goes through the normal parsers (a document from a plugin wins over the one in the input folder). Plugins are built and published by their own repository; the integrator downloads the `.wasm` and drops it in the plugins folder, nothing is fetched automatically.

The versioned contract (ABI 1.0, JSON Schemas, error codes and registry, limits) is in [`contract/plugin-abi/CONTRACT.md`](contract/plugin-abi/CONTRACT.md); `crates/plugin-example` is a minimal plugin. Check a plugin with `wafl-reporting plugin-check <plugin.wasm> [--vectors DIR]`.

Limits are set in `config.toml`: `[plugin.<vendor>.<name>]` (`max_input_mb`, `max_memory_mb`, `timeout_s`) and `[plugin_global]` (`max_memory_mb`, shared by all plugins).

## Scripts

`scripts/fa-mem.sh` (Linux, gawk): once a minute memory sampling of `ForgedAlliance.exe`, one log per game session, `~/fa-mem/fa-mem-<game id>.log` (`FA_MEM_DIR` to change), so `fa-mem.log` can be matched to a game. Supersedes `tools/memory/fa-mem.sh` of faf-WAFL_Perf.
`wafl-reporting fa-mem [--dir DIR]` does the same on **Linux and Windows** (no gawk, no PowerShell, same binary as the release zip): once a minute, resident memory and 32-bit address space of `ForgedAlliance.exe`, one `DIR/fa-mem-<game id>.log` per game (default `~/fa-mem`, `%USERPROFILE%\fa-mem` on Windows), same line format (`HH:MM:SS rss=368Mo adresses32=1221Mo`, UTC clock). Start it before or during the game (a console window, Ctrl+C at the end). The game id is read from the command line of the game process (`game_<id>.log`, `/gameid`, `/uid`); without it the file is named `fa-mem-<epoch>-<pid>.log`. Address space: on Linux the mappings below 4 GiB except `---p` (as `fa-mem.sh`); on Windows the committed and reserved regions below 4 GiB (`VirtualQueryEx`), so Windows and Linux curves are comparable in slope, not strictly in value.
