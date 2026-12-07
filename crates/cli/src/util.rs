//! Small helpers shared by the commands: JavaScript-flavored numbers and dates, paths, ids.
use std::path::{Component, Path, PathBuf};

pub use togeda_project::util::now_ms;
pub use togeda_project::util::js_round;

/// `x.toFixed(d)`: the exact binary value rounded half up (Rust's `{:.d}` rounds half to even), "-0.0" never.
pub fn to_fixed(x: f64, d: usize) -> String {
    if !x.is_finite() { return if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }; }
    let neg = x < 0.0;
    // Rust's `{:.d}` is exact and differs from JS only on exact ties (it rounds those to even). A tie at d decimals
    // needs |x| * 2^(d+1) to be an integer while x is not one; anything else can take the fast path.
    if d <= 20 && x.abs() < 1e21 && (x.fract() == 0.0 || (x.abs() * 2f64.powi(d as i32 + 1)).fract() != 0.0) {
        return finish(format!("{:.*}", d, x.abs()), neg);
    }
    to_fixed_slow(x, d)
}
/// Puts the sign back unless the text is all zeros ("-0.00" never).
fn finish(mut s: String, neg: bool) -> String {
    if neg && s.bytes().any(|b| b != b'0' && b != b'.') { s.insert(0, '-'); }
    s
}
/// The exact-expansion path, which rounds ties up like JS.
fn to_fixed_slow(x: f64, d: usize) -> String {
    let neg = x < 0.0;
    let exact = format!("{:.60}", x.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes().take(d)).map(|b| b - b'0').collect();
    let next = frac.as_bytes().get(d).map_or(0, |b| b - b'0');
    if next >= 5 {
        let mut i = digits.len();
        loop {
            if i == 0 { digits.insert(0, 1); break; }
            i -= 1;
            if digits[i] == 9 { digits[i] = 0 } else { digits[i] += 1; break; }
        }
    }
    let ilen = digits.len() - d;
    let mut s: String = digits[..ilen].iter().map(|x| (b'0' + x) as char).collect();
    if d > 0 { s.push('.'); s.extend(digits[ilen..].iter().map(|x| (b'0' + x) as char)); }
    finish(s, neg)
}
/// `+(x).toFixed(d)`.
pub fn fixed_num(x: f64, d: usize) -> f64 { to_fixed(x, d).parse().unwrap_or(x) }
/// `Math.round(x * 10^d) / 10^d`.
pub fn round_to(x: f64, d: i32) -> f64 { let k = 10f64.powi(d); js_round(x * k) / k }
/// One, two or three decimals, as JavaScript's Math.round does them.
pub fn r1(x: f64) -> f64 { round_to(x, 1) }
pub fn r2(x: f64) -> f64 { round_to(x, 2) }
pub fn r3(x: f64) -> f64 { round_to(x, 3) }

// ---- dates ----
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
/// `new Date(ms).toISOString()`.
pub fn iso(ms: f64) -> String {
    let t = ms as i64;
    let (days, rem) = (t.div_euclid(86_400_000), t.rem_euclid(86_400_000));
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}
/// `Date.parse` for ISO dates and date-times (no zone: UTC here); None when it isn't one.
pub fn parse_iso(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once('T').or_else(|| s.split_once(' ')).unwrap_or((s, ""));
    let mut d = date.split('-');
    let (y, m, dd): (i64, u32, u32) = (d.next()?.parse().ok()?, d.next().unwrap_or("1").parse().ok()?, d.next().unwrap_or("1").parse().ok()?);
    if d.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&dd) { return None; }
    let mut secs = 0.0;
    if !time.is_empty() {
        let mut p = time.split(':');
        let h: f64 = p.next()?.parse().ok()?;
        let mi: f64 = p.next().unwrap_or("0").parse().ok()?;
        let se: f64 = p.next().unwrap_or("0").parse().ok()?;
        secs = h * 3600.0 + mi * 60.0 + se;
    }
    Some(days_from_civil(y, m, dd) as f64 * 86400.0 * 1000.0 + secs * 1000.0)
}

// ---- paths ----
/// `path.resolve`: absolute and normalized (no symlinks followed).
pub fn resolve(p: &str) -> PathBuf {
    let p = Path::new(p);
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c { Component::ParentDir => { out.pop(); } Component::CurDir => {} c => out.push(c.as_os_str()) }
    }
    out
}
pub fn basename(p: &Path) -> String { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }
pub fn stem(p: &Path) -> String { p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }
pub use togeda_project::util::uuid_v4 as uuid;
pub use togeda_project::util::hex;
pub use togeda_project::audio::sha256_hex;

