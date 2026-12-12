use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use wafl_core::{Files, Middleware};
use wasmtime::{Engine, Instance, Module, Store};

/// WASM plugin, ABI v1 (same memory convention as the parsers module):
/// - `alloc(len) -> ptr`
/// - `meta() -> (ptr << 32 | len)`: JSON `{"name": "...", "version": "...", "needs": ["game_{id}.log", ...]}`
/// - `run(ptr, len) -> (ptr << 32 | len)`: input JSON `{"game_id": "...", "files": {name: text}}` (only the
///   files listed in `needs` that exist), output JSON `{"files": {name: text}}` (documents to add or replace)
///   or `{"error": "..."}`. A fresh instance serves every call, so nothing is freed.
pub struct WasmPlugin {
    engine: Engine,
    module: Module,
    name: String,
    needs: Vec<String>,
}

#[derive(Deserialize)]
struct Meta {
    name: String,
    #[serde(default)]
    needs: Vec<String>,
}

#[derive(Deserialize)]
struct Out {
    #[serde(default)]
    files: BTreeMap<String, String>,
    error: Option<String>,
}

fn call(engine: &Engine, module: &Module, func: &str, input: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut store = Store::new(engine, ());
    let inst = Instance::new(&mut store, module, &[])?;
    let mem = inst
        .get_memory(&mut store, "memory")
        .context("no memory export")?;
    let r = match input {
        None => inst
            .get_typed_func::<(), u64>(&mut store, func)?
            .call(&mut store, ())?,
        Some(b) => {
            let len = u32::try_from(b.len()).context("input over 4 GiB")?;
            let ptr = inst
                .get_typed_func::<u32, u32>(&mut store, "alloc")?
                .call(&mut store, len)?;
            mem.write(&mut store, ptr as usize, b)?;
            inst.get_typed_func::<(u32, u32), u64>(&mut store, func)?
                .call(&mut store, (ptr, len))?
        }
    };
    let mut buf = vec![0; (r & 0xffff_ffff) as usize];
    mem.read(&store, (r >> 32) as usize, &mut buf)?;
    Ok(buf)
}

impl WasmPlugin {
    pub fn load(path: &Path) -> Result<Self> {
        let engine = Engine::default();
        let module = Module::from_file(&engine, path)
            .with_context(|| format!("cannot load plugin {}", path.display()))?;
        let m: Meta = serde_json::from_slice(&call(&engine, &module, "meta", None)?)
            .with_context(|| format!("bad meta() in {}", path.display()))?;
        Ok(Self {
            engine,
            module,
            name: m.name,
            needs: m.needs,
        })
    }
}

impl Middleware for WasmPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn needs(&self) -> Vec<String> {
        self.needs.clone()
    }

    fn process(&self, game_id: &str, files: &mut Files) -> Result<()> {
        let wanted: BTreeMap<&String, &String> = self
            .needs
            .iter()
            .map(|n| n.replace("{id}", game_id))
            .filter_map(|n| files.get_key_value(&n).map(|(k, v)| (k, v)))
            .collect();
        let input =
            serde_json::to_vec(&serde_json::json!({ "game_id": game_id, "files": wanted }))?;
        let out: Out =
            serde_json::from_slice(&call(&self.engine, &self.module, "run", Some(&input))?)?;
        if let Some(e) = out.error {
            anyhow::bail!(e);
        }
        files.extend(out.files);
        Ok(())
    }
}

/// `<dir>/<name>.wasm` for each enabled name; a missing file is an error at startup, not at the first game.
pub fn load_plugins(dir: &Path, names: &[String]) -> Result<Vec<Box<dyn Middleware>>> {
    names
        .iter()
        .map(|n| {
            anyhow::ensure!(
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "bad plugin name {n:?}"
            );
            let p = dir.join(format!("{n}.wasm"));
            anyhow::ensure!(
                p.is_file(),
                "plugin {n} enabled but {} not found",
                p.display()
            );
            Ok(Box::new(WasmPlugin::load(&p)?) as Box<dyn Middleware>)
        })
        .collect()
}
