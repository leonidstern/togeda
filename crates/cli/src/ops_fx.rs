//! `plugins` and `fx` (togeda.ts `installedPlugins`, `findPlugin`, the `fx` op, `learnParams`, `setParamShown`,
//! `pluginPresets`). The plug-in host (daw-bridge-headless) is asked over host.rs; without one the commands that
//! don't need it work as in Node. Omnisphere's own controls (`patch`, `fxrack`, `effect`, `omni`) are in omni.rs; `map` and
//! `tweak` (they measure every control through the plug-in host) aren't ported and say so.
use crate::args::Args;
use crate::host::{self, Host, NO_HOST};
use crate::json::num;
use crate::ops_core::{Op, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::{find_track, track_by_id};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use togeda_project::edit::{FxParam, NewFx, RackFields};
use togeda_project::types::{FxSlot, Song, Track};

pub(crate) fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
pub(crate) fn song(o: &Open) -> std::rc::Rc<Song> { o.ed.song() }

// ---------- the plug-ins on this computer ----------

#[derive(Clone, Debug)]
pub struct PluginInfo { pub id: String, pub format: String, pub name: String, pub vendor: String, pub category: Option<String> }

pub(crate) fn sv(v: &Value, k: &str) -> String { v.get(k).and_then(Value::as_str).unwrap_or("").to_string() }

/// Audio Units from togeda-render, VST3 and CLAP from the app's scan caches (togeda.ts `installedPlugins`).
pub fn installed_plugins() -> Vec<PluginInfo> {
    let mut out = vec![];
    if let Ok(bin) = crate::hits::render_bin() {
        if let Ok(r) = std::process::Command::new(bin).arg("au").output() {
            if r.status.success() {
                for line in String::from_utf8_lossy(&r.stdout).split('\n') {
                    if line.trim().is_empty() { continue; }
                    let Ok(v) = serde_json::from_str::<Value>(line) else { break };
                    out.push(PluginInfo { id: sv(&v, "id"), format: sv(&v, "format"), name: sv(&v, "name"), vendor: sv(&v, "vendor"), category: v.get("category").and_then(Value::as_str).map(String::from) });
                }
            }
        }
    }
    let data = host::app_data();
    let read = |f: &str| std::fs::read_to_string(data.join(f)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(Value::Object(b)) = read("vst3-cache.json").and_then(|v| v.get("bundles").cloned()) {
        for (_, b) in b { for c in b.get("classes").and_then(Value::as_array).into_iter().flatten() {
            out.push(PluginInfo { id: format!("VST3:{}", sv(c, "uid")), format: "VST3".into(), name: sv(c, "name"), vendor: sv(c, "vendor"), category: c.get("sub").and_then(Value::as_str).map(String::from) });
        } }
    }
    if let Some(Value::Object(f)) = read("clap-cache.json").and_then(|v| v.get("files").cloned()) {
        for (_, f) in f { for c in f.get("plugins").and_then(Value::as_array).into_iter().flatten() {
            out.push(PluginInfo { id: format!("CLAP:{}", sv(c, "id")), format: "CLAP".into(), name: sv(c, "name"), vendor: sv(c, "vendor"), category: c.get("features").and_then(Value::as_str).map(String::from) });
        } }
    }
    out
}

pub fn is_instrument(p: &PluginInfo) -> bool {
    let c = p.category.as_deref().unwrap_or("");
    let has = |w: &str| c.split('|').any(|x| x == w);
    c == "Instrument" || (p.format == "VST3" && has("Instrument") && !c.split('|').any(|x| x.starts_with("Fx"))) || (p.format == "CLAP" && has("instrument"))
}

/// Where a format ranks when one name has several: AU, VST3, CLAP, the person's hidden formats last. Spectrasonics'
/// plug-ins are always the AU first, whatever is hidden: their patches, maps and parameter links are the AU's (Leo
/// 2026-12-02, "opens as au and read what we had mapped").
pub fn format_rank(format: &str, vendor: &str, hidden: &[String]) -> usize {
    let at = ["AU", "VST3", "CLAP"].iter().position(|x| *x == format).unwrap_or(3);
    if vendor.eq_ignore_ascii_case("Spectrasonics") { return at; }
    at + if hidden.iter().any(|h| h == format) { 4 } else { 0 }
}

/// A plug-in by id, or by name ("Pro-Q 3", "FabFilter Pro-Q 3", "Pro-Q 3 VST3"): AU first, as the app's picker.
pub fn find_plugin(q: &str) -> Result<PluginInfo> {
    let all = installed_plugins();
    if let Some(p) = all.iter().find(|p| p.id == q) { return Ok(p.clone()); }
    // The plug-in host's built-in test plug-ins (Test:Bridge:Gain:1, for tests), by id.
    if let Some(rest) = q.strip_prefix("Test:Bridge:") {
        if let Some((name, n)) = rest.rsplit_once(':') {
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(PluginInfo { id: q.into(), format: "Test".into(), name: format!("Test {name}"), vendor: "DAW Bridge".into(), category: (name == "Synth").then(|| "Instrument".into()) });
            }
        }
    }
    let want = q.to_lowercase();
    let fmt = all.iter().find(|p| want.ends_with(&format!(" {}", p.format.to_lowercase()))).map(|p| p.format.clone());
    let base: String = match &fmt { Some(f) => { let n = want.chars().count() - (f.chars().count() + 1); want.chars().take(n).collect() } None => want.clone() };
    let hit = |p: &PluginInfo| p.name.to_lowercase() == base || format!("{} {}", p.vendor, p.name).to_lowercase() == base;
    let hidden: Vec<String> = std::fs::read_to_string(host::app_data().join("settings.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("hiddenFormats").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())).unwrap_or_default();
    let mut found: Vec<&PluginInfo> = all.iter().filter(|p| hit(p) && fmt.as_ref().is_none_or(|f| &p.format == f)).collect();
    found.sort_by_key(|p| format_rank(&p.format, &p.vendor, &hidden));
    if let Some(p) = found.first() {
        // Never fall back to Spectrasonics' VST3 by itself: patches and maps are the AU's, so a missing AU is an error.
        if fmt.is_none() && p.vendor.eq_ignore_ascii_case("Spectrasonics") && p.format != "AU" {
            bail!("{}'s AU wasn't found (the AU list comes from togeda-render au); add \"{} VST3\" to take the VST3 anyway", p.name, p.name);
        }
        return Ok((*p).clone());
    }
    let near: Vec<String> = all.iter().filter(|p| format!("{} {}", p.vendor, p.name).to_lowercase().contains(&base)).take(8).map(|p| format!("{} ({}, {})", p.name, p.vendor, p.format)).collect();
    bail!("no plug-in \"{q}\"{}", if near.is_empty() { ": togeda plugins lists them".to_string() } else { format!("; close: {}", near.join(", ")) })
}

/// `togeda plugins [words]`: no project.
pub fn plugins(rest: &[String]) -> String {
    let q = rest.iter().filter(|x| !x.starts_with("--")).cloned().collect::<Vec<_>>().join(" ").to_lowercase();
    let list: Vec<String> = installed_plugins().iter()
        .filter(|p| q.is_empty() || format!("{} {} {} {}", p.vendor, p.name, p.format, p.category.as_deref().unwrap_or("")).to_lowercase().contains(&q))
        .map(|p| format!("{}  {}  {}{}  {}", p.name, p.vendor, p.format, p.category.as_deref().filter(|c| !c.is_empty()).map_or(String::new(), |c| format!("  {c}")), p.id)).collect();
    if list.is_empty() { "none".into() } else { list.join("\n") }
}

// ---------- slots ----------

fn find_slot<'a>(t: &'a Track, r: &str) -> Option<&'a FxSlot> {
    if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) { return r.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| t.fx.get(i)); }
    t.fx.iter().find(|f| f.key == r || f.name.to_lowercase() == r.to_lowercase())
}
pub fn slot<'a>(t: &'a Track, r: &str) -> Result<&'a FxSlot> {
    find_slot(t, r).ok_or_else(|| anyhow!("no plug-in {r} on {}; it has: {}", t.name, if t.fx.is_empty() { "none".to_string() } else { t.fx.iter().enumerate().map(|(i, f)| format!("{} {}", i + 1, f.name)).collect::<Vec<_>>().join(", ") }))
}

