use crate::decode::{Rebuilder, TAG, wafllm_json};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// Tool version written in the report header.
pub const VERSION: &str = "1";

/// (thread key, title); keep in phase with `FinDePartie/TRI.md`.
const THREADS: &[(&str, &str)] = &[
    ("llm", "LLM Commander"),
    ("supply", "Réseau de ravitaillement"),
    ("cap", "Cap d'unités et Centre logistique"),
    ("research", "Recherche : Pacing et Station"),
    ("perf", "Perf et mémoire"),
    ("dl", "Hotfix Dark Legacy"),
    ("pack", "Pack complet et changelog"),
    ("i18n", "Coordinateur (traduction DarkSide)"),
    ("autre", "Non classé (reste dans le thread de tri)"),
];

/// First matching rule wins: our mods first, then generic signals.
const RULES: &[(&str, &str)] = &[
    ("llm", r"wafl ?llm|wafl_llm|llmbridge|llmcommander"),
    ("supply", r"\[supply|wafl_supplynetwork"),
    (
        "cap",
        r"\[evolvingcap|\[lobbypatch\]|wafl_evolving|wafl_darklegacylobbypatch|checkunitcap|refbtriedtokill",
    ),
    (
        "research",
        r"\[rppatch\]|rm rp diag|\[researchstation\]|wafl_research|mods[\\/]researchmode",
    ),
    (
        "perf",
        r"\[wafl perf\]|wafl_perf|tifmissilecruise09|invalid args to yield|emitter|nukeprojectile|mods[\\/](claret|reui|performance boost)|^reui\.",
    ),
    (
        "dl",
        r"\[wafl hotfix\]|\[dlaipatch\]|wafl_darklegacy|mods[\\/](darklegacy|legacyacu|strategic escalation)|\bm28",
    ),
    ("pack", r"desync|out of sync|wafl_order"),
    ("i18n", r"darkside ?i18n|wafl_darksidei18n"),
];

