# faf-WAFL_Reporting

Cold-analysis reporting for [WAFL] FAF mod test games: ingests game logs into Parquet so they can be queried (DuckDB) and charted, instead of regenerating stats by hand after each game.

## Architecture (hexagonal)

| Crate | Role |
|---|---|
| `wafl-core` | Domain model, ports (`LogParser`, `GameSource`, `SeriesStore`, `HostProbe`) and use cases (`ingest_game`). No I/O. |
| `wafl-parsers` | Pure log parsers. Built natively for tests and as a **WASM module** (`wasm32-unknown-unknown`) loaded by the host. |
| `wafl-adapters` | Port implementations: wasmtime parser host, filesystem source, Parquet store (zstd), TOML user config, sysinfo host probe. |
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
wafl-reporting config-path
```

User config (created on first run): `~/.config/wafl-reporting/config.toml` on Linux, `%APPDATA%\wafl-reporting\config\config.toml` on Windows.

```toml
input_dir  = "/home/me/wafl-reporting/games"   # <id>/game_<id>.log, fa-mem.log, hw.json, meta.json
output_dir = "/home/me/wafl-reporting/out"
```

`hw.override.json` next to `config.toml` (optional, per machine) overrides probed values, e.g. `{"ram_speed_mhz": 6000}`; RAM speed is read automatically on Windows (CIM) and on Linux only with root (`dmidecode`).

`meta.json` (optional): `{"player": "...", "exclude_reason": "..."}`.

## Parquet layout

`games/<id>.parquet`, `hosts/<host_pc>.parquet`, and `mem_samples|sim_speed|log_events/game_id=<id>/data.parquet`.

```sql
SELECT game_id, max(addr32_mb) FROM read_parquet('out/mem_samples/*/*.parquet', hive_partitioning=true) GROUP BY 1;
```

## Status

Step 1: `fa-mem.log`, `Session time / Game time` lines, `Invalid args to yield` counts, host probe. Next: LLM Commander audit XML (XSD), base-52 `WAFLLLM` lines, units per army, dashboards (Docker + bind-mounted Parquet).

License: MIT.
