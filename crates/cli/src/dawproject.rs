//! `export --dawproject`: the project as a DAWproject file, written the way web/src/arrange/dawproject/write.ts writes
//! it (and zipwrite.ts: a stored ZIP), so both CLIs give the same entries. Where a line says "as the TypeScript", the
//! order of operations is kept: ids come from one counter, handed out in the order the page's code evaluates them.
use crate::hits::decode_f32;
use crate::project::Open;
use anyhow::{bail, Result};
use std::collections::{HashMap, HashSet};
use togeda_project::audio::sha256_hex;
use togeda_project::edit::{self, Editor};
use togeda_project::tempo::{TempoMap, WarpMap, PPQ};
use togeda_project::types::{Clip, FxSlot, SessionClip, Song, Track, Warp};
use togeda_snapshot::pow::js_pow;
use togeda_snapshot::warp::js_num;

const SEND_OFF_DB: f64 = -200.0;
const DEFAULT_FADE_FRAMES: f64 = 192.0;
const VOL_STEPS: f64 = 8.0;
const TRACK: [&str; 12] = ["#d9a066", "#c97b63", "#c8b04a", "#c97b63", "#9fbe7a", "#7ab8aa", "#7fafd0", "#aa9cd4", "#d49bc0", "#c97b63", "#e4c493", "#b3b3b3"];

// ---------- XML ----------

enum A { N(f64), S(String), B(bool) }
type Attrs<'a> = Vec<(&'a str, Option<A>)>;
fn n(x: f64) -> Option<A> { Some(A::N(x)) }
fn st(x: impl Into<String>) -> Option<A> { Some(A::S(x.into())) }
fn bo(x: bool) -> Option<A> { Some(A::B(x)) }
/// `name || undefined`.
fn some(x: &str) -> Option<A> { if x.is_empty() { None } else { st(x) } }
/// write.ts `f`: whole numbers and decimals as JavaScript prints them, the rest "inf" (NaN too).
fn f(x: f64) -> String { if x.is_finite() { js_num(x) } else if x > 0.0 { "inf".into() } else { "-inf".into() } }
fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn tag(name: &str, a: Attrs, body: Option<&str>) -> String {
    let mut s = format!("<{name}");
    for (k, v) in a {
        match v {
            None => {}
            Some(A::N(x)) => s.push_str(&format!(" {k}=\"{}\"", f(x))),
            Some(A::S(x)) => s.push_str(&format!(" {k}=\"{}\"", esc(&x))),
            Some(A::B(x)) => s.push_str(&format!(" {k}=\"{x}\"")),
        }
    }
    match body { None => s.push_str("/>"), Some(b) => { s.push('>'); s.push_str(b); s.push_str(&format!("</{name}>")); } }
    s
}
fn gain(db: f64) -> f64 { if db <= SEND_OFF_DB { 0.0 } else { js_pow(10.0, db / 20.0) } }
fn db_to_pos(db: f64) -> f64 { if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + (db.min(6.0) / 6.0) * 0.2 } else { 0.8 * (1.0 + db / 60.0) } }
fn pos_to_db(p: f64) -> f64 { if p <= 0.001 { -60.0 } else if p >= 0.8 { ((p - 0.8) / 0.2) * 6.0 } else { (p / 0.8 - 1.0) * 60.0 } }
fn plural(k: usize, one: &str) -> String { format!("{k} {one}{}", if k == 1 { "" } else { "s" }) }
/// `Math.round`.
fn round(x: f64) -> f64 { if !x.is_finite() { return x; } let r = x.floor(); if x - r >= 0.5 { r + 1.0 } else { r } }
fn track_color(c: i64) -> Option<A> { st(TRACK[(((c % 12) + 12) % 12) as usize]) }
fn is_ws(c: char) -> bool { matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}') }
/// `s.slice(0, k)` in UTF-16 units (a cut pair becomes U+FFFD, as TextEncoder writes it).
fn slice16(s: &str, k: usize) -> String { let u: Vec<u16> = s.encode_utf16().collect(); if u.len() <= k { s.to_string() } else { String::from_utf16_lossy(&u[..k]) } }

// ---------- files ----------

/// write.ts `wavFile`: planar float channels as a 24-bit PCM or 32-bit float WAV, each frame times `scale`.
fn wav_file(channels: &[&[f32]], rate: f64, float: bool, scale: &dyn Fn(usize) -> f64) -> Vec<u8> {
    let (ch, frames, bytes) = (channels.len(), channels.first().map_or(0, |c| c.len()), if float { 4 } else { 3 });
    let size = frames * ch * bytes;
    let mut out = vec![0u8; 44 + size + (size % 2)];
    let u32le = |o: &mut Vec<u8>, at: usize, v: u32| o[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let u16le = |o: &mut Vec<u8>, at: usize, v: u16| o[at..at + 2].copy_from_slice(&v.to_le_bytes());
    out[0..4].copy_from_slice(b"RIFF"); u32le(&mut out, 4, (36 + size + (size % 2)) as u32); out[8..12].copy_from_slice(b"WAVE");
    out[12..16].copy_from_slice(b"fmt "); u32le(&mut out, 16, 16); u16le(&mut out, 20, if float { 3 } else { 1 }); u16le(&mut out, 22, ch as u16);
    let r = rate as u32;
    u32le(&mut out, 24, r); u32le(&mut out, 28, r.wrapping_mul((ch * bytes) as u32)); u16le(&mut out, 32, (ch * bytes) as u16); u16le(&mut out, 34, (bytes * 8) as u16);
    out[36..40].copy_from_slice(b"data"); u32le(&mut out, 40, size as u32);
    let mut at = 44;
    for i in 0..frames {
        let k = scale(i);
        for c in channels {
            let x = c[i] as f64 * k;
            if float { out[at..at + 4].copy_from_slice(&(x as f32).to_le_bytes()); at += 4; continue; }
            let v = if x.is_nan() { 0 } else { round(x * 8388608.0).clamp(-8388608.0, 8388607.0) as i32 };
            out[at] = v as u8; out[at + 1] = (v >> 8) as u8; out[at + 2] = (v >> 16) as u8;
            at += 3;
        }
    }
    out
}

fn crc32(b: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| { let mut t = [0u32; 256]; for (i, e) in t.iter_mut().enumerate() { let mut c = i as u32; for _ in 0..8 { c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; } *e = c; } t });
    let mut c = !0u32;
    for &x in b { c = t[((c ^ x as u32) & 0xff) as usize] ^ (c >> 8); }
    !c
}

