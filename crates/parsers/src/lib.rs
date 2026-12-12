//! Pure log parsers. Built natively for tests and as `wasm32-unknown-unknown` for the host.
//!
//! WASM ABI: `alloc(len) -> ptr`, `parse(kind, ptr, len) -> (out_ptr << 32 | out_len)`;
//! the result is JSON. One fresh instance per call, so nothing is ever freed.
use std::collections::BTreeMap;
use wafl_core::{Kind, LogEvent, MemSample, SimSpeed};

fn hms(s: &str) -> Option<u32> {
    let mut it = s.split(':').map(|p| p.parse::<u32>().ok());
    Some(it.next()?? * 3600 + it.next()?? * 60 + it.next()??)
}

/// `HH:MM:SS rss=368Mo adresses32=1221Mo`; `t_s` counts from the first sample, midnight wrap handled.
pub fn parse_memlog(text: &str) -> Vec<MemSample> {
    let mut out = Vec::new();
    let (mut first, mut last, mut day) = (None, 0u32, 0u32);
    for l in text.lines() {
        let mut w = l.split_whitespace();
        let (Some(t), Some(r), Some(a)) = (w.next().and_then(hms), w.next(), w.next()) else { continue };
        let num = |x: &str, k: &str| x.strip_prefix(k)?.trim_end_matches("Mo").parse::<u32>().ok();
        let (Some(rss), Some(addr)) = (num(r, "rss="), num(a, "adresses32=")) else { continue };
        if t < last {
            day += 86400;
        }
        last = t;
        let t = t + day;
        let f = *first.get_or_insert(t);
        out.push(MemSample { t_s: t - f, rss_mb: rss, addr32_mb: addr });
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
            let heap = it.nth(1).and_then(|h| h.trim_end_matches('M').parse().ok());
            if let (Some(a), Some(b)) = (sess, game) {
                game_s = b;
                speed.push(SimSpeed { t_session_s: a, t_game_s: b, heap_mb: heap.unwrap_or(0.0) });
            }
        } else if l.contains("Invalid args to yield") {
            *ev.entry((game_s / 60, "invalid_yield")).or_default() += 1;
        }
    }
    let events = ev
        .into_iter()
        .map(|((m, c), n)| LogEvent { game_minute: m, category: c.into(), count: n })
        .collect();
    (speed, events)
}

fn run(kind: u32, text: &str) -> String {
    match kind {
        k if k == Kind::MemLog as u32 => serde_json::to_string(&parse_memlog(text)),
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
        let s = parse_memlog("23:59:30 rss=1Mo adresses32=2Mo\n00:00:30 rss=3Mo adresses32=4Mo\njunk\n");
        assert_eq!(s.iter().map(|m| m.t_s).collect::<Vec<_>>(), [0, 60]);
        assert_eq!(s[1].addr32_mb, 4);
    }

    #[test]
    fn gamelog() {
        let (s, e) = parse_gamelog(
            "debug: Session time: 00:08:32\tGame time: 00:01:42\tHeap: 768.0M / 695.8M\n\
             warning: Invalid args to yield(); expected tick count\n\
             warning: Invalid args to yield(); expected tick count\n",
        );
        assert_eq!((s[0].t_session_s, s[0].t_game_s, s[0].heap_mb), (512, 102, 768.0));
        assert_eq!((e[0].game_minute, e[0].count), (1, 2));
    }
}
