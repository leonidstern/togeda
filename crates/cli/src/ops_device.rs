//! `togeda device`: user devices (issue #631, DEV-8). A device is a `.togeda-device` file (crates/device) that runs
//! as the plug-in "Togeda:Device", its program kept as the slot's settings, so it lives inside the project.
//!
//! Without a project: `device check|blocks|test|save|list`. With one: `device <project> <track> add|edit|show|export|save|map|unmap|sidechain`.
use crate::args::Args;
use crate::host::{b64_decode, base64};
use crate::ops_core::{Op, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::{find_track, track_by_id};
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use togeda_device::{self as device, Device};
use togeda_project::edit::{FxParam, NewFx};
use togeda_project::types::{FxSlot, Track};

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }

/// My Devices: ~/Music/Togeda/Devices (DEV-7).
pub fn library_dir() -> PathBuf { crate::library::home_dir().join("Music/Togeda/Devices") }

/// A device file by path, else by name from My Devices.
fn read_file(what: &str) -> Result<(PathBuf, String)> {
    let p = PathBuf::from(what);
    let p = if p.is_file() { p } else {
        let lib = library_dir();
        let want = what.trim_end_matches(".togeda-device").to_lowercase();
        std::fs::read_dir(&lib).ok().into_iter().flatten().flatten().map(|e| e.path())
            .find(|f| f.extension().is_some_and(|x| x == "togeda-device") && f.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == want))
            .ok_or_else(|| anyhow!("no device file {what} (a path, or a name in {})", lib.display()))?
    };
    let src = std::fs::read_to_string(&p).with_context(|| format!("can't read {}", p.display()))?;
    Ok((p, src))
}

fn check(src: &str) -> Result<Device> { device::read(src).map_err(|e| anyhow!("{e}")) }
/// The same with its samples read from beside the file (else from `old`, the program the slot keeps) (DEV-14).
fn check_at(src: &str, file: &Path, old: Option<&str>) -> Result<Device> { device::read_in(src, file.parent(), old).map_err(|e| anyhow!("{e}")) }

fn count(n: usize, what: &str) -> String { format!("{n} {what}{}", if n == 1 { "" } else { "s" }) }

fn summary(d: &Device) -> String {
    let knobs = d.params.iter().map(|p| if p.choices.is_empty() { format!("{} {}", p.label, p.text(p.default)) } else { format!("{} {}", p.label, device::choices_text(&p.choices)) }).collect::<Vec<_>>();
    let knobs = if knobs.is_empty() { "none".into() } else { knobs.join(", ") };
    if d.kind == "midi" {
        let rules = d.blocks.iter().filter(|b| b.kind == "rule").count();
        let arp = d.blocks.iter().find(|b| b.kind == "arp").map_or(String::new(), |b| format!(", an arp ({})", b.option));
        let seq = if d.blocks.iter().any(|b| b.kind == "seq") { ", a step sequencer on the song's time" } else { "" };
        let tables = if d.tables.is_empty() { String::new() } else { format!(", {}", count(d.tables.len(), "table")) };
        return format!("{} v{}: MIDI device, {}{arp}{seq}{tables}, {} ({knobs})", d.name, d.version, count(rules, "note rule"), count(d.params.len(), "knob"));
    }
    let voices = match d.kind.as_str() { "instrument" => format!("instrument, {} voices, ", d.voices), "modulator" => "modulator (its sound passes through), ".into(), _ => String::new() };
    let outs = if d.mods.is_empty() { String::new() } else { format!(", outputs {} (togeda device … map)", d.mods.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join(", ")) };
    format!("{} v{}: {voices}{}, {} ({knobs}), about {} % of a core at 48 kHz", d.name, d.version, count(d.blocks.len(), "block"), count(d.params.len(), "knob"),
        pct(d.cost_ns / device::BUDGET_NS * 5.0)) + &memory(d) + &outs
}

/// The `!` lines of check: knobs and blocks nothing reads.
fn unread(d: &Device) -> String {
    let mut o = String::new();
    let unused = d.unused_params();
    if !unused.is_empty() { o += &format!("\n! {} nothing reads: {} (it would do nothing on the card)", if unused.len() == 1 { "a knob" } else { "knobs" }, unused.join(", ")); }
    let blocks = d.unused_blocks();
    if !blocks.is_empty() { o += &format!("\n! {} nothing reads: {} (it costs CPU and is never heard: read it in out, a mod or a display, or take it out)", if blocks.len() == 1 { "a block" } else { "blocks" }, blocks.join(", ")); }
    o
}

/// A share of a core: two decimals under 1 %, one above.
fn pct(x: f64) -> String { if x < 1.0 { format!("{x:.2}") } else { format!("{x:.1}") } }

/// Its buffers' memory when they hold any (delays, records): taken when it loads, capped.
fn memory(d: &Device) -> String {
    let m = d.memory_bytes();
    if m < 0.05e6 { String::new() } else { format!(", {:.1} MB of buffers (at most {:.0})", m / 1e6, device::MAX_MEMORY / 1e6) }
}

/// What the slot's settings say: the program text (with the engine's values once it has written them).
fn program_of(o: &Open, s: &FxSlot) -> Option<String> {
    let st = crate::ops_fx::stored_state(o, s)?;
    let bytes = b64_decode(st.trim())?;
    String::from_utf8(bytes).ok().filter(|p| p.starts_with("TDV1\n"))
}

fn device_slot<'a>(tr: &'a Track, r: &str) -> Result<&'a FxSlot> {
    let s = crate::ops_fx::slot(tr, r)?;
    if s.plugin != device::PLUGIN_ID { bail!("{} on {} isn't a device", s.name, tr.name); }
    Ok(s)
}