/// zipwrite.ts `zip`: stored, UTF-8 names, no ZIP64, every entry stamped with the local time now.
fn zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let too_big = "This export is over 4 GB, too big for one ZIP. Export fewer tracks at a time.";
    if entries.len() >= 0xffff { bail!("{too_big}"); }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    let time = ((tm.tm_hour as u32) << 11) | ((tm.tm_min as u32) << 5) | (tm.tm_sec as u32 >> 1);
    let date = (((tm.tm_year + 1900 - 1980) as u32) << 9) | (((tm.tm_mon + 1) as u32) << 5) | tm.tm_mday as u32;
    let (mut out, mut central, mut offset) = (vec![], vec![], 0usize);
    for (name, data) in entries {
        let (name, size, crc) = (name.as_bytes(), data.len() as u32, crc32(data));
        let mut l = vec![0u8; 30];
        l[0..4].copy_from_slice(&0x04034b50u32.to_le_bytes()); l[4..6].copy_from_slice(&20u16.to_le_bytes()); l[6..8].copy_from_slice(&0x0800u16.to_le_bytes());
        l[10..12].copy_from_slice(&(time as u16).to_le_bytes()); l[12..14].copy_from_slice(&(date as u16).to_le_bytes());
        l[14..18].copy_from_slice(&crc.to_le_bytes()); l[18..22].copy_from_slice(&size.to_le_bytes()); l[22..26].copy_from_slice(&size.to_le_bytes());
        l[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&l); out.extend_from_slice(name); out.extend_from_slice(data);
        let mut c = vec![0u8; 46];
        c[0..4].copy_from_slice(&0x02014b50u32.to_le_bytes()); c[4..6].copy_from_slice(&20u16.to_le_bytes()); c[6..8].copy_from_slice(&20u16.to_le_bytes());
        c[8..10].copy_from_slice(&0x0800u16.to_le_bytes()); c[12..14].copy_from_slice(&(time as u16).to_le_bytes()); c[14..16].copy_from_slice(&(date as u16).to_le_bytes());
        c[16..20].copy_from_slice(&crc.to_le_bytes()); c[20..24].copy_from_slice(&size.to_le_bytes()); c[24..28].copy_from_slice(&size.to_le_bytes());
        c[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes()); c[42..46].copy_from_slice(&(offset as u32).to_le_bytes());
        c.extend_from_slice(name);
        central.extend_from_slice(&c);
        offset += 30 + name.len() + data.len();
    }
    if offset + central.len() > 0xfffffffe { bail!("{too_big}"); }
    let mut end = vec![0u8; 22];
    end[0..4].copy_from_slice(&0x06054b50u32.to_le_bytes());
    end[8..10].copy_from_slice(&(entries.len() as u16).to_le_bytes()); end[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    end[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes()); end[16..20].copy_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&central); out.extend_from_slice(&end);
    Ok(out)
}

// ---------- plug-in settings ----------

/// write.ts `vstPresetFile`: the bridge's VST3 blob ("DBV3", sizes and states) as a .vstpreset.
fn vst_preset_file(uid: &str, blob: &[u8]) -> Option<Vec<u8>> {
    if blob.len() < 12 || &blob[0..4] != b"DBV3" { return None; }
    let u32at = |o: usize| u32::from_le_bytes([blob[o], blob[o + 1], blob[o + 2], blob[o + 3]]) as usize;
    let comp_len = u32at(4);
    if 8 + comp_len + 4 > blob.len() { return None; }
    let comp = &blob[8..8 + comp_len];
    let cont_len = u32at(8 + comp_len);
    if 12 + comp_len + cont_len > blob.len() { return None; }
    let cont = &blob[12 + comp_len..12 + comp_len + cont_len];
    let mut chunks: Vec<(&str, &[u8])> = vec![("Comp", comp)];
    if !cont.is_empty() { chunks.push(("Cont", cont)); }
    let list = 48 + comp.len() + cont.len();
    let mut out = vec![0u8; list + 8 + 20 * chunks.len()];
    out[0..4].copy_from_slice(b"VST3"); out[4..8].copy_from_slice(&1i32.to_le_bytes());
    for (i, b) in uid.bytes().enumerate() { out[8 + i] = b; }
    out[40..48].copy_from_slice(&(list as i64).to_le_bytes());
    let mut at = 48;
    out[list..list + 4].copy_from_slice(b"List"); out[list + 4..list + 8].copy_from_slice(&(chunks.len() as i32).to_le_bytes());
    for (i, (id, data)) in chunks.iter().enumerate() {
        out[at..at + data.len()].copy_from_slice(data);
        let e = list + 8 + 20 * i;
        out[e..e + id.len()].copy_from_slice(id.as_bytes()); out[e + 4..e + 12].copy_from_slice(&(at as i64).to_le_bytes()); out[e + 12..e + 20].copy_from_slice(&(data.len() as i64).to_le_bytes());
        at += data.len();
    }
    Some(out)
}

fn fourcc_num(s: &str) -> u32 { let u: Vec<u32> = s.encode_utf16().map(|x| x as u32).collect(); (u[0] << 24) | (u[1] << 16) | (u[2] << 8) | u[3] }

struct Dev { tag: &'static str, device_id: String, ext: &'static str, vst: Option<String> }
/// How each format goes into DAWproject; None for formats it has no element for.
fn device(s: &FxSlot) -> Option<Dev> {
    let id = &s.plugin[s.plugin.find(':').map_or(0, |i| i + 1)..];
    match s.format.as_str() {
        "VST3" => (id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())).then(|| Dev { tag: "Vst3Plugin", device_id: id.to_uppercase(), ext: ".vstpreset", vst: Some(id.to_uppercase()) }),
        "AU" => {
            let codes: Vec<&str> = id.split(':').collect();
            if codes.len() != 3 || codes.iter().any(|c| c.encode_utf16().count() != 4) { return None; }
            Some(Dev { tag: "AuPlugin", device_id: codes.iter().map(|c| fourcc_num(c).to_string()).collect::<Vec<_>>().join(":"), ext: ".aupreset", vst: None })
        }
        "CLAP" => Some(Dev { tag: "ClapPlugin", device_id: id.to_string(), ext: ".clap-preset", vst: None }),
        "VST2" => Some(Dev { tag: "Vst2Plugin", device_id: id.to_string(), ext: ".fxp", vst: None }),
        _ => None,
    }
}

fn fx_off(t: &Track, s: &FxSlot) -> bool {
    t.off || s.bypass || s.rack.as_deref().is_some_and(|r| !r.is_empty() && t.racks.iter().find(|x| x.id == r).is_some_and(|x| x.bypass))
}

