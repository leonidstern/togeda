//! Spectrasonics' own controls in `fx` (togeda.ts `spectrasonicsLoad`, `omnisphereFx`, `omniCmd`, `omniRack`,
//! `editSpectrasonicsState`, `currentState`): a patch, an FX rack preset or one effect read from the person's own library
//! files and written into the plug-in's saved state, and Omnisphere's controls by name. A saved state is an AU's ClassInfo
//! (a property list whose data0 is the plug-in's own XML), changed through `plutil`, so Mac only, as the plug-ins are.
//! `fx … map` and `tweak` (they play every control through the plug-in host and measure it) and `patch --like` (a taste
//! profile's vibe words) aren't ported and say so.
use crate::args::Args;
use crate::host::{self, Host, NO_HOST};
use crate::library::*;
use crate::ops_fx::{learn_params, load_one, parse_params, slot_state, sv};
use crate::project::Open;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use togeda_project::edit::FxParam;
use togeda_project::types::{FxSlot, Track};

// ---------- the settings of a slot ----------

/// `currentState`: the slot's saved settings, or its plug-in's own when it has none yet.
pub fn current_state(o: &Open, tid: &str, tname: &str, s: &FxSlot) -> Result<(String, Vec<FxParam>)> {
    if let Some(have) = slot_state(o, s)?.filter(|h| !h.is_empty()) {
        let params = s.info.as_ref().and_then(Value::as_array).map(|l| l.iter().map(|p| {
            let id = sv(p, "id");
            FxParam { v: s.params.get(&id).copied().unwrap_or(0.0), name: sv(p, "name"), unit: sv(p, "unit"), text: sv(p, "text"), steps: p.get("steps").and_then(Value::as_i64).unwrap_or(0), id }
        }).collect()).unwrap_or_default();
        return Ok((have, params));
    }
    if host::host_bin().is_none() { bail!("{NO_HOST}"); }
    let mut h = Host::open(host::takes_turns(&s.plugin, &s.name, &s.vendor))?;
    let r = (|| -> Result<(String, Vec<FxParam>)> {
        let id = format!("state:{tid}");
        let name = s.name.clone();
        let mut fresh = s.clone();
        fresh.state = None; fresh.state_hash = None;
        load_one(&mut h, o, &id, &format!("{tname} (settings)"), &fresh, &|st, c| match c {
            Some(c) => format!("{name}: {}", c.get("message").filter(|m| !m.is_null()).or(c.get("code")).and_then(Value::as_str).unwrap_or("undefined")),
            None => format!("{name} didn't load here ({st})"),
        })?;
        h.ws.send(&json!({"t": "state", "track": id, "key": s.key}))?;
        let st = h.ws.next(&|x| x["t"] == "state" && x["track"] == id.as_str() && x["key"] == s.key.as_str(), 30_000)?;
        h.ws.send(&json!({"t": "unchain", "track": id}))?;
        Ok((st["data"].as_str().unwrap_or("").to_string(), parse_params(&st["params"])))
    })();
    h.close();
    r
}

fn plutil(args: &[&str]) -> Result<String> {
    let out = std::process::Command::new("plutil").args(args).output().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("spawnSync plutil ENOENT") } else { anyhow!("{e}") })?;
    if !out.status.success() { bail!("Command failed: plutil {}\n{}", args.join(" "), String::from_utf8_lossy(&out.stderr)); }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}