/// Writes a device into a slot: its program as the slot's settings, its knobs as the slot's parameters.
fn put(o: &mut Open, tid: &str, key: &str, d: &Device, values: Option<&[f64]>) -> bool {
    let values: Vec<f64> = values.map(<[f64]>::to_vec).unwrap_or_else(|| d.defaults());
    let program = d.program(Some(&values));
    let params: Vec<FxParam> = d.params.iter().zip(&values).map(|(p, v)| FxParam {
        id: p.id.clone(), name: p.label.clone(), unit: p.unit.clone(), text: p.text(p.plain(*v)), steps: if p.steps > 1 { p.steps } else { 0 }, v: *v,
    }).collect();
    let b64 = base64(program.as_bytes());
    if b64.len() <= togeda_project::edit::kit::MAX_FX_STATE { return o.ed.set_fx_state(tid, key, device::PLUGIN_ID, &b64, &params); }
    // A device with samples is kept in the file's plug-in parts, by hash, as large plug-in settings are.
    if b64.len() > MAX_PROGRAM { return false; }
    let hash = sha256_hex(program.as_bytes());
    o.plugins.insert(hash.clone(), program.into_bytes());
    o.parts_changed = true;
    o.ed.set_fx_state_hash(tid, key, device::PLUGIN_ID, &hash, &params);
    true
}
/// The most a device's settings may be (base64), samples in: what the engine reads.
const MAX_PROGRAM: usize = 16 * 1024 * 1024;
fn sha256_hex(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }

/// Values for a new version: a knob with the same name and kind keeps its setting, as the slot has it now (a knob
/// turned since the program was written), else as the program last saved it.
fn carried(old: &str, d: &Device, now: &std::collections::BTreeMap<String, f64>) -> Vec<f64> {
    let Some(src) = device::source_of(old) else { return d.defaults() };
    let Ok(was) = device::read(src) else { return d.defaults() };
    let vals = device::values_of(old).unwrap_or_else(|| was.defaults());
    d.params.iter().map(|p| {
        was.params.iter().zip(&vals).find(|(q, _)| q.id == p.id && q.choices.len() == p.choices.len())
            .map_or(p.norm(p.default), |(q, v)| p.norm(q.plain(now.get(&q.id).copied().filter(|x| x.is_finite()).unwrap_or(*v).clamp(0.0, 1.0))))
    }).collect()
}

fn dry() -> bool { crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) }

