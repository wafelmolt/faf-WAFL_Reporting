# Changelog

## [Unreleased]
- Versioned plugin contract ABI 1.0 (`contract/plugin-abi/`): JSON Schemas, `vendor`/`provides`/`abi` in `meta`, host-supplied `now`, error codes with a per-plugin registry, per-plugin and global limits, `plugin-check` conformance command. Breaking for plugins of #19 (`meta` fields, registry).
- WASM plugin middlewares (`--plugins`, `WAFL_ENABLE_PLUGINS`), `Middleware` port, example plugin, `bridge_log` input.
- Audit XML ingested as one Parquet table per element (`audit_*`), parsed in the WASM module (`roxmltree`).
- Hexagonal Rust workspace (`wafl-core`, `wafl-parsers`, `wafl-adapters`, `wafl-reporting`).
- WASM parsers module: `fa-mem.log`, game log speed/heap lines, `Invalid args to yield` per game minute.
- Parquet store, user-space TOML config, host probe (`hw.json`).
