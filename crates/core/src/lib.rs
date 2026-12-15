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
    /// Size of `game_<id>.log` in bytes (a flood of Lua errors makes it jump, e.g. 127 MB instead of ~5 MB).
    #[serde(default)]
    pub log_bytes: Option<u64>,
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
    /// Tables written under their own name (no `audit_` prefix), e.g. `llmc_log`.
    #[serde(default)]
    pub extra: Vec<Table>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    MemLog = 0,
    GameLog = 1,
    Audit = 2,
    /// `[WAFL LLM]` lines of the game log -> table `llmc_log`.
    LlmcLog = 3,
    /// `warning:`/`error:` lines of the game log grouped by normalised signature -> table `lua_errors`.
    LuaErrors = 4,
    /// Whole game log, folded and capped -> table `log_lines` (text search).
    LogLines = 5,
    /// Same, for the per-game bridge journal `bridge_<id>.log` (rows of source `bridge`).
    BridgeLines = 6,
}

// ---- ports ----

/// Driven port: turns raw log text into series (adapter: WASM module).
pub trait LogParser {
    fn parse_memlog(&self, text: &str) -> Result<Vec<MemSample>>;
    fn parse_gamelog(&self, text: &str) -> Result<(Vec<SimSpeed>, Vec<LogEvent>)>;
    /// LLM Commander audit XML (`audit-<id>.xml`).
    fn parse_audit(&self, xml: &str) -> Result<Vec<Table>>;
    /// `[WAFL LLM]` lines of the game log (POI markers, ACU labels, imposed phases...) as tables. A parser module that
    /// predates this kind yields nothing.
    fn parse_llmc_log(&self, _text: &str) -> Result<Vec<Table>> {
        Ok(vec![])
    }
    /// `warning:` / `error:` lines of the game log counted per game minute and normalised signature.
    fn parse_lua_errors(&self, _text: &str) -> Result<Vec<Table>> {
        Ok(vec![])
    }
    /// The whole game log as searchable lines.
    fn parse_log_lines(&self, _text: &str) -> Result<Vec<Table>> {
        Ok(vec![])
    }
    /// The per-game bridge journal as searchable lines (same table, source `bridge`).
    fn parse_bridge_lines(&self, _text: &str) -> Result<Vec<Table>> {
        Ok(vec![])
    }
}

/// Driven port: where game folders come from.
pub trait GameSource {
    fn game_ids(&self) -> Result<Vec<String>>;
    /// Text of `file` in the game folder, `None` if absent.
    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>>;
    /// Seconds since the game's files were last written (`None` if it has none).
    fn idle_secs(&self, game_id: &str) -> Result<Option<u64>>;
    /// Called when the game has no `meta.json`: `meta` holds what was inferred from the logs. An adapter may fill
    /// more fields (e.g. `player` from its config) and persist the result, but must never overwrite an existing
    /// file. The returned value is what the game is ingested with. Default: keep as is, persist nothing.
    fn complete_meta(&self, _game_id: &str, meta: Meta) -> Result<Meta> {
        Ok(meta)
    }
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
    let mut inferred = None;
    let mut inferred_player = None;
    let mut log_bytes = None;
    if let Some(t) = get(&format!("game_{id}.log"))? {
        log_bytes = Some(t.len() as u64);
        inferred = infer_group_label(&t);
        inferred_player = infer_player(&t);
        (series.speed, series.events) = parser.parse_gamelog(&t)?;
        series.extra = parser.parse_llmc_log(&t)?;
        series.extra.extend(parser.parse_lua_errors(&t)?);
        series.extra.extend(parser.parse_log_lines(&t)?);
    }
    if let Some(t) = get(&format!("bridge_{id}.log"))? {
        // same table as the game log lines: concatenate (one Parquet file per table and game)
        for b in parser.parse_bridge_lines(&t)? {
            match series.extra.iter_mut().find(|x| x.name == b.name) {
                Some(x) => x.rows.extend(b.rows),
                None => series.extra.push(b),
            }
        }
    }
    if let Some(t) = get(&format!("audit-{id}.xml"))? {
        series.audit = parser.parse_audit(&t)?;
    }
    let meta: Meta = match get(META)? {
        // a hand-written file is never touched; a missing label is only inferred for this ingestion
        Some(t) => {
            let mut m: Meta = serde_json::from_str(&t)?;
            m.group_label = m.group_label.or(inferred);
            m.player = m.player.or(inferred_player);
            m
        }
        None => src.complete_meta(
            id,
            Meta {
                group_label: inferred,
                player: inferred_player,
                ..Meta::default()
            },
        )?,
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
        log_bytes,
    };
    if let Some(h) = &host {
        store.write_host(h)?;
    }
    store.write_game(&game, &series)?;
    Ok(game)
}