/// `Object.keys(params)` order: array-index keys ascending, then the rest as they were added (sorted, as Loro lists them).
fn js_key_order(keys: Vec<&String>) -> Vec<String> {
    let index = |k: &str| -> Option<u64> { (!k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()) && (k == "0" || !k.starts_with('0'))).then(|| k.parse::<u64>().ok()).flatten().filter(|v| *v < 4294967295) };
    let mut idx: Vec<(u64, &String)> = keys.iter().filter_map(|k| index(k).map(|v| (v, *k))).collect();
    idx.sort_by_key(|x| x.0);
    idx.into_iter().map(|x| x.1.clone()).chain(keys.iter().filter(|k| index(k).is_none()).map(|k| (*k).clone())).collect()
}

/// `(x ?? 0) > 0` for a raw JSON value.
fn js_positive(v: &Option<serde_json::Value>) -> bool {
    use serde_json::Value::*;
    match v { Some(Number(x)) => x.as_f64().is_some_and(|x| x > 0.0), Some(String(s)) => s.trim().parse::<f64>().is_ok_and(|x| x > 0.0), Some(Bool(b)) => *b, _ => false }
}

type Pts = Vec<(f64, f64)>;
struct Lane { target: String, steps: Option<serde_json::Value>, pts: Pts }
struct Af { path: String, channels: usize, seconds: f64 }
type Pcm = HashMap<String, Vec<Vec<f32>>>;

struct W<'a> {
    sg: &'a Song, tm: &'a TempoMap, o: &'a Open, pcm: &'a Pcm, names: HashMap<&'a str, &'a str>,
    rate: f64, id: u32, seen: HashSet<String>, files: Vec<(String, Vec<u8>)>, report: Vec<String>,
    plugin_count: usize, lane_count: usize,
    param_id: HashMap<String, String>, param_steps: HashMap<String, f64>,
    audio_files: HashMap<String, Option<std::rc::Rc<Af>>>, missing: Vec<String>,
    channel_of: HashMap<String, String>, track_of: HashMap<String, String>, master_channel: String,
    clip_xml: HashMap<String, Vec<String>>,
}