fn device_op(o: &mut Open, a: &Args) -> Result<Out> {
    let tname = a.pos.first().cloned().unwrap_or_default();
    let action = a.pos.get(1).cloned().unwrap_or_default();
    let args: Vec<String> = a.pos.iter().skip(2).cloned().collect();
    let sg = o.ed.song();
    let tr = if tname.to_lowercase() == "main" { sg.main.clone().ok_or_else(|| anyhow!("no track"))? } else { find_track(&sg, &tname)?.clone() };
    drop(sg);
    let tid = tr.id.clone();
    let cur = |o: &Open| -> Track { let s = o.ed.song(); track_by_id(&s, &tid).cloned().unwrap_or_else(|| tr.clone()) };
    match action.as_str() {
        "add" => {
            let what = args.join(" ");
            if what.is_empty() { bail!("device <project> <track> add <file or My Devices name> [--at n]"); }
            let (file, src) = read_file(&what)?;
            let d = check_at(&src, &file, None)?;
            let inst = d.kind == "instrument";
            if d.kind == "midi" && !tr.midi { bail!("{} is a MIDI device: put it on a MIDI track (togeda midi-track)", d.name); }
            if inst && !tr.midi { bail!("{} is an instrument: put it on a MIDI track (togeda midi-track)", d.name); }
            if inst && tr.fx.iter().any(|s| s.inst) { bail!("{} has an instrument already: swap it, or add another MIDI track", tr.name); }
            let key: String = togeda_project::util::uuid_v4().replace('-', "").chars().take(16).collect();
            o.ed.add_fx(&tid, &NewFx { key: key.clone(), plugin: device::PLUGIN_ID.into(), name: d.name.clone(), vendor: if d.by.is_empty() { "Togeda".into() } else { d.by.clone() }, format: "Togeda".into(), inst }, inst);
            if let Some(at) = a.str("at").filter(|_| !inst) { o.ed.place_fx(&tid, &key, (num_of(&at, "at")? - 1.0).max(0.0) as usize, false); }
            if !put(o, &tid, &key, &d, None) { bail!("the device is too large to keep in the project"); }
            // A MIDI device plays into the instrument: before it, after the MIDI devices there (DEV-12).
            if d.kind == "midi" { o.ed.set_fx_note_fx(&tid, &key, false); }
            o.ed.commit();
            t(format!("{} on {}: {}", d.name, tr.name, summary(&d)))
        }
        "edit" => {
            let s = device_slot(&cur(o), args.first().map_or("", |x| x))?.clone();
            let file = args.get(1).ok_or_else(|| anyhow!("device <project> <track> edit <n> <file>"))?;
            let (file, src) = read_file(file)?;
            let old = program_of(o, &s).unwrap_or_default();
            let was = device::source_of(&old).and_then(|x| device::read(x).ok());
            // Every saved change is a new version (DEV-7).
            let v = check(&src)?.version.max(was.as_ref().map_or(0, |w| w.version + 1));
            let d = check_at(&device::with_version(&src, v), &file, Some(&old))?;
            let vals = carried(&old, &d, &s.params);
            if !put(o, &tid, &s.key, &d, Some(&vals)) { bail!("the device is too large to keep in the project"); }
            if s.name != d.name { o.ed.rename_fx(&tid, &s.key, &d.name); }
            if d.kind == "midi" { o.ed.set_fx_note_fx(&tid, &s.key, false); }
            t(format!("{} on {} is now v{}: {}", d.name, tr.name, d.version, summary(&d)))
        }
        "save" => {
            // A device that came in with a project, into My Devices (DEV-7), as the device card's Save to My Devices.
            o.read_only = true;
            let s = device_slot(&cur(o), args.first().map_or("", |x| x))?.clone();
            let p = program_of(o, &s).ok_or_else(|| anyhow!("{} has no device file saved yet", s.name))?;
            if device::source_of(&p).is_none() { bail!("{} has no device file saved", s.name); }
            if dry() { return t(format!("would save {} to My Devices", s.name)); }
            let (to, said) = device::save_program_to(&library_dir(), &p).map_err(|e| anyhow!("{e}"))?;
            t(format!("{said}: {}", to.display()))
        }
        "map" | "unmap" => {
            // A device's modulation output moves a knob of another plug-in on the track (DEV-13).
            let tr_now = cur(o);
            let s = device_slot(&tr_now, args.first().map_or("", |x| x))?.clone();
            let p = program_of(o, &s).ok_or_else(|| anyhow!("{} has no device file saved yet", s.name))?;
            let d = device::source_of(&p).and_then(|x| device::read(x).ok()).ok_or_else(|| anyhow!("{} has no device file saved", s.name))?;
            let usage = || anyhow!("device <project> <track> {action} <n> <output> <plug-in>/<parameter>{}", if action == "map" { " [--depth -1..1]" } else { "" });
            let maps = togeda_project::edit::mod_maps(&s);
            if action == "unmap" && args.len() < 2 {
                for m in &maps { o.ed.set_fx_mod(&tid, &s.key, &m.output, &m.slot, &m.param, None, false); }
                o.ed.commit();
                return t(format!("{} moves no knobs now", s.name));
            }
            let output = args.get(1).ok_or_else(usage)?;
            if !d.mods.iter().any(|(n, _)| n == output) {
                bail!("{} has no output {output}; its outputs: {}", d.name, if d.mods.is_empty() { "none (add [mods] to its file)".to_string() } else { d.mods.iter().map(|m| m.0.clone()).collect::<Vec<_>>().join(", ") });
            }
            let (pl, param) = args.get(2).and_then(|x| x.rsplit_once('/')).ok_or_else(usage)?;
            let to = crate::ops_fx::slot(&tr_now, pl)?.clone();
            if to.key == s.key { bail!("a device can't move its own knobs"); }
            let infos: Vec<(String, String)> = to.info.as_ref().and_then(|i| i.as_array()).map(|a| a.iter().map(|p| (p["id"].as_str().unwrap_or("").to_string(), p["name"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
            let id = infos.iter().find(|(i, n)| i == param || n.eq_ignore_ascii_case(param)).map(|(i, _)| i.clone())
                .or_else(|| to.params.contains_key(param).then(|| param.to_string()))
                .ok_or_else(|| anyhow!("{} has no parameter {param}{}", to.name, if infos.is_empty() { " (run `togeda fx … show` once so its parameters are read)".to_string() } else { format!("; it has: {}", infos.iter().take(24).map(|x| x.1.clone()).collect::<Vec<_>>().join(", ")) }))?;
            let name = infos.iter().find(|(i, _)| *i == id).map_or(id.clone(), |x| x.1.clone());
            if action == "unmap" {
                if !o.ed.set_fx_mod(&tid, &s.key, output, &to.key, &id, None, true) { bail!("{output} doesn't move {}/{name}", to.name); }
                return t(format!("{} {output} no longer moves {}/{name}", s.name, to.name));
            }
            let depth = match a.str("depth") { Some(v) => num_of(&v, "depth")?, None => 0.5 };
            if !(-1.0..=1.0).contains(&depth) { bail!("--depth goes from -1 to 1"); }
            if !o.ed.set_fx_mod(&tid, &s.key, output, &to.key, &id, Some(depth), true) { bail!("couldn't map it"); }
            t(format!("{} {output} moves {}/{name} by {depth:+} of its range", s.name, to.name))
        }
        "sidechain" => {
            // The track a device hears as `sidechain`: that track's audio before its plug-ins (the card's Sidechain).
            let s = device_slot(&cur(o), args.first().map_or("", |x| x))?.clone();
            let from = args.get(1).ok_or_else(|| anyhow!("device <project> <track> sidechain <n> <track>|none"))?;
            let from_id = if from.eq_ignore_ascii_case("none") { None } else {
                let sg = o.ed.song();
                let f = find_track(&sg, from)?;
                if f.id == tid { bail!("a track can't be its own sidechain"); }
                Some((f.id.clone(), f.name.clone()))
            };
            if let Some(d) = program_of(o, &s).and_then(|p| device::source_of(&p).and_then(|x| device::read(x).ok())) {
                if from_id.is_some() && !d.hears_sidechain() { bail!("{} doesn't read `sidechain`: use it in a block or expr first", d.name); }
            }
            if dry() { return t(format!("would set {}'s sidechain to {}", s.name, from_id.as_ref().map_or("none", |f| f.1.as_str()))); }
            if !o.ed.set_fx_side(&tid, &s.key, from_id.as_ref().map(|f| f.0.as_str()), true) { bail!("couldn't set it (a protected track?)"); }
            t(match from_id { Some((_, n)) => format!("{} on {} hears {n} as its sidechain", s.name, tr.name), None => format!("{} on {} hears no sidechain", s.name, tr.name) })
        }
        "show" | "export" => {
            o.read_only = action == "show";
            let s = device_slot(&cur(o), args.first().map_or("", |x| x))?.clone();
            let p = program_of(o, &s).ok_or_else(|| anyhow!("{} has no device file saved yet", s.name))?;
            let src = device::source_of(&p).ok_or_else(|| anyhow!("{} has no device file saved", s.name))?.to_string();
            if action == "export" {
                let to = args.get(1).ok_or_else(|| anyhow!("device <project> <track> export <n> <file>"))?;
                o.read_only = true;
                if dry() { return t(format!("would write {to}")); }
                std::fs::write(to, &src)?;
                return t(format!("wrote {to}"));
            }
            t(src)
        }
        _ => bail!("usage: togeda {}", OPS_DEVICE[0].usage),
    }
}

/// The commands that take no project. None: not one of them (the project op runs).
pub fn global(rest: &[String]) -> Option<Result<String>> {
    let sub = rest.first()?.as_str();
    if !["check", "blocks", "test", "save", "list"].contains(&sub) { return None; }
    let a = Args::parse(&rest[1..]);
    Some((|| -> Result<String> {
        const TEST_USAGE: &str = "device test <file> [--in <audio>] [--side <audio>] [--set <knob>=<value> …] [--bpm n] [--sr n] [--out <wav|mid|json>] [--all] [--phrase]";
        let known: &[&str] = match sub { "check" => &["program"], "test" => &["in", "side", "set", "bpm", "sr", "out", "all", "phrase"], _ => &[] };
        if a.has("help") { return Ok(format!("usage: togeda {}", if sub == "test" { TEST_USAGE } else { OPS_DEVICE[0].usage })); }
        if let Some((k, _)) = a.order.iter().find(|(k, _)| !known.contains(&k.as_str()) && !GLOBAL_FLAGS.contains(&k.as_str())) {
            bail!("device {sub} has no --{k}{}", if known.is_empty() { String::new() } else { format!(" (it takes {})", known.iter().map(|k| format!("--{k}")).collect::<Vec<_>>().join(", ")) });
        }
        match sub {
            "blocks" => Ok(format!("Blocks (name option inputs=default  # what it does):\n{}\n\nExpr: numbers, + - * / % ^, < > <= >= == !=, && || !, a ? b : c, \
                params and blocks by name, in (this channel), sidechain, sr, beat, bpm (the tempo), pi, and for stereo work left and right (the input's two sides) and channel (0 left, 1 right); functions {}. \
                [defs] name = \"expr\": a named part any expr (and any def) reads by name, put in where it is read (each use counts toward an expr's 256 parts).\n\nSamples: [samples] name = \"file.wav\" (beside the device file; \
                sample, grain and wavetable play them; grain with source = \"<a record block>\" plays live input instead). Tables: [tables] name = [numbers] (up to 256; table steps through them).\n\nModulators hear the track's notes wherever they sit: \
                note, freq, velocity, pressure and slide of the last note played, gate (1 while a key is down) and cc(n), in blocks and mods.\n\nInstruments (kind = \"instrument\", voices = 1..16, default 8): \
                each voice runs the blocks for one note and reads note (MIDI number, bend included), freq (Hz), velocity (0..1), gate \
                (1 while the key or the sustain pedal holds it), and from an MPE controller pressure and slide (0..1; channels 2-16 bend \
                their own notes ±48), voice (which one, from 0) and voices (how many sound); cc(n) reads a controller (0..1); a voice is free again once gate is 0 and it is quiet. \
                A [post] table of blocks runs once on the voices' sum, after them: it reads that sum as in (or voices_out), params and its own blocks, \
                not a voice's names or blocks; its out is what the instrument plays (a reverb, delay or compressor on the whole instrument: \
                its tail rings on when the voices are free, and its CPU counts once).\n\nMIDI devices (kind = \"midi\", \
                before the instrument): [[notes]] rules (pitch, velocity, delay and length in beats, repeat 1-64, when; length 0 ends with the played note; hold = true stops its notes when the key is let go; on = \"release\" plays on the key's release) reading note, velocity, k (the repeat), rand, step (the seq's step, or how many steps the arp played; 0 with neither), beat, bpm and [tables] as name[i]; [state] name = start: memory between notes that rules and the seq read and a rule's set = {{ name = expr }} writes after each note it makes (pitch there is the note made; a reset starts them over); [seq] (a step sequencer on the song's time, no keys needed: rate in beats, steps, pitch, velocity, length in beats, when; reading step, the last key's note and velocity, rand, tables); \
                [arp] (order up/down/updown/played/random, rate in beats, octaves, gate).",
                device::kinds_help(), device::expr::FUNCS.iter().map(|(f, n)| format!("{f}/{n}")).collect::<Vec<_>>().join(" "))),
            "list" => {
                let mut l: Vec<String> = std::fs::read_dir(library_dir()).ok().into_iter().flatten().flatten().map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "togeda-device"))
                    .map(|p| match std::fs::read_to_string(&p).ok().and_then(|s| device::read(&s).ok()) { Some(d) => summary(&d), None => format!("{} (doesn't check out)", p.display()) }).collect();
                l.sort();
                Ok(if l.is_empty() { format!("no devices in {}", library_dir().display()) } else { l.join("\n") })
            }
            "check" => {
                let (file, src) = read_file(a.pos.first().map_or("", |x| x))?;
                let d = check_at(&src, &file, None)?;
                if a.has("program") { return Ok(d.program(None)); }
                Ok(format!("ok: {}{}", summary(&d), unread(&d)))
            }
            "save" => {
                let (file, src) = read_file(a.pos.first().map_or("", |x| x))?;
                let d = check_at(&src, &file, None)?;
                let to = library_dir().join(format!("{}.togeda-device", device::file_stem(&d.name)));
                if dry() { return Ok(format!("would save to My Devices: {}", to.display())); }
                let audio: Vec<_> = d.samples.iter().filter_map(|x| Some((x.name.clone(), x.audio.clone()?))).collect();
                let (to, said) = device::save_to(&library_dir(), &src, &audio).map_err(|e| anyhow!("{e}"))?;
                Ok(format!("{said}: {}", to.display()))
            }
            "test" => {
                let (file, src) = read_file(a.pos.first().map_or("", |x| x))?;
                let d = check_at(&src, &file, None)?;
                let values = set_values(&d, &a)?;
                // A fresh name, created only if nothing is there (never another file through a planted link).
                let tmp = std::env::temp_dir().join(format!("togeda-device-{}-{}.tdv", std::process::id(), togeda_project::util::uuid_v4()));
                { use std::io::Write; std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?.write_all(d.program(Some(&values)).as_bytes())?; }
                let mut args: Vec<String> = vec!["device".into(), tmp.to_string_lossy().into()];
                if d.hears_sidechain() { args.push("--hears-side".into()); }
                // Long enough to hear its longest delay or record come round (a 20 s tap with no feedback).
                args.push("--listen".into());
                // A device with mods hears at least 80 beats, so a 16-beat cycle comes round 5 times.
                let bpm_in = a.str("bpm").and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0).unwrap_or(120.0);
                let listen = if d.mods.is_empty() { d.listen_seconds() } else { d.listen_seconds().max(80.0 * 60.0 / bpm_in) };
                args.push(format!("{listen}"));
                // A seq plays on its own: on an empty track, unless --phrase plays it keys too.
                let empty = d.blocks.iter().any(|b| b.kind == "seq") && !a.has("phrase");
                if empty { args.push("--empty".into()); }
                // A MIDI device's --out is its notes (.mid or JSON), written here from the list; a sound's is a WAV.
                let midi = d.kind == "midi";
                for k in ["in", "side", "out", "bpm", "sr"] { if k == "out" && (dry() || midi) { continue; } if let Some(v) = a.str(k) { args.push(format!("--{k}")); args.push(v); } }
                let r = crate::hits::render_json(&args.iter().map(String::as_str).collect::<Vec<_>>());
                let _ = std::fs::remove_file(&tmp);
                let v = r?;
                let f = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(f64::NAN);
                let bpm = a.str("bpm").and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0).unwrap_or(120.0);
                // The rate it played at: --sr, else the input's own, else 48 kHz (what --out is written at).
                let rate = f("rate");
                let rate = if rate.is_finite() && rate > 0.0 { rate } else { 48_000.0 };
                let phrase = PHRASE.replace("48 kHz", &khz(rate));
                if v.get("midi").and_then(serde_json::Value::as_bool) == Some(true) {
                    let stuck = f("stuck");
                    let notes = made_notes(&v);
                    let shown = if a.has("all") { notes.len() } else { notes.len().min(SHOWN) };
                    let lines: Vec<String> = notes[..shown].iter().map(|n| format!("{:.3}s {} v{}{}", n.start, pitch_name(n.pitch), n.vel,
                        if n.len < 0.0 { " (never ends)".into() } else { format!(" {:.3}s", n.len) })).collect();
                    let cut = notes.len() - shown;
                    let wrote = match a.str("out").filter(|_| !dry()) {
                        Some(o) => { write_made(&o, &notes, bpm)?; format!("\nwrote {o} ({} notes{})", notes.len(), if o.to_lowercase().ends_with(".mid") { format!(", a MIDI file at {bpm} BPM") } else { ", JSON: start and length in seconds and beats".into() }) }
                        None => String::new(),
                    };
                    let heard = if empty { format!("played an empty MIDI track for 9.5 s with the song playing at {bpm} BPM (--phrase plays it the test phrase)") } else { phrase.clone() };
                    return Ok(format!("{}\n{heard}\nits {} notes became {}, the last {:.2} s in; {} (start, pitch, velocity 0-127, length):\n  {}{}{}{}", summary(&d), f("notesIn"), f("notesOut"), f("lastSeconds"),
                        if cut > 0 { format!("the first {shown}") } else { "all of them".into() },
                        lines.join("\n  "),
                        if cut > 0 { format!("\n  … {cut} more not shown (--all lists every one, --out <file.mid|file.json> writes them)") } else { String::new() },
                        if stuck > 0.0 { format!("\n! {stuck} notes never end: a rule's note must keep its played note's length") } else { String::new() },
                        wrote));
                }
                let mut notes = vec![];
                let inst = v.get("instrument").and_then(serde_json::Value::as_bool).unwrap_or(false);
                let sounding = v.get("sounding").and_then(serde_json::Value::as_bool).unwrap_or(false);
                if inst && sounding { notes.push("a note never stops: let `gate` end it (an env on gate, times the output)".into()); }
                if f("peakDb") > -0.1 { notes.push("reaches full scale: lower its gain or drive".into()); }
                if f("rmsDb") < -80.0 { notes.push(if inst { "almost silent: check `out` plays an osc at `freq` times `gate` or an env" } else { "almost silent: check `out` reads the signal" }.into()); }
                if f("dc").abs() > 0.01 { notes.push("DC offset: a filter hp at 20 Hz before out helps".into()); }
                if let Some(n) = over_budget(inst, if inst && f("cpuAllVoicesPercent") > 0.0 { f("cpuAllVoicesPercent") } else { f("cpuPercent") }, rate) { notes.push(n); }
                // A source block (noise for hiss, an lfo-free osc for a drone) sounds on without input: say which.
                let source = d.blocks.iter().find(|b| ["noise", "osc", "chaos", "fm", "morph", "unison", "harmonia", "impulse", "pluck"].contains(&b.kind.as_str()));
                if !inst && sounding { notes.push(match source {
                    Some(b) => format!("still sounding {:.0} s after the input ended: block `{}` ({}) sounds with no input (fine for hiss or a drone; times a `follower` of `in` makes it stop with the input)", f("ringsSeconds"), b.name, b.kind),
                    None => format!("still sounding {:.0} s after the input ended: a feedback or a loop never dies away (fine for a drone or texture that should hold)", f("ringsSeconds")),
                }); }
                // What it heard and what came of it, in words an agent can check against the ask.
                let mut said = vec![if inst { phrase.clone() } else if a.has("in") { format!("played the given audio at {}, then silence for its tail", khz(rate)) }
                    else { "played a sweep 20 Hz-20 kHz at -12 dBFS (2 s), 0.5 s silence, four 100 ms noise bursts, then silence for its tail".into() }];
                if d.hears_notes() { said.push(format!("and, as a modulator hearing notes, {}", phrase.trim_start_matches("played "))); }
                if v.get("side").and_then(serde_json::Value::as_bool) == Some(true) {
                    said.push(format!("sidechain: {}; {}",
                        if a.has("side") { "the given audio".to_string() } else { format!("a kick on every beat at {bpm} BPM (--side <audio> for another)") },
                        if f("dipDb").is_finite() { format!("the output is {:+.1} dB while the side hits against between hits", f("dipDb")) } else { "it has no hits with gaps between, so no dip was measured".into() }));
                }
                for ((name, _), m) in d.mods.iter().zip(v.get("mods").and_then(serde_json::Value::as_array).cloned().unwrap_or_default()) {
                    let g = |i: usize| m.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                    let per = g(2);
                    said.push(format!("output {name}: {:.2} to {:.2}{}", g(0), g(1), if per > 0.0 { format!(", about {} a cycle at {bpm} BPM", beats_text(1.0 / per)) } else if per < 0.0 || g(1) - g(0) > 1e-3 { ", moves but doesn't repeat (no cycle within 3/4 of what it heard)".into() } else { ", steady".into() }));
                }
                for (x, m) in d.displays.iter().zip(v.get("shown").and_then(serde_json::Value::as_array).cloned().unwrap_or_default()) {
                    let g = |i: usize| m.get(i).and_then(serde_json::Value::as_f64);
                    match (x.kind.as_str(), g(0), g(1)) {
                        ("xy", _, _) => {}
                        (_, Some(lo), Some(hi)) => said.push(format!("{} {}: {lo:.3} to {hi:.3} (shown over {} to {}){}", x.kind, x.label, x.range.0, x.range.1,
                            if hi < x.range.0 || lo > x.range.1 { " ! outside what it shows" } else if hi > x.range.1 || lo < x.range.0 { " ! goes past what it shows: widen range or scale the value" } else if (hi - lo).abs() < 1e-6 { " ! it never moves" } else { "" })),
                        _ => said.push(format!("{} {}: nothing", x.kind, x.label)),
                    }
                }
                if !a.order.iter().any(|(k, _)| k == "set") { } else { said.push(format!("knobs: {}", d.params.iter().zip(&values).map(|(p, v)| format!("{} {}", p.id, p.text(p.plain(*v)))).collect::<Vec<_>>().join(", "))); }
                Ok(format!("{}\n{}\npeak {:.1} dBFS, RMS {:.1} dBFS, DC {:.4}, rings {:.2} s after {} (to -60 dBFS, heard up to {:.0} s after), CPU {:.2} % of a core (here{}){}{}",
                    summary(&d), said.join("\n"), f("peakDb"), f("rmsDb"), f("dc"), f("ringsSeconds"), if inst { "the last note" } else { "the input" }, listen.min(130.0).max(d.tail) + 4.0, f("cpuPercent"),
                    // An instrument's estimate counts every voice: what it measured a voice, times its voices.
                    if inst && f("cpuAllVoicesPercent") > 0.0 { format!("; about {:.2} % with all {} voices sounding", f("cpuAllVoicesPercent"), d.voices) } else { String::new() },
                    if notes.is_empty() { String::new() } else { format!("\n{}", notes.iter().map(|n| format!("! {n}")).collect::<Vec<_>>().join("\n")) },
                    a.str("out").filter(|_| !dry()).map_or(String::new(), |o| format!("\nwrote {o} ({} stereo, 32-bit float WAV)", khz(rate)))))
            }
            _ => unreachable!(),
        }
    })())
}