/// presetName.ts: the preset or patch a plug-in's saved settings name.
pub fn preset_name(b64: Option<&str>) -> Option<String> {
    let b64 = b64.filter(|s| !s.is_empty())?;
    let cut = if b64.len() > 4_000_000 { let mut e = 4_000_000; while !b64.is_char_boundary(e) { e -= 1; } &b64[..e] } else { b64 };
    let text = String::from_utf8_lossy(&host::b64_decode(cut)?).to_string();
    let c: Vec<char> = text.chars().collect();
    let starts = |i: usize, w: &str| w.chars().enumerate().all(|(k, ch)| c.get(i + k) == Some(&ch));
    let keys = ["OrigPatchName", "PatchName", "patchName", "PresetName", "presetName", "ProgramName", "programName", "preset_name"];
    let tags = ["PatchName", "PresetName", "ProgramName"];
    let mut i = 0;
    while i < c.len() {
        let mut hit: Option<(String, usize)> = None;
        if c[i] == '<' {
            for tg in tags {
                if starts(i + 1, tg) && c.get(i + 1 + tg.len()) == Some(&'>') {
                    let from = i + 2 + tg.len();
                    let mut j = from;
                    while j < c.len() && c[j] != '<' && j - from < 120 { j += 1; }
                    if j < c.len() && c[j] == '<' && j - from <= 120 { hit = Some((c[from..j].iter().collect(), j + 1)); break; }
                }
            }
        } else {
            for k in keys {
                if starts(i, k) {
                    let mut j = i + k.len();
                    while c.get(j).is_some_and(|x| x.is_whitespace()) { j += 1; }
                    if c.get(j) != Some(&'=') { continue; }
                    j += 1;
                    while c.get(j).is_some_and(|x| x.is_whitespace()) { j += 1; }
                    if c.get(j) != Some(&'"') { continue; }
                    let from = j + 1;
                    let mut e = from;
                    while e < c.len() && c[e] != '"' && e - from < 120 { e += 1; }
                    if e < c.len() && c[e] == '"' { hit = Some((c[from..e].iter().collect(), e + 1)); break; }
                }
            }
        }
        match hit {
            Some((name, next)) => {
                let name = name.trim().to_string();
                if !name.is_empty() && name.chars().any(|x| x.is_alphanumeric()) { return Some(name.replace("&amp;", "&").replace("&quot;", "\"").replace("&apos;", "'")); }
                i = next.max(i + 1);
            }
            None => i += 1,
        }
    }
    None
}

/// togeda.ts `storedState`: a slot's settings, inline or by hash in the file.
pub fn stored_state(o: &Open, s: &FxSlot) -> Option<String> {
    s.state.clone().or_else(|| s.state_hash.as_ref().and_then(|h| kept_part(&o.plugins, h)).map(part_state))
}
/// The plug-in part named `hash`, only when its bytes are the ones the name promises: a damaged part is never used as
/// settings (it would be kept inline or under a new, matching hash and pass every later check).
pub fn kept_part<'a>(plugins: &'a std::collections::BTreeMap<String, Vec<u8>>, hash: &str) -> Option<&'a [u8]> {
    plugins.get(hash).map(Vec::as_slice).filter(|b| togeda_project::audio::sha256_hex(b) == hash)
}
/// A plug-in part as settings (base64).
pub fn part_state(b: &[u8]) -> String {
    // A part holds the plug-in's own bytes: reading the file (`read_parts`) turned older files' base64 text into them,
    // so the bytes are never guessed at here (settings made only of base64's letters are settings too).
    crate::host::base64(b)
}
/// `slotState`: what a plug-in gets here. A drum kit's `togeda-audio:` sounds need this folder's Audio Files.
pub fn slot_state(o: &Open, s: &FxSlot) -> Result<Option<String>> {
    let st = stored_state(o, s);
    if st.is_some() && s.kit { bail!("{}: a drum kit's settings need the kit's sounds put in; that isn't built yet", s.name); }
    Ok(st)
}

/// The rack's name a slot is in.
fn rack_name(t: &Track, f: &FxSlot) -> Option<String> {
    f.rack.as_ref().map(|id| t.racks.iter().find(|r| r.id == *id).map_or("Rack".to_string(), |r| r.name.clone()))
}

/// The same with settings held by hash read from the file (what `lines()` does through `storedState`).
fn lines_of(o: &Open, t: &Track) -> String {
    let l: Vec<String> = t.fx.iter().enumerate().map(|(i, f)| {
        let pr = preset_name(stored_state(o, f).as_deref());
        format!("{} {}{}  {} {}{}{}{}  [{}]", i + 1, f.name, pr.map_or(String::new(), |p| format!(": {p}")), f.vendor, f.format, if f.bypass { "  bypassed" } else { "" },
            if f.inst { "  instrument" } else { "" }, rack_name(t, f).map_or(String::new(), |r| format!("  in rack {r}")), f.key)
    }).collect();
    if l.is_empty() { format!("{} has no plug-ins", t.name) } else { l.join("\n") }
}