impl W<'_> {
    fn id(&mut self) -> String { let s = format!("id{}", self.id); self.id += 1; s }
    /// A file name safe everywhere and unique within the archive.
    fn name(&mut self, dir: &str, base: &str, ext: &str) -> String {
        let mut clean = String::new();
        let mut ws = false;
        for c in base.chars() {
            let c = if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) <= 0x1f || c as u32 == 0x7f { '_' } else { c };
            if is_ws(c) { ws = true; continue; }
            if ws { clean.push(' '); ws = false; }
            clean.push(c);
        }
        if ws { clean.push(' '); }
        let clean = clean.trim_matches(is_ws).to_string();
        let clean = slice16(&clean, 60);
        let clean = if clean.is_empty() { "Audio".to_string() } else { clean };
        let mut name = format!("{dir}/{clean}{ext}");
        let mut k = 2;
        while self.seen.contains(&name.to_lowercase()) { name = format!("{dir}/{clean} {k}{ext}"); k += 1; }
        self.seen.insert(name.to_lowercase());
        name
    }

    fn lanes_of(&self, node: &str) -> Vec<Lane> {
        let mut out: Vec<Lane> = self.sg.auto_lanes.iter().filter(|l| l.node == node && l.keyed && l.read && !l.pts.is_empty())
            .map(|l| Lane { target: l.target.clone(), steps: l.steps.clone(), pts: l.pts.iter().map(|p| (p.tick, p.v)).collect() }).collect();
        out.sort_by(|a, b| a.target.encode_utf16().cmp(b.target.encode_utf16()));
        out
    }

    fn devices_xml(&mut self, t: &Track) -> Result<String> {
        let mut out: Vec<String> = vec![];
        let lanes = self.lanes_of(&t.id);
        for s in &t.fx {
            let Some(d) = device(s) else { self.report.push(format!("{}: {} ({}) has no DAWproject form and was left out.", t.name, s.name, s.format)); continue };
            let mut ids: Vec<String> = vec![];
            let mut seen = HashSet::new();
            let mut add = |k: String, ids: &mut Vec<String>| { if seen.insert(k.clone()) { ids.push(k); } };
            if let Some(serde_json::Value::Array(a)) = &s.info { for p in a { if let Some(i) = p["id"].as_str() { add(i.to_string(), &mut ids); } } }
            for k in js_key_order(s.params.keys().collect()) { add(k, &mut ids); }
            let pre = format!("fx:{}:", s.key);
            for l in lanes.iter().filter(|l| l.target.starts_with(&pre)) { add(l.target[pre.len()..].to_string(), &mut ids); }
            let mut params: Vec<String> = vec![];
            for pid in &ids {
                let digits = pid.strip_prefix('-').unwrap_or(pid);
                if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) { continue; } // DAWproject parameter ids are integers
                let info = match &s.info { Some(serde_json::Value::Array(a)) => a.iter().find(|p| p["id"].as_str() == Some(pid)), _ => None };
                let el = self.id();
                let steps = info.and_then(|p| p["steps"].as_f64()).unwrap_or(0.0);
                let v = s.params.get(pid).copied();
                self.param_id.insert(format!("{}/fx:{}:{pid}", t.id, s.key), el.clone());
                self.param_steps.insert(el.clone(), steps);
                let nm = info.and_then(|p| p["name"].as_str()).filter(|x| !x.is_empty()).map_or_else(|| format!("Parameter {pid}"), str::to_string);
                let base = |a: &mut Attrs| { a.push(("parameterID", st(pid.clone()))); a.push(("name", st(nm.clone()))); };
                let mut a: Attrs = vec![];
                base(&mut a);
                // Our values are 0-1; an on/off or stepped parameter goes as what it is.
                if steps == 2.0 {
                    a.push(("value", v.map(|v| A::B(v >= 0.5)))); a.push(("id", st(el)));
                    params.push(tag("BoolParameter", a, None));
                } else if steps > 2.0 {
                    a.push(("min", n(0.0))); a.push(("max", n(steps - 1.0))); a.push(("value", v.map(|v| A::N(round(v * (steps - 1.0)))))); a.push(("id", st(el)));
                    params.push(tag("IntegerParameter", a, None));
                } else {
                    a.push(("unit", st("normalized"))); a.push(("min", n(0.0))); a.push(("max", n(1.0))); a.push(("value", v.map(A::N))); a.push(("id", st(el)));
                    params.push(tag("RealParameter", a, None));
                }
            }
            let mut state = String::new();
            let saved: Option<String> = if s.state_hash.is_some() { s.state_hash.as_ref().and_then(|h| self.o.plugins.get(h)).map(|b| String::from_utf8_lossy(b).to_string()) } else { s.state.clone() };
            if let Some(saved) = saved.filter(|x| !x.is_empty()) {
                let Some(raw) = crate::host::b64_decode(&saved) else { bail!("The string to be decoded is not correctly encoded.") };
                let bytes = match &d.vst { Some(uid) => vst_preset_file(uid, &raw), None => Some(raw) };
                if let Some(bytes) = bytes {
                    let path = self.name("plugins", &slice16(&format!("{} {}", s.name, s.key), 50), d.ext);
                    self.files.push((path.clone(), bytes));
                    state = tag("State", vec![("path", st(path))], None);
                } else { self.report.push(format!("{}: the settings of {} weren't readable; it opens with its defaults.", t.name, s.name)); }
            }
            let dev_id = self.id();
            let enabled = tag("Enabled", vec![("value", bo(!fx_off(t, s))), ("id", st(self.id())), ("name", st("On/Off"))], None);
            out.push(tag(d.tag, vec![("deviceID", st(d.device_id)), ("deviceName", st(s.name.clone())), ("deviceVendor", some(&s.vendor)), ("deviceRole", st("audioFX")), ("loaded", bo(true)), ("id", st(dev_id)), ("name", st(s.name.clone()))],
                Some(&(tag("Parameters", vec![], Some(&params.join(""))) + &enabled + &state))));
            self.plugin_count += 1;
        }
        Ok(if out.is_empty() { String::new() } else { tag("Devices", vec![], Some(&out.join(""))) })
    }

    fn volume(&mut self, db: f64, r: &str) -> String {
        let el = self.id();
        self.param_id.insert(format!("{r}/vol"), el.clone());
        tag("Volume", vec![("max", n(2.0)), ("min", n(0.0)), ("unit", st("linear")), ("value", n(gain(db))), ("id", st(el)), ("name", st("Volume"))], None)
    }
    fn pan(&mut self, p: f64, r: &str) -> String {
        let el = self.id();
        self.param_id.insert(format!("{r}/pan"), el.clone());
        tag("Pan", vec![("max", n(1.0)), ("min", n(0.0)), ("unit", st("normalized")), ("value", n((p + 1.0) / 2.0)), ("id", st(el)), ("name", st("Pan"))], None)
    }

    /// A group is a Track with its tracks nested inside it, its Channel a "submix".
    fn track_xml(&mut self, t: &Track) -> Result<String> {
        let sg = self.sg;
        let out = sg.routes.iter().find(|r| r.0 == t.id).and_then(|r| r.1.to.clone());
        let mut sends: Vec<String> = vec![];
        if t.kind == "audio" {
            for r in sg.returns.iter().filter(|r| t.sends.get(&r.id).is_some_and(|s| s.0 > SEND_OFF_DB)) {
                let (db, pre) = t.sends[&r.id];
                let dest = self.channel_of.get(&r.id).cloned();
                let sid = self.id();
                let en = tag("Enable", vec![("value", bo(true)), ("id", st(self.id()))], None);
                let vol = tag("Volume", vec![("max", n(2.0)), ("min", n(0.0)), ("unit", st("linear")), ("value", n(gain(db))), ("id", st(self.id())), ("name", st("Send"))], None);
                sends.push(tag("Send", vec![("destination", dest.map(A::S)), ("type", st(if pre { "pre" } else { "post" })), ("id", st(sid))], Some(&(en + &vol))));
            }
        }
        let mut members = String::new();
        if t.group { for k in sg.tracks.iter().filter(|k| k.parent.as_deref() == Some(t.id.as_str())) { members.push_str(&self.track_xml(k)?); } }
        let dest = out.filter(|o| !o.is_empty()).and_then(|o| self.channel_of.get(&o).cloned()).unwrap_or_else(|| self.master_channel.clone());
        let role = if t.kind == "return" { "effect" } else if t.group { "submix" } else if t.vca { "vca" } else { "regular" };
        let devices = self.devices_xml(t)?;
        let mute = tag("Mute", vec![("value", bo(t.mute)), ("id", st(self.id())), ("name", st("Mute"))], None);
        let pan = self.pan(t.pan, &t.id);
        let sends = if sends.is_empty() { String::new() } else { tag("Sends", vec![], Some(&sends.join(""))) };
        let vol = self.volume(t.volume_db, &t.id);
        let channel = tag("Channel", vec![("audioChannels", n(2.0)), ("destination", st(dest)), ("role", st(role)), ("solo", bo(false)), ("id", st(self.channel_of[&t.id].clone()))],
            Some(&(devices + &mute + &pan + &sends + &vol)));
        Ok(tag("Track", vec![("contentType", st("audio")), ("loaded", bo(true)), ("id", st(self.track_of[&t.id].clone())), ("name", st(t.name.clone())), ("color", track_color(t.color))], Some(&(channel + &members))))
    }

    /// One audio file per source, channel pick and clip gain; a gain line with points is baked into the file too.
    fn file_for(&mut self, hash: &str, ch: Option<i64>, gain_db: f64, clip_name: &str, gp: &[(f64, f64)]) -> Option<std::rc::Rc<Af>> {
        let gp_key = if gp.is_empty() { String::new() } else { format!("[{}]", gp.iter().map(|p| format!("[{},{}]", js_num(p.0), js_num(p.1))).collect::<Vec<_>>().join(",")) };
        let key = format!("{hash}|{}|{}|{gp_key}", ch.map_or(String::new(), |c| c.to_string()), js_num(gain_db));
        if let Some(x) = self.audio_files.get(&key) { return x.clone(); }
        let mut out = None;
        if let Some(pcm) = self.pcm.get(hash).filter(|p| !p.is_empty()) {
            let chans: Vec<&[f32]> = match ch { Some(c) if c >= 0 => vec![&pcm[(c as usize).min(pcm.len() - 1)][..]], _ => pcm.iter().take(2).map(|c| &c[..]).collect() };
            let base = self.names.get(hash).copied().filter(|x| !x.is_empty()).unwrap_or(if clip_name.is_empty() { "Audio" } else { clip_name }).to_string();
            let nm = if !gp.is_empty() { format!("{base} gain line") } else if gain_db != 0.0 {
                format!("{base} {}{}dB", if gain_db > 0.0 { "+" } else { "" }, js_num(crate::util::to_fixed(gain_db, 1).parse::<f64>().unwrap_or(0.0)))
            } else { base };
            let path = self.name("audio", &nm, ".wav");
            let data = if !gp.is_empty() {
                let gp = gp.to_vec();
                wav_file(&chans, self.rate, false, &|f| gain(gain_line_db(gain_db, &gp, f as f64)))
            } else { let k = if gain_db != 0.0 { gain(gain_db) } else { 1.0 }; wav_file(&chans, self.rate, false, &|_| k) };
            self.files.push((path.clone(), data));
            out = Some(std::rc::Rc::new(Af { path, channels: chans.len(), seconds: pcm[0].len() as f64 / self.rate }));
        }
        self.audio_files.insert(key, out.clone());
        out
    }

    fn audio_xml(&mut self, file: &Af, warp: Option<&Warp>, warped: bool) -> String {
        let algo = if warped { warp.map(|w| w.mode.as_str()).filter(|m| matches!(*m, "complex" | "repitch" | "beats")) } else { None };
        let id = self.id();
        tag("Audio", vec![("channels", n(file.channels as f64)), ("duration", n(file.seconds)), ("sampleRate", n(self.rate)), ("algorithm", algo.and_then(|a| st(a))), ("id", st(id))],
            Some(&tag("File", vec![("path", st(file.path.clone()))], None)))
    }

    /// Warp points for a warped clip's source: its start, every marker inside and its end, in beats from the source's start.
    fn warps_xml(&self, map: &WarpMap, frames: f64, audio: &str) -> String {
        let src_beats = |f: f64| map.beat(f) - map.beat(0.0);
        let mut points = vec![0.0];
        points.extend(map.markers.iter().map(|m| m.f).filter(|f| *f > 0.0 && *f < frames));
        points.push(frames);
        tag("Warps", vec![("contentTimeUnit", st("seconds")), ("timeUnit", st("beats"))],
            Some(&(audio.to_string() + &points.iter().map(|f| tag("Warp", vec![("time", n(src_beats(*f))), ("contentTime", n(f / self.rate))], None)).collect::<String>())))
    }

    fn play(&mut self, t: &Track, c: &Clip, s: f64, e: f64) {
        let sg = self.sg;
        let skip = edit::ticks_to_src(sg, c, s - c.span.s, c.span.o);
        // (from where the piece starts: a warped clip's speed there, not at the clip's start)
        let length = (c.span.n - skip).min(edit::ticks_to_src(sg, c, e - s, c.span.o + skip));
        let Some(blob) = c.blob.as_ref().filter(|b| length > 0.0 && !b.is_empty()) else { return };
        let Some(file) = self.file_for(blob, c.ch, c.gain_db, &c.name, &c.gp) else { self.missing.push(format!("{} on {}", if c.name.is_empty() { "Clip" } else { &c.name }, t.name)); return };
        let offset = c.span.o + skip;
        let frames = round(file.seconds * self.rate);
        let fades: [f64; 2] = match &c.fades {
            Some(v) => [v[0].as_f64().unwrap_or(f64::NAN), v[1].as_f64().unwrap_or(f64::NAN)],
            None => [if offset > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 }, if offset + length < frames { DEFAULT_FADE_FRAMES } else { 0.0 }],
        };
        let warped = edit::is_warped(c);
        let map = warped.then(|| WarpMap::new(&c.wm, c.wb.unwrap(), sg.rate));
        let audio = self.audio_xml(&file, c.warp.as_ref(), warped);
        let src_beats = |f: f64| map.as_ref().map_or(0.0, |m| m.beat(f) - m.beat(0.0));
        // Fades in timeline seconds (the fade out measured back from the end).
        let at0 = |from: f64| c.span.s + edit::src_to_ticks(sg, c, from - c.span.o, c.span.o);
        let fade_sec = |fr: f64, from: f64| (self.tm.frame_at(at0(from) + edit::src_to_ticks(sg, c, fr.min(length), from)) - self.tm.frame_at(at0(from))) / self.rate;
        let mut a: Attrs = vec![("time", n(s / PPQ)), ("duration", n(edit::src_to_ticks(sg, c, length, offset) / PPQ))];
        if map.is_some() { a.extend([("contentTimeUnit", st("beats")), ("playStart", n(src_beats(offset))), ("playStop", n(src_beats(offset + length)))]); }
        else { a.extend([("contentTimeUnit", st("seconds")), ("playStart", n(offset / self.rate)), ("playStop", n((offset + length) / self.rate))]); }
        a.extend([("fadeTimeUnit", st("seconds")), ("fadeInTime", n(fade_sec(fades[0], offset))), ("fadeOutTime", n(fade_sec(fades[1], offset + length - fades[1].min(length)))),
            ("name", some(&c.name))]);
        if let Some(col) = c.color { a.push(("color", track_color(col))); }
        if c.mute { a.push(("enable", bo(false))); }
        let body = match &map { Some(m) => self.warps_xml(m, frames, &audio), None => audio };
        self.clip_xml.entry(t.id.clone()).or_default().push(tag("Clip", a, Some(&body)));
    }

    /// A slot's clip starts at 0 and lasts its loop length; a looping clip loops from its start for that length, one that
    /// plays once stops at the end of its audio (as launcher.ts plays them).
    fn slot_clip(&mut self, t: &Track, c: &SessionClip) -> String {
        let sg = self.sg;
        let Some(blob) = c.blob.as_ref().filter(|b| !b.is_empty()) else { return String::new() };
        let Some(file) = self.file_for(blob, c.ch, c.gain_db, &c.name, &[]) else { self.missing.push(format!("{} on {} (Session View)", if c.name.is_empty() { "Clip" } else { &c.name }, t.name)); return String::new() };
        let warped = c.warp.as_ref().is_some_and(|w| w.on) && c.wb.is_some_and(|b| b != 0.0);
        let map = warped.then(|| WarpMap::new(&c.wm, c.wb.unwrap(), sg.rate));
        let len_beats = c.len / PPQ;
        let out_ticks = match &map {
            Some(m) => (m.beat(c.o + c.n) - m.beat(c.o)) * PPQ,
            None => c.n / (60.0 / self.tm.bpm_at(0.0) / PPQ * sg.rate),
        };
        let out_beats = out_ticks / PPQ;
        let beats_long = if c.r#loop { len_beats } else { len_beats.min(out_beats) };
        // Content units: beats from the source's start when warped, else source seconds.
        let start = match &map { Some(m) => m.beat(c.o) - m.beat(0.0), None => c.o / self.rate };
        let span = if map.is_some() { beats_long } else { (beats_long * 60.0) / sg.bpm }; // Session clips play at the song's first tempo
        let audio = self.audio_xml(&file, c.warp.as_ref(), warped);
        let mut a: Attrs = vec![("time", n(0.0)), ("duration", n(beats_long)), ("contentTimeUnit", st(if map.is_some() { "beats" } else { "seconds" })), ("playStart", n(start))];
        if c.r#loop { a.extend([("loopStart", n(start)), ("loopEnd", n(start + span))]); } else { a.push(("playStop", n(start + span))); }
        a.push(("name", some(&c.name)));
        let body = match &map { Some(m) => self.warps_xml(m, round(file.seconds * self.rate), &audio), None => audio };
        tag("Clip", a, Some(&body))
    }

    fn points_xml(&mut self, r: &str, l: &Lane) -> String {
        let Some(el) = self.param_id.get(&format!("{r}/{}", l.target)).cloned() else { return String::new() };
        let mut pts: Pts = l.pts.clone();
        let mut unit = "normalized";
        if l.target == "vol" {
            // Linear gain in the file; extra points keep the ramp's shape (AUT-13 interpolates in fader position).
            unit = "linear";
            let mut dense: Pts = vec![];
            for (i, p) in pts.iter().enumerate() {
                dense.push((p.0, gain(p.1)));
                let Some(q) = pts.get(i + 1) else { continue };
                if q.1 == p.1 || q.0 == p.0 { continue; }
                let (a, b) = (db_to_pos(p.1), db_to_pos(q.1));
                let mut k = 1.0;
                while k < VOL_STEPS {
                    let pos = a + ((b - a) * k) / VOL_STEPS;
                    dense.push((p.0 + ((q.0 - p.0) * k) / VOL_STEPS, if pos <= 0.001 { 0.0 } else { gain(pos_to_db(pos)) }));
                    k += 1.0;
                }
            }
            pts = dense;
        } else if l.target == "pan" { pts = pts.iter().map(|p| (p.0, (p.1 + 1.0) / 2.0)).collect(); }
        let hold = js_positive(&l.steps);
        let steps = self.param_steps.get(&el).copied().unwrap_or(0.0);
        self.lane_count += 1;
        // Points match their parameter's type: on/off and stepped parameters step.
        let pid = self.id();
        let target = tag("Target", vec![("parameter", st(el))], None);
        if steps == 2.0 {
            return tag("Points", vec![("id", st(pid))], Some(&(target + &pts.iter().map(|p| tag("BoolPoint", vec![("time", n(p.0 / PPQ)), ("value", bo(p.1 >= 0.5))], None)).collect::<String>())));
        }
        if steps > 2.0 {
            return tag("Points", vec![("id", st(pid))], Some(&(target + &pts.iter().map(|p| tag("IntegerPoint", vec![("time", n(p.0 / PPQ)), ("value", n(round(p.1 * (steps - 1.0))))], None)).collect::<String>())));
        }
        tag("Points", vec![("id", st(pid)), ("unit", st(unit))], Some(&(target + &pts.iter().map(|p| tag("RealPoint", vec![("time", n(p.0 / PPQ)), ("value", n(p.1)), ("interpolation", st(if hold { "hold" } else { "linear" }))], None)).collect::<String>())))
    }
}

