//! Pure log parsers. Built natively for tests and as `wasm32-unknown-unknown` for the host.
//!
//! WASM ABI: `alloc(len) -> ptr`, `parse(kind, ptr, len) -> (out_ptr << 32 | out_len)`;
//! the result is JSON. One fresh instance per call, so nothing is ever freed.
use std::collections::BTreeMap;
use wafl_core::{Cell, Kind, LogEvent, MemSample, SimSpeed, Table};

fn hms(s: &str) -> Option<u32> {
    let mut it = s.split(':').map(|p| p.parse::<u32>().ok());
    Some(it.next()?? * 3600 + it.next()?? * 60 + it.next()??)
}

/// `608.0M` / `1.125G` / `512K` -> MB (the engine switches to `G` above 1 GB).
fn heap_mb(s: &str) -> Option<f32> {
    let (n, k) = match s.chars().last()? {
        'K' => (s.trim_end_matches('K'), 1.0 / 1024.0),
        'M' => (s.trim_end_matches('M'), 1.0),
        'G' => (s.trim_end_matches('G'), 1024.0),
        _ => return None,
    };
    n.parse::<f32>().ok().map(|v| v * k)
}

/// `HH:MM:SS rss=368Mo adresses32=1221Mo`; `t_s` counts from the first sample, midnight wrap handled.
pub fn parse_memlog(text: &str) -> Vec<MemSample> {
    let mut out = Vec::new();
    let (mut first, mut last, mut day) = (None, 0u32, 0u32);
    for l in text.lines() {
        let mut w = l.split_whitespace();
        let (Some(t), Some(r), Some(a)) = (w.next().and_then(hms), w.next(), w.next()) else {
            continue;
        };
        let num = |x: &str, k: &str| {
            x.strip_prefix(k)?
                .trim_end_matches("Mo")
                .parse::<u32>()
                .ok()
        };
        let (Some(rss), Some(addr)) = (num(r, "rss="), num(a, "adresses32=")) else {
            continue;
        };
        if t < last {
            day += 86400;
        }
        last = t;
        let t = t + day;
        let f = *first.get_or_insert(t);
        out.push(MemSample {
            t_s: t - f,
            rss_mb: rss,
            addr32_mb: addr,
        });
    }
    out
}

/// `Session time: HH:MM:SS Game time: HH:MM:SS Heap: 608.0M / ...` lines, plus per-minute counts of
/// known warnings (`Invalid args to yield`) dated by the last game time seen.
pub fn parse_gamelog(text: &str) -> (Vec<SimSpeed>, Vec<LogEvent>) {
    let mut speed = Vec::new();
    let mut ev: BTreeMap<(u32, &'static str), u32> = BTreeMap::new();
    let mut game_s = 0;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("debug: Session time: ") {
            let mut it = r.split_whitespace();
            let sess = it.next().and_then(hms);
            let game = it.nth(2).and_then(hms);
            let heap = it.nth(1).and_then(heap_mb);
            if let (Some(a), Some(b)) = (sess, game) {
                game_s = b;
                speed.push(SimSpeed {
                    t_session_s: a,
                    t_game_s: b,
                    heap_mb: heap.unwrap_or(0.0),
                });
            }
        } else if l.contains("Invalid args to yield") {
            *ev.entry((game_s / 60, "invalid_yield")).or_default() += 1;
        }
    }
    let events = ev
        .into_iter()
        .map(|((m, c), n)| LogEvent {
            game_minute: m,
            category: c.into(),
            count: n,
        })
        .collect();
    (speed, events)
}

/// Elements of the audit that become a table `<name>` (attributes + `text` for elements with text).
/// Each row also gets the attributes of its parent element as `p_<attr>` (e.g. `force` -> its `decision`).
const AUDIT_TABLES: &[&str] = &[
    "armee",
    "performance",
    "echantillon",
    "pont",
    "llm",
    "appel",
    "coutAppel",
    "levier",
    "ordre",
    "creux",
    "menace",
    "decision",
    "force",
    "constat",
    "vu",
    "mort",
    "acu",
    "amelioration",
    "evenement",
    "bilan",
    "repliSim",
    "trace",
];

/// Table of an audit element: the retreat elements (`replis` section) get names that say what they are.
fn table_name(el: &str) -> String {
    match el {
        "evenement" => "repli".into(),
        "bilan" => "repli_bilan".into(),
        other => snake(other),
    }
}