/// The list as `fx` answers: its lines, or under --json one object per slot.
fn list_out(o: &Open, t: &Track) -> Out {
    if !crate::json_out() { return Out::Text(lines_of(o, t)); }
    Out::Json(crate::json::arr(t.fx.iter().enumerate().map(|(i, f)| crate::json::obj(vec![
        ("n", crate::json::n((i + 1) as f64)), ("key", crate::json::s(f.key.clone())), ("name", crate::json::s(f.name.clone())), ("vendor", crate::json::s(f.vendor.clone())),
        ("format", crate::json::s(f.format.clone())), ("bypass", crate::json::J::Bool(f.bypass)), ("rack", rack_name(t, f).map_or(crate::json::J::Null, crate::json::J::Str)),
        ("instrument", crate::json::J::Bool(f.inst)), ("preset", preset_name(stored_state(o, f).as_deref()).map_or(crate::json::J::Null, crate::json::J::Str)),
    ])).collect()))
}

// ---------- through the plug-in host ----------

pub(crate) fn parse_params(list: &Value) -> Vec<FxParam> {
    list.as_array().map(|a| a.iter().map(|p| FxParam {
        id: sv(p, "id"), name: sv(p, "name"), unit: sv(p, "unit"), text: sv(p, "text"), steps: p.get("steps").and_then(Value::as_i64).unwrap_or(0), v: p.get("v").and_then(Value::as_f64).unwrap_or(f64::NAN),
    }).collect()).unwrap_or_default()
}

pub(crate) fn slot_json(o: &Open, s: &FxSlot) -> Result<Value> {
    Ok(json!({"key": s.key, "plugin": s.plugin, "bypass": true, "by": s.by, "params": s.params, "state": slot_state(o, s)?}))
}

/// One chain of one slot loaded in the host: `err` words the failures (they differ per command).
pub(crate) fn load_one(h: &mut Host, o: &Open, id: &str, label: &str, s: &FxSlot, err: &dyn Fn(&str, Option<&Value>) -> String) -> Result<()> {
    host::open_chain(&mut h.ws, id, &format!("{label}"), &o.project, &o.name, vec![slot_json(o, s)?])?;
    loop {
        let c = h.ws.next(&|x| (x["t"] == "chain" && x["track"] == id) || x["t"] == "error", 120_000)?;
        if c["t"] == "error" { bail!("{}", err("error", Some(&c))); }
        let st = c["slots"].as_array().and_then(|a| a.iter().find(|x| x["key"] == s.key)).and_then(|x| x["status"].as_str()).map(String::from);
        match st.as_deref() { Some("ok") => return Ok(()), Some("loading") => continue, other => bail!("{}", err(other.unwrap_or("undefined"), None)) }
    }
}

/// togeda.ts `learnParams`: the plug-ins with no parameter names (or `keys`) loaded once, their settings and parameters
/// saved into the project; `read` only collects what the plug-in shows now. Quietly nothing without a host.
pub(crate) fn learn_params(o: &mut Open, tid: &str, keys: Option<&[String]>, mut read: Option<&mut BTreeMap<String, Vec<FxParam>>>) -> Result<usize> {
    let sg = song(o);
    let Some(tr) = track_by_id(&sg, tid) else { return Ok(0) };
    let want: Vec<FxSlot> = tr.fx.iter().filter(|s| keys.map_or(s.info.as_ref().and_then(Value::as_array).is_none_or(|a| a.is_empty()), |k| k.contains(&s.key)) && !s.plugin.starts_with("Hardware:")).cloned().collect();
    let tname = tr.name.clone();
    drop(sg);
    if want.is_empty() || host::host_bin().is_none() { return Ok(0); }
    let turn = want.iter().any(|s| host::takes_turns(&s.plugin, &s.name, &s.vendor));
    let mut h = Host::open(turn)?;
    let r = (|| -> Result<usize> {
        let id = format!("learn:{tid}");
        let slots: Vec<Value> = want.iter().map(|s| slot_json(o, s)).collect::<Result<_>>()?;
        host::open_chain(&mut h.ws, &id, &format!("{tname} (parameters)"), &o.project, &o.name, slots)?;
        let chain = loop {
            let c = h.ws.next(&|x| (x["t"] == "chain" && x["track"] == id.as_str()) || x["t"] == "error", 120_000)?;
            if c["t"] == "error" || c["slots"].as_array().is_none_or(|a| a.iter().all(|x| x["status"] != "loading")) { break c; }
        };
        let mut n = 0;
        for s in &want {
            let ok = chain["slots"].as_array().and_then(|a| a.iter().find(|x| x["key"] == s.key)).is_some_and(|x| x["status"] == "ok");
            if !ok { continue; }
            h.ws.send(&json!({"t": "state", "track": id, "key": s.key}))?;
            let st = h.ws.next(&|x| x["t"] == "state" && x["track"] == id.as_str() && x["key"] == s.key.as_str(), 30_000)?;
            let ps = parse_params(&st["params"]);
            if !ps.is_empty() {
                match read.as_deref_mut() { Some(m) => { m.insert(s.key.clone(), ps); } None => { o.ed.set_fx_state(tid, &s.key, &s.plugin, st["data"].as_str().unwrap_or(""), &ps); } }
                n += 1;
            }
        }
        h.ws.send(&json!({"t": "unchain", "track": id}))?;
        Ok(n)
    })();
    h.close();
    r
}

