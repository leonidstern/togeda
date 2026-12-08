//! A theme's seeds become its colors here, in the app (Leo 2026-12-08, "add this to theme in settings"): the same
//! derivation as design/tokens.mjs's `themeCols`/`themeData` and design/oklch.mjs, number for number, so Settings ›
//! Theme can make a theme on any Mac with no repository and no Node. design/tokens.json is built in; a test holds every
//! theme here to theme.rs's THEMES (which tokens.mjs writes), and, where Node is there, every start to tokens.mjs too.
use serde_json::{Map, Value};
use std::sync::OnceLock;

/// design/tokens.json as this build has it.
pub const TOKENS_JSON: &str = include_str!("../../../../design/tokens.json");
/// It, read once.
pub fn tokens() -> &'static Value {
    static T: OnceLock<Value> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(TOKENS_JSON).unwrap_or(Value::Null))
}

/// One color token as a theme has it: sRGB, alpha, and Display P3 numbers for a wide one.
#[derive(Clone, Debug, PartialEq)]
pub struct OutCol { pub rgb: u32, pub a: f32, pub wide: Option<[f32; 3]> }
/// A theme as the app takes it (tokens.mjs `--theme` prints the same).
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub name: String,
    pub light: bool,
    pub ink: f32,
    pub picked: f32,
    pub note: f32,
    pub clip_name: f32,
    pub cols: Vec<OutCol>,
    pub tracks: Vec<(u32, u32)>,
    pub tracks_p3: Vec<[f32; 3]>,
}

// ---------- OKLCH (design/oklch.mjs) ----------
type V3 = [f64; 3];
fn mul(m: &[V3; 3], v: V3) -> V3 { [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]) }
const LAB_LMS: [V3; 3] = [[1.0, 0.3963377774, 0.2158037573], [1.0, -0.1055613458, -0.0638541728], [1.0, -0.0894841775, -1.291485548]];
const LMS_SRGB: [V3; 3] = [[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.707614701]];
const SRGB_P3: [V3; 3] = [[0.8224621209, 0.1775378791, 0.0], [0.0331941989, 0.9668058011, 0.0], [0.0170826307, 0.0723974407, 0.9105199286]];
fn encode(c: f64) -> f64 { if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }
fn decode(c: f64) -> f64 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }

