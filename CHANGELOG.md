# Changelog

## [Unreleased]
- WASM plugin middlewares (`--plugins`, `WAFL_ENABLE_PLUGINS`), `Middleware` port, example plugin, `bridge_log` input.
- Audit XML ingested as one Parquet table per element (`audit_*`), parsed in the WASM module (`roxmltree`).
- Hexagonal Rust workspace (`wafl-core`, `wafl-parsers`, `wafl-adapters`, `wafl-reporting`).
- WASM parsers module: `fa-mem.log`, game log speed/heap lines, `Invalid args to yield` per game minute.
- Parquet store, user-space TOML config, host probe (`hw.json`).
