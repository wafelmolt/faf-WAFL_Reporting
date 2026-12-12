use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use wafl_core::{Files, Middleware};
use wasmtime::{
    Config as WtConfig, Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder,
};

/// Plugin contract implemented here: `contract/plugin-abi/CONTRACT.md` (ABI 1.0).
pub const ABI_MAJOR: u32 = 1;
pub const ABI_MINOR: u32 = 0;

/// Same major, and a minor the host knows.
#[allow(clippy::absurd_extreme_comparisons)]
pub(crate) fn abi_supported(abi: (u32, u32)) -> bool {
    abi.0 == ABI_MAJOR && abi.1 <= ABI_MINOR
}

pub(crate) const META_SCHEMA: &str =
    include_str!("../../../contract/plugin-abi/1/meta.schema.json");
pub(crate) const INPUT_SCHEMA: &str =
    include_str!("../../../contract/plugin-abi/1/input.schema.json");
pub(crate) const OUTPUT_SCHEMA: &str =
    include_str!("../../../contract/plugin-abi/1/output.schema.json");
pub(crate) const REGISTRY_SCHEMA: &str =
    include_str!("../../../contract/plugin-abi/1/error-registry.schema.json");
const RESERVED: &str = include_str!("../../../contract/plugin-abi/errors.json");

/// Per-plugin limits, `[plugin.<vendor>.<name>]` in the config.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default = "d_input")]
    pub max_input_mb: u64,
    #[serde(default = "d_mem")]
    pub max_memory_mb: u64,
    #[serde(default = "d_time")]
    pub timeout_s: u64,
}
fn d_input() -> u64 {
    256
}
fn d_mem() -> u64 {
    1024
}
fn d_time() -> u64 {
    60
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_mb: d_input(),
            max_memory_mb: d_mem(),
            timeout_s: d_time(),
        }
    }
}

/// Global limits, `[plugin_global]`: every concurrent plugin call must fit in this memory budget together.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GlobalLimits {
    #[serde(default = "d_gmem")]
    pub max_memory_mb: u64,
}
fn d_gmem() -> u64 {
    2048
}
impl Default for GlobalLimits {
    fn default() -> Self {
        Self {
            max_memory_mb: d_gmem(),
        }
    }
}

/// `vendor -> name -> limits`.
pub type PluginLimits = BTreeMap<String, BTreeMap<String, Limits>>;

/// code -> id; contract-reserved codes plus the plugin's own (`<name>.errors.json`, codes >= 1000).
pub(crate) type Registry = BTreeMap<u32, String>;

pub(crate) fn parse_registry(text: &str) -> Result<Registry> {
    let m: BTreeMap<String, Value> = serde_json::from_str(text)?;
    m.into_iter()
        .map(|(k, v)| {
            Ok((
                k.parse()?,
                v["id"]
                    .as_str()
                    .context("registry entry without id")?
                    .into(),
            ))
        })
        .collect()
}

fn reserved() -> Registry {
    parse_registry(RESERVED).expect("contract errors.json")
}

fn describe(reg: &Registry, code: u32) -> String {
    match reg.get(&code) {
        Some(id) => format!("error {code} ({id})"),
        None => format!("unregistered error code {code}"),
    }
}

/// Memory shared by every plugin call: a call reserves its `max_memory_mb` first.
#[derive(Clone)]
pub struct Budget {
    total: u64,
    used: Arc<Mutex<u64>>,
}
impl Budget {
    pub fn new(g: GlobalLimits) -> Self {
        Self {
            total: g.max_memory_mb << 20,
            used: Arc::default(),
        }
    }
    fn reserve(&self, n: u64) -> Option<Reservation> {
        let mut u = self.used.lock().ok()?;
        if *u + n > self.total {
            return None;
        }
        *u += n;
        Some(Reservation(self.clone(), n))
    }
}
struct Reservation(Budget, u64);
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut u) = self.0.used.lock() {
            *u -= self.1;
        }
    }
}

pub(crate) fn engine() -> Result<Engine> {
    let mut c = WtConfig::new();
    c.epoch_interruption(true);
    Engine::new(&c)
}

/// Host-side failure of one call; `code` is a host-owned code (100-103).
pub(crate) struct CallErr(pub u32);