/// A measured CPU over the budget (5 % of a core, 20 % for an instrument with all its voices sounding), as at 48 kHz:
/// `check`'s estimate let it through, but this machine took more.
fn over_budget(inst: bool, pct: f64, rate: f64) -> Option<String> {
    let at48 = pct * 48_000.0 / if rate > 0.0 { rate } else { 48_000.0 };
    let most = if inst { 20.0 } else { 5.0 };
    (at48.is_finite() && at48 > most).then(|| format!("measured {at48:.1} % of a core{} at 48 kHz, over its budget of {most:.0} %: fewer {} or blocks (the estimate said less; a busy machine reads higher, so test again)",
        if inst { " with all voices sounding" } else { "" }, if inst { "voices, oscillators" } else { "blocks, expr parts" }))
}

/// Flags any command takes besides its own.
const GLOBAL_FLAGS: &[&str] = &["dry"];

/// What `test` plays an instrument or a MIDI device.
const PHRASE: &str = "played the test phrase at 48 kHz (C3 = 60): C1, then C6 hard, then C3 soft (0.45 s each), a 10-note chord from C2 held 1.5 s with a bend up, \
    a 16-note run of sixteenths from C4 at 3.2 s, then E3 held by the sustain pedal until 5.5 s";

/// How many notes `test` lists of a MIDI device's without --all.
const SHOWN: usize = 40;