/// A number and its unit from a plug-in's text or a value typed in its units ("-16 dB", "4:1", "1.2 kHz", "30ms").
pub fn unit_value(text: &str) -> Option<(f64, String)> {
    let t = text.trim().replace(',', ".");
    let low = t.to_lowercase();
    {
        let body = low.strip_prefix('-').unwrap_or(&low).trim_start();
        let rest = body.strip_prefix("infinity").or_else(|| body.strip_prefix("inf")).or_else(|| body.strip_prefix('∞'));
        let neg_inf_sym = low.strip_prefix('-').is_some_and(|r| r.trim_start().starts_with('∞'));
        if let Some(r) = rest { if low.starts_with('-') || low.starts_with("inf") || low.starts_with(char::is_whitespace) || neg_inf_sym || true { if body.starts_with("inf") || neg_inf_sym { return Some((f64::NEG_INFINITY, r.trim_start().to_string())); } } }
    }
    let c: Vec<char> = t.chars().collect();
    // (-?\d+(?:\.\d+)?(?:e[+-]?\d+)?)\s*(k(?=hz)|k(?![a-z]))?\s*(:\s*1|[a-z%°]+)?  (case-insensitive, first match anywhere)
    for start in 0..c.len() {
        let mut i = start;
        if c[i] == '-' { i += 1; }
        let d0 = i;
        while c.get(i).is_some_and(|x| x.is_ascii_digit()) { i += 1; }
        if i == d0 { continue; }
        if c.get(i) == Some(&'.') && c.get(i + 1).is_some_and(|x| x.is_ascii_digit()) { i += 1; while c.get(i).is_some_and(|x| x.is_ascii_digit()) { i += 1; } }
        if c.get(i).is_some_and(|x| *x == 'e' || *x == 'E') {
            let mut j = i + 1;
            if c.get(j).is_some_and(|x| *x == '+' || *x == '-') { j += 1; }
            let e0 = j;
            while c.get(j).is_some_and(|x| x.is_ascii_digit()) { j += 1; }
            if j > e0 { i = j; }
        }
        let mut n: f64 = c[start..i].iter().collect::<String>().parse().ok()?;
        let mut j = i;
        while c.get(j).is_some_and(|x| x.is_whitespace()) { j += 1; }
        let lower = |k: usize| c.get(k).map(|x| x.to_ascii_lowercase());
        let mut kilo = false;
        if lower(j) == Some('k') {
            let hz = lower(j + 1) == Some('h') && lower(j + 2) == Some('z');
            let alpha = lower(j + 1).is_some_and(|x| x.is_ascii_lowercase());
            if hz || !alpha { kilo = true; j += 1; }
        }
        let after_k = j;
        while c.get(j).is_some_and(|x| x.is_whitespace()) { j += 1; }
        let mut unit = String::new();
        if c.get(j) == Some(&':') {
            let mut k = j + 1;
            while c.get(k).is_some_and(|x| x.is_whitespace()) { k += 1; }
            if c.get(k) == Some(&'1') { unit = c[j..=k].iter().collect(); }
        }
        if unit.is_empty() {
            let mut k = j;
            while c.get(k).is_some_and(|x| x.is_ascii_alphabetic() || *x == '%' || *x == '°') { k += 1; }
            if k > j { unit = c[j..k].iter().collect(); }
        }
        let _ = after_k;
        let mut unit: String = unit.to_lowercase().chars().filter(|x| !x.is_whitespace()).collect();
        if kilo { n *= 1000.0; }
        if matches!(unit.as_str(), "s" | "sec" | "secs") { n *= 1000.0; unit = "ms".into(); }
        if unit == "khz" { n *= 1000.0; unit = "hz".into(); }
        return Some((n, unit));
    }
    None
}

/// A value typed in the plug-in's own units (has a unit, a ratio or a word), not a plain 0-1 number.
pub fn in_units(v: &str) -> bool {
    let t = v.trim();
    // !/^-?\d*\.?\d+$/
    let c: Vec<char> = t.chars().collect();
    let mut i = 0;
    if c.first() == Some(&'-') { i = 1; }
    let d0 = i;
    while c.get(i).is_some_and(|x| x.is_ascii_digit()) { i += 1; }
    let plain = if c.get(i) == Some(&'.') { let f = i + 1; let mut k = f; while c.get(k).is_some_and(|x| x.is_ascii_digit()) { k += 1; } k > f && k == c.len() } else { i > d0 && i == c.len() };
    !plain
}

struct Shown { name: String, v: f64, text: String, asked: Option<String> }

/// The values tried to find a value by its words: every step of a stepped parameter (a choice knob's 64 names all
/// read), else 21 points across.
fn probe_points(steps: i64) -> Vec<f64> {
    let n = if (2..=128).contains(&steps) { steps - 1 } else { 20 };
    (0..=n).map(|i| i as f64 / n as f64).collect()
}

/// togeda.ts `setParamShown`: a parameter set through the plug-in host so its own text comes back.
fn set_param_shown(o: &mut Open, tid: &str, tname: &str, s: &FxSlot, want: &str, value: &str) -> Result<Option<Shown>> {
    if host::host_bin().is_none() || s.plugin.starts_with("Hardware:") { return Ok(None); }
    let mut h = Host::open(host::takes_turns(&s.plugin, &s.name, &s.vendor))?;
    let r = (|| -> Result<Shown> {
        let id = format!("param:{tid}");
        let name = s.name.clone();
        load_one(&mut h, o, &id, &format!("{tname} (parameters)"), s, &|st, c| if st == "error" { let _ = c; format!("{name} didn't load in the plug-in host") } else { format!("{name} didn't load in the plug-in host ({st})") })?;
        h.ws.send(&json!({"t": "params", "track": id, "key": s.key}))?;
        let l = h.ws.next(&|x| x["t"] == "params" && x["track"] == id.as_str(), 30_000)?;
        let list: Vec<Value> = l["list"].as_array().cloned().unwrap_or_default();
        let w = want.to_lowercase();
        let par = list.iter().find(|x| sv(x, "id") == want).or_else(|| list.iter().find(|x| sv(x, "name").to_lowercase() == w)).or_else(|| list.iter().find(|x| x["i"].to_string() == want)).or_else(|| list.iter().find(|x| sv(x, "name").to_lowercase().contains(&w)))
            .ok_or_else(|| anyhow!("{} has no parameter \"{want}\": togeda fx <project> {tname} show <n> lists them", s.name))?.clone();
        let pid = sv(&par, "id");
        let set = |h: &mut Host, v: f64| -> Result<(f64, String)> {
            h.ws.send(&json!({"t": "set", "track": id, "key": s.key, "id": pid, "v": v}))?;
            let r = h.ws.next(&|x| x["t"] == "param" && x["track"] == id.as_str() && x["id"] == pid.as_str(), 10_000)?;
            Ok((r["v"].as_f64().unwrap_or(f64::NAN), sv(&r, "text")))
        };
        let mut asked: Option<String> = None;
        let best: (f64, String);
        if !in_units(value) { best = set(&mut h, crate::util::within(num_of(value, "value (0-1)")?, 0.0, 1.0, "value", "")?)?; }
        else {
            let goal = unit_value(value);
            let word = value.trim().to_lowercase();
            let mut tried: Vec<(f64, String, Option<f64>)> = vec![];
            let at = |h: &mut Host, v: f64, tried: &mut Vec<(f64, String, Option<f64>)>| -> Result<usize> {
                let r = set(h, v)?;
                let n = unit_value(&r.1).map(|u| u.0);
                tried.push((r.0, r.1, n));
                Ok(tried.len() - 1)
            };
            for v in probe_points(par.get("steps").and_then(Value::as_i64).unwrap_or(0)) { at(&mut h, v, &mut tried)?; }
            let named = tried.iter().find(|x| x.1.trim().to_lowercase() == word).or_else(|| tried.iter().find(|x| x.1.to_lowercase().contains(&word))).cloned();
            let exact = tried.iter().find(|x| x.1.trim().to_lowercase() == word).cloned();
            let has_digit = word.chars().any(|c| c.is_ascii_digit());
            // A step named exactly as asked ("1/16 T", "Tape") wins over reading the words as a number.
            if let Some(x) = exact { best = set(&mut h, x.0)?; }
            else if goal.is_none() || (named.is_some() && !has_digit) {
                let Some(nm) = named else { bail!("{} never shows \"{value}\" (it goes {} to {})", sv(&par, "name"), tried[0].1, tried[tried.len() - 1].1) };
                best = set(&mut h, nm.0)?;
            } else {
                let g = goal.unwrap().0;
                let dist = |x: &Option<f64>| match x { None => f64::INFINITY, Some(n) if *n == g => 0.0, Some(n) => (n - g).abs() };
                let num0: Vec<&(f64, String, Option<f64>)> = tried.iter().filter(|x| x.2.is_some_and(|n| n.is_finite())).collect();
                if num0.is_empty() { bail!("{} shows no numbers ({}): give a 0-1 value", sv(&par, "name"), tried[0].1); }
                let (first, last) = (num0[0].1.clone(), num0[num0.len() - 1].1.clone());
                let mut lo: Option<usize> = None;
                for i in 0..tried.len() - 1 {
                    if let (Some(a), Some(b)) = (tried[i].2, tried[i + 1].2) { if (a - g) * (b - g) <= 0.0 && a != b { lo = Some(i); break; } }
                }
                if let Some(l) = lo {
                    let (mut a, mut b) = (tried[l].clone(), tried[l + 1].clone());
                    for _ in 0..16 {
                        let k = at(&mut h, (a.0 + b.0) / 2.0, &mut tried)?;
                        let mid = tried[k].clone();
                        let Some(mn) = mid.2 else { break };
                        if (a.2.unwrap() - g) * (mn - g) <= 0.0 { b = mid; } else { a = mid; }
                        if (b.0 - a.0).abs() < 1e-5 { break; }
                    }
                }
                let mut pick = tried[0].clone();
                for y in &tried { if dist(&y.2) < dist(&pick.2) { pick = y.clone(); } }
                best = set(&mut h, pick.0)?;
                if lo.is_none() { asked = Some(format!("{value} is past its range ({first} to {last})")); }
                else if dist(&pick.2) > (0.05f64).max(g.abs() * 0.01) { asked = Some(format!("{value} isn't one of its steps")); }
            }
        }
        h.ws.send(&json!({"t": "state", "track": id, "key": s.key}))?;
        let st = h.ws.next(&|x| x["t"] == "state" && x["track"] == id.as_str() && x["key"] == s.key.as_str(), 30_000)?;
        o.ed.set_fx_param(tid, &s.key, &pid, best.0, true);
        let ps = parse_params(&st["params"]);
        if !ps.is_empty() { o.ed.set_fx_state(tid, &s.key, &s.plugin, st["data"].as_str().unwrap_or(""), &ps); }
        h.ws.send(&json!({"t": "unchain", "track": id}))?;
        Ok(Shown { name: sv(&par, "name"), v: best.0, text: best.1, asked })
    })();
    h.close();
    r.map(Some)
}

