//! Hexagonal core: domain model, ports and use cases. No I/O, no platform code.
use anyhow::Result;
use serde::{Deserialize, Serialize};

// ---- domain ----

/// One sample of `fa-mem.log`; `t_s` is seconds since the first sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemSample {
    pub t_s: u32,
    pub rss_mb: u32,
    pub addr32_mb: u32,
}

/// One `Session time / Game time` line of the game log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimSpeed {
    pub t_session_s: u32,
    pub t_game_s: u32,
    pub heap_mb: f32,
}

/// Count of a log message category in one game minute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEvent {
    pub game_minute: u32,
    pub category: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Host {
    pub host_pc: String,
    pub os: String,
    pub cpu: String,
    pub cores: u32,
    pub ram_mb: u64,
    pub gpu: String,
    /// `None` when unreadable; set by hand through `hw.override.json`.
    #[serde(default)]
    pub ram_speed_mhz: Option<u32>,
}

/// Optional `meta.json` of a game folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Meta {
    pub player: Option<String>,
    pub exclude_reason: Option<String>,
    /// Free label used to compare games in trends (e.g. `LLMC 0.3`, `without LLMC`).
    #[serde(default)]
    pub group_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub game_id: String,
    pub duration_game_s: u32,
    pub player: Option<String>,
    pub host_pc: Option<String>,
    pub exclude_reason: Option<String>,
    #[serde(default)]
    pub group_label: Option<String>,
}

/// One typed value of a generic table row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Cell {
    Null,
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(String),
}

/// Generic table (one per audit element); the column set is the union of the rows' attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Series {
    pub mem: Vec<MemSample>,
    pub speed: Vec<SimSpeed>,
    pub events: Vec<LogEvent>,
    pub audit: Vec<Table>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    MemLog = 0,
    GameLog = 1,
    Audit = 2,
}

// ---- ports ----

/// Driven port: turns raw log text into series (adapter: WASM module).
pub trait LogParser {
    fn parse_memlog(&self, text: &str) -> Result<Vec<MemSample>>;
    fn parse_gamelog(&self, text: &str) -> Result<(Vec<SimSpeed>, Vec<LogEvent>)>;
    /// LLM Commander audit XML (`audit-<id>.xml`).
    fn parse_audit(&self, xml: &str) -> Result<Vec<Table>>;
}

/// Driven port: where game folders come from.
pub trait GameSource {
    fn game_ids(&self) -> Result<Vec<String>>;
    /// Text of `file` in the game folder, `None` if absent.
    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>>;
    /// Seconds since the game's files were last written (`None` if it has none).
    fn idle_secs(&self, game_id: &str) -> Result<Option<u64>>;
}

/// Driven port: where series go.
pub trait SeriesStore {
    fn write_game(&self, game: &Game, series: &Series) -> Result<()>;
    fn write_host(&self, host: &Host) -> Result<()>;
    /// True once the game was fully written: this is the ingestion journal (the store writes it last).
    fn has_game(&self, game_id: &str) -> Result<bool>;
}

/// Driven port: reads the local machine.
pub trait HostProbe {
    fn probe(&self) -> Host;
}

// ---- use cases ----

pub const MEMLOG: &str = "fa-mem.log";
pub const HW: &str = "hw.json";
pub const META: &str = "meta.json";
pub const BRIDGE: &str = "bridge.log";

/// Raw documents of a game by file name (`game_<id>.log`, `fa-mem.log`, `bridge.log`, `audit-<id>.xml`...).
pub type Files = std::collections::BTreeMap<String, String>;

/// Driven port: processing step between reading the raw files and parsing them (adapter: WASM plugin).
/// A middleware reads the files it `needs` and adds or replaces documents (e.g. generates `audit-<id>.xml`
/// from the game log and the bridge log); documents it returns win over the ones from the source.
pub trait Middleware {
    fn name(&self) -> &str;
    /// File names it reads; `{id}` stands for the game id.
    fn needs(&self) -> Vec<String>;
    fn process(&self, game_id: &str, files: &mut Files) -> Result<()>;
}