/// JavaScript's `Number(text)`: trimmed, "" is 0, 0x/0o/0b prefixes, else a decimal; NaN when it isn't a number.
pub fn js_number(t: &str) -> f64 {
    let t = t.trim();
    if t.is_empty() { return 0.0; }
    let radix = |p: &str, r: u32| t.strip_prefix(p).or_else(|| t.strip_prefix(&p.to_uppercase())).map(|d| if d.is_empty() { f64::NAN } else { u64::from_str_radix(d, r).map_or(f64::NAN, |v| v as f64) });
    if let Some(v) = radix("0x", 16).or_else(|| radix("0o", 8)).or_else(|| radix("0b", 2)) { return v; }
    if t == "Infinity" || t == "+Infinity" { return f64::INFINITY; }
    if t == "-Infinity" { return f64::NEG_INFINITY; }
    let ok = t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if !ok { return f64::NAN; }
    t.parse::<f64>().unwrap_or(f64::NAN)
}
/// togeda.ts `num(v, what)`: a finite number or "what: a number, not "v"".
pub fn num_of(v: &str, what: &str) -> anyhow::Result<f64> {
    let n = js_number(v);
    if n.is_finite() { Ok(n) } else { Err(usage(format!("{what}: a number, not \"{v}\""))) }
}

/// A typed value inside its range, else a usage error naming the range ("volume is -144 to +12 dB"): values are refused, never clamped.
pub fn within(v: f64, lo: f64, hi: f64, what: &str, unit: &str) -> anyhow::Result<f64> {
    if v >= lo && v <= hi { return Ok(v); }
    let f = |x: f64| if lo < 0.0 && x > 0.0 && unit == " dB" { format!("+{}", fmt_range(x)) } else { fmt_range(x) };
    Err(usage(format!("{what} is {} to {}{unit}", f(lo), f(hi))))
}
fn fmt_range(x: f64) -> String { if x == x.trunc() { format!("{}", x as i64) } else { format!("{x}") } }

/// The name a new track gets: itself when free, else the next free number ("Kick" gives "Kick 2", then "Kick 3").
/// Names count as taken whatever their case, so one name finds one track.
pub fn free_track_name(s: &togeda_project::Song, name: &str) -> String {
    let taken = |n: &str| s.tracks.iter().chain(s.returns.iter()).any(|t| t.name.to_lowercase() == n.to_lowercase());
    if !taken(name) { return name.to_string(); }
    let (base, start) = match name.rsplit_once(' ').and_then(|(b, n)| n.parse::<u32>().ok().filter(|k| *k >= 2 && !b.is_empty()).map(|k| (b, k + 1))) { Some(x) => x, None => (name, 2) };
    (start..).map(|k| format!("{base} {k}")).find(|n| !taken(n)).unwrap()
}
/// A new return's name: "Return A" to "Return D", the first letter no return has.
pub fn free_return_name(s: &togeda_project::Song) -> String {
    let name = ["A", "B", "C", "D"].iter().map(|l| format!("Return {l}")).find(|n| !s.returns.iter().any(|r| r.name.to_lowercase() == n.to_lowercase())).unwrap_or_else(|| "Return".into());
    free_track_name(s, &name)
}

/// Text a `togeda serve` request carried as the command's standard input (None: read the real one).
pub static STDIN_GIVEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The command's standard input, whole: what a serve request handed over, else the process's own.
pub fn read_stdin() -> std::io::Result<String> {
    use std::io::Read;
    if let Some(t) = STDIN_GIVEN.lock().ok().and_then(|g| g.clone()) { return Ok(t); }
    let mut t = String::new();
    std::io::stdin().read_to_string(&mut t)?;
    Ok(t)
}
/// Set while `togeda serve` runs commands: an opened project is freed after its command (a one-shot run leaves it to the OS).
pub static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// SHA-1 (the WebSocket handshake's accept value, serve's note names; not for anything secret).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend(((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | (!b & d), 0x5A827999u32), 20..=39 => (b ^ c ^ d, 0x6ED9EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC), _ => (b ^ c ^ d, 0xCA62C1D6) };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) { *x = x.wrapping_add(y); }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() { out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes()); }
    out
}
/// SHA-1 as lowercase hex (the names of serve's notes and its settings key; not for anything secret).
pub fn sha1_hex(data: &[u8]) -> String { sha1(data).iter().map(|x| format!("{x:02x}")).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha1_known() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    fn same(x: f64, d: usize) {
        let a = to_fixed(x, d);
        let b = if x.is_finite() { to_fixed_slow(x, d) } else { a.clone() };
        assert_eq!(a, b, "to_fixed({x:?}, {d})");
    }

    #[test]
    fn to_fixed_fast_path_matches_slow_path() {
        let edge = [0.5, 1.5, 2.5, 0.125, 0.375, 1.005, 8.345, -0.0, 0.0, -0.4, -0.5, 1e21, -1e21, 1e20, 123456789.125, 5e-324, 1e-300, -1e-10, 0.995, 9.995, 99.5, 0.05, 0.25, 2.675, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, f64::MIN_POSITIVE];
        for x in edge { for d in 0..=6 { same(x, d); } }
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(-0.4, 0), "0");
        assert_eq!(to_fixed(-0.5, 0), "-1");
        assert_eq!(to_fixed(0.125, 2), "0.13");
        let mut s = 0x9E3779B97F4A7C15u64;
        let mut next = move || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
        for i in 0..300_000u32 {
            let r = next();
            let unit = (r >> 11) as f64 / (1u64 << 53) as f64;
            let sign = if r & 1 == 0 { 1.0 } else { -1.0 };
            let x = match i % 6 {
                0 => unit * 2.0 - 1.0,
                1 => unit * 1000.0,
                2 => unit * 1e9,
                3 => (r % 100_000) as f64 / 8.0,            // many exact ties
                4 => ((r >> 8) % 1_000_000) as f64 / 1024.0, // dyadic fractions
                _ => f64::from_bits(next() & 0x7FEF_FFFF_FFFF_FFFF), // any magnitude
            };
            same(sign * x, (r >> 40) as usize % 7);
        }
    }
}