/// model.ts `gainLineDb`.
fn gain_line_db(gain_db: f64, p: &[(f64, f64)], f: f64) -> f64 {
    if p.is_empty() { return gain_db; }
    if f <= p[0].0 { return gain_db + p[0].1; }
    for i in 1..p.len() { if f < p[i].0 { return gain_db + p[i - 1].1 + ((p[i].1 - p[i - 1].1) * (f - p[i - 1].0)) / (p[i].0 - p[i - 1].0); } }
    gain_db + p[p.len() - 1].1
}

pub struct Made { pub zip: Vec<u8>, pub report: Vec<String>, pub files: usize, pub plugins: usize, pub lanes: usize }

/// write.ts `writeDawproject` with 24-bit audio.
pub fn write_dawproject(o: &Open, title: &str, pcm: &Pcm) -> Result<Made> {
    let sg = o.ed.song();
    let sg: &Song = &sg;
    let tm = edit::map_of(sg);
    let names: HashMap<&str, &str> = sg.files.iter().map(|f| (f.hash.as_str(), f.name.as_str())).collect();
    let mut w = W { sg, tm, o, pcm, names, rate: sg.rate, id: 0, seen: HashSet::new(), files: vec![], report: vec![], plugin_count: 0, lane_count: 0,
        param_id: HashMap::new(), param_steps: HashMap::new(), audio_files: HashMap::new(), missing: vec![], channel_of: HashMap::new(), track_of: HashMap::new(),
        master_channel: String::new(), clip_xml: HashMap::new() };
    let master_track = w.id();
    w.master_channel = w.id();
    for t in sg.tracks.iter().chain(sg.returns.iter()) { let (a, b) = (w.id(), w.id()); w.track_of.insert(t.id.clone(), a); w.channel_of.insert(t.id.clone(), b); }

    // ----- Channels -----
    let mut structure: Vec<String> = vec![];
    for t in sg.tracks.iter().filter(|t| t.parent.is_none()).chain(sg.returns.iter()) { structure.push(w.track_xml(t)?); }
    let master_id = sg.master_id.clone();
    let mut main_inner = String::new();
    if let Some(m) = &sg.main { main_inner += &w.devices_xml(m)?; }
    main_inner += &tag("Mute", vec![("value", bo(false)), ("id", st(w.id())), ("name", st("Mute"))], None);
    let main_vol = sg.main.as_ref().map_or(0.0, |m| m.volume_db);
    main_inner += &w.volume(main_vol, master_id.as_deref().unwrap_or("master"));
    structure.push(tag("Track", vec![("contentType", st("audio")), ("loaded", bo(true)), ("id", st(master_track.clone())), ("name", st("Main"))],
        Some(&tag("Channel", vec![("audioChannels", n(2.0)), ("role", st("master")), ("solo", bo(false)), ("id", st(w.master_channel.clone()))], Some(&main_inner)))));

    // ----- What each track plays (as engine.ts fill does) -----
    let ids: HashSet<&str> = sg.tracks.iter().map(|t| t.id.as_str()).collect();
    for c in sg.clips.iter() {
        if c.lane.as_deref().is_some_and(|l| !l.is_empty()) || !ids.contains(c.span.t.as_str()) { continue; }
        let t = sg.tracks.iter().find(|t| t.id == c.span.t).unwrap();
        w.play(t, c, c.span.s, c.span.s + edit::length_ticks(sg, c));
    }
    for t in &sg.tracks { for (c, s, e) in Editor::comp_pieces(sg, t, None) { w.play(t, c, s, e); } }

    // ----- Session View: a clip slot per filled slot, scenes in order -----
    let mut scenes_xml: Vec<String> = vec![];
    for sc in &sg.session.scenes {
        let mut slots: Vec<String> = vec![];
        for t in &sg.tracks {
            let c = sg.session.slots.get(&format!("{}/{}", t.id, sc.id)).and_then(|id| sg.session.clips.iter().find(|c| &c.id == id));
            let clip = match c { Some(c) => w.slot_clip(t, c), None => String::new() };
            if !clip.is_empty() { let sid = w.id(); slots.push(tag("ClipSlot", vec![("track", w.track_of.get(&t.id).cloned().map(A::S)), ("hasStop", bo(true)), ("id", st(sid))], Some(&clip))); }
        }
        let (a, b) = (w.id(), w.id());
        scenes_xml.push(tag("Scene", vec![("id", st(a)), ("name", some(&sc.name))], Some(&tag("Lanes", vec![("timeUnit", st("beats")), ("id", st(b))], Some(&slots.join(""))))));
    }
    if !w.missing.is_empty() {
        let m = &w.missing;
        w.report.push(format!("Still loading, left out: {}{}.", m.iter().take(5).cloned().collect::<Vec<_>>().join(", "), if m.len() > 5 { format!(" and {} more", m.len() - 5) } else { String::new() }));
    }

    // ----- Automation -----
    let mut lane_xml: Vec<String> = vec![];
    for t in sg.tracks.iter().chain(sg.returns.iter()) {
        let mut auto = String::new();
        for l in w.lanes_of(&t.id) { auto += &w.points_xml(&t.id, &l); }
        let (lid, cid) = (w.id(), w.id());
        let clips = w.clip_xml.get(&t.id).map(|c| c.join("")).unwrap_or_default();
        lane_xml.push(tag("Lanes", vec![("track", w.track_of.get(&t.id).cloned().map(A::S)), ("id", st(lid))], Some(&(tag("Clips", vec![("id", st(cid))], Some(&clips)) + &auto))));
    }
    if let Some(mid) = &master_id {
        let mut auto = String::new();
        for l in w.lanes_of(mid).into_iter().filter(|l| l.target == "vol" || l.target.starts_with("fx:")) { auto += &w.points_xml(mid, &l); }
        if !auto.is_empty() { let lid = w.id(); lane_xml.push(tag("Lanes", vec![("track", st(master_track.clone())), ("id", st(lid))], Some(&auto))); }
    }

    let (num, den) = sg.sig;
    let (tempo_id, sig_id) = (w.id(), w.id());
    let tempo_xml = if tm.steady() { String::new() } else {
        let tid = w.id();
        let mut all: Vec<(f64, f64)> = vec![(0.0, tm.bpm0)];
        all.extend(tm.points.iter().map(|p| (p.tick, p.bpm)));
        let rp: Vec<String> = all.iter().enumerate().map(|(i, p)| {
            let ramp = tm.points.get(i).is_some_and(|q| q.ramp); // the point after this one (all[i + 1])
            tag("RealPoint", vec![("time", n(p.0 / PPQ)), ("value", n(p.1)), ("interpolation", st(if ramp { "linear" } else { "hold" }))], None)
        }).collect();
        tag("TempoAutomation", vec![("id", st(tid)), ("unit", st("bpm")), ("name", st("Tempo"))], Some(&(tag("Target", vec![("parameter", st(tempo_id.clone()))], None) + &rp.join(""))))
    };
    let sig_xml = if tm.sigs.is_empty() { String::new() } else {
        let sid = w.id();
        tag("TimeSignatureAutomation", vec![("id", st(sid))], Some(&(tag("Target", vec![("parameter", st(sig_id.clone()))], None)
            + &tm.sig_starts().iter().map(|x| tag("TimeSignaturePoint", vec![("time", n(x.1 / PPQ)), ("numerator", n(x.2 as f64)), ("denominator", n(x.3 as f64))], None)).collect::<String>())))
    };
    let arrangement_id = w.id();
    let lanes_id = w.id();
    let markers = if sg.markers.is_empty() { String::new() } else {
        let mid = w.id();
        tag("Markers", vec![("id", st(mid))], Some(&sg.markers.iter().map(|m| tag("Marker", vec![("time", n(m.tick / PPQ)), ("name", st(m.name.clone()))], None)).collect::<String>()))
    };
    let project = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_string() + &tag("Project", vec![("version", st("1.0"))], Some(
        &(tag("Application", vec![("name", st("Togeda (headless)")), ("version", st("1.0"))], None)
        + &tag("Transport", vec![], Some(&(tag("Tempo", vec![("max", n(999.0)), ("min", n(20.0)), ("unit", st("bpm")), ("value", n(sg.bpm)), ("id", st(tempo_id)), ("name", st("Tempo"))], None)
            + &tag("TimeSignature", vec![("denominator", n(den as f64)), ("numerator", n(num as f64)), ("id", st(sig_id))], None))))
        + &tag("Structure", vec![], Some(&structure.join("")))
        + &tag("Arrangement", vec![("id", st(arrangement_id))], Some(
            // The schema's order: Lanes, Markers, TempoAutomation, TimeSignatureAutomation.
            &(tag("Lanes", vec![("timeUnit", st("beats")), ("id", st(lanes_id))], Some(&lane_xml.join("")))
            + &markers + &tempo_xml + &sig_xml)))
        + &tag("Scenes", vec![], Some(&scenes_xml.join(""))))));
    let metadata = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_string() + &tag("MetaData", vec![], Some(&tag("Title", vec![], Some(&esc(title)))));
    let mut entries = vec![("project.xml".to_string(), project.into_bytes()), ("metadata.xml".to_string(), metadata.into_bytes())];
    entries.append(&mut w.files);
    let zipped = zip(&entries)?;
    let pc = w.plugin_count;
    if pc > 0 { w.report.insert(0, format!("{} with {} settings; the other DAW needs {} installed.", plural(pc, "plug-in"), if pc == 1 { "its" } else { "their" }, if pc == 1 { "it" } else { "them" })); }
    Ok(Made { zip: zipped, report: w.report, files: entries.iter().filter(|e| e.0.starts_with("audio/")).count(), plugins: pc, lanes: w.lane_count })
}