/// One call on a fresh instance. The plugin's own words never leave this function.
pub(crate) fn call(
    engine: &Engine,
    module: &Module,
    func: &str,
    input: Option<&[u8]>,
    lim: &Limits,
) -> Result<Vec<u8>, CallErr> {
    let dbg = |e: &dyn std::fmt::Display| {
        if std::env::var_os("WAFL_PLUGIN_DEBUG").is_some() {
            eprintln!("plugin runtime: {e}");
        }
    };
    let trap = |e: anyhow::Error| {
        dbg(&format!("{e:#}"));
        CallErr(100)
    };
    if input.is_some_and(|b| b.len() as u64 > lim.max_input_mb << 20) {
        return Err(CallErr(103));
    }
    let limits: StoreLimits = StoreLimitsBuilder::new()
        .memory_size((lim.max_memory_mb << 20) as usize)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(engine, limits);
    store.limiter(|l| l);
    store.set_epoch_deadline(1);
    let (tx, rx) = mpsc::channel::<()>();
    let (e, secs) = (engine.clone(), lim.timeout_s);
    let timer = std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_secs(secs)) {
            e.increment_epoch();
        }
    });
    let r = (|| -> Result<Vec<u8>> {
        let inst = Instance::new(&mut store, module, &[])?;
        let mem = inst
            .get_memory(&mut store, "memory")
            .context("no memory export")?;
        let r = match input {
            None => inst
                .get_typed_func::<(), u64>(&mut store, func)?
                .call(&mut store, ())?,
            Some(b) => {
                let len = u32::try_from(b.len())?;
                let ptr = inst
                    .get_typed_func::<u32, u32>(&mut store, "alloc")?
                    .call(&mut store, len)?;
                mem.write(&mut store, ptr as usize, b)?;
                inst.get_typed_func::<(u32, u32), u64>(&mut store, func)?
                    .call(&mut store, (ptr, len))?
            }
        };
        let len = (r & 0xffff_ffff) as usize;
        anyhow::ensure!(len <= mem.data_size(&store), "output larger than memory");
        let mut buf = vec![0; len];
        mem.read(&store, (r >> 32) as usize, &mut buf)?;
        Ok(buf)
    })();
    drop(tx);
    let _ = timer.join();
    r.map_err(|e| {
        let limit = e
            .downcast_ref::<wasmtime::Trap>()
            .is_some_and(|t| *t == wasmtime::Trap::Interrupt)
            || format!("{e:#}").contains("memory");
        if limit {
            dbg(&format!("{e:#}"));
            CallErr(103)
        } else {
            trap(e)
        }
    })
}