/// A note a MIDI device made in `test`: start and length in seconds (length -1: never ends).
#[derive(Clone, Debug, PartialEq)]
struct Made { start: f64, pitch: i64, vel: i64, len: f64, ch: i64 }

fn made_notes(v: &serde_json::Value) -> Vec<Made> {
    v.get("made").and_then(serde_json::Value::as_array).map(|l| l.iter().filter_map(|n| {
        let n = n.as_array()?;
        let g = |i: usize| n.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        Some(Made { start: g(0), pitch: g(1) as i64, vel: g(2) as i64, len: g(3), ch: g(4) as i64 })
    }).collect()).unwrap_or_default()
}

/// `test --out` for a MIDI device: its notes as a .mid (at the test's tempo; a note that never ends lasts to the
/// last one's end) or, any other name, as JSON.
fn write_made(path: &str, notes: &[Made], bpm: f64) -> Result<()> {
    let beats = |s: f64| s * bpm / 60.0;
    let bytes = if path.to_lowercase().ends_with(".mid") {
        let end = notes.iter().map(|n| n.start + n.len.max(0.0)).fold(0.0, f64::max);
        let smf: Vec<_> = notes.iter().map(|n| togeda_project::smf::SmfNote { p: n.pitch, t: beats(n.start), d: beats(if n.len < 0.0 { end - n.start } else { n.len }).max(1.0 / 960.0), v: n.vel, ch: n.ch }).collect();
        togeda_project::smf::write_smf(&[togeda_project::smf::SmfTrack { name: "Made".into(), notes: smf }], bpm, (4, 4))
    } else {
        let l: Vec<_> = notes.iter().map(|n| serde_json::json!({ "start": n.start, "startBeats": beats(n.start), "pitch": n.pitch, "name": pitch_name(n.pitch),
            "velocity": n.vel, "length": n.len, "lengthBeats": if n.len < 0.0 { -1.0 } else { beats(n.len) }, "channel": n.ch })).collect();
        (serde_json::to_string_pretty(&serde_json::json!({ "bpm": bpm, "notes": l }))? + "\n").into_bytes()
    };
    std::fs::write(path, bytes).map_err(|e| anyhow!("can't write {path}: {e}"))
}