/// togeda.ts `pluginPresets`: the plug-in's own presets, listed (`want` None) or one loaded.
pub struct Loaded { pub text: String, pub data: String, pub params: Vec<FxParam> }
/// `write`: the settings go into the project (fx preset); offer reads them back from a project that stays as it was.
pub fn plugin_presets(o: &mut Open, tid: &str, tname: &str, s: &FxSlot, want: Option<&str>, words: &str, write: bool) -> Result<Loaded> {
    if host::host_bin().is_none() { bail!("no plug-in host: cmake --build build-bridge --target daw-bridge-headless"); }
    let mut h = Host::open(host::takes_turns(&s.plugin, &s.name, &s.vendor))?;
    let r = (|| -> Result<Loaded> {
        let id = format!("presets:{tid}");
        host::open_chain(&mut h.ws, &id, &format!("{tname} (presets)"), &o.project, &o.name, vec![slot_json(o, s)?])?;
        loop {
            let c = h.ws.next(&|x| (x["t"] == "chain" && x["track"] == id.as_str()) || x["t"] == "error", 120_000)?;
            if c["t"] == "error" { bail!("{}: {}", s.name, c.get("message").filter(|m| !m.is_null()).or(c.get("code")).and_then(Value::as_str).unwrap_or("undefined")); }
            match c["slots"][0]["status"].as_str() { Some("ok") => break, Some("loading") | None => {} Some(st) => bail!("{} didn't load here ({st})", s.name) }
        }
        h.ws.send(&json!({"t": "presets", "track": id, "key": s.key}))?;
        let l = h.ws.next(&|x| x["t"] == "presets" && x["track"] == id.as_str(), 30_000)?;
        let list: Vec<Value> = l["list"].as_array().cloned().unwrap_or_default();
        let label = |p: &Value| { let f = sv(p, "folder"); if f.is_empty() { sv(p, "name") } else { format!("{f}/{}", sv(p, "name")) } };
        let Some(want) = want else {
            let w: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
            let shown: Vec<String> = list.iter().enumerate().filter(|(_, p)| w.iter().all(|x| label(p).to_lowercase().contains(x))).take(200).map(|(i, p)| format!("{} {}", i + 1, label(p))).collect();
            o.read_only = true;
            return Ok(Loaded { text: if shown.is_empty() { format!("{} lists no presets{}", s.name, if w.is_empty() { "" } else { " with those words" }) } else { shown.join("\n") }, data: String::new(), params: vec![] });
        };
        let wl = want.to_lowercase();
        let i: i64 = if !want.is_empty() && want.bytes().all(|b| b.is_ascii_digit()) { want.parse::<i64>().unwrap_or(0) - 1 } else { list.iter().position(|p| sv(p, "name").to_lowercase() == wl || label(p).to_lowercase() == wl).map_or(-1, |x| x as i64) };
        let j = if i >= 0 { i } else { list.iter().position(|p| label(p).to_lowercase().contains(&wl)).map_or(-1, |x| x as i64) };
        if j < 0 || list.get(j as usize).is_none() {
            // A sound from its mapped library files (togeda library map): only its own browser loads those.
            let nth = song(o).tracks.iter().chain(song(o).returns.iter()).chain(song(o).main.iter()).find(|t| t.id == tid).and_then(|t| t.fx.iter().position(|x| x.key == s.key)).map_or(0, |p| p + 1);
            if let Some(m) = crate::library::preset_in_library(&s.plugin, &s.name, &s.vendor, want, nth)? { bail!("{m}"); }
            bail!("{} has no preset \"{want}\" (fx … presets {nth} lists them)", s.name);
        }
        h.ws.send(&json!({"t": "loadPreset", "track": id, "key": s.key, "i": j}))?;
        let r = h.ws.next(&|x| (x["t"] == "presetLoaded" && x["track"] == id.as_str()) || x["t"] == "error", 30_000)?;
        if r["t"] == "error" { bail!("{}", r.get("message").and_then(Value::as_str).map_or(format!("{} didn't load that preset", s.name), String::from)); }
        let ps = parse_params(&r["params"]);
        let data = r["data"].as_str().unwrap_or("").to_string();
        if write {
            o.ed.set_fx_state(tid, &s.key, &s.plugin, &data, &ps);
            for p in &ps { if p.v.is_finite() { o.ed.set_fx_param(tid, &s.key, &p.id, p.v, true); } }
        }
        h.ws.send(&json!({"t": "unchain", "track": id}))?;
        Ok(Loaded { text: format!("{}: preset {} loaded", s.name, label(&list[j as usize])), data, params: ps })
    })();
    h.close();
    r
}

