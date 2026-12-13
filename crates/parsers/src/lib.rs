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
];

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
        maps.entry(name).or_default().push(row);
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
                name: name.into(),
                columns,
                rows,
            }
        })
        .collect())
}

fn run(kind: u32, text: &str) -> String {
    match kind {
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
        assert!(parse_audit("<audit schemaVersion=\"2.0\"/>").is_err());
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
