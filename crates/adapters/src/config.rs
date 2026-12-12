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
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        let d = ProjectDirs::from("", "", "wafl-reporting").context("no home directory")?;
        Ok(d.config_dir().join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let p = Self::path()?;
        if let Ok(t) = std::fs::read_to_string(&p) {
            return toml::from_str(&t).with_context(|| format!("bad config {}", p.display()));
        }
        let home = BaseDirs::new().context("no home directory")?.home_dir().join("wafl-reporting");
        let c = Self { input_dir: home.join("games"), output_dir: home.join("out"), parsers_wasm: None };
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, toml::to_string_pretty(&c)?)?;
        eprintln!("created default config {}", p.display());
        Ok(c)
    }

    pub fn wasm_path(&self) -> Result<PathBuf> {
        match &self.parsers_wasm {
            Some(p) => Ok(p.clone()),
            None => Ok(std::env::current_exe()?.with_file_name("wafl_parsers.wasm")),
        }
    }
}
