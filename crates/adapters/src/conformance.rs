//! Conformance checks of a plugin against `contract/plugin-abi/CONTRACT.md`; run by `wafl-reporting plugin-check`
//! and callable from a plugin repository's own tests.
use crate::plugin::*;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::Path;
use wasmtime::Module;

pub struct Check {
    pub name: &'static str,
    /// `None` = passed.
    pub error: Option<String>,
}

fn ensure(c: bool, m: impl FnOnce() -> String) -> Result<()> {
    if c { Ok(()) } else { anyhow::bail!(m()) }
}

const NOW: &str = "2026-01-01T00:00:00Z";

pub fn check_plugin(path: &Path, vectors: Option<&Path>) -> Result<Vec<Check>> {
    let mut out = Vec::new();
    let mut add = |name, r: Result<()>| {
        out.push(Check {
            name,
            error: r.err().map(|e| format!("{e:#}")),
        })
    };
    let lim = Limits::default();
    let engine = engine()?;
    let module = Module::from_file(&engine, path).context("not a loadable wasm module")?;

    add(
        "no imports",
        ensure(module.imports().len() == 0, || "module has imports".into()),
    );
    let exports: Vec<&str> = module.exports().map(|e| e.name()).collect();
    add(
        "exports memory, alloc, meta, run",
        ["memory", "alloc", "meta", "run"]
            .iter()
            .try_for_each(|n| ensure(exports.contains(n), || format!("missing export {n}"))),
    );
    let run = |input: &Value| -> Result<Vec<u8>, u32> {
        call(
            &engine,
            &module,
            "run",
            Some(&serde_json::to_vec(input).unwrap()),
            &lim,
        )
        .map_err(|e| e.0)
    };
    let meta = call(&engine, &module, "meta", None, &lim)
        .map_err(|e| anyhow::anyhow!("meta() failed (host error {})", e.0))
        .and_then(|b| parse_meta(&b));
    let meta = match meta {
        Ok(m) => {
            add("meta() matches meta.schema.json", Ok(()));
            m
        }
        Err(e) => {
            add("meta() matches meta.schema.json", Err(e));
            return Ok(out);
        }
    };
    add(
        "abi supported",
        ensure(abi_supported(meta.abi), || {
            format!(
                "abi {}.{} not supported (host {ABI_MAJOR}.{ABI_MINOR})",
                meta.abi.0, meta.abi.1
            )
        }),
    );
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    add(
        "file name equals meta name",
        ensure(stem == meta.name, || {
            format!("{stem}.wasm declares name {}", meta.name)
        }),
    );

    let mut own_codes = Vec::new();
    let rp = path.with_extension("errors.json");
    add(
        "error registry valid (codes >= 1000)",
        (|| {
            let t = std::fs::read_to_string(&rp)
                .with_context(|| format!("registry {} not found", rp.display()))?;
            let v: Value = serde_json::from_str(&t)?;
            if let Err(e) = validator(REGISTRY_SCHEMA).validate(&v) {
                anyhow::bail!("{e}");
            }
            let reg = parse_registry(&t)?;
            anyhow::ensure!(reg.keys().all(|c| *c >= 1000), "plugin codes start at 1000");
            let ids: std::collections::BTreeSet<_> = reg.values().collect();
            anyhow::ensure!(ids.len() == reg.len(), "duplicate id in registry");
            own_codes = reg.into_keys().collect();
            Ok(())
        })(),
    );
    let allowed = |c: u64| (1..100).contains(&c) || own_codes.iter().any(|o| u64::from(*o) == c);
    let provides = |id: &str| -> Vec<String> {
        meta.provides
            .iter()
            .map(|n| n.replace("{id}", id))
            .collect()
    };
    let out_ok = |raw: &[u8], id: &str| -> Result<Value> {
        let v: Value = serde_json::from_slice(raw).context("output is not JSON")?;
        if let Err(e) = validator(OUTPUT_SCHEMA).validate(&v) {
            anyhow::bail!("output does not match output.schema.json: {e}");
        }
        if let Some(c) = v["error"]["code"].as_u64() {
            anyhow::ensure!(
                allowed(c),
                "error code {c} is neither reserved (1-99) nor in the registry"
            );
        }
        if let Some(f) = v["files"].as_object() {
            let p = provides(id);
            f.keys()
                .try_for_each(|k| ensure(p.contains(k), || format!("file {k} not in provides")))?;
        }
        Ok(v)
    };
    let base_files: serde_json::Map<String, Value> = meta
        .needs
        .iter()
        .map(|n| (n.replace("{id}", "1"), json!("")))
        .collect();
    let base = json!({ "game_id": "1", "now": NOW, "files": base_files });
    let mut first = None;
    add(
        "run on minimal input: valid output or registered error",
        (|| {
            let raw = run(&base).map_err(|c| anyhow::anyhow!("host error {c}"))?;
            out_ok(&raw, "1")?;
            first = Some(raw);
            Ok(())
        })(),
    );
    add(
        "deterministic for a fixed input (incl. now)",
        (|| {
            let a = first.clone().context("no first run")?;
            let b = run(&base).map_err(|c| anyhow::anyhow!("host error {c}"))?;
            anyhow::ensure!(a == b, "two fresh instances gave different outputs");
            Ok(())
        })(),
    );
    add(
        "unknown input fields are ignored",
        (|| {
            let mut v = base.clone();
            v["x_future_field"] = json!({ "a": 1 });
            let a = first.clone().context("no first run")?;
            let b = run(&v).map_err(|c| anyhow::anyhow!("host error {c}"))?;
            anyhow::ensure!(a == b, "output changed when an unknown field was added");
            Ok(())
        })(),
    );

    if let Some(dir) = vectors {
        let mut cases: Vec<_> = std::fs::read_dir(dir)
            .with_context(|| format!("vectors {}", dir.display()))?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("input.json").is_file())
            .collect();
        cases.sort_by_key(|e| e.file_name());
        for c in cases {
            let r = (|| -> Result<()> {
                let mut input: Value =
                    serde_json::from_slice(&std::fs::read(c.path().join("input.json"))?)?;
                input["now"] = input.get("now").cloned().unwrap_or(json!(NOW));
                if let Err(e) = validator(INPUT_SCHEMA).validate(&input) {
                    anyhow::bail!("input.json does not match input.schema.json: {e}");
                }
                let id = input["game_id"].as_str().unwrap_or("1").to_string();
                let raw = run(&input).map_err(|c| anyhow::anyhow!("host error {c}"))?;
                let got = out_ok(&raw, &id)?;
                if let Ok(t) = std::fs::read(c.path().join("expected.json")) {
                    let want: Value = serde_json::from_slice(&t)?;
                    anyhow::ensure!(got == want, "output differs from expected.json");
                }
                Ok(())
            })();
            out.push(Check {
                name: "vector",
                error: r
                    .err()
                    .map(|e| format!("{}: {e:#}", c.file_name().to_string_lossy())),
            });
        }
    }
    Ok(out)
}