fn snake(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if c.is_ascii_uppercase() {
            o.push('_');
            o.push(c.to_ascii_lowercase());
        } else {
            o.push(c);
        }
    }
    o
}

fn cell(v: &str) -> Cell {
    match v {
        "true" => Cell::Bool(true),
        "false" => Cell::Bool(false),
        "" => Cell::Null,
        _ => v
            .parse()
            .map(Cell::Int)
            .or_else(|_| v.parse().map(Cell::Num))
            .unwrap_or_else(|_| Cell::Str(v.to_string())),
    }
}

/// Fails if the root is not a `schemaVersion="1.x"` audit (the XSD `audit-1.1.xsd` lives in faf-WAFL_LLMCommander).
pub fn parse_audit(xml: &str) -> Result<Vec<Table>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "audit"
        || !root
            .attribute("schemaVersion")
            .is_some_and(|v| v.starts_with("1."))
    {
        return Err("not an audit schemaVersion 1.x".into());
    }
    let mut maps: BTreeMap<&str, Vec<BTreeMap<String, Cell>>> = BTreeMap::new();
    for n in root.descendants().filter(|n| n.is_element()) {
        let name = n.tag_name().name();
        let Some(&name) = AUDIT_TABLES.iter().find(|t| **t == name) else {
            continue;
        };
        let mut row = BTreeMap::new();
        for a in n.attributes() {
            row.insert(snake(a.name()), cell(a.value()));
        }
        let text: String = n
            .children()
            .filter(|c| c.is_text())
            .filter_map(|c| c.text())
            .collect();
        if !text.trim().is_empty() {
            row.insert("text".into(), Cell::Str(text.trim().to_string()));
        }
        if let Some(p) = n.parent_element().filter(|p| p != &root) {
            for a in p.attributes() {
                row.insert(format!("p_{}", snake(a.name())), cell(a.value()));
            }
        }
        let rows = maps.entry(name).or_default();
        if name == "evenement" {
            // the bridge journal has no tick: the order of the lines is the only time axis
            row.insert("seq".into(), Cell::Int(rows.len() as i64));
        }
        rows.push(row);
    }
    Ok(maps
        .into_iter()
        .map(|(name, rows)| {
            let columns: Vec<String> = rows
                .iter()
                .flat_map(|r| r.keys().cloned())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let rows = rows
                .iter()
                .map(|r| {
                    columns
                        .iter()
                        .map(|c| r.get(c).cloned().unwrap_or(Cell::Null))
                        .collect()
                })
                .collect();
            Table {
                name: table_name(name),
                columns,
                rows,
            }
        })
        .collect())
}