fn valid_file(n: &str) -> bool {
    let stripped = n.replace("{id}", "");
    !n.is_empty()
        && !n.contains("..")
        && stripped
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub(crate) struct Meta {
    pub abi: (u32, u32),
    pub vendor: String,
    pub name: String,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

pub(crate) fn validator(schema: &str) -> jsonschema::Validator {
    jsonschema::validator_for(&serde_json::from_str::<Value>(schema).expect("embedded schema"))
        .expect("embedded schema")
}

pub(crate) fn parse_meta(bytes: &[u8]) -> Result<Meta> {
    let v: Value = serde_json::from_slice(bytes)?;
    if let Err(e) = validator(META_SCHEMA).validate(&v) {
        anyhow::bail!("meta() does not match meta.schema.json: {e}");
    }
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let abi = s("abi");
    let (ma, mi) = abi.split_once('.').context("abi")?;
    Ok(Meta {
        abi: (ma.parse()?, mi.parse()?),
        vendor: s("vendor"),
        name: s("name"),
        needs: list("needs"),
        provides: list("provides"),
    })
}

/// WASM plugin, contract `contract/plugin-abi/CONTRACT.md` (ABI 1.0).
pub struct WasmPlugin {
    engine: Engine,
    module: Module,
    id: String,
    needs: Vec<String>,
    provides: Vec<String>,
    registry: Registry,
    limits: Limits,
    budget: Budget,
}

impl WasmPlugin {
    pub fn load(path: &Path, limits: Limits, budget: Budget) -> Result<Self> {
        let engine = engine()?;
        let module = Module::from_file(&engine, path)
            .with_context(|| format!("cannot load plugin {}", path.display()))?;
        anyhow::ensure!(
            module.imports().len() == 0,
            "plugin {} has imports; a plugin must be pure",
            path.display()
        );
        let raw = call(&engine, &module, "meta", None, &limits)
            .map_err(|e| anyhow::anyhow!("meta() of {}: host error {}", path.display(), e.0))?;
        let m = parse_meta(&raw).with_context(|| format!("bad meta() in {}", path.display()))?;
        anyhow::ensure!(
            abi_supported(m.abi),
            "plugin {} needs abi {}.{}, host supports {ABI_MAJOR}.{ABI_MINOR} (error 104)",
            path.display(),
            m.abi.0,
            m.abi.1
        );
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        anyhow::ensure!(
            stem == m.name,
            "plugin file {} must be named {}.wasm",
            path.display(),
            m.name
        );
        let mut registry = reserved();
        let rp = path.with_extension("errors.json");
        if let Ok(t) = std::fs::read_to_string(&rp) {
            let own =
                parse_registry(&t).with_context(|| format!("bad registry {}", rp.display()))?;
            anyhow::ensure!(
                own.keys().all(|c| *c >= 1000),
                "registry {}: plugin codes start at 1000",
                rp.display()
            );
            registry.extend(own);
        }
        Ok(Self {
            engine,
            module,
            id: format!("{}.{}", m.vendor, m.name),
            needs: m.needs,
            provides: m.provides,
            registry,
            limits,
            budget,
        })
    }

    fn fail(&self, code: u32) -> anyhow::Error {
        anyhow::anyhow!("{}", describe(&self.registry, code))
    }
}

/// RFC 3339 UTC, whole seconds.
fn now_rfc3339() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = ((s / 86400) as i64, s % 86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

impl Middleware for WasmPlugin {
    fn name(&self) -> &str {
        &self.id
    }

    fn needs(&self) -> Vec<String> {
        self.needs.clone()
    }

    fn process(&self, game_id: &str, files: &mut Files) -> Result<()> {
        let wanted: BTreeMap<&String, &String> = self
            .needs
            .iter()
            .map(|n| n.replace("{id}", game_id))
            .filter_map(|n| files.get_key_value(&n))
            .collect();
        if wanted.is_empty() {
            return Ok(()); // nothing to work on: the plugin is skipped
        }
        let input = serde_json::to_vec(&json!({
            "game_id": game_id,
            "now": now_rfc3339(),
            "host": { "os": std::env::consts::OS },
            "files": wanted,
        }))?;
        let _r = self
            .budget
            .reserve(self.limits.max_memory_mb << 20)
            .ok_or_else(|| self.fail(103))?;
        let raw = call(
            &self.engine,
            &self.module,
            "run",
            Some(&input),
            &self.limits,
        )
        .map_err(|e| self.fail(e.0))?;
        let out: Value = serde_json::from_slice(&raw).map_err(|_| self.fail(101))?;
        if let Some(e) = out.get("error") {
            let code = e["code"].as_u64().and_then(|c| u32::try_from(c).ok());
            return Err(match code {
                Some(c) if !(100..1000).contains(&c) && c > 0 => self.fail(c),
                _ => self.fail(101), // host-owned or missing code
            });
        }
        let outf = out
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| self.fail(101))?;
        let provided: Vec<String> = self
            .provides
            .iter()
            .map(|n| n.replace("{id}", game_id))
            .collect();
        let mut add = Vec::new();
        for (k, v) in outf {
            let text = v.as_str().ok_or_else(|| self.fail(101))?;
            if !valid_file(k) || !provided.contains(k) {
                return Err(self.fail(102));
            }
            add.push((k.clone(), text.to_string()));
        }
        files.extend(add);
        Ok(())
    }
}

/// `<dir>/<name>.wasm` for each enabled name (`vendor.name` limits come from `limits`); a missing file is an
/// error at startup, not at the first game. The sum of the plugins' memory limits must fit the global budget.
pub fn load_plugins(
    dir: &Path,
    names: &[String],
    limits: &PluginLimits,
    global: GlobalLimits,
) -> Result<Vec<Box<dyn Middleware>>> {
    let budget = Budget::new(global);
    let v: Vec<WasmPlugin> = names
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
            // limits are keyed by vendor, which only the plugin's meta() knows: load with defaults first
            let probe = WasmPlugin::load(&p, Limits::default(), budget.clone())?;
            let (vendor, name) = probe.id.split_once('.').unwrap_or_default();
            let lim = limits
                .get(vendor)
                .and_then(|m| m.get(name))
                .copied()
                .unwrap_or_default();
            Ok(WasmPlugin {
                limits: lim,
                ..probe
            })
        })
        .collect::<Result<_>>()?;
    let sum: u64 = v.iter().map(|p| p.limits.max_memory_mb).sum();
    anyhow::ensure!(
        sum <= global.max_memory_mb,
        "enabled plugins may use {sum} MiB together, over the global budget of {} MiB ([plugin_global] max_memory_mb)",
        global.max_memory_mb
    );
    Ok(v.into_iter()
        .map(|p| Box::new(p) as Box<dyn Middleware>)
        .collect())
}