/// togeda.ts `audioFiles`: Audio Files' hashes kept by name, size and time in Bounced Files/.render/hashes.json (a folder
/// that has no Audio Files is left alone; else Bounced Files/.render is made), each file's path by its SHA-256.
fn audio_files(o: &Open) -> Vec<(String, std::path::PathBuf)> {
    let dir = o.dir.join("Audio Files");
    if !dir.exists() { return vec![]; }
    let keep = o.dir.join("Bounced Files").join(".render").join("hashes.json");
    let known: serde_json::Value = std::fs::read_to_string(&keep).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::Value::Null);
    let mut now = serde_json::Map::new();
    let mut out = vec![];
    let mut names: Vec<_> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok()).collect()).unwrap_or_default();
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let nm = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        if nm.starts_with('.') || !p.is_file() { continue; }
        let (mtime, size) = crate::project::stamp(&p);
        let k = &known[&nm];
        let hash = match (k["size"].as_f64(), k["mtime"].as_f64(), k["hash"].as_str()) {
            (Some(s), Some(m), Some(h)) if s == size as f64 && m == mtime => h.to_string(),
            _ => sha256_hex(&std::fs::read(&p).unwrap_or_default()),
        };
        now.insert(nm, serde_json::json!({ "size": size, "mtime": mtime, "hash": hash }));
        out.push((hash, p));
    }
    let _ = std::fs::create_dir_all(keep.parent().unwrap());
    let _ = std::fs::write(&keep, serde_json::Value::Object(now).to_string());
    out
}

