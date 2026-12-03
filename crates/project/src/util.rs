//! Small helpers for reading Loro values the way the page does (JavaScript's rules for truthiness,
//! rounding and the validators in peer.ts).
use crate::peer::PEER;
use crate::schema::{self, S};
use loro::LoroValue;
use serde_json::Value;

pub type V = LoroValue;

pub fn mget<'a>(v: &'a V, k: &str) -> Option<&'a V> {
    if let V::Map(m) = v { m.get(k) } else { None }
}
pub fn mkeys(v: &V) -> Vec<&String> {
    if let V::Map(m) = v { m.iter().map(|(k, _)| k).collect() } else { vec![] }
}
pub fn is_map(v: Option<&V>) -> bool { matches!(v, Some(V::Map(_))) }
pub fn json(v: &V) -> Value { serde_json::to_value(v).unwrap_or(Value::Null) }
pub fn num(v: Option<&V>) -> Option<f64> {
    match v? { V::Double(d) => Some(*d), V::I64(i) => Some(*i as f64), _ => None }
}
pub fn text(v: Option<&V>) -> Option<String> {
    if let V::String(s) = v? { Some(s.to_string()) } else { None }
}
/// `x === true`.
pub fn is_true(v: Option<&V>) -> bool { matches!(v, Some(V::Bool(true))) }
/// JavaScript truthiness.
pub fn truthy(v: Option<&V>) -> bool {
    match v {
        None | Some(V::Null) => false,
        Some(V::Bool(b)) => *b,
        Some(V::Double(d)) => *d != 0.0 && !d.is_nan(),
        Some(V::I64(i)) => *i != 0,
        Some(V::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
pub fn js_round(x: f64) -> f64 { (x + 0.5).floor() }
/// `peer.or(schema, value, fallback)`: the checked value, or None for the fallback.
pub fn or(s: &S, v: Option<&V>) -> Option<Value> {
    schema::or_lv(s, v)
}
pub fn or_str(v: Option<&V>) -> Option<String> {
    match v? { V::String(s) => Some(s.to_string()), _ => None }
}
pub fn or_num(v: Option<&V>) -> Option<f64> { num(v) }
pub fn or_int(v: Option<&V>) -> Option<i64> {
    let f = num(v)?;
    if f.fract() == 0.0 && f.abs() < 9e15 { Some(f as i64) } else { None }
}
pub fn or_bool(v: Option<&V>) -> Option<bool> { if let V::Bool(b) = v? { Some(*b) } else { None } }
pub fn or_unit(v: Option<&V>) -> Option<f64> {
    let f = num(v)?;
    (0.0..=1.0).contains(&f).then_some(f)
}
pub fn or_pan(v: Option<&V>) -> Option<f64> {
    let f = num(v)?;
    (-1.0..=1.0).contains(&f).then_some(f)
}
pub fn or_bpm(v: Option<&V>) -> Option<f64> {
    let f = num(v)?;
    (20.0..=999.0).contains(&f).then_some(f)
}
pub fn or_sha(v: Option<&V>) -> Option<String> {
    let s = or_str(v)?;
    schema::is_sha(&s).then_some(s)
}
pub fn peer() -> &'static crate::peer::Peer { &PEER }
pub fn utf16_prefix(s: &str, n: usize) -> String {
    if s.encode_utf16().count() <= n { return s.to_string(); }
    let units: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&units)
}
pub fn sorted_cmp(a: f64, b: f64) -> std::cmp::Ordering { a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal) }

/// A random version 4 UUID, as a project's id is written in a `.togeda`.
pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("random");
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Milliseconds since the Unix epoch (the clock a project's `at` times use).
pub fn now_ms() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64) }
/// Lowercase hex of bytes.
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
/// Base64 (standard, padded).
pub fn b64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { if i <= c.len() { o.push(T[(v >> (18 - 6 * i) & 63) as usize] as char); } else { o.push('='); } }
    }
    o
}
/// Base64 (standard, padding optional) back to bytes; None on anything else.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    // Stops at the first '=' (padding ends the data), as the CLI's own decoder did.
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, b'=' => break, _ => return None } as u32;
        acc = acc << 6 | v; bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    Some(out)
}

/// "1 file", "3 files": `n` and the word, with an "s" unless there is one.
pub fn plural(n: usize, one: &str) -> String { format!("{n} {one}{}", plural_s(n)) }
/// "" for one, else "s".
pub fn plural_s(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }

/// A file name nothing in `dir` has: `name`, then "stem 2.ext", "stem 3.ext"… (nothing is written over).
pub fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let (stem, ext) = match name.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")), _ => (name.to_string(), String::new()) };
    (1..).map(|k| dir.join(if k == 1 { name.to_string() } else { format!("{stem} {k}{ext}") })).find(|p| !p.exists()).expect("a free name")
}

/// A folder name nothing in `root` has: `base`, then "base 2", "base 3"…
pub fn free_dir(root: &std::path::Path, base: &str) -> std::path::PathBuf {
    (1..).map(|k| root.join(if k == 1 { base.to_string() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name")
}