fn temp_dir() -> Result<PathBuf> {
    let d = std::env::temp_dir().join(format!("togeda-state-{}-{}", std::process::id(), now_ms() as u64));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
/// `/(<key>data0<\/key>\s*<data>)([\s\S]*?)(<\/data>)/`: (match start, end of group 1, end of group 2, match end).
fn data0(xml: &str) -> Option<(usize, usize, usize, usize)> {
    let key = "<key>data0</key>";
    let mut from = 0;
    while let Some(p) = xml[from..].find(key) {
        let i = from + p;
        let after = xml[i + key.len()..].trim_start_matches(|c: char| c.is_whitespace());
        if after.starts_with("<data>") {
            let g1 = xml.len() - after.len() + "<data>".len();
            if let Some(q) = xml[g1..].find("</data>") { return Some((i, g1, g1 + q, g1 + q + "</data>".len())); }
        }
        from = i + 1;
    }
    None
}
fn b64_text(t: &str) -> Vec<u8> { host::b64_decode(&t.split_whitespace().collect::<String>()).unwrap_or_default() }

/// `spectrasonicsXml`: the XML inside a Spectrasonics state (data0).
pub fn spectrasonics_xml(state: &str) -> Result<String> {
    let dir = temp_dir()?;
    let r = (|| -> Result<String> {
        let bin = dir.join("s.plist");
        std::fs::write(&bin, host::b64_decode(state).unwrap_or_default())?;
        let xp = plutil(&["-convert", "xml1", "-o", "-", &bin.to_string_lossy()])?;
        let Some((_, g1, g2, _)) = data0(&xp) else { bail!("no data0") };
        Ok(String::from_utf8_lossy(&b64_text(&xp[g1..g2])).to_string())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// `editSpectrasonicsState`: the slot's XML changed by `edit`, put back into its saved state.
pub fn edit_state(o: &mut Open, tid: &str, s: &FxSlot, data: &str, params: &[FxParam], edit: &mut dyn FnMut(&str) -> Result<String>) -> Result<()> {
    let dir = temp_dir()?;
    let r = (|| -> Result<()> {
        let bin = dir.join("s.plist");
        std::fs::write(&bin, host::b64_decode(data).unwrap_or_default())?;
        let xp = plutil(&["-convert", "xml1", "-o", "-", &bin.to_string_lossy()])?;
        let Some((m0, g1, g2, m1)) = data0(&xp) else { bail!("{}: its saved settings aren't the kind Togeda can change (no data0)", s.name) };
        let xml = String::from_utf8_lossy(&b64_text(&xp[g1..g2])).to_string();
        let next = edit(&xml)?;
        let x = dir.join("x.plist");
        std::fs::write(&x, format!("{}{}{}{}{}", &xp[..m0], &xp[m0..g1], host::base64(next.as_bytes()), &xp[g2..m1], &xp[m1..]))?;
        plutil(&["-convert", "binary1", "-o", &bin.to_string_lossy(), &x.to_string_lossy()])?;
        let bytes = std::fs::read(&bin)?;
        let b64 = host::base64(&bytes);
        if b64.len() <= togeda_project::edit::kit::MAX_FX_STATE { o.ed.set_fx_state(tid, &s.key, &s.plugin, &b64, params); }
        else {
            let hash = hex(&Sha256::digest(&bytes));
            o.plugins.insert(hash.clone(), b64.into_bytes());
            o.parts_changed = true;
            o.ed.set_fx_state_hash(tid, &s.key, &s.plugin, &hash, params);
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

// ---------- positions in a state's XML (JavaScript's indexOf and slice, byte offsets) ----------

/// `xml.indexOf(pat, from)` (a negative `from` is 0): -1 when not there.
fn idx(xml: &str, pat: &str, from: i64) -> i64 {
    let f = from.max(0) as usize;
    if f > xml.len() || !xml.is_char_boundary(f) { return -1; }
    xml[f..].find(pat).map_or(-1, |i| (i + f) as i64)
}
/// `xml.lastIndexOf(pat, from)`: a match that starts at `from` or before.
fn last_idx(xml: &str, pat: &str, from: i64) -> i64 {
    if from < 0 { return if xml.starts_with(pat) { 0 } else { -1 }; }
    let mut cap = ((from as usize).saturating_add(pat.len())).min(xml.len());
    while !xml.is_char_boundary(cap) { cap -= 1; }
    xml[..cap].rfind(pat).map_or(-1, |i| i as i64)
}
fn part_n(a: &Args) -> Result<i64> {
    let n = if a.has("part") { js_round(flag_num(a, "part")?) as i64 } else { 1 };
    if !(1..=8).contains(&n) { bail!("--part is 1 to 8"); }
    Ok(n)
}
fn clamp_boundary(x: &str, mut i: usize) -> usize { i = i.min(x.len()); while !x.is_char_boundary(i) { i -= 1; } i }

/// `omniRack`: where an Omnisphere effects rack sits in its saved XML (the rack's inside: start and end).
fn omni_rack(xml: &str, to: &str, part: i64) -> Result<(usize, usize)> {
    let inner = |open: &str, close: &str, from: i64, until: i64| -> Result<(usize, usize)> {
        let i = idx(xml, open, from);
        if i < 0 || i > until { bail!("no {to} effects rack in these settings"); }
        let a = idx(xml, ">", i) + 1;
        let b = idx(xml, close, a);
        if b < 0 { bail!("no {to} effects rack in these settings"); }
        Ok((a as usize, b as usize))
    };
    let t = to.to_lowercase();
    let all = xml.len() as i64;
    if t == "master" { return inner("<MEffRack", "</MEffRack>", 0, all); }
    if let Some(n) = t.strip_prefix("aux").map(|r| r.strip_prefix(':').unwrap_or(r)).filter(|r| matches!(*r, "1" | "2" | "3" | "4")) {
        let k = n.parse::<i64>().unwrap() - 1;
        return inner(&format!("<AEffRack{k}"), &format!("</AEffRack{k}>"), 0, all);
    }
    let mut at: i64 = -1;
    for _ in 0..part { at = idx(xml, "<SynthEngine", at + 1); if at < 0 { bail!("no part {part}"); } }
    let end = idx(xml, "</SynthEngine>", at);
    if let Some(l) = t.strip_prefix("layer").map(|r| r.strip_prefix(':').unwrap_or(r)).filter(|r| matches!(*r, "a" | "b" | "c" | "d")) {
        let mut v = at;
        for _ in 0..=("abcd".find(l).unwrap()) { v = idx(xml, "<VOICE", v + 1); if v < 0 || v > end { bail!("part {part} has no layer {}", l.to_uppercase()); } }
        return inner("<EFFRACK", "</EFFRACK>", v, idx(xml, "</VOICE>", v));
    }
    if t != "part" { bail!("--to part | layer:a-d | aux:1-4 | master"); }
    inner("<EFFRACK", "</EFFRACK>", last_idx(xml, "</VOICE>", end), end)
}

/// Omnisphere's values as its files keep them: a 32-bit float's bits in hex ("3f800000" is 1), "0" for 0.
fn omni_hex(v: f64) -> String {
    if v == 0.0 { return "0".into(); }
    let h = format!("{:08x}", (v as f32).to_bits());
    let t = h.trim_start_matches('0');
    if t.is_empty() { "0".into() } else { t.to_string() }
}
fn omni_value(h: &str) -> f64 { f32::from_bits(h.bytes().fold(0u32, |a, c| a.wrapping_mul(16).wrapping_add((c as char).to_digit(16).unwrap_or(0)))) as f64 }
fn r3(x: f64) -> f64 { js_round(x * 1000.0) / 1000.0 }

/// Where a part's patches are, by its role (Omnisphere's categories).
fn part_categories(role: &str) -> Option<Vec<&'static str>> {
    Some(match role {
        "chords" => vec!["Strings", "Pads + Strings", "Pads", "Keyboards", "Bowed Colors"], "pad" => vec!["Pads", "Pads + Strings", "Textures", "Textures Playable", "Vox Humana"],
        "bass" => vec!["Bass Sounds", "Synth Bass", "Strings"], "lead" => vec!["Picked + Plucked", "Bell Tones", "Keyboards", "Winds", "Bells and Vibes", "Guitars"],
        "drums" => vec!["Drums + Perc", "Percussive Organic", "Percussive Tonal", "Electro Perc"],
        "drone" => vec!["Textures", "Textures Soundscape", "Pads", "Noisescapes"], "texture" => vec!["Textures", "Noisescapes", "Textures Soundscape", "Textures Playable"],
        "sub" => vec!["Bass Sounds", "Synth Bass"], "motif" => vec!["Picked + Plucked", "Bell Tones", "Bells and Vibes", "Keyboards"], "impact" => vec!["Hits + Bits", "Hits and Bits", "Transition Effects", "Effects"],
        "kick" => vec!["Drums + Perc", "Percussive Organic", "Electro Perc"], "rim" => vec!["Drums + Perc", "Percussive Organic", "Percussive Tonal"], "top" => vec!["Drums + Perc", "Percussive Organic", "Electro Perc"],
        _ => return None,
    })
}

/// `fx <p> <track> patch <n> [<name>] [--search words] [--category … --mood … …] [--list n] [--part 1-8]`.
pub fn patch(o: &mut Open, tid: &str, tr: &Track, s: &FxSlot, name: &str, a: &Args) -> Result<String> {
    let product = ["Omnisphere", "Keyscape", "Trilian"].iter().find(|p| s.name.to_lowercase().contains(&p.to_lowercase())).copied();
    let Some(product) = product.filter(|_| s.vendor.to_lowercase().contains("spectrasonics")) else { bail!("{}: patches load only into Spectrasonics plug-ins (Omnisphere, Keyscape, Trilian)", s.name) };
    let mut filters = filter_flags(a);
    filters.retain(|f| f.0 != "like" && f.0 != "map");
    let search: Vec<String> = match a.flags.get("search") { Some(Some(v)) => js_split_ws(v), _ => vec![] };
    let mut pick = name.to_string();
    let mut why = String::new();
    // --map "clean dark pad, slow attack, no mud": the best match in the sound map (togeda library sounds), no rendering.
    if let Some(Some(m)) = a.flags.get("map") {
        let l = lookup(product, &[m.clone()], a.flags.get("role").and_then(|v| v.as_deref()), 1.0)?;
        let Some(top) = l.top.first() else { bail!("nothing mapped for \"{m}\" yet (togeda library sound-map {product})") };
        pick = js_str(top.row.get("name"));
        why = format!(" (the sound map's best for \"{m}\")");
    }
    let part = part_n(a)?;
    if let Some(Some(like)) = a.flags.get("like") {
        // --like <profile>: the profile's vibe words, in the part's categories (the track's role unless --role is given).
        let Some(p) = crate::taste_profile::load_profile(like)? else { bail!("no taste profile \"{like}\"") };
        let Some(wj) = crate::ops_taste_cmd::profile_words(&p) else { bail!("{} has no vibe read yet: taste add its songs again (links with --refresh)", p.name) };
        let words = crate::vibe::words_from_j(&wj);
        let Some(lib) = mapped_library(product)? else { bail!("togeda library map {product} first") };
        let role = match a.flags.get("role") { Some(Some(r)) => r.clone(), Some(None) => "true".to_string(), None => tr.role.clone().or_else(|| crate::ops_mix::guess_role(&tr.name).map(str::to_string)).unwrap_or_else(|| "chords".to_string()) };
        // (a --role given says the part itself: the track name's own gate, a kick or a shaker, only when it isn't)
        let gate = if a.flags.contains_key("role") { role.clone() } else { crate::ops_freq::gate_of(&tr.name, &role) };
        let cats = part_categories(&gate).or_else(|| part_categories(&role)).unwrap_or_else(|| part_categories("chords").unwrap());
        // A role's own words in a patch's name come first, then the vibe.
        let hint = |g: &str, n: &str| -> bool {
            let n = n.to_lowercase();
            let any = |w: &[&str]| w.iter().any(|x| n.contains(x));
            let word = |w: &str| n.match_indices(w).any(|(i, _)| { let b = n.as_bytes(); i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') });
            match g {
                "top" => any(&["shak", "hat", "tick", "maraca", "cabasa", "tamb", "seed", "rattle"]),
                "rim" => word("rim") || any(&["clack", "stick", "click", "snap", "knock", "wood"]),
                "kick" => any(&["kick", "taiko", "strike", "boom", "thud", "low drum", "bass drum"]),
                "impact" => word("hit") || any(&["impact", "boom", "slam", "stab", "thump"]),
                "sub" => word("sub") || any(&["808", "sine", "low end"]),
                "drone" => any(&["drone", "hum", "organ", "bowed"]),
                "texture" => any(&["texture", "noise", "air", "wind", "grain", "dust", "scape"]),
                _ => false,
            }
        };
        let entries: Vec<Entry> = lib.entries.iter().filter(|e| e.kind.as_deref() != Some("multi")).cloned().collect();
        let ranked0 = lib_rank(&entries, &cats, &words);
        let hinted = matches!(gate.as_str(), "top" | "rim" | "kick" | "impact" | "sub" | "drone" | "texture");
        let ranked: Vec<(Entry, f64, Vec<String>)> = if hinted {
            ranked0.iter().filter(|x| hint(&gate, &x.0.name)).cloned().chain(ranked0.iter().filter(|x| !hint(&gate, &x.0.name)).cloned()).collect()
        } else { ranked0 };
        if a.has("list") {
            o.read_only = true;
            let n = if matches!(a.flags.get("list"), Some(None)) { 20.0 } else { flag_num(a, "list")? };
            let mut out = vec![format!("{}'s vibe: {}; {}: {}", p.name, crate::vibe::vibe_line(&words), role, cats.join(", "))];
            out.extend(take_n(&ranked, n).iter().enumerate().map(|(i, x)| format!("{} {}  ({})", i + 1, entry_line(&x.0), x.2.join(", "))));
            out.push(format!("{} found", ranked.len()));
            return Ok(out.join("\n"));
        }
        if a.has("audition") { bail!("fx patch --like … --audition plays each candidate through the plug-in host and isn't ported to the Rust CLI yet"); }
        let best = ranked.first().map_or(0.0, |x| x.1);
        let top: Vec<&(Entry, f64, Vec<String>)> = ranked.iter().filter(|x| x.1 >= best - 0.5).take(8).collect();
        if top.is_empty() { bail!("no {product} {role} patch with {}'s words ({})", p.name, crate::vibe::vibe_line(&words)); }
        let seed = if a.has("seed") { flag_num(a, "seed")? } else { 0.0 };
        let k = seed % top.len() as f64;
        if k < 0.0 || k.fract() != 0.0 || k.is_nan() { bail!("Cannot read properties of undefined (reading 'e')"); }
        let pk = top[k as usize];
        pick = pk.0.name.clone();
        why = format!(" (for {}'s {}, as {})", p.name, pk.2.join(", "), role);
    }
    let list_on = match a.flags.get("list") { None => false, Some(None) => true, Some(Some(v)) => !v.is_empty() };
    if why.is_empty() && (name.is_empty() || !filters.is_empty() || !search.is_empty() || list_on) {
        let Some(lib) = mapped_library(product)? else { bail!("togeda library map {product} first (filters and search use the map)") };
        let entries: Vec<Entry> = lib.entries.iter().filter(|e| e.kind.as_deref() != Some("multi")).cloned().collect();
        let words: Vec<String> = if name.is_empty() { vec![] } else { js_split_ws(name) }.into_iter().chain(search).collect();
        let hits = lib_find(&entries, &filters, &words);
        if a.has("list") {
            o.read_only = true;
            let n = if matches!(a.flags.get("list"), Some(None)) { 20.0 } else { flag_num(a, "list")? };
            let mut out: Vec<String> = take_n(&hits, n).iter().enumerate().map(|(i, e)| format!("{} {}", i + 1, entry_line(e))).collect();
            out.push(format!("{} found", hits.len()));
            return Ok(out.join("\n"));
        }
        if hits.is_empty() { bail!("no {product} patch with those filters and words (library find {product} … shows what there is)"); }
        pick = hits[0].name.clone();
    }
    let Some(p) = spectrasonics_patch(product, &pick) else { bail!("no {product} patch \"{pick}\" in this Mac's library files") };
    let (data, params) = current_state(o, tid, &tr.name, s)?;
    edit_state(o, tid, s, &data, &params, &mut |xml| {
        // The multi's parts are its <SynthEngine> elements in order; part n's is swapped for the patch's.
        let mut at: i64 = -1;
        for _ in 0..part { at = idx(xml, "<SynthEngine", at + 1); if at < 0 { bail!("{}'s settings have no part {part}", s.name); } }
        let end = idx(xml, "</SynthEngine>", at);
        if end < 0 { bail!("{}'s settings have no part {part}", s.name); }
        Ok(format!("{}{}{}", &xml[..at as usize], p.engine, &xml[end as usize + "</SynthEngine>".len()..]))
    })?;
    Ok(format!("{} part {part}: {}  [{}]{why}", s.name, p.name, p.folder))
}

fn replace_first(x: &str, pat_open: &str, repl: &str) -> String {
    // `x.replace(/<pat_open>[^"]*"/, repl)`: pat_open is `Type="` or `Active="`
    match x.find(pat_open) {
        Some(i) => { let from = i + pat_open.len(); match x[from..].find('"') { Some(q) => format!("{}{}{}", &x[..i], repl, &x[from + q + 1..]), None => x.to_string() } }
        None => x.to_string(),
    }
}
/// ` P(\d+)="[^"]*"` → ` P$1="0"`, everywhere.
fn zero_ps(x: &str) -> String {
    let mut out = String::new();
    let mut rest = x;
    while let Some(i) = rest.find(" P") {
        let after = &rest[i + 2..];
        let d = after.bytes().take_while(u8::is_ascii_digit).count();
        if d > 0 && after[d..].starts_with("=\"") {
            if let Some(q) = after[d + 2..].find('"') {
                out.push_str(&rest[..i]);
                out.push_str(&format!(" P{}=\"0\"", &after[..d]));
                rest = &after[d + 2 + q + 1..];
                continue;
            }
        }
        out.push_str(&rest[..i + 2]);
        rest = after;
    }
    out.push_str(rest);
    out
}
/// `unit.replace(new RegExp(` ${k}="[^"]*"`), ...)`: the first ` P3="…"`.
fn set_attr(unit: &str, k: &str, v: &str) -> String {
    let pat = format!(" {k}=\"");
    match unit.find(&pat) {
        Some(i) => { let from = i + pat.len(); match unit[from..].find('"') { Some(q) => format!("{} {k}=\"{v}\"{}", &unit[..i], &unit[from + q + 1..]), None => unit.to_string() } }
        None => unit.to_string(),
    }
}
fn type_of(m: &str) -> String {
    match m.find("Type=\"") { Some(i) => { let f = i + 6; m[f..].find('"').map_or("?".to_string(), |q| m[f..f + q].to_string()) } None => "?".into() }
}

/// `fx <p> <track> fxrack <n> <rack preset> [--to …] [--part n]` and `effect <n> <effect> [--preset …] [--slot 1-4] [--to …] [--set P3=0.4,…] [--off]`.
pub fn omnisphere_fx(o: &mut Open, tid: &str, tr: &Track, s: &FxSlot, action: &str, name: &str, a: &Args) -> Result<String> {
    if !s.name.to_lowercase().contains("omnisphere") || !s.vendor.to_lowercase().contains("spectrasonics") { bail!("{}: Omnisphere's effects only go into Omnisphere", s.name); }
    // FX-Omnisphere (the effect plug-in) has one rack, the Master's: there it's the default.
    let fx_only = s.name.to_lowercase().starts_with("fx-omnisphere");
    let to = match a.flags.get("to") { Some(Some(t)) => t.clone(), _ => if fx_only { "master".into() } else { "part".into() } };
    let part = if a.has("part") { js_round(flag_num(a, "part")?) as i64 } else { 1 };
    let off = matches!(a.flags.get("off"), Some(None)) || matches!(a.flags.get("off"), Some(Some(v)) if !v.is_empty());
    let set_str = match a.flags.get("set") { Some(Some(v)) => Some(v.clone()), _ => None };
    let mut mods: Vec<String> = vec![];
    let mut said = String::new();
    if action == "fxrack" {
        if name.is_empty() { bail!("fx … fxrack <n> <rack preset name> (library find Omnisphere --kind rack lists them)"); }
        let Some(r) = spectrasonics_fx("Omnisphere", true, name, None) else { bail!("no Omnisphere FX rack \"{name}\" in this Mac's library files") };
        said = format!("rack {} [{}]", r.name, r.folder);
        mods = r.modules;
    } else if !off && (!name.is_empty() || set_str.is_none()) {
        // (No name with --set: the unit already in the slot keeps its place and only the settings change.)
        if name.is_empty() { bail!("fx … effect <n> <effect name> [--preset …] (library filters Omnisphere --filter library lists the effects)"); }
        let preset = match a.flags.get("preset") { Some(Some(p)) => p.clone(), _ => "Default Preset".into() };
        let r = spectrasonics_fx("Omnisphere", false, &preset, Some(name)).or_else(|| spectrasonics_fx("Omnisphere", false, "", Some(name)));
        let Some(r) = r else { bail!("no Omnisphere effect \"{name}\" in this Mac's library files") };
        said = format!("{} {}", r.folder, r.name);
        mods = r.modules.into_iter().take(1).collect();
    }
    let mut sets: Vec<(String, f64)> = vec![];
    if let Some(ss) = &set_str {
        for x in ss.split(',') {
            let mut p = x.split('=');
            let k = p.next().unwrap_or("").trim().to_uppercase();
            let v = match p.next() { None => f64::NAN, Some(v) => js_number(v) };
            sets.push((k, if v.is_nan() { v } else { v.clamp(0.0, 1.0) }));
        }
    }
    if sets.iter().any(|(k, v)| !(k.starts_with('P') && k.len() > 1 && k[1..].bytes().all(|c| c.is_ascii_digit())) || !v.is_finite()) { bail!("--set P<n>=<0-1>, for example --set P3=0.4"); }
    let (data, params) = current_state(o, tid, &tr.name, s)?;
    let mut before: Vec<String> = vec![];
    let slot_flag = if a.has("slot") { Some(js_round(flag_num(a, "slot")?) as i64 - 1) } else { None };
    edit_state(o, tid, s, &data, &params, &mut |xml| {
        let (ra, rb) = omni_rack(xml, &to, part)?;
        let have: Vec<String> = effect_modules(&xml[ra..rb], &["EFFMODULE"]).into_iter().map(String::from).collect();
        before = have.iter().map(|x| type_of(x)).collect();
        let empty = replace_first(&zero_ps(&replace_first(have.first().map_or("", String::as_str), "Type=\"", "Type=\"No Effect\"")), "Active=\"", "Active=\"0\"");
        let next: Vec<String>;
        if action == "fxrack" { next = (0..have.len()).map(|i| mods.get(i).cloned().unwrap_or_else(|| empty.clone())).collect(); }
        else {
            let slot = slot_flag.unwrap_or_else(|| before.iter().position(|b| b == "No Effect").map_or(0, |p| p as i64));
            if slot < 0 || slot >= have.len() as i64 { bail!("--slot is 1 to {}", have.len()); }
            let slot = slot as usize;
            let mut unit = if off { empty.clone() } else { mods.first().cloned().unwrap_or_else(|| have[slot].clone()) };
            if !off && mods.is_empty() { unit = have[slot].clone(); }
            for (k, v) in &sets { if unit.contains(&format!(" {k}=\"")) { unit = set_attr(&unit, k, &omni_hex(*v)); } }
            next = have.iter().enumerate().map(|(i, x)| if i == slot { unit.clone() } else { x.clone() }).collect();
            said = format!("{} in slot {}{}", if said.is_empty() { "slot".to_string() } else { said.clone() }, slot + 1, if sets.is_empty() { String::new() } else { format!(" ({})", sets.iter().map(|(k, v)| format!("{k}={}", fmt_f(*v))).collect::<Vec<_>>().join(", ")) });
        }
        Ok(format!("{}{}{}", &xml[..ra], next.join(" "), &xml[rb..]))
    })?;
    Ok(format!("{} {}: {} (was: {})", s.name, if to == "part" { format!("part {part}") } else { to.clone() }, if action == "effect" && off { "slot emptied".to_string() } else { said }, before.join(", ")))
}

// ---------- Omnisphere's controls by name ----------

fn unit_dir() -> PathBuf { lib_dir().join("omni-units") }
/// `unitNames`: a unit's settings named as measured (omni-units) or as Leo's knobs confirmed them.
fn unit_names(unit: &str) -> Vec<(String, String)> {
    use crate::json::J;
    let safe: String = { let mut o = String::new(); let mut run = false; for c in unit.chars() { if c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '+' | '-') { o.push(c); run = false; } else if !run { o.push('_'); run = true; } } o };
    let obj_of = |j: Option<&J>| -> Vec<(String, String)> { match j { Some(J::Obj(o)) => o.iter().map(|(k, v)| (k.clone(), js_str(Some(v)))).collect(), _ => vec![] } };
    let file = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|t| crate::jsonparse::parse_ordered(&t));
    let truth_all = file(unit_dir().join("truth.json"));
    // (Names known for sure: the knobs Leo assigned in Omnisphere's own window; a truth file's entry for a type replaces the seed's.)
    let truth: Vec<(String, String)> = match truth_all.as_ref().and_then(|t| t.get(unit)) { Some(x) => obj_of(Some(x)), None => if unit == "Super Verb" { vec![("P13".into(), "Mix".into())] } else { vec![] } };
    let measured = obj_of(file(unit_dir().join(format!("{safe}.json"))).as_ref().and_then(|j| j.get("names")));
    let mut keys: Vec<String> = vec![];
    for (k, _) in measured.iter().chain(truth.iter()) { if !keys.contains(k) { keys.push(k.clone()); } }
    keys.into_iter().map(|pp| {
        let t = truth.iter().find(|x| x.0 == pp).map(|x| x.1.clone());
        let m = measured.iter().find(|x| x.0 == pp).map(|x| x.1.clone()).filter(|x| !x.is_empty());
        let v = t.unwrap_or_else(|| match m { Some(m) if m != pp => { let t = m.as_str(); let cut = t.rfind(' ').filter(|i| t[i + 1..].bytes().all(|c| c.is_ascii_digit()) && !t[i + 1..].is_empty()).map_or(t.len(), |i| i); format!("{}?", &t[..cut]) } _ => pp.clone() });
        (pp, v)
    }).collect()
}

/// A control of layer A's synth: where its tag sits in the XML and which attribute holds its value.
struct Ctl { name: String, i: usize, a: String }
/// `attr`: the position of ` <a>="hex"` inside the tag at `i`.
fn attr(x: &str, i: usize, a: &str) -> Option<usize> {
    let e = idx(x, ">", i as i64);
    let end = if e < 0 { x.len().saturating_sub(1) } else { e as usize };
    let seg = x.get(i..end)?;
    let pat = format!("{a}=\"");
    for (p, c) in seg.char_indices() {
        if !c.is_whitespace() { continue; }
        let r = &seg[p + c.len_utf8()..];
        if let Some(v) = r.strip_prefix(pat.as_str()) {
            let d = v.bytes().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)).count();
            if d > 0 && v[d..].starts_with('"') { return Some(i + p); }
        }
    }
    None
}
impl Ctl {
    fn get(&self, x: &str) -> Option<f64> {
        let j = attr(x, self.i, &self.a)?;
        let w = &x[j..clamp_boundary(x, j + 24)];
        let mut from = 0;
        while let Some(p) = w[from..].find("=\"") {
            let v = &w[from + p + 2..];
            let d = v.bytes().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)).count();
            if d > 0 && v[d..].starts_with('"') { return Some(omni_value(&v[..d])); }
            from += p + 1;
        }
        None
    }
    fn set(&self, x: &str, v: f64) -> String {
        let Some(j) = attr(x, self.i, &self.a) else { return x.to_string() };
        let w = &x[j..clamp_boundary(x, j + 40)];
        // /\s\w+="([0-9a-f]+)"/
        let mut len = None;
        for (p, c) in w.char_indices() {
            if !c.is_whitespace() { continue; }
            let r = &w[p + c.len_utf8()..];
            let wl = r.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
            if wl > 0 && r[wl..].starts_with("=\"") {
                let h = &r[wl + 2..];
                let d = h.bytes().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)).count();
                if d > 0 && h[d..].starts_with('"') { len = Some(p + c.len_utf8() + wl + 2 + d + 1); break; }
            }
        }
        match len { Some(l) => format!("{} {}=\"{}\"{}", &x[..j], self.a, omni_hex(v), &x[j + l..]), None => x.to_string() }
    }
}
fn layer_a(xml: &str, part: i64) -> Vec<Ctl> {
    let mut out = vec![];
    let mut at: i64 = -1;
    for _ in 0..part { at = idx(xml, "<SynthEngine", at + 1); }
    let end = idx(xml, "</SynthEngine>", at);
    let v0 = idx(xml, "<VOICE", at);
    let v0e = idx(xml, "</VOICE>", v0);
    if v0 > 0 && v0 < end {
        let mut ctl = |name: String, tag: &str, a: &str| {
            let i = idx(xml, &format!("<{tag} "), v0 + 1);
            if i < 0 || i > v0e { return; }
            if attr(xml, i as usize, a).is_none() { return; }
            out.push(Ctl { name, i: i as usize, a: a.to_string() });
        };
        for (a, nm) in [("freq", "filter cutoff"), ("res", "filter resonance")] { ctl(format!("layer A {nm} (FILTER {a})"), "FILTER", a); }
        for (a, nm) in [("attk", "attack"), ("decy", "decay"), ("sust", "sustain"), ("rels", "release")] { ctl(format!("layer A amp {nm} (AENVPARAMS {a})"), "AENVPARAMS", a); }
        ctl("layer A unison width (UNI uwdth)".into(), "UNI", "uwdth");
    }
    out
}

/// One or more whitespace characters off the front.
fn ws1(t: &str) -> Option<&str> { let r = t.trim_start_matches(char::is_whitespace); (r.len() < t.len()).then_some(r) }
/// `<ML ID="n"  Ch="-1"  Kind="16"  PID="…">` entries of a state's MIDI-learn list: every id, and the PIDs.
fn ml_entries(xml: &str) -> (Vec<i64>, Vec<String>) {
    let (mut ids, mut pids) = (vec![], vec![]);
    let mut from = 0;
    while let Some(p) = xml[from..].find("<ML ID=\"") {
        let at = from + p;
        from = at + 1;
        let r = &xml[at + 8..];
        let d = r.bytes().take_while(u8::is_ascii_digit).count();
        if d == 0 { continue; }
        let Some(r) = r[d..].strip_prefix('"').and_then(ws1) else { continue };
        let Some(r) = r.strip_prefix("Ch=\"-1\"").and_then(ws1) else { continue };
        let Some(r) = r.strip_prefix("Kind=\"16\"") else { continue };
        ids.push(xml[at + 8..at + 8 + d].parse().unwrap_or(0));
        if let Some(pid) = ws1(r).and_then(|r| r.strip_prefix("PID=\"")) { if let Some(q) = pid.find('"') { if q > 0 { pids.push(pid[..q].to_string()); } } }
    }
    (ids, pids)
}

struct Place { where_: String, unit: String, slot: usize, to: String }

/// `fx <p> <track> omni <n> show | link | set "<where> > <unit> > <setting>" <0-1>`.
pub fn omni_cmd(o: &mut Open, tid: &str, tr: &Track, s: &FxSlot, args: &[String], a: &Args) -> Result<String> {
    if !s.name.to_lowercase().contains("omnisphere") { bail!("{} isn't Omnisphere", s.name); }
    let (verb, path, value) = (args.first(), args.get(1), args.get(2));
    let part = part_n(a)?;
    let (data, params) = current_state(o, tid, &tr.name, s)?;
    let xml = spectrasonics_xml(&data)?;
    let mut places: Vec<Place> = vec![];
    for to in ["part", "layer:a", "layer:b", "layer:c", "layer:d", "aux:1", "aux:2", "aux:3", "aux:4", "master"] {
        let Ok((ra, rb)) = omni_rack(&xml, to, part) else { continue };
        let seg = &xml[ra..rb];
        // /<EFFMODULE\b[^>]*Type="([^"]*)"/g (greedy: the last Type=" in the tag)
        let mut i = 0;
        let mut n = 0;
        while let Some(p) = seg[i..].find("<EFFMODULE") {
            let at = i + p;
            let after = at + "<EFFMODULE".len();
            i = at + 1;
            if seg[after..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') { continue; }
            let gt = seg[after..].find('>').map_or(seg.len(), |x| x + after);
            let tag = &seg[after..gt];
            let Some(k) = tag.rfind("Type=\"") else { continue };
            let Some(q) = tag[k + 6..].find('"') else { continue };
            let ty = &tag[k + 6..k + 6 + q];
            if ty != "No Effect" {
                let label = if to == "part" { "Part".to_string() } else {
                    let l = to.replacen("layer:", "Layer ", 1).replacen("aux:", "Aux ", 1).replacen("master", "Master", 1);
                    if let Some(r) = l.strip_prefix("Layer ") { format!("Layer {}", r.to_uppercase()) } else { l }
                };
                places.push(Place { where_: label, unit: ty.to_string(), slot: n, to: to.to_string() });
            }
            n += 1;
        }
    }
    let synth = layer_a(&xml, part);
    let values = |pl: &Place| -> Result<Vec<(String, f64)>> {
        let (ra, rb) = omni_rack(&xml, &pl.to, part)?;
        let tags: Vec<&str> = { let seg = &xml[ra..rb]; let mut v = vec![]; let mut i = 0; while let Some(p) = seg[i..].find("<EFFMODULE") { let at = i + p; let after = at + 10; i = at + 1; if seg[after..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') { continue; } if let Some(gt) = seg[after..].find('>') { v.push(&seg[at..after + gt + 1]); i = after + gt + 1; } } v };
        let tag = tags.get(pl.slot).copied().unwrap_or("");
        let mut out: Vec<(String, f64)> = vec![];
        let mut from = 0;
        while let Some(p) = tag[from..].find(" P") {
            let at = from + p + 1;
            let r = &tag[at + 1..];
            let d = r.bytes().take_while(u8::is_ascii_digit).count();
            from = at;
            if d == 0 || !r[d..].starts_with("=\"") { continue; }
            let h = &r[d + 2..];
            let hl = h.bytes().take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)).count();
            if hl == 0 || !h[hl..].starts_with('"') { continue; }
            let k = format!("P{}", &r[..d]);
            let v = r3(omni_value(&h[..hl]));
            match out.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = v, None => out.push((k, v)) }
        }
        Ok(out)
    };
    let verb_s = verb.map(String::as_str);
    if verb_s.is_none() || verb_s == Some("show") {
        o.read_only = true;
        let mut out = vec![format!("Omnisphere part {part} on {}:", tr.name), "  Layer A:".to_string()];
        for c in &synth {
            let nm = c.name.strip_prefix("layer A ").unwrap_or(&c.name);
            let nm = match nm.find(" (") { Some(i) => &nm[..i], None => nm };
            out.push(format!("    {nm}  {}", fmt_f(r3(c.get(&xml).unwrap_or(0.0)))));
        }
        for pl in &places {
            let names = unit_names(&pl.unit);
            let vs = values(pl)?;
            out.push(format!("  {} > {} (slot {}): {}{}", pl.where_, pl.unit, pl.slot + 1,
                vs.iter().map(|(p, v)| match names.iter().find(|x| x.0 == *p) { Some((_, n)) if !n.is_empty() && n != p => format!("{n} ({p}) {}", fmt_f(*v)), _ => format!("{p} {}", fmt_f(*v)) }).collect::<Vec<_>>().join(", "),
                if names.is_empty() { format!("  (not named yet: library omni-units --units \"{}\")", pl.unit) } else { String::new() }));
        }
        return Ok(out.join("\n"));
    }
    if verb_s == Some("link") {
        // Host automation for the part's own FX: every unit in the part's rack linked to the free AU parameters from 192
        // up (Omnisphere has 512), named settings only when the unit is named (all 15 else).
        let (ids, used) = ml_entries(&xml);
        let maxid: i64 = ids.into_iter().fold(if xml.contains("<SynthEngine") { 191 } else { -1 }, i64::max);
        let mut next = maxid + 1;
        let mut add = String::new();
        let mut said: Vec<String> = vec![];
        let mut added = 0;
        for pl in places.iter().filter(|x| x.to == "part" || x.to == "master") {
            let names = unit_names(&pl.unit);
            let ps: Vec<String> = if names.is_empty() { (0..15).map(|i| format!("P{i}")).collect() } else { names.iter().filter(|(pp, nm)| nm != pp).map(|(pp, _)| pp.clone()).collect() };
            for pp in ps {
                let pid = if pl.to == "master" { format!("FX_MSTR0_{}_{pp}", pl.slot) } else { format!("p{}_E{}_{pp}", part - 1, pl.slot + 1) };
                if used.contains(&pid) || next > 511 { continue; }
                add.push_str(&format!("<ML ID=\"{next}\"  Ch=\"-1\"  Kind=\"16\"  PID=\"{pid}\">\n</ML>\n "));
                said.push(format!("Param {next}: {} {}", pl.unit, names.iter().find(|x| x.0 == pp).map_or(pp.clone(), |x| x.1.clone())));
                next += 1; added += 1;
            }
        }
        if added == 0 { return Ok(format!("{}: nothing new to link (the part's rack units are linked already, or it has none)", tr.name)); }
        edit_state(o, tid, s, &data, &params, &mut |x| Ok(x.replacen("</MIDIlearn2>", &format!("{add}</MIDIlearn2>"), 1)))?;
        // The names the plug-in host gives them from now on, into the project too.
        let _ = learn_params(o, tid, Some(&[s.key.clone()]), None);
        let mut out = vec![format!("{}: {added} Omnisphere FX settings linked to host automation (lanes and knobs):", tr.name)];
        out.extend(said.iter().map(|x| format!("  {x}")));
        return Ok(out.join("\n"));
    }
    let (Some("set"), Some(path), Some(value)) = (verb_s, path, value) else { bail!("omni <n> show | link | set \"<where> > <unit> > <setting>\" <0-1>") };
    let v = num_of(value, "value")?.clamp(0.0, 1.0);
    let bits: Vec<String> = path.split('>').map(|x| x.trim().to_lowercase()).collect();
    if bits.len() == 2 && bits[0] == "layer a" {
        let Some(c) = synth.iter().find(|x| x.name.to_lowercase().contains(&bits[1])) else { bail!("no layer A control \"{}\" ({})", bits[1], synth.iter().map(|x| x.name.strip_prefix("layer A ").unwrap_or(&x.name).to_string()).collect::<Vec<_>>().join(", ")) };
        edit_state(o, tid, s, &data, &params, &mut |x| Ok(c.set(x, v)))?;
        return Ok(format!("{}: Layer A {} → {}", tr.name, c.name.strip_prefix("layer A ").unwrap_or(&c.name), fmt_f(v)));
    }
    if bits.len() != 3 { bail!("omni set \"<where> > <unit> > <setting>\", e.g. \"Master > Super Verb > Mix\""); }
    let Some(pl) = places.iter().find(|x| x.where_.to_lowercase() == bits[0] && x.unit.to_lowercase() == bits[1]) else {
        bail!("no {} on {} ({})", bits[1], bits[0], if places.is_empty() { "no units".to_string() } else { places.iter().map(|x| format!("{} > {}", x.where_, x.unit)).collect::<Vec<_>>().join(", ") });
    };
    let names = unit_names(&pl.unit);
    let is_p = bits[2].starts_with('p') && bits[2].len() > 1 && bits[2][1..].bytes().all(|c| c.is_ascii_digit());
    let pn = if is_p { Some(bits[2].to_uppercase()) } else { names.iter().find(|(_, n)| n.to_lowercase() == bits[2]).map(|(k, _)| k.clone()) };
    let Some(pn) = pn else { bail!("{} has no setting \"{}\"{}", pl.unit, bits[2], if names.is_empty() { format!(" (not named yet: library omni-units --units \"{}\")", pl.unit) } else { format!(" ({})", names.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(", ")) }) };
    // The same as `fx … effect <n> --slot <k> --to <where> --set P<n>=<v> --part <n>` on this project.
    let mut a2 = Args::default();
    for (k, val) in [("slot", (pl.slot + 1).to_string()), ("to", pl.to.clone()), ("set", format!("{pn}={}", fmt_f(v))), ("part", part.to_string())] { a2.flags.insert(k.into(), Some(val.clone())); a2.order.push((k.into(), Some(val))); }
    omnisphere_fx(o, tid, tr, s, "effect", "", &a2)?;
    Ok(format!("{}: {} > {} > {} ({pn}) → {}", tr.name, pl.where_, pl.unit, names.iter().find(|x| x.0 == pn).map_or(pn.clone(), |x| x.1.clone()), fmt_f(v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_values() {
        assert_eq!(omni_hex(0.0), "0");
        assert_eq!(omni_hex(1.0), "3f800000");
        assert_eq!(omni_hex(0.5), "3f000000");
        assert_eq!(omni_value("3f800000"), 1.0);
        assert_eq!(r3(omni_value(&omni_hex(0.4))), 0.4);
    }
    #[test]
    fn racks() {
        let xml = "<Root><SynthEngine><VOICE a=\"1\"><EFFRACK x><EFFMODULE Type=\"A\" P0=\"0\">m</EFFMODULE></EFFRACK></VOICE><VOICE><EFFRACK><EFFMODULE Type=\"B\"></EFFMODULE></EFFRACK></VOICE><EFFRACK><EFFMODULE Type=\"No Effect\"></EFFMODULE></EFFRACK></SynthEngine><MEffRack ok><EFFMODULE Type=\"M\"></EFFMODULE></MEffRack></Root>";
        let (a, b) = omni_rack(xml, "layer:a", 1).unwrap();
        assert!(xml[a..b].contains("Type=\"A\""));
        let (a, b) = omni_rack(xml, "layer:b", 1).unwrap();
        assert!(xml[a..b].contains("Type=\"B\""));
        let (a, b) = omni_rack(xml, "part", 1).unwrap();
        assert!(xml[a..b].contains("No Effect"));
        let (a, b) = omni_rack(xml, "master", 1).unwrap();
        assert!(xml[a..b].contains("Type=\"M\""));
        assert!(omni_rack(xml, "layer:c", 1).is_err());
        assert!(omni_rack(xml, "aux:1", 1).is_err());
        assert!(omni_rack(xml, "nowhere", 1).is_err());
    }
    #[test]
    fn unit_edits() {
        let u = "<EFFMODULE Type=\"X\" Active=\"1\" P0=\"3f800000\" P1=\"0\">";
        assert_eq!(zero_ps(u), "<EFFMODULE Type=\"X\" Active=\"1\" P0=\"0\" P1=\"0\">");
        assert_eq!(replace_first(u, "Type=\"", "Type=\"No Effect\""), "<EFFMODULE Type=\"No Effect\" Active=\"1\" P0=\"3f800000\" P1=\"0\">");
        assert_eq!(set_attr(u, "P0", "3f000000"), "<EFFMODULE Type=\"X\" Active=\"1\" P0=\"3f000000\" P1=\"0\">");
        assert_eq!(type_of(u), "X");
    }
    #[test]
    fn controls() {
        let xml = "<SynthEngine><VOICE><FILTER type=\"1\" freq=\"3f000000\" res=\"0\"></FILTER></VOICE></SynthEngine>";
        let c = layer_a(xml, 1);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].get(xml), Some(0.5));
        let y = c[0].set(xml, 1.0);
        assert!(y.contains(" freq=\"3f800000\""));
        assert_eq!(c[0].get(&y), Some(1.0));
    }
    #[test]
    fn data0_found() {
        let p = "<plist><dict><key>data0</key>\n  <data>\n  aGk=\n  </data></dict></plist>";
        let (m0, g1, g2, m1) = data0(p).unwrap();
        assert_eq!(&p[m0..m0 + 16], "<key>data0</key>");
        assert_eq!(String::from_utf8(b64_text(&p[g1..g2])).unwrap(), "hi");
        assert!(p[m1..].starts_with("</dict>"));
    }
}