/// A usage error: bad or missing arguments, exit 2 (errors.ts `CliError("usage")`).
pub fn usage(m: impl Into<String>) -> anyhow::Error { crate::ops_project::CliError("usage", m.into()).into() }

thread_local! { static NOTHING: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
/// A command that wrote nothing says why in its own words (COM-9): the text is its result, and when the run saves
/// nothing `main` fails with this reason instead of the general `nothing changed`.
pub fn nothing_because(why: String) -> anyhow::Result<crate::Out> { NOTHING.with(|n| *n.borrow_mut() = Some(why.clone())); Ok(crate::ops_core::Out::Text(why)) }
/// The reason a command gave for writing nothing (taken once), else the general line.
pub fn nothing_reason() -> String { NOTHING.with(|n| n.borrow_mut().take()).unwrap_or_else(|| "nothing changed (the same value)".into()) }

/// A 32-bit float WAV at 48 kHz from planar channels, with `chunk` (a bext, say) before the data: nothing past full
/// scale is clipped.
pub fn float_wav(chs: &[Vec<f32>], chunk: &[u8]) -> Vec<u8> {
    let (k, n) = (chs.len(), chs[0].len());
    let data = n * 4 * k;
    let mut b = Vec::with_capacity(44 + chunk.len() + data);
    b.extend(b"RIFF"); b.extend(((36 + chunk.len() + data) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend((k as u16).to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend((48000u32 * 4 * k as u32).to_le_bytes()); b.extend((4 * k as u16).to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(chunk);
    b.extend(b"data"); b.extend((data as u32).to_le_bytes());
    for i in 0..n { for c in chs { b.extend(c[i].to_le_bytes()); } }
    b
}

/// The items in their first order, each once.
pub fn uniq(v: impl Iterator<Item = String>) -> Vec<String> { let mut o: Vec<String> = vec![]; for x in v { if !o.contains(&x) { o.push(x); } } o }
/// `padEnd`: spaces after `t` up to `n` UTF-16 units.
pub fn pad_end(t: &str, n: usize) -> String { let l = t.encode_utf16().count(); if l >= n { t.to_string() } else { format!("{t}{}", " ".repeat(n - l)) } }
pub fn utf16_len(s: &str) -> usize { s.encode_utf16().count() }
/// A name made safe for a file: the characters a Mac or Windows folder refuses become spaces.
pub fn safe_file(n: &str) -> String { n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect() }
pub fn is_link(v: &str) -> bool { let l = v.to_lowercase(); l.starts_with("http://") || l.starts_with("https://") }
/// A JSON array of numbers (anything else NaN), empty when it isn't one.
pub fn nums(v: Option<&serde_json::Value>) -> Vec<f64> { v.and_then(serde_json::Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() }

/// One of togeda's own programs: `env` when set (empty: none), else beside this togeda (the app's Helpers/cli, the npm
/// package; the ~/.togeda/bin link followed), else a build folder of this checkout.
pub fn find_tool(env: &str, name: &str) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    if let Ok(p) = std::env::var(env) { return (!p.is_empty()).then(|| PathBuf::from(p)); }
    let name = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let beside = std::env::current_exe().ok().map(|e| e.canonicalize().unwrap_or(e)).and_then(|e| e.parent().map(|d| d.join(&name)));
    beside.into_iter().chain(["build-bridge", "build", "build/Release"].map(|d| root.join(d).join(&name))).find(|p| p.is_file())
}