static RULE_RX: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|(t, r)| (*t, Regex::new(&format!("(?i){r}")).unwrap()))
        .collect()
});
static OWN_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(WAFL[^\]]*|Supply\w*|EvolvingCap\w*|ResearchStation|LobbyPatch|DLAIPatch|RPPatch)\]|WAFLLLM|RM rp diag|DarkSide i18n").unwrap()
});
static TIME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Session time: (\d+):(\d+):(\d+)\s+Game time: (\d+):(\d+):(\d+)\s+Heap: ([\d.]+)([MG]) / ([\d.]+)[MG]").unwrap()
});
static NOISE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(Blueprints Loading|SSB >>>|Hooked |DISK: )").unwrap());
static MOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^info:\s+"(.+?)"\s+v([\d.]+)\s+\(([^)]*)\)\s+by (.*)$"#).unwrap()
});
static LEVEL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(info|warning|debug|error|spew|log):\s?(.*)$").unwrap());
static FRAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+\S").unwrap());
static HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(at|0x)\s?[0-9a-f]{6,16}\b").unwrap());
static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+)?").unwrap());
static REUI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(ReUI\.\w+): \[[^\]]*\]").unwrap());
static KIND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""k":"([^"]+)""#).unwrap());
static MODDIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)mods[\\/]([^\\/]+)").unwrap());

fn hms(h: &str, m: &str, s: &str) -> u32 {
    let p = |x: &str| x.parse::<u32>().unwrap_or(0);
    p(h) * 3600 + p(m) * 60 + p(s)
}

fn fmt(t: Option<u32>) -> String {
    match t {
        None => "chargement".into(),
        Some(t) => format!("{}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60),
    }
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn normalize(msg: &str) -> String {
    let m = HEX.replace_all(msg, "$1 #");
    let m = NUM.replace_all(&m, "#");
    let m = REUI.replace(&m, "$1: [...]");
    cut(&m, 200)
}

fn classify(text: &str) -> &'static str {
    RULE_RX
        .iter()
        .find(|(_, rx)| rx.is_match(text))
        .map_or("autre", |(t, _)| t)
}

struct ErrorEntry {
    n: u32,
    first: Option<u32>,
    last: Option<u32>,
    thread: &'static str,
    example: String,
    frames: Vec<String>,
}

struct Own {
    n: u32,
    thread: &'static str,
    head: Vec<String>,
    tail: Vec<String>,
}

#[derive(Default)]
pub struct Report {
    mods: Vec<(String, String, String, String)>,
    /// (session_s, game_s, heap_mb)
    samples: Vec<(u32, u32, f32)>,
    errors: Vec<ErrorEntry>,
    err_idx: HashMap<String, usize>,
    own: Vec<(String, Own)>,
    game: Option<u32>,
    lines: usize,
    last_line: String,
    llm_kinds: Vec<(String, u32)>,
}

impl Report {
    fn add_error(&mut self, msg: &str, frames: &[String]) {
        if msg.is_empty() {
            return;
        }
        let frames: Vec<&String> = frames
            .iter()
            .filter(|f| !f.contains("stack traceback"))
            .collect();
        let frame = frames
            .iter()
            .map(|f| f.trim())
            .find(|f| !f.starts_with("[C]"))
            .unwrap_or("");
        let sig = format!("{} | {}", normalize(msg), normalize(frame));
        let i = match self.err_idx.get(&sig) {
            Some(&i) => i,
            None => {
                let all = format!(
                    "{msg}\n{}",
                    frames
                        .iter()
                        .map(|f| f.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                self.errors.push(ErrorEntry {
                    n: 0,
                    first: self.game,
                    last: self.game,
                    thread: classify(&all),
                    example: cut(msg, 300),
                    frames: frames.iter().take(4).map(|f| cut(f.trim(), 200)).collect(),
                });
                self.err_idx.insert(sig, self.errors.len() - 1);
                self.errors.len() - 1
            }
        };
        self.errors[i].n += 1;
        self.errors[i].last = self.game;
    }

    fn add_own(&mut self, text: &str) {
        let key = OWN_PREFIX
            .find(text)
            .map_or_else(|| cut(text, 20), |m| m.as_str().to_string());
        let i = match self.own.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                self.own.push((
                    key,
                    Own {
                        n: 0,
                        thread: classify(text),
                        head: vec![],
                        tail: vec![],
                    },
                ));
                self.own.len() - 1
            }
        };
        let o = &mut self.own[i].1;
        o.n += 1;
        let line = format!("[{}] {}", fmt(self.game), cut(text, 240));
        if o.head.len() < 5 {
            o.head.push(line);
        } else {
            o.tail.push(line);
            if o.tail.len() > 3 {
                o.tail.remove(0);
            }
        }
    }
}

/// Parses a game log given as lines (`.gz` decompression and UTF-8 lossy decoding are the caller's job).
pub fn parse<'a>(lines: impl IntoIterator<Item = &'a str>) -> Report {
    let mut r = Report::default();
    let mut rb = Rebuilder::default();
    let mut in_mods = false;
    let (mut cur_msg, mut cur_frames, mut cur_is_err): (Option<String>, Vec<String>, bool) =
        (None, vec![], false);
    for raw in lines {
        r.lines += 1;
        let mut line = raw.trim_end_matches(['\n', '\r']).to_string();
        if line.contains(TAG) {
            if let Some(j) = wafllm_json(&line, &mut rb) {
                let i = line.find(TAG).unwrap();
                line = format!("{}{TAG}{j}", &line[..i]);
                let k = KIND
                    .captures(&j)
                    .map_or("?", |c| c.get(1).unwrap().as_str());
                match r.llm_kinds.iter_mut().find(|(n, _)| n == k) {
                    Some(e) => e.1 += 1,
                    None => r.llm_kinds.push((k.to_string(), 1)),
                }
            }
        }
        if !line.trim().is_empty() {
            r.last_line = line.clone();
        }
        if FRAME_RE.is_match(&line) && cur_msg.is_some() && !LEVEL_RE.is_match(&line) {
            if cur_frames.len() < 12 {
                cur_frames.push(line.clone());
            }
            continue;
        }
        let Some(m) = LEVEL_RE.captures(&line) else {
            continue;
        };
        let level = m[1].to_lowercase();
        let text = m.get(2).unwrap().as_str().to_string();
        // M28 writes its own call stack as `warning:   ...file.lua(n)` lines.
        if cur_is_err
            && level == "warning"
            && (text.chars().next().is_some_and(char::is_whitespace)
                || text.starts_with("stack traceback"))
        {
            if cur_frames.len() < 12 {
                cur_frames.push(text);
            }
            continue;
        }
        if cur_is_err {
            if let Some(msg) = &cur_msg {
                r.add_error(msg, &cur_frames);
            }
        }
        if NOISE.is_match(&text) {
            (cur_msg, cur_frames, cur_is_err) = (None, vec![], false);
            continue;
        }
        cur_msg = Some(text.clone());
        cur_frames = vec![];
        cur_is_err = level == "warning" || level == "error";
        if text.starts_with("Active ") && text.contains("mods") {
            in_mods = true;
            continue;
        }
        if in_mods {
            if let Some(mm) = MOD_RE.captures(&line) {
                let g = (
                    mm[1].to_string(),
                    mm[2].to_string(),
                    mm[3].to_string(),
                    mm[4].to_string(),
                );
                if !r.mods.contains(&g) {
                    r.mods.push(g);
                }
                continue;
            }
            in_mods = false;
        }
        if let Some(t) = TIME_RE.captures(&text) {
            let g = hms(&t[4], &t[5], &t[6]);
            r.game = Some(g);
            let heap = t[7].parse::<f32>().unwrap_or(0.0) * if &t[8] == "G" { 1024.0 } else { 1.0 };
            r.samples.push((hms(&t[1], &t[2], &t[3]), g, heap));
            cur_is_err = false;
            continue;
        }
        if OWN_PREFIX.is_match(&text) {
            r.add_own(&text);
        }
    }
    if cur_is_err {
        if let Some(msg) = &cur_msg {
            r.add_error(msg, &cur_frames);
        }
    }
    r
}

/// Average speed (game time / real time) per slice of `step` game seconds.
fn speed_table(s: &[(u32, u32, f32)], step: u32) -> Vec<(u32, u32, f64, f32)> {
    let row = |a: &(u32, u32, f32), b: &(u32, u32, f32)| {
        let ds = b.0 as f64 - a.0 as f64;
        (
            a.1,
            b.1,
            if ds > 0.0 {
                (b.1 - a.1) as f64 / ds
            } else {
                0.0
            },
            b.2,
        )
    };
    let (mut rows, mut start) = (vec![], None);
    for x in s.iter().filter(|x| x.1 > 0) {
        match start {
            None => start = Some(x),
            Some(a) if x.1 - a.1 >= step => {
                rows.push(row(a, x));
                start = Some(x);
            }
            _ => {}
        }
    }
    if let (Some(a), Some(l)) = (start, s.last()) {
        if l.1 > a.1 {
            rows.push(row(a, l));
        }
    }
    rows
}

/// Markdown report. `name` = game id or file name, `mem` = fa-mem.log name, only mentioned.
pub fn render(r: &Report, name: &str, mem: Option<&str>) -> String {
    let mut o: Vec<String> = vec![
        format!("# Tri de fin de partie {name}"),
        String::new(),
        format!(
            "_wafl-reporting triage v{VERSION}, {} lignes lues._",
            r.lines
        ),
        String::new(),
        "## Mods actifs".into(),
        String::new(),
    ];
    let is_wafl = |m: &&(String, String, String, String)| {
        m.2.to_lowercase().contains("wafl") || m.0.starts_with("[WAFL]")
    };
    let wafl: Vec<_> = r.mods.iter().filter(is_wafl).collect();
    if wafl.is_empty() {
        o.push("- (aucun mod WAFL trouvé)".into());
    }
    o.extend(wafl.iter().map(|m| format!("- {} v{}", m.0, m.1)));
    let others: Vec<_> = r.mods.iter().filter(|m| !is_wafl(m)).collect();
    if !others.is_empty() {
        o.push(format!(
            "- Autres : {}",
            others
                .iter()
                .map(|m| format!("{} v{}", m.0, m.1))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    o.extend(["".into(), "## Vitesse et mémoire".into(), "".into()]);
    if let Some(last) = r.samples.last() {
        o.push(format!(
            "Fin du log : jeu {}, heap {:.0} Mo. Dernière ligne : `{}`",
            fmt(Some(last.1)),
            last.2,
            cut(r.last_line.trim(), 160)
        ));
        o.extend([
            "".into(),
            "| Jeu | Vitesse | Heap (Mo) |".into(),
            "|---|---|---|".into(),
        ]);
        for (a, b, v, h) in speed_table(&r.samples, 600) {
            o.push(format!(
                "| {} → {} | {:.2}x | {:.0} |",
                fmt(Some(a)),
                fmt(Some(b)),
                v,
                h
            ));
        }
    } else {
        o.push("Aucune ligne « Session time / Game time ».".into());
    }
    if let Some(m) = mem {
        o.extend([
            "".into(),
            format!("fa-mem.log fourni : `{m}` (pour Mod perf)."),
        ]);
    }
    let mut errs: Vec<&ErrorEntry> = r.errors.iter().collect();
    errs.sort_by(|a, b| b.n.cmp(&a.n));
    for (key, title) in THREADS {
        let es: Vec<&&ErrorEntry> = errs.iter().filter(|e| e.thread == *key).collect();
        let owns: Vec<&(String, Own)> = r.own.iter().filter(|(_, x)| x.thread == *key).collect();
        if es.is_empty() && owns.is_empty() {
            continue;
        }
        o.extend(["".into(), format!("## → {title}"), "".into()]);
        if *key == "autre" && !es.is_empty() {
            let mut src: BTreeMap<String, u32> = BTreeMap::new();
            for e in &es {
                let hay = format!("{} {}", e.example, e.frames.join(" "));
                let set: std::collections::BTreeSet<String> = MODDIR
                    .captures_iter(&hay)
                    .map(|c| c[1].to_lowercase())
                    .collect();
                for m in set {
                    *src.entry(m).or_default() += e.n;
                }
            }
            if !src.is_empty() {
                let mut v: Vec<_> = src.into_iter().collect();
                v.sort_by(|a, b| b.1.cmp(&a.1));
                o.extend([
                    "".into(),
                    format!(
                        "Mods cités dans ces erreurs : {}",
                        v.iter()
                            .take(12)
                            .map(|(k, n)| format!("{k} ({n})"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ]);
            }
        }
        if !es.is_empty() {
            o.push(format!(
                "Erreurs : {} sortes, {} occurrences.",
                es.len(),
                es.iter().map(|e| e.n).sum::<u32>()
            ));
            for e in es.iter().take(8) {
                o.push(format!(
                    "- **{}×** (jeu {} → {}) `{}`",
                    e.n,
                    fmt(e.first),
                    fmt(e.last),
                    e.example
                ));
                o.extend(e.frames.iter().take(2).map(|f| format!("  - `{f}`")));
            }
            if es.len() > 8 {
                o.push(format!(
                    "- … {} autres sortes, {} occurrences",
                    es.len() - 8,
                    es[8..].iter().map(|e| e.n).sum::<u32>()
                ));
            }
        }
        if *key == "llm" && !r.llm_kinds.is_empty() {
            let mut v: Vec<_> = r.llm_kinds.iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1)); // stable: ties keep first-seen order
            o.extend([
                format!(
                    "Événements WAFLLLM décodés (base 52) : {}",
                    v.iter()
                        .take(12)
                        .map(|(k, n)| format!("{k} {n}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "".into(),
            ]);
        }
        for (k, x) in owns {
            o.extend([
                "".into(),
                format!("Diagnostic `{k}` : {} lignes.", x.n),
                "```".into(),
            ]);
            o.extend(x.head.iter().cloned());
            if !x.tail.is_empty() {
                o.push("…".into());
                o.extend(x.tail.iter().cloned());
            }
            o.push("```".into());
        }
    }
    o.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "info: Active (enabled) mods:\n\
info: \"[WAFL] Perf\" v06 (wafl) by Wafèlmolt\n\
info: \"Other\" v1 (x) by y\n\
debug: Session time: 00:01:30\tGame time: 00:00:00\tHeap: 608.0M / 586.9M\n\
debug: Session time: 00:12:00\tGame time: 00:10:30\tHeap: 1.0G / 1.0G\n\
debug: Session time: 00:23:00\tGame time: 00:21:30\tHeap: 1.125G / 1.0G\n\
warning: [WAFL Perf] boom 12\n\
warning: [WAFL Perf] boom 34\n\
warning: Something at 0xdeadbeef\n\
\tstack traceback:\n\
\t\tmods/legacyacu/x.lua(3)\n";

    #[test]
    fn report_sections() {
        let r = parse(LOG.lines());
        let md = render(&r, "1", Some("fa-mem.log"));
        assert!(md.contains("- [WAFL] Perf v06"), "{md}");
        assert!(md.contains("- Autres : Other v1"));
        assert!(md.contains("1152 |"));
        assert!(md.contains("## → Perf et mémoire"));
        assert!(md.contains("**2×**"), "{md}");
        assert!(md.contains("## → Hotfix Dark Legacy"));
    }

    #[test]
    fn speed_slices() {
        let t = speed_table(
            &[
                (90, 0, 1.0),
                (100, 8, 1.0),
                (700, 610, 2.0),
                (800, 700, 3.0),
            ],
            600,
        );
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].0, t[0].1), (8, 610));
    }
}