/// togeda.ts `exportAs --dawproject`: the file's path and the answer's JSON.
pub fn export_dawproject(o: &Open, out: Option<&str>) -> Result<String> {
    use crate::json as j;
    let mut pcm: Pcm = HashMap::new();
    for (hash, path) in audio_files(o) { pcm.insert(hash, decode_f32(&path)?); }
    let made = write_dawproject(o, &o.name, &pcm)?;
    let path = match out.filter(|p| !p.is_empty()) { Some(p) => crate::util::resolve(p), None => o.dir.join("Bounced Files").join(format!("{}.dawproject", o.out_name())) };
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
    std::fs::write(&path, &made.zip).map_err(|e| {
        let (code, text) = match e.raw_os_error() { Some(2) => ("ENOENT", "no such file or directory"), Some(13) => ("EACCES", "permission denied"), Some(21) => ("EISDIR", "illegal operation on a directory"), _ => return anyhow::anyhow!("{e}") };
        anyhow::anyhow!("{code}: {text}, open '{}'", path.display())
    })?;
    Ok(j::obj(vec![("file", j::s(path.to_string_lossy().to_string())), ("audioFiles", j::n(made.files as f64)), ("plugins", j::n(made.plugins as f64)), ("automationLanes", j::n(made.lanes as f64)),
        ("report", j::arr(made.report.into_iter().map(j::s).collect()))]).pretty())
}

