use crate::plugin::{GlobalLimits, PluginLimits};
use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// User-space config: `<config dir>/wafl-reporting/config.toml` (created with defaults on first run).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Folder holding one sub-folder per game (`<id>/game_<id>.log`, `fa-mem.log`, ...).
    pub input_dir: PathBuf,
    /// Where Parquet files and `hw.json` are written.
    pub output_dir: PathBuf,
    /// Parser module; default `wafl_parsers.wasm` next to the executable.
    pub parsers_wasm: Option<PathBuf>,
    /// Folder of WASM parser modules; a `wafl_parsers.wasm` there overrides the default one.
    #[serde(default)]
    pub plugins_dir: Option<PathBuf>,
    /// `watch` mode: raw folders (read-only is enough), see `LayoutSource`.
    #[serde(default)]
    pub game_log_dir: Option<PathBuf>,
    #[serde(default)]
    pub memlog_dir: Option<PathBuf>,
    #[serde(default)]
    pub audit_dir: Option<PathBuf>,
    #[serde(default)]
    pub hw_json: Option<PathBuf>,
    #[serde(default)]
    pub bridge_log: Option<PathBuf>,
    /// Where `<id>.json` meta files are read and generated (writable). Default: `<output_dir>/meta`.
    #[serde(default)]
    pub meta_dir: Option<PathBuf>,
    /// `watch`: keep a gzip copy of each game's raw files in `<output_dir>/archive/<id>/` and re-ingest from it when the
    /// original is gone. Number of most recent games whose archive is kept (WAFL_ARCHIVE_KEEP); 0 = keep all.
    #[serde(default)]
    pub archive_keep: usize,
    /// `player` put in generated meta files (WAFL_PLAYER).
    #[serde(default)]
    pub player: Option<String>,
    /// Names of the plugins to enable (`<plugins_dir>/<name>.wasm`); `--plugins a,b` or `WAFL_ENABLE_PLUGINS=a,b`.
    #[serde(default)]
    pub plugins: Vec<String>,
    /// Per-plugin limits: `[plugin.<vendor>.<name>]` with `max_input_mb`, `max_memory_mb`, `timeout_s`.
    #[serde(default)]
    pub plugin: PluginLimits,
    /// `[plugin_global]`: `max_memory_mb`, shared by every concurrent plugin call.
    #[serde(default)]
    pub plugin_global: GlobalLimits,
    #[serde(default = "d_interval")]
    pub interval_s: u64,
    /// A game whose log was not written for this long is considered finished.
    #[serde(default = "d_settle")]
    pub settle_s: u64,
}

fn d_interval() -> u64 {
    60
}
fn d_settle() -> u64 {
    120
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        let d = ProjectDirs::from("", "", "wafl-reporting").context("no home directory")?;
        Ok(d.config_dir().join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let p = Self::path()?;
        if let Ok(t) = std::fs::read_to_string(&p) {
            let c: Self =
                toml::from_str(&t).with_context(|| format!("bad config {}", p.display()))?;
            return Ok(c.with_env());
        }
        let home = BaseDirs::new()
            .context("no home directory")?
            .home_dir()
            .join("wafl-reporting");
        let c = Self {
            input_dir: home.join("games"),
            output_dir: home.join("out"),
            parsers_wasm: None,
            plugins_dir: None,
            game_log_dir: None,
            memlog_dir: None,
            audit_dir: None,
            hw_json: None,
            bridge_log: None,
            meta_dir: None,
            archive_keep: 0,
            player: None,
            plugins: vec![],
            plugin: PluginLimits::new(),
            plugin_global: GlobalLimits::default(),
            interval_s: d_interval(),
            settle_s: d_settle(),
        };
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, toml::to_string_pretty(&c)?)?;
        eprintln!("created default config {}", p.display());
        Ok(c.with_env())
    }

    /// Environment overrides (containers have no user config): WAFL_INPUT_DIR, WAFL_OUTPUT_DIR, WAFL_PARSERS_WASM, WAFL_PLUGINS_DIR,
    /// WAFL_GAME_LOG_DIR, WAFL_MEMLOG_DIR, WAFL_AUDIT_DIR, WAFL_HW_JSON, WAFL_BRIDGE_LOG, WAFL_META_DIR, WAFL_PLAYER, WAFL_ENABLE_PLUGINS, WAFL_INTERVAL_S, WAFL_SETTLE_S.
    fn with_env(mut self) -> Self {
        let p = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let n = |k: &str| std::env::var(k).ok()?.parse::<u64>().ok();
        self.input_dir = p("WAFL_INPUT_DIR").unwrap_or(self.input_dir);
        self.output_dir = p("WAFL_OUTPUT_DIR").unwrap_or(self.output_dir);
        self.parsers_wasm = p("WAFL_PARSERS_WASM").or(self.parsers_wasm);
        self.plugins_dir = p("WAFL_PLUGINS_DIR").or(self.plugins_dir);
        self.game_log_dir = p("WAFL_GAME_LOG_DIR").or(self.game_log_dir);
        self.memlog_dir = p("WAFL_MEMLOG_DIR").or(self.memlog_dir);
        self.audit_dir = p("WAFL_AUDIT_DIR").or(self.audit_dir);
        self.hw_json = p("WAFL_HW_JSON").or(self.hw_json);
        self.bridge_log = p("WAFL_BRIDGE_LOG").or(self.bridge_log);
        self.meta_dir = p("WAFL_META_DIR").or(self.meta_dir);
        self.player = std::env::var("WAFL_PLAYER").ok().or(self.player);
        if let Ok(v) = std::env::var("WAFL_ENABLE_PLUGINS") {
            self.plugins = v
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
        self.archive_keep = n("WAFL_ARCHIVE_KEEP").map_or(self.archive_keep, |k| k as usize);
        self.interval_s = n("WAFL_INTERVAL_S").unwrap_or(self.interval_s);
        self.settle_s = n("WAFL_SETTLE_S").unwrap_or(self.settle_s);
        self
    }

    /// Plugins folder: `plugins_dir`, else `plugins/` next to the user config.
    pub fn plugins_path(&self) -> Result<PathBuf> {
        match &self.plugins_dir {
            Some(d) => Ok(d.clone()),
            None => Ok(Self::path()?.with_file_name("plugins")),
        }
    }

    /// Meta folder: `meta_dir`, else `meta/` in the output folder.
    pub fn meta_path(&self) -> PathBuf {
        self.meta_dir
            .clone()
            .unwrap_or_else(|| self.output_dir.join("meta"))
    }

    pub fn wasm_path(&self) -> Result<PathBuf> {
        let plugin = self
            .plugins_dir
            .as_ref()
            .map(|d| d.join("wafl_parsers.wasm"));
        if let Some(p) = plugin.filter(|p| p.is_file()) {
            return Ok(p);
        }
        match &self.parsers_wasm {
            Some(p) => Ok(p.clone()),
            None => Ok(std::env::current_exe()?.with_file_name("wafl_parsers.wasm")),
        }
    }
}