/// `oklch(62.4% 0.206 255.5)` → [L 0..1, C, H], as oklch.mjs's `parse`.
pub fn parse(s: &str) -> Option<V3> {
    let s = s.trim().strip_prefix("oklch(")?.strip_suffix(')')?;
    let mut it = s.split_whitespace();
    let l: f64 = it.next()?.strip_suffix('%')?.parse().ok()?;
    let (c, h): (f64, f64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if it.next().is_some() || l < 0.0 || c < 0.0 || h < 0.0 { return None; }
    Some([l / 100.0, c, h])
}
fn lin_srgb([l, c, h]: V3) -> V3 {
    let h = h * std::f64::consts::PI / 180.0;
    mul(&LMS_SRGB, mul(&LAB_LMS, [l, c * h.cos(), c * h.sin()]).map(|v| v.powf(3.0)))
}
fn in_gamut(v: V3) -> bool { v.iter().all(|c| (-0.002..=1.002).contains(c)) }
/// Whether an oklch() is inside sRGB (a color on the edge, written to 0.0001, may land a hair past it).
fn in_srgb(p: V3) -> bool { in_gamut(lin_srgb(p).map(encode)) }
fn hex_of(p: V3) -> u32 {
    let [r, g, b] = lin_srgb(p).map(|c| (encode(c).clamp(0.0, 1.0) * 255.0).round() as u32);
    (r << 16) | (g << 8) | b
}
/// A token value (`oklch(…)` or `#rrggbb`) as sRGB.
fn hex(s: &str) -> u32 {
    if let Some(h) = s.strip_prefix('#') { return u32::from_str_radix(h, 16).unwrap_or(0); }
    parse(s).map_or(0, hex_of)
}
/// Display P3 numbers (0..1) of an oklch() or a hex.
fn p3(s: &str) -> [f32; 3] {
    let lin = match parse(s) {
        Some(p) => lin_srgb(p),
        None => { let h = hex(s); [16, 8, 0].map(|k| decode(((h >> k) & 255) as f64 / 255.0)) }
    };
    mul(&SRGB_P3, lin).map(|c| fixed(encode(c.max(0.0)).clamp(0.0, 1.0), 4) as f32)
}

/// JavaScript's `Number(x.toFixed(d))`: the nearest number with `d` decimals, a tie going away from zero (Rust's own
/// formatting breaks ties to even).
pub fn fixed(x: f64, d: usize) -> f64 {
    let exact = format!("{:.*}", d + 60, x.abs());
    let dot = exact.find('.').unwrap_or(exact.len());
    let rest = &exact[dot + 1 + d..];
    let tie = rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0');
    let mut v: f64 = format!("{:.*}", d, x.abs()).parse().unwrap_or(0.0);
    if tie && v < x.abs() { v = format!("{:.*}", d, v + 10f64.powi(-(d as i32))).parse().unwrap_or(v); }
    if x < 0.0 { -v } else { v }
}
/// tokens.mjs's `ok(l, c, h)` read back: the string it writes (L to 0.01 %, C to 0.0001, H to 0.1°), parsed.
fn ok(l: f64, c: f64, h: f64) -> V3 { [fixed(l, 2) / 100.0, fixed(c, 4), fixed(h, 1)] }
/// A color past sRGB, its chroma eased until it fits.
fn ease(l: f64, mut c: f64, h: f64) -> V3 {
    while c > 0.0 && !in_srgb(ok(l, c, h)) { c -= 0.002; }
    ok(l, c.max(0.0), h)
}

// ---------- the derivation (design/tokens.mjs) ----------
fn num(v: &Value) -> Option<f64> { v.as_f64() }
fn val(v: &Value) -> &Value { if let Some(a) = v.as_array() { &a[0] } else if v.get("oklch").is_some_and(Value::is_string) { &v["oklch"] } else { v } }
fn is_ok(s: &str) -> bool { parse(s).is_some() }
fn is_ref(v: &Value) -> bool { v.as_str().is_some_and(|s| !s.starts_with('#') && !is_ok(s)) }
fn is_wide(v: &Value) -> bool { v.is_object() && v.get("oklch").is_some_and(Value::is_string) }
fn is_tint(v: &Value) -> bool { v.is_object() && v.get("of").is_some_and(Value::is_string) }
fn is_solid(v: &Value) -> bool { v.is_object() && v.get("over").is_some() }
fn is_soft(v: &Value) -> bool { v.is_object() && !is_solid(v) && !is_wide(v) && !is_tint(v) }
/// A soft token's lay: (toward white, amount).
fn soft_of(v: &Value) -> (bool, f64) {
    match num(&v["white"]) { Some(a) => (true, a), None => (false, num(&v["black"]).unwrap_or(0.0)) }
}
fn lay(rgb: V3, (white, a): (bool, f64)) -> V3 { let to = if white { 255.0 } else { 0.0 }; rgb.map(|c| c + (to - c) * a) }
fn rgb_of(h: u32) -> V3 { [16, 8, 0].map(|k| ((h >> k) & 255) as f64) }
fn round_hex(rgb: V3) -> u32 { let [r, g, b] = rgb.map(|c| c.round() as u32); (r << 16) | (g << 8) | b }

/// The color tokens, in tokens.json's order.
fn toks() -> Vec<(&'static str, &'static Value)> {
    tokens()["color"].as_object().map(|o| o.iter().filter(|(k, _)| !k.starts_with('$')).map(|(k, v)| (k.as_str(), v)).collect()).unwrap_or_default()
}
fn color(key: &str) -> &'static Value { &tokens()["color"][key] }

/// Every color token a theme's seeds make (tokens.mjs `themeCols`).
fn theme_cols(th: &Map<String, Value>) -> Vec<OutCol> {
    let dark = th.get("mode").and_then(Value::as_str) != Some("light");
    let f = |k: &str| th.get(k).and_then(num).unwrap_or(0.0);
    let (k, hue, tint) = (f("steps"), f("hue"), f("tint"));
    let fg: Vec<f64> = th.get("fg").and_then(Value::as_array).map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    let mut soft: std::collections::HashMap<&str, (bool, f64)> = Default::default();
    let mut plain: std::collections::HashMap<&str, V3> = Default::default();
    let page = ok(f("page"), tint, hue);
    for (key, v) in toks() {
        if !is_soft(v) { continue; }
        if key.starts_with("line-") || v.get("keep").is_some_and(|x| x.as_bool() == Some(true)) {
            // Lines keep their own ink; a light theme has its own strengths.
            let s = if dark { v } else { v.get("light").filter(|l| !l.is_null()).unwrap_or(v) };
            soft.insert(key, soft_of(s));
        } else {
            let (_, a) = soft_of(v);
            let fg_i = ["fg", "fg-2", "fg-3"].iter().position(|x| *x == key);
            let amt = match fg_i {
                Some(i) => fg.get(i).copied().unwrap_or(0.0),
                None if key == "sunk" => if dark { a } else { 0.06 * k },
                None => (a * k).min(1.0),
            };
            let amt = fixed(amt, 3);
            soft.insert(key, if key == "sunk" { (false, amt) } else { (dark, amt) });
        }
    }
    let s = |k: &str, dflt: &str| -> V3 { parse(th.get(k).and_then(Value::as_str).unwrap_or(dflt)).unwrap_or([0.5, 0.0, 0.0]) };
    let pg = f("page");
    plain.insert("edge", if dark { ok(if pg <= 23.0 { (pg - 22.73).max(0.0) } else { pg * 0.6 }, tint * 0.5, hue) } else { ok(pg - 26.0, tint, hue) });
    plain.insert("page", page);
    plain.insert("float", ok(f("float"), tint, hue));
    plain.insert("white", if dark { [1.0, 0.0, 0.0] } else { ok(16.0, tint, hue) });
    let base = |key: &str| val(color(key)).as_str().unwrap_or("oklch(50% 0 0)").to_string();
    plain.insert("label", s("label", &base("label")));
    plain.insert("on-accent", s("on-accent", &base("on-accent")));
    plain.insert("accent", s("accent", &base("accent")));
    plain.insert("sel-time", s("sel", &base("sel-time")));
    plain.insert("insert", if dark { s("", &base("insert")) } else { [0.62, 0.13, 230.0] });
    for w in ["level", "fade-handle", "warning", "danger"] {
        if th.get(w).and_then(Value::as_str).is_some() { plain.insert(w, s(w, "")); }
    }
    // A seed past sRGB eases its chroma until it fits.
    for p in plain.values_mut() { *p = ease(p[0] * 100.0, p[1], p[2]); }

    fn hex_in(key: &str, plain: &std::collections::HashMap<&str, V3>) -> u32 {
        if let Some(p) = plain.get(key) { return hex_of(*p); }
        let x = val(color(key));
        match x.as_str() { Some(r) if is_ref(x) => hex_in(r, plain), Some(s) => hex(s), None => 0 }
    }
    let lay_of = |key: &str| soft.get(key).copied().unwrap_or_else(|| soft_of(color(key)));
    let solid_in = |v: &Value| {
        let over: Vec<&str> = v["over"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let mut rgb = rgb_of(hex_in(over.first().copied().unwrap_or("page"), &plain));
        for key in over.iter().skip(1) { rgb = lay(rgb, lay_of(key)); }
        match (num(&v["white"]), num(&v["black"])) {
            (Some(a), _) => rgb = lay(rgb, (dark, a)), // a light theme lays its own white as black
            (None, Some(a)) => rgb = lay(rgb, (false, a)),
            _ => {}
        }
        round_hex(rgb)
    };
    toks().into_iter().map(|(key, v)| {
        if is_tint(v) { return OutCol { rgb: hex_in(v["of"].as_str().unwrap_or("page"), &plain), a: num(&v["a"]).unwrap_or(1.0) as f32, wide: None }; }
        if is_soft(v) { let (w, a) = soft[key]; return OutCol { rgb: if w { 0xffffff } else { 0 }, a: a as f32, wide: None }; } // ds-ok: a soft token is white or black at an opacity, as tokens.mjs writes it
        if is_solid(v) { return OutCol { rgb: solid_in(v), a: 1.0, wide: None }; }
        if let Some(p) = plain.get(key) { return OutCol { rgb: hex_of(*p), a: 1.0, wide: None }; }
        let x = val(v);
        if is_ref(x) { return OutCol { rgb: hex_in(x.as_str().unwrap_or(""), &plain), a: 1.0, wide: None }; }
        OutCol { rgb: hex(x.as_str().unwrap_or("")), a: 1.0, wide: is_wide(v).then(|| p3(v["p3"].as_str().unwrap_or(""))) }
    }).collect()
}

/// A kept track color moved by a theme's [lightness ±, chroma ×] (hue kept), eased into sRGB.
fn move_track(s: &str, dl: f64, kc: f64) -> u32 {
    let [l, c, h] = parse(s).unwrap_or([0.5, 0.0, 0.0]);
    let l = (l * 100.0 + dl).clamp(5.0, 95.0);
    hex_of(ease(l, c * kc, h))
}

/// A theme as the app takes it at run time (tokens.mjs `themeData`): its colors, its track colors and how they're used.
pub fn derive(key: &str, th: &Map<String, Value>) -> Data {
    let t = tokens();
    let mut uses = t["track-use"].as_object().cloned().unwrap_or_default();
    if let Some(o) = th.get("track-use").and_then(Value::as_object) { uses.extend(o.clone()); }
    let u = |k: &str| uses.get(k).and_then(num).unwrap_or(0.0) as f32;
    let has_mode = th.contains_key("mode");
    let mv = th.get("track").and_then(Value::as_array).map(|a| (a.first().and_then(num).unwrap_or(0.0), a.get(1).and_then(num).unwrap_or(1.0))).unwrap_or((0.0, 1.0));
    let pal = th.get("palette").and_then(Value::as_array);
    let kept: Vec<&str> = t["track"]["list"].as_array().map(|l| l.iter().filter_map(|e| e.as_array().and_then(|a| a[0].as_str())).collect()).unwrap_or_default();
    let tracks = if !has_mode { vec![] } else {
        kept.iter().enumerate().map(|(i, e)| (hex(e), match pal {
            Some(p) => move_track(p.get(i).and_then(Value::as_str).unwrap_or(e), mv.0, mv.1),
            None => move_track(e, mv.0, mv.1),
        })).collect()
    };
    let tracks_p3 = th.get("palette-p3").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(p3).collect()).unwrap_or_default();
    Data {
        name: th.get("name").and_then(Value::as_str).unwrap_or(key).to_string(),
        light: th.get("mode").and_then(Value::as_str) == Some("light"),
        ink: u("ink"), picked: u("picked"), note: u("note"), clip_name: u("clip-name"),
        cols: if has_mode { theme_cols(th) } else { vec![] },
        tracks, tracks_p3,
    }
}
/// The seeds of a theme tokens.json has (`themes`, then `theme-starts`).
pub fn seeds_of(key: &str) -> Option<&'static Map<String, Value>> {
    ["themes", "theme-starts"].iter().find_map(|g| tokens()[g].get(key)).and_then(Value::as_object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::theme::{self, Col};

    fn cols(d: &Data) -> Vec<Col> {
        d.cols.iter().map(|c| { let k = Col::solid(c.rgb).alpha(c.a); match c.wide { Some(w) => k.wide(w), None => k } }).collect()
    }

    /// Every shipped theme made here is theme.rs's THEMES (written by tokens.mjs) number for number.
    #[test]
    fn the_app_makes_the_shipped_themes_exactly() {
        for t in theme::THEMES {
            let d = derive(t.key, seeds_of(t.key).unwrap_or_else(|| panic!("{} in tokens.json", t.key)));
            assert_eq!(cols(&d), t.cols, "{}: colors", t.key);
            assert_eq!(d.tracks, t.tracks, "{}: track colors", t.key);
            assert_eq!(d.tracks_p3, t.tracks_p3, "{}: wide track colors", t.key);
            assert_eq!(d.light, t.light, "{}: light", t.key);
            assert_eq!((d.ink, d.picked, d.note, d.clip_name), (t.ink, t.picked, t.note, t.clip_name), "{}: track use", t.key);
        }
    }

    /// Every theme there is to start from comes out as tokens.mjs makes it (where Node is there to ask).
    #[test]
    fn every_start_matches_tokens_mjs() {
        if std::process::Command::new("node").arg("--version").output().is_err() { eprintln!("no node: skipped"); return; }
        let repo = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        for g in ["themes", "theme-starts"] {
            for (key, th) in tokens()[g].as_object().unwrap().iter().filter(|(k, _)| !k.starts_with('$')) {
                let Some(th) = th.as_object().filter(|o| o.contains_key("mode")) else { continue };
                let out = std::process::Command::new("node").arg(format!("{repo}/design/tokens.mjs")).args(["--theme-key", key]).output().unwrap();
                if !out.status.success() { continue; } // only `themes` keys are asked by name
                let js: Value = serde_json::from_slice(&out.stdout).unwrap();
                let d = derive(key, th);
                let jc: Vec<(u32, f32)> = js["cols"].as_array().unwrap().iter().map(|c| (c["rgb"].as_u64().unwrap() as u32, c["a"].as_f64().unwrap() as f32)).collect();
                assert_eq!(d.cols.iter().map(|c| (c.rgb, c.a)).collect::<Vec<_>>(), jc, "{key}: colors");
            }
        }
    }

    /// The seeds of starts that aren't `themes` go through tokens.mjs `--theme FILE`.
    #[test]
    fn the_starts_match_tokens_mjs_from_a_file() {
        if std::process::Command::new("node").arg("--version").output().is_err() { return; }
        let repo = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let dir = tempfile::tempdir().unwrap();
        for (key, th) in tokens()["theme-starts"].as_object().unwrap().iter().filter(|(k, _)| !k.starts_with('$')) {
            let Some(th) = th.as_object().filter(|o| o.contains_key("mode")) else { continue };
            let f = dir.path().join(format!("{key}.json"));
            let mut m = th.clone();
            m.insert("key".into(), key.clone().into());
            std::fs::write(&f, serde_json::to_string(&m).unwrap()).unwrap();
            let out = std::process::Command::new("node").arg(format!("{repo}/design/tokens.mjs")).args(["--theme", &f.to_string_lossy()]).output().unwrap();
            assert!(out.status.success(), "{key}: {}", String::from_utf8_lossy(&out.stderr));
            let js: Value = serde_json::from_slice(&out.stdout).unwrap();
            let d = derive(key, th);
            let jc: Vec<(u32, f32)> = js["cols"].as_array().unwrap().iter().map(|c| (c["rgb"].as_u64().unwrap() as u32, c["a"].as_f64().unwrap() as f32)).collect();
            assert_eq!(d.cols.iter().map(|c| (c.rgb, c.a)).collect::<Vec<_>>(), jc, "{key}: colors");
            let jt: Vec<(u32, u32)> = js["tracks"].as_array().unwrap().iter().map(|t| (t[0].as_u64().unwrap() as u32, t[1].as_u64().unwrap() as u32)).collect();
            assert_eq!(d.tracks, jt, "{key}: track colors");
            let jp: Vec<[f32; 3]> = js["tracksP3"].as_array().unwrap().iter().map(|w| [0, 1, 2].map(|i| w[i].as_f64().unwrap() as f32)).collect();
            assert_eq!(d.tracks_p3, jp, "{key}: wide track colors");
        }
    }

    /// toFixed's rounding: a tie goes away from zero, as in JavaScript.
    #[test]
    fn fixed_rounds_as_javascript() {
        assert_eq!(fixed(0.125, 2), 0.13);
        assert_eq!(fixed(2.5, 0), 3.0);
        assert_eq!(fixed(-2.5, 0), -3.0);
        assert_eq!(fixed(1.005, 2), 1.0); // 1.005 is 1.00499… as a double
        assert_eq!(fixed(62.43, 2), 62.43);
    }
}