#[cfg(test)]
mod tests {
    // An exported .dawproject read back by the app's own import (was the export cases of web/scripts/dawproject-test.mjs).
    use serde_json::Value;

    fn run(a: &[&str]) -> String { crate::run(a.iter().map(|s| s.to_string()).collect()).unwrap_or_else(|e| panic!("togeda {a:?}: {e}")) }
    fn wav(path: &std::path::Path, frames: u32) {
        let mut b = b"RIFF".to_vec();
        b.extend((36 + frames * 2).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(48000u32.to_le_bytes()); b.extend(96000u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend((frames * 2).to_le_bytes());
        for i in 0..frames { b.extend((((i as f64 / 10.0).sin() * 8000.0) as i16).to_le_bytes()); }
        std::fs::write(path, b).unwrap();
    }
    /// The project as JSON, ids swapped for names so two projects compare.
    fn shape(p: &str) -> Value {
        let mut j: Value = serde_json::from_str(&run(&["json", p])).unwrap();
        let names: Vec<(String, String)> = ["tracks", "returns"].iter().flat_map(|k| j[k].as_array().cloned().unwrap_or_default())
            .map(|t| (t["id"].as_str().unwrap_or("").to_string(), t["name"].as_str().unwrap_or("").to_string())).collect();
        let name_of = |id: &Value| id.as_str().and_then(|i| names.iter().find(|n| n.0 == i)).map_or(Value::Null, |n| Value::from(n.1.clone()));
        for k in ["tracks", "returns"] {
            for t in j[k].as_array_mut().unwrap() {
                t["id"] = Value::Null;
                t["out"] = name_of(&t["out"]);
                for c in t["clips"].as_array_mut().unwrap() { c["id"] = Value::Null; }
            }
        }
        serde_json::json!({ "bpm": j["bpm"], "sig": j["sig"], "tracks": j["tracks"], "returns": j["returns"], "main": j["main"]["volumeDb"] })
    }

    #[test]
    fn a_project_goes_out_as_dawproject_and_comes_back_the_same() {
        let dir = tempfile_dir();
        let p = dir.join("P").join("Song");
        let p = p.to_str().unwrap();
        let hit = dir.join("hit.wav");
        wav(&hit, 48000);
        run(&["new", p]);
        run(&["import", p, hit.to_str().unwrap(), "--track", "Audio 1", "--at", "3"]);
        run(&["return", p]);
        run(&["send", p, "Audio 1", "A", "-6", "--pre"]);
        run(&["track", p, "Bus"]);
        run(&["route", p, "Audio 1", "--output", "Bus"]);
        run(&["auto", p, "Audio 1", "vol", "1=0", "5=-12"]);
        run(&["tempo", p, "9=90", "17=~140", "--sig", "3=7/8"]);
        run(&["group", p, "Drums", "Bus"]);
        run(&["mix", p, "Audio 1", "--volume", "-3", "--pan", "0.25"]);
        // export --dawproject, with the audio read here (CI has no togeda-render to decode it).
        let o = crate::project::open(p).unwrap();
        let pcm: super::Pcm = super::audio_files(&o).into_iter().map(|(h, f)| {
            let b = std::fs::read(f).unwrap();
            (h, vec![b[44..].chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.0).collect()])
        }).collect();
        let made = super::write_dawproject(&o, "Song", &pcm).unwrap();
        assert_eq!((made.files, made.lanes), (1, 1));
        let file = dir.join("Song.dawproject");
        std::fs::write(&file, &made.zip).unwrap();
        let file = file.to_str().unwrap();

        let back = editor_core::dawproject::import_new(std::path::Path::new(file), &dir.join("Back")).unwrap();
        let q = back.file.parent().unwrap().to_str().unwrap().to_string();
        assert_eq!((back.tempo_changes, back.sig_changes, back.groups, back.returns), (2, 1, 1, 1), "{}", back.line());
        let (mut a, mut b) = (shape(&q), shape(p));
        // A dB ramp goes out as linear gain with fader-law points every 2 beats, so it comes back as those points
        // on the same line: 0 dB at bar 1 to -12 at bar 5 is -1.5 dB a half bar.
        let vol = a["tracks"][0]["automation"]["vol"].take();
        let line: Vec<String> = ["1.1.1=0", "1.3.1=-1.5", "2.1.1=-3", "2.3.1=-4.5", "3.1.1=-6", "3.3.1=-7.5", "4.1.1=-9", "4.5.1=-10.5", "5.2.1=-12"].map(String::from).into();
        assert_eq!(vol, serde_json::json!(line), "the volume ramp on its line");
        b["tracks"][0]["automation"]["vol"].take();
        assert_eq!(a, b, "tracks, clips, Output, group, mix and returns come back");
        assert_eq!(run(&["tempo", &q]), run(&["tempo", p]), "the same tempo map");
        assert_eq!(run(&["send", &q, "Audio 1"]), run(&["send", p, "Audio 1"]), "the same sends");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-dawproject-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