// ---------- fx ----------

fn nope(what: &str) -> anyhow::Error { anyhow!("fx {what} isn't built yet") }

fn texts_file(o: &Open, s: &FxSlot) -> PathBuf {
    use sha2::{Digest, Sha256};
    let st = stored_state(o, s);
    let sh = match (&s.state_hash, &st) { (Some(h), _) => Value::String(h.clone()), (None, Some(st)) => Value::String(hex(&Sha256::digest(st.as_bytes()))), _ => Value::Null };
    let params: serde_json::Map<String, Value> = s.params.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let key = hex(&Sha256::digest(serde_json::to_string(&json!([s.plugin, sh, params])).unwrap_or_default().as_bytes()));
    host::keep_dir().join("cache").join("fx-texts").join(format!("{key}.json"))
}

fn fx_op(o: &mut Open, a: &Args) -> Result<Out> {
    let tname = a.pos.first().cloned().unwrap_or_default();
    let action = a.pos.get(1).cloned();
    let args: Vec<String> = a.pos.iter().skip(2).cloned().collect();
    let sg = song(o);
    let tr = if tname.to_lowercase() == "main" { sg.main.clone().ok_or_else(|| anyhow!("no track"))? } else { find_track(&sg, &tname)?.clone() };
    drop(sg);
    let tid = tr.id.clone();
    let cur = |o: &Open| -> Track { let s = song(o); track_by_id(&s, &tid).cloned().unwrap_or_else(|| tr.clone()) };
    let Some(action) = action else { o.read_only = true; return Ok(list_out(o, &cur(o))); };
    match action.as_str() {
        "add" => {
            let p = find_plugin(&args.join(" "))?;
            let key: String = uuid().replace('-', "").chars().take(16).collect();
            let inst = is_instrument(&p);
            if inst && !tr.midi { bail!("{} is an instrument: put it on a MIDI track (togeda midi-track)", p.name); }
            o.ed.add_fx(&tid, &NewFx { key: key.clone(), plugin: p.id.clone(), name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst }, !a.has("at"));
            if let Some(at) = a.str("at") {
                let n = num_of(&at, "at")?;
                o.ed.place_fx(&tid, &key, (n - 1.0).max(0.0) as usize, false);
                o.ed.commit();
            }
            // Its parameters' names and settings, from the plug-in itself, as the app saves them.
            let _ = learn_params(o, &tid, Some(&[key]), None);
            return Ok(list_out(o, &cur(o)));
        }
        "rack" => {
            let keys: Vec<String> = args.iter().map(|r| slot(&cur(o), r).map(|s| s.key.clone())).collect::<Result<_>>()?;
            if keys.is_empty() { return Err(crate::util::usage("rack <n…>: the plug-ins to group")); }
            let Some(id) = o.ed.group_fx(&tid, &keys) else { bail!("{}: nothing to group", tr.name) };
            if let Some(n) = a.str("name") { o.ed.set_rack(&tid, &id, RackFields { name: Some(n.chars().take(64).collect()), ..Default::default() }); }
            let name = cur(o).racks.iter().find(|r| r.id == id).map_or("Rack".to_string(), |r| r.name.clone());
            return t(format!("{} plug-ins in a rack ({name})", keys.len()));
        }
        "macro" => return macro_cmd(o, a, &tid, &tr, &args),
        "remove" | "bypass" | "move" | "param" | "show" | "fxrack" | "effect" | "omni" | "patch" | "map" | "tweak" | "presets" | "preset" => {}
        _ => return Err(crate::util::usage(format!("fx action \"{action}\": usage: togeda fx <project> <track> [add|rack|macro|remove|bypass|move|param|show|presets|preset|patch|fxrack|effect]"))),
    }
    let first = args.first().cloned().unwrap_or_default();
    let mut s = slot(&cur(o), &first)?.clone();
    // No names yet (added before, never loaded): read them from the plug-in first, and keep them.
    let mut learned = false;
    if (action == "show" || action == "param") && s.info.as_ref().and_then(Value::as_array).is_none_or(|a| a.is_empty()) {
        learned = learn_params(o, &tid, Some(&[s.key.clone()]), None).unwrap_or(0) > 0;
    }
    if learned { s = slot(&cur(o), &s.key)?.clone(); }
    match action.as_str() {
        "remove" => o.ed.remove_units(&tid, &[s.key.clone()]),
        "bypass" => {
            let on = match args.get(1).map(String::as_str) { Some("on") => true, Some("off") => false, _ => return Err(crate::util::usage("bypass <n> on|off")) };
            o.ed.set_fx_bypass(&tid, &s.key, on)
        }
        "move" => { let n = num_of(args.get(1).map_or("undefined", |x| x), "to")?; o.ed.place_fx(&tid, &s.key, (n - 1.0).max(0.0) as usize, false); o.ed.commit(); }
        "param" => {
            let want = args.get(1).cloned().unwrap_or_default();
            let value = args.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
            if value.is_empty() { bail!("param <n> <parameter> <value>: 0-1, or in the plug-in's units (-16dB, 4:1, 30ms)"); }
            // Through the plug-in host: its own text back, and values in its units.
            let r = match set_param_shown(o, &tid, &tr.name, &s, &want, &value) { Ok(r) => r, Err(e) => { if in_units(&value) { return Err(e); } None } };
            if let Some(r) = r {
                return t(format!("{}  {}  {}  ({}){}", s.name, r.name, r.text, num(round_to(r.v, 4)), r.asked.map_or(String::new(), |q| format!("\n  {q}: set to the nearest"))));
            }
            if in_units(&value) { bail!("{NO_HOST}"); }
            let id = s.info.as_ref().and_then(Value::as_array).and_then(|l| l.iter().find(|p| sv(p, "id") == want || sv(p, "name").to_lowercase() == want.to_lowercase())).map(|p| sv(p, "id")).unwrap_or(want);
            o.ed.set_fx_param(&tid, &s.key, &id, crate::util::within(num_of(&value, "value (0-1)")?, 0.0, 1.0, "value", "")?, true);
        }
        "show" => return show(o, &tid, &tr, &s, learned),
        "fxrack" | "effect" => return t(crate::omni::omnisphere_fx(o, &tid, &tr, &s, &action, &args.iter().skip(1).cloned().collect::<Vec<_>>().join(" "), a)?),
        "omni" => return t(crate::omni::omni_cmd(o, &tid, &tr, &s, &args[1..], a)?),
        "patch" => return t(crate::omni::patch(o, &tid, &tr, &s, &args.iter().skip(1).cloned().collect::<Vec<_>>().join(" "), a)?),
        "map" | "tweak" => return Err(nope(&action)),
        "presets" | "preset" => {
            let rest = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            return t(if action == "preset" { plugin_presets(o, &tid, &tr.name, &s, Some(&rest), "", true)?.text } else { plugin_presets(o, &tid, &tr.name, &s, None, &rest, true)?.text });
        }
        _ => return Err(crate::util::usage(format!("fx action \"{action}\": usage: togeda fx <project> <track> [add|remove|…]"))),
    }
    Ok(list_out(o, &cur(o)))
}