/// Ingests one game folder. `game_*.log` is looked up as `game_<id>.log`.
pub fn ingest_game(
    src: &dyn GameSource,
    parser: &dyn LogParser,
    store: &dyn SeriesStore,
    middlewares: &[Box<dyn Middleware>],
    id: &str,
) -> Result<Game> {
    let mut files = Files::new();
    for m in middlewares {
        for n in m.needs() {
            let n = n.replace("{id}", id);
            if !files.contains_key(&n) {
                if let Some(t) = src.read(id, &n)? {
                    files.insert(n, t);
                }
            }
        }
        m.process(id, &mut files)
            .map_err(|e| anyhow::anyhow!("plugin {}: {e:#}", m.name()))?;
    }
    // a document produced by a middleware wins; otherwise it comes from the source
    let mut get = |n: &str| -> Result<Option<String>> {
        match files.remove(n) {
            Some(t) => Ok(Some(t)),
            None => src.read(id, n),
        }
    };
    let mut series = Series::default();
    if let Some(t) = get(MEMLOG)? {
        series.mem = parser.parse_memlog(&t)?;
    }
    if let Some(t) = get(&format!("game_{id}.log"))? {
        (series.speed, series.events) = parser.parse_gamelog(&t)?;
    }
    if let Some(t) = get(&format!("audit-{id}.xml"))? {
        series.audit = parser.parse_audit(&t)?;
    }
    let meta: Meta = match get(META)? {
        Some(t) => serde_json::from_str(&t)?,
        None => Meta::default(),
    };
    let host: Option<Host> = match get(HW)? {
        Some(t) => Some(serde_json::from_str(&t)?),
        None => None,
    };
    let game = Game {
        game_id: id.to_string(),
        duration_game_s: series.speed.iter().map(|s| s.t_game_s).max().unwrap_or(0),
        player: meta.player,
        host_pc: host.as_ref().map(|h| h.host_pc.clone()),
        exclude_reason: meta.exclude_reason,
        group_label: meta.group_label,
    };
    if let Some(h) = &host {
        store.write_host(h)?;
    }
    store.write_game(&game, &series)?;
    Ok(game)
}

pub fn host_json(h: &Host) -> Result<String> {
    Ok(serde_json::to_string_pretty(h)?)
}

/// Ingests every game the store does not have yet and whose files have been idle for `settle_s` (a game still being
/// written is left for a later pass). A failing game is reported and retried on the next pass
/// (shortcut: no back-off).
pub fn ingest_new(
    src: &dyn GameSource,
    parser: &dyn LogParser,
    store: &dyn SeriesStore,
    middlewares: &[Box<dyn Middleware>],
    settle_s: u64,
) -> Result<Vec<Game>> {
    let mut done = Vec::new();
    for id in src.game_ids()? {
        if store.has_game(&id)? || src.idle_secs(&id)?.is_none_or(|s| s < settle_s) {
            continue;
        }
        match ingest_game(src, parser, store, middlewares, &id) {
            Ok(g) => done.push(g),
            Err(e) => eprintln!("game {id}: {e:#}"),
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Src;
    impl GameSource for Src {
        fn game_ids(&self) -> Result<Vec<String>> {
            Ok(vec!["1".into()])
        }
        fn read(&self, _: &str, file: &str) -> Result<Option<String>> {
            Ok((file == "audit-1.xml")
                .then(|| "from-source".to_string())
                .or((file == "x.log").then(|| "abc".to_string())))
        }
        fn idle_secs(&self, _: &str) -> Result<Option<u64>> {
            Ok(Some(0))
        }
    }

    struct P(RefCell<Vec<String>>);
    impl LogParser for P {
        fn parse_memlog(&self, _: &str) -> Result<Vec<MemSample>> {
            Ok(vec![])
        }
        fn parse_gamelog(&self, _: &str) -> Result<(Vec<SimSpeed>, Vec<LogEvent>)> {
            Ok((vec![], vec![]))
        }
        fn parse_audit(&self, xml: &str) -> Result<Vec<Table>> {
            self.0.borrow_mut().push(xml.to_string());
            Ok(vec![])
        }
    }

    struct Store;
    impl SeriesStore for Store {
        fn write_game(&self, _: &Game, _: &Series) -> Result<()> {
            Ok(())
        }
        fn write_host(&self, _: &Host) -> Result<()> {
            Ok(())
        }
        fn has_game(&self, _: &str) -> Result<bool> {
            Ok(false)
        }
    }

    struct Gen;
    impl Middleware for Gen {
        fn name(&self) -> &str {
            "gen"
        }
        fn needs(&self) -> Vec<String> {
            vec!["x.log".into()]
        }
        fn process(&self, id: &str, f: &mut Files) -> Result<()> {
            let n = f["x.log"].len();
            f.insert(format!("audit-{id}.xml"), format!("generated {n}"));
            Ok(())
        }
    }

    #[test]
    fn middleware_output_wins_over_source() {
        let p = P(RefCell::new(vec![]));
        ingest_game(&Src, &p, &Store, &[Box::new(Gen)], "1").unwrap();
        assert_eq!(*p.0.borrow(), ["generated 3"]);
        let p = P(RefCell::new(vec![]));
        ingest_game(&Src, &p, &Store, &[], "1").unwrap();
        assert_eq!(*p.0.borrow(), ["from-source"]);
    }
}
