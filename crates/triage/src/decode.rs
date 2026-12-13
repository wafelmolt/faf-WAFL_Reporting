//! Decoder of the `WAFLLLM Z<letters>` (base 52) and `WAFLLLM Y...` (state packets, full/delta, optional LZ)
//! lines written by the LLM Commander mod (same format and rules as `bridge/src/packet.rs`; port of `wafl_decode.py`).
use serde_json::{Map, Value};

pub const TAG: &str = "WAFLLLM ";

fn alpha(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a') as u32 + 26),
        _ => None,
    }
}

/// 5 letters -> 3 bytes; trailing NUL padding removed.
pub fn decode_letters(letters: &str) -> Option<Vec<u8>> {
    let b = letters.as_bytes();
    if b.len() % 5 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(b.len() / 5 * 3);
    for ch in b.chunks(5) {
        let mut v = 0u32;
        for &c in ch {
            v = v * 52 + alpha(c)?;
        }
        out.extend_from_slice(&[(v >> 16 & 255) as u8, (v >> 8 & 255) as u8, (v & 255) as u8]);
    }
    while out.last() == Some(&0) {
        out.pop();
    }
    Some(out)
}

pub fn lz_decode(b: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut i) = (Vec::new(), 0usize);
    while i < b.len() {
        let t = b[i] as usize;
        i += 1;
        if t < 128 {
            out.extend_from_slice(b.get(i..i + t + 1).unwrap_or(&b[i.min(b.len())..]));
            i += t + 1;
        } else {
            let off = *b.get(i)? as usize * 256 + *b.get(i + 1)? as usize;
            i += 2;
            if off == 0 || off > out.len() {
                return None;
            }
            for _ in 0..t - 125 {
                out.push(out[out.len() - off]);
            }
        }
    }
    Some(out)
}