fn show(o: &mut Open, tid: &str, tr: &Track, s: &FxSlot, learned: bool) -> Result<Out> {
    // The plug-in's own text for each value, read again from the plug-in when a value was set without it.
    let mut now: BTreeMap<String, Vec<FxParam>> = BTreeMap::new();
    let file = texts_file(o, s);
    if let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) { now.insert(s.key.clone(), parse_params(&v)); }
    if !learned && !now.contains_key(&s.key) {
        let _ = learn_params(o, tid, Some(&[s.key.clone()]), Some(&mut now));
        if let Some(p) = now.get(&s.key) {
            let _ = std::fs::create_dir_all(file.parent().unwrap());
            let arr: Vec<Value> = p.iter().map(|x| json!({"id": x.id, "name": x.name, "unit": x.unit, "text": x.text, "v": x.v})).collect();
            let _ = std::fs::write(&file, serde_json::to_string(&arr)?);
        }
    }
    let live: BTreeMap<String, &FxParam> = now.get(&s.key).map(|l| l.iter().map(|x| (x.id.clone(), x)).collect()).unwrap_or_default();
    o.read_only = !learned;
    let cur = { let sg = song(o); track_by_id(&sg, tid).and_then(|t| t.fx.iter().find(|x| x.key == s.key).cloned()).unwrap_or_else(|| s.clone()) };
    let p = &cur.params;
    let info: Vec<Value> = cur.info.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
    let _ = tr;
    let mut out = vec![format!("{} ({} {}){}", cur.name, cur.vendor, cur.format, if cur.bypass { " bypassed" } else { "" })];
    if info.is_empty() { out.push("  no parameter names: the plug-in host couldn't load it here (set by id meanwhile)".into()); }
    for x in &info {
        let id = sv(x, "id");
        let text = live.get(&id).map(|l| l.text.clone()).unwrap_or_else(|| sv(x, "text"));
        let unit = sv(x, "unit");
        let v = live.get(&id).map(|l| l.v).filter(|v| !v.is_nan()).or_else(|| x.get("v").and_then(Value::as_f64));
        let val = p.get(&id).copied().or(v);
        out.push(format!("  {id}  {}  {}{}{}", sv(x, "name"), if text.is_empty() { "?".to_string() } else { text.clone() },
            if !unit.is_empty() && !text.is_empty() && !text.to_lowercase().contains(&unit.to_lowercase()) { format!(" {unit}") } else { String::new() },
            val.map_or(String::new(), |v| format!("  ({})", num(round_to(v, 4))))));
    }
    for (k, v) in p { if !info.iter().any(|x| sv(x, "id") == *k) { out.push(format!("  {k}  {}", num(*v))); } }
    t(out.join("\n"))
}

fn macro_cmd(o: &mut Open, a: &Args, tid: &str, tr: &Track, args: &[String]) -> Result<Out> {
    let cur = |o: &Open| -> Track { let s = song(o); track_by_id(&s, tid).cloned().unwrap_or_else(|| tr.clone()) };
    let rref = args.first().cloned().unwrap_or_default();
    let c = cur(o);
    let rack = c.racks.iter().find(|r| r.id == rref || r.name.to_lowercase() == rref.to_lowercase()).or_else(|| if !rref.is_empty() && rref.bytes().all(|b| b.is_ascii_digit()) { rref.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| c.racks.get(i)) } else { None }).cloned();
    let Some(rack) = rack else {
        bail!("no rack {} on {}; racks: {}", if rref.is_empty() { "named".to_string() } else { rref }, tr.name, if c.racks.is_empty() { "none (fx … rack <n…> makes one)".to_string() } else { c.racks.iter().enumerate().map(|(i, r)| format!("{} {}", i + 1, r.name)).collect::<Vec<_>>().join(", ") });
    };
    let show = |o: &Open| -> String {
        let c = cur(o);
        let r = c.racks.iter().find(|r| r.id == rack.id).unwrap();
        let name_of = |slot: &str, param: &str| { let f = c.fx.iter().find(|x| x.key == slot); format!("{}/{}", f.map_or(slot.to_string(), |f| f.name.clone()), f.and_then(|f| f.info.as_ref()).and_then(Value::as_array).and_then(|l| l.iter().find(|x| sv(x, "id") == param)).map_or(param.to_string(), |x| sv(x, "name"))) };
        let l: Vec<String> = r.macros.iter().enumerate().filter(|(_, m)| !m.maps.is_empty() || m.name.as_deref().is_some_and(|n| !n.is_empty())).map(|(i, m)| {
            let nm = m.name.clone().unwrap_or_default();
            format!("{} {}{}{}: {}", i + 1, nm, if nm.is_empty() { "" } else { " " }, num(round_to(m.v, 3)),
                if m.maps.is_empty() { "nothing mapped".to_string() } else { m.maps.iter().map(|mp| format!("{} {}..{}", name_of(&mp.slot, &mp.param), num(round_to(mp.min, 3)), num(round_to(mp.max, 3)))).collect::<Vec<_>>().join(", ") })
        }).collect();
        if l.is_empty() { format!("{} has no macros mapped", rack.name) } else { l.join("\n") }
    };
    let Some(n_arg) = args.get(1) else { o.read_only = true; return t(show(o)); };
    let n = num_of(n_arg, "macro")? - 1.0;
    if n.fract() != 0.0 || !(0.0..8.0).contains(&n) { return Err(crate::util::usage("a macro is 1 to 8")); }
    let n = n as i64;
    let param = |o: &Open, spec: &str| -> Result<(FxSlot, String)> {
        let cut = spec.rfind('/').filter(|c| *c > 0);
        let Some(cut) = cut else { bail!("\"{spec}\": a parameter is <plug-in>/<parameter>, like \"Pro-Q 3/Gain\" or \"2/gain\"") };
        let c = cur(o);
        let f = slot(&c, &spec[..cut])?.clone();
        if f.rack.as_deref() != Some(rack.id.as_str()) { bail!("{} isn't in {}", f.name, rack.name); }
        let want = &spec[cut + 1..];
        let infos: Vec<Value> = f.info.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
        let info = infos.iter().find(|x| sv(x, "id") == want || sv(x, "name").to_lowercase() == want.to_lowercase());
        if !infos.is_empty() && info.is_none() { bail!("{} has no parameter \"{want}\" (fx … show lists them)", f.name); }
        let id = info.map_or(want.to_string(), |x| sv(x, "id"));
        Ok((f, id))
    };
    if let Some(u) = a.str("unmap") { let (f, id) = param(o, &u)?; o.ed.unmap_macro(tid, &rack.id, n, &f.key, &id); }
    if let Some(m) = a.str("map") {
        let (f, id) = param(o, &m)?;
        o.ed.map_macro(tid, &rack.id, n, &f.key, &id, f.params.get(&id).copied().unwrap_or(0.5), false);
        if a.has("min") || a.has("max") {
            let mn = match a.str("min") { Some(v) => num_of(&v, "min")?, None => 0.0 };
            let mx = match a.str("max") { Some(v) => num_of(&v, "max")?, None => 1.0 };
            o.ed.set_macro_range(tid, &rack.id, n, &f.key, &id, mn, mx);
        }
    }
    if let Some(nm) = a.str("name") { o.ed.set_macro_name(tid, &rack.id, n, Some(&nm).filter(|x| !x.is_empty()).map(String::as_str)); }
    if let Some(v) = args.get(2) {
        let v = crate::util::within(num_of(v, "value (0-1)")?, 0.0, 1.0, "value", "")?;
        o.ed.set_macro(tid, &rack.id, n, v, false);
        let maps = cur(o).racks.iter().find(|r| r.id == rack.id).map(|r| r.macros[n as usize].maps.clone()).unwrap_or_default();
        for mp in maps { o.ed.set_fx_param(tid, &mp.slot, &mp.param, mp.min + (mp.max - mp.min) * v, false); }
        o.ed.commit();
    }
    t(show(o))
}