/// A sample rate in words: 48 kHz, 44.1 kHz.
fn khz(rate: f64) -> String { let k = rate / 1000.0; if (k - k.round()).abs() < 1e-9 { format!("{k:.0} kHz") } else { format!("{} kHz", (k * 10.0).round() / 10.0) } }

fn pitch_name(n: i64) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[n.rem_euclid(12) as usize], n.div_euclid(12) - 2)
}
fn beats_text(b: f64) -> String {
    let r = (b * 4.0).round() / 4.0;
    if (b - r).abs() < 0.08 { if r == 1.0 { "1 beat".into() } else { format!("{r} beats") } } else { format!("{b:.2} beats") }
}

/// `--set knob=value` (its own units, or a choice's name): the knobs `test` plays with.
fn set_values(d: &Device, a: &Args) -> Result<Vec<f64>> {
    let mut v = d.defaults();
    for (k, val) in a.order.iter().filter(|(k, _)| k == "set") {
        let val = val.as_deref().ok_or_else(|| anyhow!("--{k} takes <knob>=<value>"))?;
        let (id, x) = val.split_once('=').ok_or_else(|| anyhow!("--set {val}: write it as <knob>=<value>"))?;
        let i = d.params.iter().position(|p| p.id == id.trim()).ok_or_else(|| anyhow!("--set: no knob `{id}` (its knobs: {})", d.params.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")))?;
        let p = &d.params[i];
        let plain = match p.choices.iter().position(|c| c.eq_ignore_ascii_case(x.trim())) {
            Some(c) => p.min + c as f64,
            None => x.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| anyhow!("--set {id}: `{x}` is a number{}", if p.choices.is_empty() { String::new() } else { format!(" or one of {}", p.choices.join(", ")) }))?,
        };
        v[i] = p.norm(plain);
    }
    Ok(v)
}

pub const OPS_DEVICE: &[Op] = &[
    Op { name: "device", usage: "device <project> <track|main> add <file|name> [--at n] | edit <n> <file> | show <n> | export <n> <file> | save <n> | map <n> <output> <plug-in>/<parameter> [--depth v] | unmap <n> [<output> <plug-in>/<parameter>] | sidechain <n> <track>|none;  device check <file> [--program] | blocks | test <file> [--in <audio>] [--side <audio>] [--set <knob>=<value>] [--bpm n] [--sr n] [--out <wav|mid|json>] [--all] | save <file> | list",
        write: true,
        help: "user devices (Max for Live style effects, instruments, MIDI devices and modulators written as a .togeda-device file: Togeda's blocks plus one-sample math, knobs from its params): add one to a track (kept in the project), replace it with a new version (knobs keep their settings), print its file, save it to My Devices, map a device's modulation output to another plug-in's knob on the track (--depth -1..1 of its range, around the knob's own value; unmap), pick the track a device hears as `sidechain` (that track's audio before its plug-ins); without a project: check a file, list the blocks and expr functions, hear it (`test`: what it played, level, DC, ring, CPU, the dip under a sidechain, mods' and displays' ranges, a MIDI device's notes; --set tries knob settings; --out writes what it played, at the input's rate or --sr, a MIDI device's notes as .mid or JSON; --all lists every note), save it to My Devices, list My Devices",
        run: device_op },
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_version_keeps_knobs_of_the_same_name() {
        let v1 = device::read("name = \"D\"\n[params]\ntime = { range = [10, 1000], default = 100, curve = \"log\" }\nmix = { range = [0, 1], default = 0.5 }\n[blocks]\nout = { kind = \"gain\" }\n").unwrap();
        let mut vals = v1.defaults();
        vals[1] = 0.9;
        let old = v1.program(Some(&vals));
        let v2 = device::read("name = \"D\"\n[params]\nmix = { range = [0, 1], default = 0.5 }\nfeedback = { range = [0, 1], default = 0.3 }\n[blocks]\nout = { kind = \"gain\" }\n").unwrap();
        let got = carried(&old, &v2, &Default::default());
        assert!((got[0] - 0.9).abs() < 1e-9, "mix kept: {got:?}");
        assert!((got[1] - 0.3).abs() < 1e-9, "a new knob starts at its default");
        // A knob turned since the program was written (the slot's value) wins over the program's.
        let now = [("mix".to_string(), 0.25)].into_iter().collect();
        assert!((carried(&old, &v2, &now)[0] - 0.25).abs() < 1e-9);
    }

    #[test]
    fn test_takes_knobs_by_name_in_their_own_units_or_a_choice() {
        let d = device::read("name = \"X\"\n[params]\ndepth = { range = [0, 24], unit = \"dB\", default = 6 }\nmode = { choices = [\"Clean\", \"Tape\"] }\n[blocks]\nout = { kind = \"gain\", db = \"-depth * mode\" }\n").unwrap();
        let a = Args::parse(&["--set".into(), "depth=12".into(), "--set".into(), "mode=tape".into()]);
        let v = set_values(&d, &a).unwrap();
        assert_eq!((d.params[0].plain(v[0]), d.params[1].plain(v[1])), (12.0, 1.0));
        let e = set_values(&d, &Args::parse(&["--set".into(), "wobble=1".into()])).unwrap_err().to_string();
        assert!(e.contains("no knob `wobble` (its knobs: depth, mode)"), "{e}");
        assert!(set_values(&d, &Args::parse(&["--set".into(), "mode=Warm".into()])).unwrap_err().to_string().contains("one of Clean, Tape"));
    }
    #[test]
    fn a_midi_devices_notes_are_all_read_and_written_as_mid_or_json() {
        let v: serde_json::Value = serde_json::from_str(&format!("{{\"made\":[{}]}}", (0..100).map(|i| format!("[{},60,90,0.25,0]", i as f64 * 0.5)).collect::<Vec<_>>().join(","))).unwrap();
        let notes = made_notes(&v);
        assert_eq!(notes.len(), 100, "every note, past the 40 shown");
        assert_eq!(notes[1], Made { start: 0.5, pitch: 60, vel: 90, len: 0.25, ch: 0 });
        let dir = std::env::temp_dir().join(format!("togeda-made-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mid = dir.join("made.mid");
        write_made(mid.to_str().unwrap(), &notes, 120.0).unwrap();
        let back = togeda_project::smf::read_smf(&std::fs::read(&mid).unwrap()).unwrap();
        assert_eq!(back[0].notes.len(), 100);
        assert!((back[0].notes[1].t - 1.0).abs() < 1e-3 && (back[0].notes[1].d - 0.5).abs() < 1e-3, "beats at 120 BPM: {:?}", back[0].notes[1]);
        let json = dir.join("made.json");
        write_made(json.to_str().unwrap(), &notes, 120.0).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(j["notes"].as_array().unwrap().len(), 100);
        assert_eq!(j["notes"][1]["startBeats"].as_f64(), Some(1.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn check_names_knobs_and_blocks_nothing_reads() {
        let d = device::read("name = \"X\"\n[params]\nk = { range = [0, 1] }\n[blocks]\nspare = { kind = \"filter\" }\nout = { kind = \"gain\" }\n").unwrap();
        let u = unread(&d);
        assert!(u.contains("! a knob nothing reads: k") && u.contains("! a block nothing reads: spare (it costs CPU"), "{u}");
    }
    #[test]
    fn check_reports_a_long_delays_memory() {
        let d = device::read("name = \"X\"\n[blocks]\nout = { kind = \"delay\", max_ms = 20000, time = 15000 }\n").unwrap();
        assert!(summary(&d).contains(", 7.7 MB of buffers (at most 64)"), "{}", summary(&d));
        let g = device::read("name = \"X\"\n[blocks]\nout = { kind = \"gain\" }\n").unwrap();
        assert!(!summary(&g).contains("MB"), "{}", summary(&g));
    }
    #[test]
    fn choice_names_with_a_slash_read_apart_in_check() {
        let d = device::read("name = \"X\"\n[params]\nrate = { choices = [\"1/4\", \"1/8\", \"1/16 T\"] }\nmode = { choices = [\"Free\", \"Sync\"] }\n[blocks]\nout = { kind = \"gain\", db = \"rate + mode\" }\n").unwrap();
        let s = summary(&d);
        assert!(s.contains("Rate 1/4 | 1/8 | 1/16 T, Mode Free/Sync"), "{s}");
    }
    #[test]
    fn test_flags_a_measured_cpu_over_budget() {
        assert!(over_budget(true, 23.0, 48_000.0).unwrap().contains("measured 23.0 % of a core with all voices sounding at 48 kHz, over its budget of 20 %"));
        assert!(over_budget(true, 17.0, 48_000.0).is_none());
        assert!(over_budget(false, 6.0, 48_000.0).unwrap().contains("over its budget of 5 %"));
        // At 96 kHz it does twice the work: 8 % there is 4 % at 48 kHz.
        assert!(over_budget(false, 8.0, 96_000.0).is_none());
    }
    #[test]
    fn test_words_name_notes_beats_and_counts() {
        assert_eq!((pitch_name(60).as_str(), pitch_name(36).as_str(), pitch_name(61).as_str()), ("C3", "C1", "C#3"));
        assert_eq!((beats_text(1.02).as_str(), beats_text(0.5).as_str(), beats_text(0.33).as_str()), ("1 beat", "0.5 beats", "0.33 beats"));
        assert_eq!((count(1, "knob").as_str(), count(2, "knob").as_str()), ("1 knob", "2 knobs"));
    }
}