/// Cohort label deduced from the mod list of the game log, with the convention of the hand-written `meta.json`:
/// `without LLMC` (mod absent), `LLMC 0.X` (uid ending `cv0-X-Y`), `LLMC <= v14` (old integer numbering, uid
/// ending `cvN`). `None` when the log has no mod list. Cohorts like `config tests` stay manual.
pub fn infer_group_label(game_log: &str) -> Option<String> {
    if !game_log.contains("Active ") && !game_log.contains("AddSearchPath") {
        return None;
    }
    let line = game_log
        .lines()
        .find(|l| l.contains("[WAFL] LLM Commander") && l.contains("-wafl-"));
    let Some(line) = line else {
        return Some("without LLMC".into());
    };
    let tail = line.split("-wafl-").nth(1)?;
    let ver = tail.split(')').next()?.split("cv").nth(1)?;
    let parts: Vec<&str> = ver.split('-').collect();
    match parts.as_slice() {
        ["0", minor, ..] if minor.chars().all(|c| c.is_ascii_digit()) => {
            Some(format!("LLMC 0.{minor}"))
        }
        [n] if n.chars().all(|c| c.is_ascii_digit()) => Some("LLMC <= v14".into()),
        _ => None,
    }
}

/// Nickname of the local player, from the game log line `LOBBY: starting with local uid of <uid> [<nick>]`
/// (written by every client, so each player's own log names that player). `None` when the line is absent
/// (e.g. a replay or an old log). Other humans only show up as `ConnectToPeer (name=...)`.
pub fn infer_player(game_log: &str) -> Option<String> {
    let l = game_log
        .lines()
        .find(|l| l.contains("starting with local uid of"))?;
    let nick = l.rsplit_once('[')?.1.strip_suffix(']')?.trim();
    (!nick.is_empty()).then(|| nick.to_string())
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

    #[test]
    fn group_label_from_mod_list() {
        let l = |uid: &str| {
            format!(
                "info: Active mods:\ninfo:         \"[WAFL] LLM Commander\"  v0.3 (4e8d1c72-a913-wafl-5b06-7f2e9d3c{uid}) by W\n"
            )
        };
        assert_eq!(infer_group_label(&l("v0-3-0")).as_deref(), Some("LLMC 0.3"));
        assert_eq!(infer_group_label(&l("v14")).as_deref(), Some("LLMC <= v14"));
        assert_eq!(
            infer_group_label("info: Active mods:\ninfo: \"[WAFL] Perf\" v6 (x-wafl-y)\n")
                .as_deref(),
            Some("without LLMC")
        );
        assert_eq!(infer_group_label("nothing"), None);
    }

    #[test]
    fn player_from_lobby_line() {
        let l = "info: x\ninfo: LOBBY: starting with local uid of 123430 [Wafls]\ninfo: y\n";
        assert_eq!(infer_player(l).as_deref(), Some("Wafls"));
        assert_eq!(
            infer_player("info: LOBBY: starting with local uid of 1 []"),
            None
        );
        assert_eq!(infer_player("nothing"), None);
    }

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