pub const OPS_FX: &[Op] = &[
    Op { name: "fx", usage: "fx <project> <track|main> [add <plug-in> [--at n] | rack <n…> [--name …] | macro <rack> [<1-8> [value] [--map <plug-in>/<param> [--min --max]] [--unmap …] [--name …]] | remove <n> | bypass <n> on|off | move <n> <to> | param <n> <param> <0-1 | value in its units: -16dB, 4:1, 30ms, a word> | show <n> | presets <n> [words] | preset <n> <name|number> | patch <n> <name or filters> | fxrack <n> <rack preset> [--part n] | effect <n> <effect> …]",
        write: true,
        help: "a track's plug-ins: list (no action), add one by name or id, group some into a rack and map, name and turn its macros, remove, bypass, reorder, set a parameter (0-1, or in the plug-in's own units, found on its scale; prints the plug-in's own text), show one's parameters as the plug-in shows them now, list its own presets or load one by name; Omnisphere (Spectrasonics): load a patch from the person's library, an FX rack preset or one effect",
        run: fx_op },
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_made_only_of_base64_letters_go_to_the_plug_in_as_they_are() {
        assert_eq!(part_state(b"QUJD"), "UVVKRA==", "the bytes Q U J D, not the ABC they would decode to");
        assert_eq!(part_state(b"AAAA"), "QUFBQQ==");
    }
    #[test]
    fn a_damaged_settings_part_is_never_used_as_settings() {
        let mut plugins = std::collections::BTreeMap::new();
        let good = b"real settings".to_vec();
        let h = togeda_project::audio::sha256_hex(&good);
        plugins.insert(h.clone(), good.clone());
        assert_eq!(kept_part(&plugins, &h), Some(good.as_slice()));
        plugins.insert(h.clone(), b"damaged".to_vec());
        assert_eq!(kept_part(&plugins, &h), None, "bytes that don't match their name are not the plug-in's settings");
    }
    #[test]
    fn a_value_by_its_name_tries_every_choice_of_a_64_choice_knob() {
        let p = probe_points(64);
        assert_eq!((p.len(), p[0], p[63]), (64, 0.0, 1.0));
        assert!((p[17] - 17.0 / 63.0).abs() < 1e-12, "step 18 of 64 is tried exactly");
        assert_eq!(probe_points(0).len(), 21, "a knob without steps: 21 points across");
    }
    #[test]
    fn spectrasonics_is_always_the_au_first() {
        let hidden = vec!["AU".to_string()];
        let mut f = vec![("VST3", "Spectrasonics"), ("AU", "Spectrasonics")];
        f.sort_by_key(|(fmt, v)| format_rank(fmt, v, &hidden));
        assert_eq!(f[0].0, "AU");
        let mut g = vec![("AU", "Valhalla"), ("VST3", "Valhalla")];
        g.sort_by_key(|(fmt, v)| format_rank(fmt, v, &hidden));
        assert_eq!(g[0].0, "VST3", "another vendor's hidden format goes last");
    }
    #[test]
    fn units() {
        assert_eq!(unit_value("-16.0 dB"), Some((-16.0, "db".into())));
        assert_eq!(unit_value("4:1"), Some((4.0, ":1".into())));
        assert_eq!(unit_value("1.2 kHz"), Some((1200.0, "hz".into())));
        assert_eq!(unit_value("30ms"), Some((30.0, "ms".into())));
        assert_eq!(unit_value("2.35e+04 Hz"), Some((23500.0, "hz".into())));
        assert_eq!(unit_value("0.5 s"), Some((500.0, "ms".into())));
        assert_eq!(unit_value("-inf dB").map(|x| x.0), Some(f64::NEG_INFINITY));
        assert!(in_units("-16dB") && in_units("on") && !in_units("0.5") && !in_units("-.5") && !in_units("1"));
    }
    #[test]
    fn preset_names() {
        let b = |s: &str| { let mut o = String::new(); let t = host::base64(s.as_bytes()); o.push_str(&t); o };
        assert_eq!(preset_name(Some(&b("<X PatchName=\"\" OrigPatchName=\"Warm &amp; Soft\"/>"))), Some("Warm & Soft".into()));
        assert_eq!(preset_name(Some(&b("<PresetName>Lead</PresetName>"))), Some("Lead".into()));
        assert_eq!(preset_name(Some(&b("nothing"))), None);
        assert_eq!(preset_name(None), None);
    }
}
