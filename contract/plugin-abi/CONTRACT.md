# Plugin contract, ABI 1.0

Normative description of what a `wafl-reporting` WASM plugin must implement. Machine-readable parts: `1/*.schema.json` (JSON Schema 2020-12) and `errors.json`. Check a plugin with `wafl-reporting plugin-check <plugin.wasm> [--vectors DIR]`.

Key words MUST / SHOULD as in RFC 2119.

## 1. Public and internal ports

| Port | Status |
|---|---|
| `Middleware` | **Public**: plugins implement it (documents in, documents out). |
| `LogParser` | Internal (`wafl_parsers.wasm`, version-locked to the host). |
| `GameSource`, `SeriesStore`, `HostProbe`, `ConfigProvider` | Internal (I/O, storage, configuration). A plugin cannot reach them; its only effect is the documents it returns. |

A plugin cannot add a port. Whatever must reach storage goes through a document the host parsers already know (e.g. `audit-<id>.xml`).

## 2. Module

- Target `wasm32-unknown-unknown`, **no imports** (no clock, FS, network, WASI): pure and deterministic.
- Exports: `memory`, `alloc(len: u32) -> u32`, `meta() -> u64`, `run(ptr: u32, len: u32) -> u64`. A `u64` result is `ptr << 32 | len` of a UTF-8 JSON string. A fresh instance serves each call, nothing is freed.
- The file is `<name>.wasm` where `name` is the one in `meta()`. Its error registry is `<name>.errors.json` next to it.

## 3. `meta()` (`1/meta.schema.json`)

```json
{"abi":"1.0","vendor":"wafl","name":"audit","version":"0.1.0",
 "needs":["game_{id}.log","bridge.log"],"provides":["audit-{id}.xml"]}
```

- `abi`: `MAJOR.MINOR` of this contract. `vendor`: `[a-z0-9-]+`; the plugin id is `vendor.name` and must be unique among enabled plugins.
- `needs`, `provides`: flat file names (`[A-Za-z0-9._-]`, no `/`, no `..`); the only placeholder is `{id}` (game id).
- `provides` is enforced: an output file not listed is rejected (error 102).

## 4. `run` (`1/input.schema.json`, `1/output.schema.json`)

Input: `{"game_id","now","host":{"os"},"files":{name:text}}`.
- `files` holds only the `needs` that exist. If none exists, `run` is not called (plugin skipped).
- `now`: RFC 3339 UTC, `YYYY-MM-DDTHH:MM:SSZ`, supplied by the host at each call. Plugins have no clock: everything environmental comes through host-supplied input fields; new ones are optional MINOR additions. `host` is optional.
- Unknown input fields MUST be ignored; the host ignores unknown output fields except as the schema says.

Output: `{"files":{name:text}}` (documents to add or replace; a returned document wins over the source one) or `{"error":{"code":n}}`.

Plugins run in the order of `--plugins` / `WAFL_ENABLE_PLUGINS`; a plugin sees an earlier plugin's output only if it lists it in `needs`.

## 5. Errors: code only

A plugin reports a failure with a numeric code and nothing else: no message, no log, no stack trace. Plugin-supplied text never reaches the host log.

- `1`-`99`: reserved, usable by plugins (`errors.json`).
- `100`-`999`: host-owned (trap, invalid output, undeclared output, limit exceeded, incompatible abi). A plugin returning one is an invalid output (101).
- `1000`+: plugin-specific. The author MUST document every code in `<name>.errors.json` (`1/error-registry.schema.json`): `{"1203":{"id":"missing_bridge_log","summary":"...","hint":"..."}}`. Codes are scoped to the plugin id, so two vendors may use the same number.
- The host prints `plugin <vendor.name>: error <code> (<id>)`, or `unregistered error code <n>`. Any error fails the game's ingest: nothing is journaled, no partial output is kept.
- The runtime's own message for a trap is printed only with `WAFL_PLUGIN_DEBUG=1`, in the host's words.

## 6. Limits (`config.toml`)

Per plugin, `[plugin.<vendor>.<name>]` (defaults shown):

```toml
max_input_mb  = 256
max_memory_mb = 1024
timeout_s     = 60
```

Global, `[plugin_global]`: `max_memory_mb = 2048`. Every enabled plugin must fit in it together: the sum of the enabled plugins' `max_memory_mb` is checked at startup, and each call reserves its share of the budget at run time (a call that does not fit fails with 103). Exceeding a limit is error 103.

## 7. Versioning

Contract semver. The host accepts the same MAJOR and a plugin MINOR no greater than its own, and refuses otherwise at startup (error 104). MINOR = additive, optional fields only. MAJOR = anything else. Schemas of a released MINOR do not change; see `CHANGELOG.md`.

## 8. Conformance

`plugin-check` verifies: no imports; required exports; `meta()` schema, abi, file name; registry validity (codes >= 1000, unique ids); `run` on a minimal input gives a schema-valid output whose files are in `provides` and whose error code is reserved or registered; determinism for a fixed input; unknown input fields ignored; then the plugin's own vectors: `<dir>/<case>/input.json` and optional `expected.json` (the full expected output). The same function is exported as `wafl_adapters::check_plugin` for use in a plugin repository's tests.