fn apply_patch(base: Value, patch: &Value) -> Option<Value> {
    let Value::Object(p) = patch else {
        return Some(patch.clone());
    };
    if p.contains_key("~a") {
        let mut base = base;
        for (k, v) in p {
            if k == "~a" {
                continue;
            }
            let i: usize = k.parse().ok()?;
            if let Value::Array(a) = &mut base {
                if 0 < i && i <= a.len() {
                    let old = std::mem::take(&mut a[i - 1]);
                    a[i - 1] = apply_patch(old, v)?;
                }
            }
        }
        return Some(base);
    }
    if !p.contains_key("~") {
        return Some(patch.clone());
    }
    let mut m = match base {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    if let Some(Value::Array(del)) = p.get("~") {
        for k in del.iter().filter_map(Value::as_str) {
            m.shift_remove(k);
        }
    }
    for (k, v) in p {
        if k != "~" {
            // keeps the key position (like a Python dict assignment)
            let old = m.get_mut(k).map(std::mem::take).unwrap_or(Value::Null);
            m.insert(k.clone(), apply_patch(old, v)?);
        }
    }
    Some(Value::Object(m))
}

/// Rebuilds the full state from `Y` packets (no state until a gap is filled by a full packet).
#[derive(Default)]
pub struct Rebuilder {
    state: Option<Value>,
    seq: u32,
}

impl Rebuilder {
    fn handle(&mut self, payload: &str) -> Option<String> {
        let b = payload.as_bytes();
        let seq = alpha(*b.get(2)?)? * 52 + alpha(*b.get(3)?)?;
        let mut body = decode_letters(payload.get(4..)?)?;
        if b[1] == b'L' {
            body = lz_decode(&body)?;
        }
        let v: Value = serde_json::from_slice(&body).ok()?;
        if b[0] == b'D' {
            if self.state.is_none() || seq != (self.seq + 1) % 2704 {
                self.state = None;
                return None;
            }
            self.state = Some(apply_patch(self.state.take()?, &v)?);
        } else {
            self.state = Some(v);
        }
        self.seq = seq;
        let mut out = self.state.clone()?;
        if let Value::Object(m) = &mut out {
            for key in ["armies", "intel"] {
                if let Some(Value::Object(o)) = m.get(key) {
                    let mut kv: Vec<(i64, &Value)> = o
                        .iter()
                        .map(|(k, v)| Some((k.parse().ok()?, v)))
                        .collect::<Option<_>>()?;
                    kv.sort_by_key(|x| x.0);
                    let arr = Value::Array(kv.into_iter().map(|x| x.1.clone()).collect());
                    m.insert(key.into(), arr);
                }
            }
            m.insert("k".into(), "state".into());
        }
        serde_json::to_string(&out).ok()
    }
}

/// JSON of a line (old `WAFLLLM {` or new `WAFLLLM Z`/`Y`); `None` if it is not a (decodable) mod line.
pub fn wafllm_json(line: &str, rb: &mut Rebuilder) -> Option<String> {
    let i = line.find(TAG)?;
    let payload = line[i + TAG.len()..].trim();
    if let Some(z) = payload.strip_prefix('Z') {
        return String::from_utf8(decode_letters(z)?).ok();
    }
    if let Some(y) = payload.strip_prefix('Y') {
        return rb.handle(y);
    }
    payload.starts_with('{').then(|| payload.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(b: &[u8]) -> String {
        let a = |i: u32| {
            (if i < 26 {
                b'A' + i as u8
            } else {
                b'a' + (i - 26) as u8
            }) as char
        };
        let mut s = String::new();
        for ch in b.chunks(3) {
            let mut v = 0u32;
            for i in 0..3 {
                v = v << 8 | *ch.get(i).unwrap_or(&0) as u32;
            }
            let mut d = [0u32; 5];
            for x in d.iter_mut().rev() {
                *x = v % 52;
                v /= 52;
            }
            s.extend(d.iter().map(|&x| a(x)));
        }
        s
    }

    #[test]
    fn letters_roundtrip() {
        let j = r#"{"k":"x","v":1}"#;
        let mut rb = Rebuilder::default();
        let line = format!("info: WAFLLLM Z{}", enc(j.as_bytes()));
        assert_eq!(wafllm_json(&line, &mut rb).as_deref(), Some(j));
        assert_eq!(
            wafllm_json("WAFLLLM {\"a\":1}", &mut rb).as_deref(),
            Some("{\"a\":1}")
        );
        assert_eq!(wafllm_json("WAFLLLM Zabc", &mut rb), None);
        assert_eq!(wafllm_json("no tag", &mut rb), None);
    }

    #[test]
    fn lz_literal_and_copy() {
        // literal "abc" (len-1 = 2), then copy 4 bytes from offset 3 (t = 125 + 4)
        assert_eq!(
            lz_decode(&[2, b'a', b'b', b'c', 129, 0, 3]).unwrap(),
            b"abcabca"
        );
        assert!(lz_decode(&[129, 0, 3]).is_none());
    }

    #[test]
    fn full_then_delta_state() {
        let mut rb = Rebuilder::default();
        let full = format!(
            "YFN{}{}",
            "AA",
            enc(br#"{"armies":{"2":{"n":"b"},"1":{"n":"a"}},"t":1}"#)
        );
        let out = wafllm_json(&format!("WAFLLLM {full}"), &mut rb).unwrap();
        assert_eq!(out, r#"{"armies":[{"n":"a"},{"n":"b"}],"t":1,"k":"state"}"#);
        let delta = format!("YDN{}{}", "AB", enc(br#"{"t":2,"~":["armies"]}"#));
        let out = wafllm_json(&format!("WAFLLLM {delta}"), &mut rb).unwrap();
        assert_eq!(out, r#"{"t":2,"k":"state"}"#);
        // sequence gap: delta dropped
        let gap = format!("YDN{}{}", "AD", enc(br#"{"t":3,"~":[]}"#));
        assert_eq!(wafllm_json(&format!("WAFLLLM {gap}"), &mut rb), None);
    }
}