/// `info: [WAFL LLM] ...` lines of the game log as table `llmc_log` (columns: game_s = game time of the previous
/// `Session time` line, t_s = time written in the line when there is one, kind, army, value, previous, text, detail).
/// Kinds: `poi_markers_change` (army, previous -> value), `poi_markers_received` (army, value, previous),
/// `poi_visible` (value), `acu_label_army` (army, value = ACU id), `acu_label_model` (text = model, value = ACU id),
/// `acu_label_drawn` (value = ACU id), `acu_label_probe_missing` (previous = probe number, value = ACU id, text = model,
/// label absent), `acu_label_visible` (value = ACU id), `acu_label_active`, `phase_imposed` (text = army name, detail = phase,
/// value = seconds), `other` (text = the line). `line` = 1-based line number in the log, `raw` = the whole line without
/// the `info: ` level, untruncated.
pub fn parse_llmc_log(text: &str) -> Table {
    const P: &str = "info: [WAFL LLM] ";
    let mut game_s = 0u32;
    let mut rows = Vec::new();
    for (n, l) in text.lines().enumerate() {
        if let Some(r) = l.strip_prefix("debug: Session time: ") {
            if let Some(g) = r.split_whitespace().nth(3).and_then(hms) {
                game_s = g;
            }
            continue;
        }
        let Some(r) = l.strip_prefix(P) else { continue };
        let num = |s: &str| s.trim().parse::<i64>().ok();
        let int = |o: Option<i64>| o.map_or(Cell::Null, Cell::Int);
        let s = |x: &str| Cell::Str(x.to_string());
        // (t_s, kind, army, value, previous, text, detail)
        let mut row = (None, "other", None, None, None, Cell::Null, Cell::Null);
        if let Some(rest) = r.strip_prefix("marqueurs POI : ") {
            let w: Vec<&str> = rest.split_whitespace().collect();
            // "armee A X -> Y a T s" | "armee A recoit N (avant M) a T s" | "N visible(s) a l'ecran a T s"
            if w.first() == Some(&"armee") && w.get(3) == Some(&"->") {
                row = (
                    num(w[w.len() - 2]),
                    "poi_markers_change",
                    num(w[1]),
                    num(w[4]),
                    num(w[2]),
                    Cell::Null,
                    Cell::Null,
                );
            } else if w.first() == Some(&"armee") && w.get(2) == Some(&"recoit") {
                row = (
                    num(w[w.len() - 2]),
                    "poi_markers_received",
                    num(w[1]),
                    num(w[3]),
                    num(w[5].trim_end_matches(')')),
                    Cell::Null,
                    Cell::Null,
                );
            } else if w.get(1) == Some(&"visible(s)") {
                row = (
                    num(w[w.len() - 2]),
                    "poi_visible",
                    None,
                    num(w[0]),
                    None,
                    Cell::Null,
                    Cell::Null,
                );
            }
        } else if let Some(rest) = r.strip_prefix("etiquette ACU : armee ") {
            let w: Vec<&str> = rest.split_whitespace().collect();
            if w.len() == 3 && w[1] == "ACU" {
                row = (
                    None,
                    "acu_label_army",
                    num(w[0]),
                    num(w[2]),
                    None,
                    Cell::Null,
                    Cell::Null,
                );
            }
        } else if let Some(rest) = r.strip_prefix("etiquettes ACU : ") {
            if let Some((model, id)) = rest.rsplit_once(" sur ") {
                row = (
                    None,
                    "acu_label_model",
                    None,
                    num(id),
                    None,
                    s(model),
                    Cell::Null,
                );
            } else if let Some(p) = rest.strip_prefix("sonde ") {
                // "sonde N <model> (ID) inconnu, etiquette absente"
                let (n, m) = p.split_once(' ').unwrap_or(("", p));
                if let Some((model, id)) = m
                    .rsplit_once(" (")
                    .and_then(|(a, b)| Some((a, b.split(')').next()?)))
                {
                    row = (
                        None,
                        "acu_label_probe_missing",
                        None,
                        num(id),
                        num(n),
                        s(model),
                        Cell::Null,
                    );
                }
            } else if let Some(id) = rest
                .strip_prefix("ACU ")
                .and_then(|x| x.strip_suffix(" visible, etiquette dessinee"))
            {
                row = (
                    None,
                    "acu_label_visible",
                    None,
                    num(id),
                    None,
                    Cell::Null,
                    Cell::Null,
                );
            } else if rest.starts_with("OnFrame actif") {
                row.1 = "acu_label_active";
            } else if let Some(id) = rest.strip_prefix("etiquette de ") {
                row = (
                    None,
                    "acu_label_drawn",
                    None,
                    num(id.split_whitespace().next().unwrap_or("")),
                    None,
                    Cell::Null,
                    s(rest),
                );
            }
        } else if let Some((name, rest)) = r.split_once(" : phase ") {
            let w: Vec<&str> = rest.split_whitespace().collect();
            if w.len() >= 4 && w[1] == "imposee" {
                row = (
                    None,
                    "phase_imposed",
                    None,
                    num(w[3]),
                    None,
                    s(name),
                    s(w[0]),
                );
            }
        }
        if row.1 == "other" {
            row.5 = s(&r.chars().take(200).collect::<String>());
        }
        rows.push(vec![
            Cell::Int(i64::from(game_s)),
            int(row.0),
            s(row.1),
            int(row.2),
            int(row.3),
            int(row.4),
            row.5,
            row.6,
            Cell::Int(n as i64 + 1),
            s(&l["info: ".len()..]),
        ]);
    }
    Table {
        name: "llmc_log".into(),
        columns: [
            "game_s", "t_s", "kind", "army", "value", "previous", "text", "detail", "line", "raw",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    }
}

/// Longest stored line (chars); the rest is cut.
const MAX_LINE: usize = 500;
/// At most this many rows per game in `log_lines`; a last row tells how many lines were left out.
const MAX_LOG_ROWS: usize = 150_000;

/// The whole log as table `log_lines` (columns: source, line = 1-based number of the first line, game_s = game time
/// of the previous `Session time` line, level = word before the first `: `, repeat = consecutive lines equal after
/// `normalise` folded into this row, text cut at 500 chars) for text search. Floods are folded and the table is
/// capped, so a 127 MB log stays small.
pub fn parse_log_lines(text: &str, source: &str) -> Table {
    let mut game_s = 0u32;
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut key = String::new();
    let mut dropped = 0u64;
    for (n, l) in text.lines().enumerate() {
        if let Some(g) = l
            .strip_prefix("debug: Session time: ")
            .and_then(|r| r.split_whitespace().nth(3))
            .and_then(hms)
        {
            game_s = g;
        }
        // the bridge journal has no session clock: its `[repli]` and `[appel]` lines carry `t=<game seconds>`, the
        // other lines keep the last one seen (0 before the first)
        if source == "bridge"
            && (l.starts_with("[repli] ") || l.starts_with("[appel] "))
            && let Some(t) = l
                .split_whitespace()
                .find_map(|w| w.strip_prefix("t=")?.parse::<f64>().ok())
        {
            game_s = game_s.max(t as u32);
        }
        let k = normalise(l);
        if !rows.is_empty() && k == key {
            if let Some(Cell::Int(r)) = rows.last_mut().and_then(|r| r.get_mut(4)) {
                *r += 1;
            }
            continue;
        }
        if rows.len() >= MAX_LOG_ROWS {
            dropped += 1;
            continue;
        }
        key = k;
        let level = l
            .split_once(": ")
            .map(|x| x.0)
            .filter(|w| w.len() <= 8 && w.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or("");
        rows.push(vec![
            Cell::Str(source.into()),
            Cell::Int(n as i64 + 1),
            Cell::Int(i64::from(game_s)),
            Cell::Str(level.into()),
            Cell::Int(1),
            Cell::Str(l.chars().take(MAX_LINE).collect()),
        ]);
    }
    if dropped > 0 {
        rows.push(vec![
            Cell::Str(source.into()),
            Cell::Int(text.lines().count() as i64),
            Cell::Int(i64::from(game_s)),
            Cell::Str("".into()),
            Cell::Int(1),
            Cell::Str(format!("[log_lines cap: {dropped} further lines left out]")),
        ]);
    }
    Table {
        name: "log_lines".into(),
        columns: ["source", "line", "game_s", "level", "repeat", "text"]
            .map(String::from)
            .to_vec(),
        rows,
    }
}

/// Signature of a `warning:` / `error:` headline: hex-looking tokens become `H`, digit runs `N`, cut at 160 chars.
/// Stack-trace frames (indented continuation lines), `stack traceback:` and `Invalid args to yield` (already counted in
/// `log_events`) give `None`.
fn lua_signature(msg: &str) -> Option<String> {
    if msg.starts_with(char::is_whitespace)
        || msg.trim_start_matches('"').starts_with("stack traceback")
        || msg.contains("Invalid args to yield")
    {
        return None;
    }
    Some(normalise(msg).chars().take(160).collect())
}

/// Hex-looking tokens -> `H`, digit runs -> `N`.
fn normalise(msg: &str) -> String {
    let mut out = String::new();
    for (i, tok) in msg.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        // an address may be followed by punctuation (`0c4edc5:`)
        let core = tok.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        let hexy = core.len() >= 6
            && core.chars().all(|c| c.is_ascii_hexdigit())
            && core.chars().any(|c| c.is_ascii_digit());
        let tok = if hexy {
            format!("H{}", &tok[core.len()..])
        } else {
            tok.to_string()
        };
        let mut prev_digit = false;
        for c in tok.chars() {
            if c.is_ascii_digit() {
                if !prev_digit {
                    out.push('N');
                }
                prev_digit = true;
            } else {
                out.push(c);
                prev_digit = false;
            }
        }
    }
    out
}

/// At most this many distinct signatures per game; the rest is counted under `(other)`.
const MAX_SIGNATURES: usize = 200;

/// `warning:` / `error:` headlines of the game log as table `lua_errors` (`game_minute`, `level`, `signature`, `count`).
pub fn parse_lua_errors(text: &str) -> Table {
    let mut counts: BTreeMap<(u32, &'static str, String), u32> = BTreeMap::new();
    let mut game_s = 0u32;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("debug: Session time: ") {
            if let Some(g) = r.split_whitespace().nth(3).and_then(hms) {
                game_s = g;
            }
            continue;
        }
        let (level, msg) = if let Some(m) = l.strip_prefix("warning: ") {
            ("warning", m)
        } else if let Some(m) = l.strip_prefix("error: ") {
            ("error", m)
        } else {
            continue;
        };
        if let Some(sig) = lua_signature(msg) {
            *counts.entry((game_s / 60, level, sig)).or_default() += 1;
        }
    }
    let mut totals: BTreeMap<&str, u64> = BTreeMap::new();
    for ((_, _, sig), n) in &counts {
        *totals.entry(sig.as_str()).or_default() += u64::from(*n);
    }
    let mut ranked: Vec<_> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let keep: std::collections::BTreeSet<String> = ranked
        .into_iter()
        .take(MAX_SIGNATURES)
        .map(|(s, _)| s.to_string())
        .collect();
    let mut merged: BTreeMap<(u32, &'static str, String), u32> = BTreeMap::new();
    for ((m, lv, sig), n) in counts {
        let sig = if keep.contains(&sig) {
            sig
        } else {
            "(other)".into()
        };
        *merged.entry((m, lv, sig)).or_default() += n;
    }
    Table {
        name: "lua_errors".into(),
        columns: ["game_minute", "level", "signature", "count"]
            .map(String::from)
            .to_vec(),
        rows: merged
            .into_iter()
            .map(|((m, lv, sig), n)| {
                vec![
                    Cell::Int(i64::from(m)),
                    Cell::Str(lv.into()),
                    Cell::Str(sig),
                    Cell::Int(i64::from(n)),
                ]
            })
            .collect(),
    }
}

fn run(kind: u32, text: &str) -> String {
    match kind {
        k if k == Kind::LuaErrors as u32 => {
            serde_json::to_string(&Ok::<_, String>(vec![parse_lua_errors(text)]))
        }
        k if k == Kind::LogLines as u32 => {
            serde_json::to_string(&Ok::<_, String>(vec![parse_log_lines(text, "game")]))
        }
        k if k == Kind::BridgeLines as u32 => {
            serde_json::to_string(&Ok::<_, String>(vec![parse_log_lines(text, "bridge")]))
        }
        k if k == Kind::LlmcLog as u32 => {
            serde_json::to_string(&Ok::<_, String>(vec![parse_llmc_log(text)]))
        }
        k if k == Kind::MemLog as u32 => serde_json::to_string(&parse_memlog(text)),
        k if k == Kind::Audit as u32 => serde_json::to_string(&parse_audit(text)),
        _ => serde_json::to_string(&parse_gamelog(text)),
    }
    .unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: u32) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len as usize);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr..ptr+len` must be a UTF-8 buffer obtained from `alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn parse(kind: u32, ptr: *const u8, len: u32) -> u64 {
    let text = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len as usize) });
    let out = run(kind, &text).into_bytes().leak();
    ((out.as_ptr() as u64) << 32) | out.len() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memlog() {
        let s = parse_memlog(
            "23:59:30 rss=1Mo adresses32=2Mo\n00:00:30 rss=3Mo adresses32=4Mo\njunk\n",
        );
        assert_eq!(s.iter().map(|m| m.t_s).collect::<Vec<_>>(), [0, 60]);
        assert_eq!(s[1].addr32_mb, 4);
    }

    #[test]
    fn log_lines_fold_floods() {
        let t = parse_log_lines(
            "debug: Session time: 00:00:10  Game time: 00:00:09  Heap: 1.0M / 2.0M\n\
             warning: x 1\nwarning: x 2\nwarning: x 3\ninfo: done\n",
            "game",
        );
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.rows[1][4], Cell::Int(3));
        assert_eq!(t.rows[1][1], Cell::Int(2));
        assert_eq!(t.rows[1][2], Cell::Int(9));
        assert_eq!(t.rows[1][3], Cell::Str("warning".into()));
    }

    #[test]
    fn bridge_lines_take_game_time_from_timed_lines() {
        let t = parse_log_lines(
            "[llm] before\n[appel] Gibson [Haiku 5.5] point t=95 in=10 out=2 cout=0.000100\n[llm] after\n\
             [repli] t=120 Gibson groupe 1 : fin (x) uid=3\n[appel] Gibson [Haiku 5.5] fait t=100 in=1 out=1 cout=?\n",
            "bridge",
        );
        let g: Vec<_> = t.rows.iter().map(|r| r[2].clone()).collect();
        assert_eq!(g, [0, 95, 95, 120, 120].map(Cell::Int));
        // the game log keeps its own clock: `t=` is not read there
        let t = parse_log_lines("[repli] t=50 x\n", "game");
        assert_eq!(t.rows[0][2], Cell::Int(0));
    }

    #[test]
    fn llmc_log_lines() {
        let t = parse_llmc_log(
            "debug: Session time: 00:05:00  Game time: 00:04:30  Heap: 1.0M / 2.0M\n\
             info: [WAFL LLM] marqueurs POI : armee 3 0 -> 2 a 263 s\n\
             info: [WAFL LLM] marqueurs POI : armee 2 recoit 4 (avant 1) a 270 s\n\
             info: [WAFL LLM] marqueurs POI : 5 visible(s) a l'ecran a 3 s\n\
             info: [WAFL LLM] etiquette ACU : armee 2 ACU 1048576\n\
             info: [WAFL LLM] etiquettes ACU : Haiku 5.5 sur 2097152\n\
             info: [WAFL LLM] etiquettes ACU : etiquette de 2097152 dessinee (point connu)\n\
             info: [WAFL LLM] etiquettes ACU : OnFrame actif\n\
             info: [WAFL LLM] Gibson (AI: Gong Adaptive) : phase TECH imposee pour 120 s\n\
             info: [WAFL LLM] etiquettes ACU : sonde 4 Haiku 5.5 (1048576) inconnu, etiquette absente\n\
             info: [WAFL LLM] etiquettes ACU : ACU 3145728 visible, etiquette dessinee\n\
             info: [WAFL LLM] something new\n",
        );
        let k: Vec<_> = t
            .rows
            .iter()
            .map(|r| match &r[2] {
                Cell::Str(s) => s.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            k,
            [
                "poi_markers_change",
                "poi_markers_received",
                "poi_visible",
                "acu_label_army",
                "acu_label_model",
                "acu_label_drawn",
                "acu_label_active",
                "phase_imposed",
                "acu_label_probe_missing",
                "acu_label_visible",
                "other"
            ]
        );
        // 0 -> 2 for army 3 at 263 s, game time of the last Session line (270 s)
        assert_eq!(
            &t.rows[0][..6],
            [
                Cell::Int(270),
                Cell::Int(263),
                Cell::Str("poi_markers_change".into()),
                Cell::Int(3),
                Cell::Int(2),
                Cell::Int(0)
            ]
        );
        assert_eq!(&t.rows[1][3..6], [Cell::Int(2), Cell::Int(4), Cell::Int(1)]);
        assert_eq!(t.rows[0][8], Cell::Int(2));
        assert_eq!(
            t.rows[10][9],
            Cell::Str("[WAFL LLM] something new".into())
        );
        assert_eq!(t.rows[2][4], Cell::Int(5));
        assert_eq!(t.rows[7][4], Cell::Int(120));
    }

    #[test]
    fn lua_errors() {
        let t = parse_lua_errors(
            "debug: Session time: 00:05:00  Game time: 00:02:10  Heap: 1.0M / 2.0M\n\
             warning: Error running OnFrame script in CScriptObject at 0c4edc5: poimarks.lua(12): access to nonexistent\n\
             warning: Error running OnFrame script in CScriptObject at 0c4edd9: poimarks.lua(99): access to nonexistent\n\
             warning:         ...orders.lua(7): in function `x'\n\
             warning: \"stack traceback:\n\
             warning: Invalid args to yield(); expected tick count\n\
             error: boom 42\n\
             info: ignored\n",
        );
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][1], Cell::Str("error".into()));
        assert_eq!(t.rows[1][0], Cell::Int(2));
        assert_eq!(t.rows[1][3], Cell::Int(2));
        assert_eq!(t.rows[1][2], Cell::Str("Error running OnFrame script in CScriptObject at H: poimarksNlua(N): access to nonexistent".replace("poimarksNlua", "poimarks.lua")));
    }

    #[test]
    fn audit() {
        let t = parse_audit(
            r#"<audit schemaVersion="1.1"><performance duree="9"><echantillon jeu="3" vitesse="0.97" heapMax="5"/></performance>
               <decision t="1" valeur="X"><force categorie="land" nous="2"/></decision><constat code="c">hello</constat></audit>"#,
        )
        .unwrap();
        let f = t.iter().find(|t| t.name == "force").unwrap();
        assert_eq!(f.columns, ["categorie", "nous", "p_t", "p_valeur"]);
        assert_eq!(f.rows[0][1], Cell::Int(2));
        assert_eq!(
            t.iter().find(|t| t.name == "echantillon").unwrap().rows[0][3],
            Cell::Num(0.97)
        );
        let m = parse_audit(
            r#"<audit schemaVersion="1.1"><acus><mort t="7200" ia="2"><trace t="710" pvPourcent="40" ordre="Move" appelants="x"/></mort></acus></audit>"#,
        )
        .unwrap();
        let tr = m.iter().find(|t| t.name == "trace").unwrap();
        assert_eq!(tr.columns, ["appelants", "ordre", "p_ia", "p_t", "pv_pourcent", "t"]);
        assert_eq!(tr.rows[0][2], Cell::Int(2));
        assert!(parse_audit("<audit schemaVersion=\"2.0\"/>").is_err());
    }

    #[test]
    fn audit_repli() {
        let t = parse_audit(
            r#"<audit schemaVersion="1.1"><replis retreatOk="1"><bilan nature="air" entrees="2"/>
               <evenement nature="terre" evt="deficit" nom="A" groupe="M1" r="0.5" uid="G1" succ="G2" from="G0,G3"/><evenement nature="air" evt="fin" nom="A" groupe="CHASSE-C" raison="groupe disparu"/>
               <repliSim t="10" ia="1" ok="false" raison="moins de 6"/></replis></audit>"#,
        )
        .unwrap();
        let get = |n: &str| t.iter().find(|t| t.name == n).unwrap();
        assert_eq!(get("repli").rows.len(), 2);
        let c = get("repli").columns.iter().position(|c| c == "seq").unwrap();
        assert_eq!(get("repli").rows[1][c], Cell::Int(1));
        for k in ["uid", "succ", "from"] {
            assert!(get("repli").columns.iter().any(|c| c == k), "{k}");
        }
        assert_eq!(get("repli_bilan").rows.len(), 1);
        assert_eq!(get("repli_sim").rows.len(), 1);
    }

    #[test]
    fn audit_cout_appel() {
        let t = parse_audit(
            r#"<audit schemaVersion="1.1"><llm appels="2" cout="0.1"><coutAppel ia="IA2" modele="Haiku 5.5" type="demande" t="120" entree="5121" sortie="80" cout="0.000912"/>
               <coutAppel ia="IA3" modele="X" type="point" t="300" entree="6372" sortie="40"/></llm></audit>"#,
        )
        .unwrap();
        let c = t.iter().find(|t| t.name == "cout_appel").unwrap();
        assert_eq!(c.rows.len(), 2);
        let i = c.columns.iter().position(|c| c == "cout").unwrap();
        assert_eq!(c.rows[0][i], Cell::Num(0.000912));
        assert_eq!(c.rows[1][i], Cell::Null);
    }

    #[test]
    fn gamelog() {
        let (s, e) = parse_gamelog(
            "debug: Session time: 00:08:32\tGame time: 00:01:42\tHeap: 768.0M / 695.8M\n\
             warning: Invalid args to yield(); expected tick count\n\
             warning: Invalid args to yield(); expected tick count\n",
        );
        assert_eq!(
            (s[0].t_session_s, s[0].t_game_s, s[0].heap_mb),
            (512, 102, 768.0)
        );
        assert_eq!((e[0].game_minute, e[0].count), (1, 2));
    }

    #[test]
    fn gamelog_heap_in_gigabytes() {
        let (s, _) = parse_gamelog(
            "debug: Session time: 00:21:57\tGame time: 00:19:32\tHeap: 1.125G / 1.092G\n",
        );
        assert_eq!(s[0].heap_mb, 1152.0);
        assert_eq!(heap_mb("512K"), Some(0.5));
        assert_eq!(heap_mb("x"), None);
    }
}
