//! `togeda`, the Rust command line (crates/cli): the Node CLI's core commands on the project crate's `Editor`.
//! Same words, flags and `--json` shapes as web/scripts/headless/togeda.ts; see README.md for what is not ported.
mod args;
mod comments;
mod dawproject;
mod export;
mod frames;
mod hist;
mod hits;
mod host;
mod ops_fx;
mod library;
mod omni;
mod json;
mod jsonparse;
mod live;
mod serve;
mod tui;
mod kept;
mod edit_places;
mod kit_tracks;
mod kit_make;
mod ops_kit;
mod patterns;
mod patterns_fetch;
mod freesound;
mod score_file;
mod ops_alt;
mod ops_core;
mod ops_mix;
mod ops_edit;
mod ops_midi;
mod ops_music;
mod ops_ear;
mod ops_hear;
mod ops_audio;
mod ops_loop;
mod ops_spectrum;
mod ops_measure;
mod ops_compare;
mod ops_compare_deep;
mod ops_freq;
mod readbounce;
mod spectrum;
mod loops;
mod ops_taste;
mod ops_taste_cmd;
mod taste;
mod taste_profile;
mod vibe;
mod ops_offer;
mod ops_render;
mod print;
mod process;
mod render;
mod ops_picture;
mod ops_video;
mod ops_conform;
mod cut_list;
mod plan;
mod check;
mod gen;
mod guard;
mod midi;
mod ops_project;
mod project;
mod util;
mod view;

use anyhow::{bail, Result};
use args::Args;
use json::*;
use ops_core::{find_op, Out, OPS};
use project::*;
use std::sync::atomic::{AtomicBool, Ordering};
use util::*;
use view::*;

static JSON_OUT: AtomicBool = AtomicBool::new(false);
pub fn json_out() -> bool { JSON_OUT.load(Ordering::Relaxed) }

/// The project's audio files by SHA-256: their frames at 48 kHz (WAV only).
pub fn audio_frames(o: &Open) -> std::collections::HashMap<String, f64> {
    let mut out = std::collections::HashMap::new();
    let Ok(rd) = std::fs::read_dir(o.dir.join("Audio Files")) else { return out };
    for e in rd.filter_map(|e| e.ok()) {
        if e.file_name().to_string_lossy().starts_with('.') { continue; }
        if let Ok(b) = std::fs::read(e.path()) { if let Some(f) = ops_core::wav_frames(&b) { out.insert(sha256_hex(&b), f); } }
    }
    out
}

// ---------- errors ----------

/// The error code for a message, as errors.ts reads it from the words.
fn error_code(m: &str) -> (&'static str, i32) {
    let lower = m.to_lowercase();
    let word = |w: &str| lower.match_indices(w).any(|(i, _)| { let b = lower.as_bytes(); (i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'_') && b.get(i + w.len()).is_none_or(|c| !c.is_ascii_alphanumeric() && *c != b'_') });
    let flag_colon = m.strip_prefix("--").is_some_and(|r| { let k: String = r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect(); !k.is_empty() && r[k.len()..].starts_with(':') });
    if lower.starts_with("usage:") || flag_colon || lower.contains("unknown command") || m.contains("no command \"") || lower.contains("is <bar>=") { return ("usage", 2); }
    if lower.contains("locked from claude") { return ("locked", 4); }
    if word("busy") || word("in use") || word("is taken") || word("try again") { return ("busy", 5); }
    if (lower.starts_with("no ") && m.chars().nth(3).is_some_and(|c| !c.is_whitespace())) || lower.contains("not found") || lower.contains("no such file") || lower.contains("doesn't exist") || lower.contains("isn't there") || m.contains("ENOENT") { return ("not_found", 3); }
    ("failed", 1)
}
const CODES: &str = "2 usage, 3 not_found, 4 locked, 5 busy, 1 failed";

// ---------- help ----------

const PLUGINS_LINE: &str = "togeda plugins [<search>]   the plug-ins on this Mac (AU, VST3, CLAP), for fx add";
const NEW_LINE: &str = "togeda new <folder> [--name <name>] [--from <project> [--sections]] [--force]   a new project folder (Audio 1, 120 BPM), or a template's tracks, plug-ins and mix with no audio; refuses a name like an existing project's (a variant is an alternative: togeda alt)";

fn help_lines() -> Vec<String> {
    let mut l = vec![NEW_LINE.to_string()];
    l.push(ops_alt::ALT_LINE.into());
    l.push(ops_alt::FOLD_LINE.into());
    l.push(PLUGINS_LINE.into());
    l.push(ops_alt::FIND_AUDIO_LINE.into());
    l.extend(OPS.iter().chain(ops_mix::OPS2.iter()).chain(ops_edit::OPS3.iter()).chain(ops_project::OPS_PROJECT.iter()).chain(ops_midi::OPS4.iter()).chain(ops_music::OPS5.iter()).chain(ops_ear::OPS_EAR.iter()).chain(ops_fx::OPS_FX.iter()).chain(ops_render::OPS_RENDER.iter()).chain(ops_audio::OPS_AUDIO.iter()).chain(ops_loop::OPS_LOOP.iter()).chain(ops_spectrum::OPS_SPECTRUM.iter()).chain(ops_measure::OPS_MEASURE.iter()).chain(process::OPS_PROCESS.iter()).chain(ops_video::OPS_VIDEO.iter()).chain(ops_conform::OPS_CONFORM.iter()).chain(ops_kit::OPS_KIT.iter()).filter(|o| o.name != "color").map(|o| format!("togeda {:<62} {}", o.usage, o.help)));
    l.push("togeda batch <project> [<file> | - | --lines '<line>\\n<line>…']   many commands in one open and save: lines of \"<command> <args…>\" without the project".into());
    l.push("togeda guide [<section> | --sections]   how to work as an agent: notation, commands, checking a bounce (the repo's togeda skill); one section by a word of its heading".into());
    l.push("togeda agent-brief [--full]   the system prompt of an agent asked from the app or togeda tui: the rules and every command's usage (--full: the whole guide and help)".into());
    l.push("togeda color <project> <track> <0-11>   a track's color by index (Rust CLI only)".into());
    l.extend([
        String::new(),
        "<project> is a project folder or its .togeda, or its link (togeda://project/<id>/<name>, from Copy Link for Agent); --alt \"<name>\" works in its alternative; edits save at once. --agent <name> names the edits; --dry-run says what a".into(),
        "write would change and saves nothing; --json answers {ok, command, result, changes} (errors: {ok: false, error, code}, exiting".into(),
        format!("{CODES}); togeda schema <command> gives its --json result's JSON Schema;"),
        "--icon <svg|png> (or TOGEDA_AGENT_ICON) shows your own picture for --agent in the person's toolbar.".into(),
    ]);
    l
}
fn help(rest: &[String]) -> String {
    let Some(w) = rest.first() else { return help_lines().join("\n") };
    let want = w.to_lowercase();
    if let Some(op) = find_op(&want) { return format!("togeda {}\n  {}", op.usage, op.help); }
    let hits: Vec<String> = help_lines().into_iter().filter(|l| l.to_lowercase().starts_with(&format!("togeda {want} ")) || l.to_lowercase() == format!("togeda {want}")).map(|l| {
        // `l.replace(/ {2,}/, "\n  ")`: the first run of two or more spaces
        match l.find("  ") { Some(i) => { let rest = l[i..].trim_start_matches(' '); format!("{}\n  {rest}", &l[..i]) } None => l }
    }).collect();
    if hits.is_empty() { format!("no command \"{w}\": togeda help lists them all") } else { hits.join("\n") }
}

// ---------- new ----------

fn what_of(cmd: &str, args: &[String]) -> String {
    std::iter::once(cmd.to_string()).chain(args.iter().map(|x| if x.chars().any(char::is_whitespace) && !x.contains(['"', '\'']) { format!("\"{x}\"") } else { x.clone() })).collect::<Vec<_>>().join(" ")
}

/// The empty project, as the relay and the window make one (localProjects.ts startSong).
fn genesis(doc: &loro::LoroDoc, name: &str) -> Result<()> {
    use loro::{LoroValue, TreeParentId};
    let meta = doc.get_map("meta");
    meta.insert("schema", LoroValue::I64(1))?;
    meta.insert("ppq", LoroValue::I64(960))?;
    meta.insert("rate", LoroValue::I64(48000))?;
    meta.insert("bpm", LoroValue::I64(120))?;
    meta.insert("sig", LoroValue::from(vec![LoroValue::I64(4), LoroValue::I64(4)]))?;
    let tree = doc.get_tree("structure");
    let master = tree.create(TreeParentId::Root)?;
    let m = tree.get_meta(master)?;
    m.insert("kind", "master")?;
    m.insert("name", "Master")?;
    meta.insert("masterId", master.to_string())?;
    let track = tree.create(TreeParentId::Root)?;
    let d = tree.get_meta(track)?;
    d.insert("kind", "audio")?;
    d.insert("name", "Audio 1")?;
    d.insert("color", LoroValue::I64(0))?;
    d.insert("volumeDb", LoroValue::I64(0))?;
    d.insert("pan", LoroValue::I64(0))?;
    d.insert("mute", false)?;
    doc.set_next_commit_origin("sys:genesis");
    doc.commit();
    meta.insert("name", name)?;
    doc.commit();
    Ok(())
}

fn new_project(a: &Args, agent: &str) -> Result<String> {
    use togeda_project::edit::{Editor, Env};
    let dir = resolve(a.pos.first().map_or("", |s| s));
    let name = a.str("name").unwrap_or_else(|| basename(&dir));
    if dir.is_dir() && std::fs::read_dir(&dir)?.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().ends_with(".togeda")) { bail!("{} already has a project", dir.display()); }
    ops_alt::new_checks(&dir, a)?;
    for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(dir.join(sub))?; }
    let doc = loro::LoroDoc::new();
    genesis(&doc, &name)?;
    let file = dir.join(format!("{}.togeda", basename(&dir)));
    let ed = Editor::new(doc, None, "agent", Env::real());
    let mut o = Open { file, dir: dir.clone(), own: dir, ed, project: uuid(), name: name.clone(), plugins: Default::default(), versions: vec![], read: None, agent: agent.into(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false };
    // --from <project>: a template: its tracks, returns, groups, faders, pans, routing, Main's level, tempo and
    // signature; no clips, audio or automation. --sections brings its sections too.
    if let Some(from) = a.flags.get("from") {
        let from = from.clone().unwrap_or_else(|| "true".into());
        let src = open(&from)?;
        let sg = src.ed.song();
        // (a rack on a return or Main isn't copied: refused rather than its plug-ins coming loose)
        let racked = sg.returns.iter().find(|t| !t.racks.is_empty()).map(|t| t.name.clone()).or_else(|| sg.main.as_ref().filter(|m| !m.racks.is_empty()).map(|_| "Main".to_string()));
        if let Some(name) = racked { bail!("new --from: {name} has a rack, which a template doesn't copy yet (ungroup it in the template first)"); }
        // Plug-ins on returns and Main come with their settings (a track's own are copyTracksFrom's: not ported).
        let copy_fx = |ed: &mut Editor, from: &togeda_project::types::Track, to: &str| {
            for f in &from.fx {
                ed.add_fx(to, &togeda_project::edit::NewFx { key: f.key.clone(), plugin: f.plugin.clone(), name: f.name.clone(), vendor: f.vendor.clone(), format: f.format.clone(), inst: false }, true);
                for pid in print::js_key_order(f.params.keys()) { ed.set_fx_param(to, &f.key, pid, f.params[pid], true); }
                if f.bypass { ed.set_fx_bypass(to, &f.key, true); }
                if let Some(st) = ops_fx::stored_state(&src, f).filter(|x| !x.is_empty()) {
                    let ps: Vec<togeda_project::edit::FxParam> = f.info.as_ref().and_then(|i| i.as_array()).map(|a| a.iter().map(|x| togeda_project::edit::FxParam {
                        id: x["id"].as_str().unwrap_or("").into(), name: x["name"].as_str().unwrap_or("").into(), unit: x["unit"].as_str().unwrap_or("").into(), text: x["text"].as_str().unwrap_or("").into(),
                        steps: x["steps"].as_i64().unwrap_or(0), v: f.params.get(x["id"].as_str().unwrap_or("")).copied().unwrap_or(0.0) }).collect()).unwrap_or_default();
                    ed.set_fx_state(to, &f.key, &f.plugin, &st, &ps);
                }
            }
        };
        o.ed.set_tempo(sg.bpm, 0.0);
        if (sg.sig.0, sg.sig.1) != (4, 4) { o.ed.set_sig(sg.sig.0 as u32, sg.sig.1 as u32); }
        if !sg.tracks.is_empty() { let ids: Vec<String> = o.ed.song().tracks.iter().map(|t| t.id.clone()).collect(); for id in ids { o.ed.delete_track(&id); } }
        for r in &sg.returns {
            let Some(id) = o.ed.add_return(&r.name) else { continue };
            o.ed.set_track(&id, togeda_project::edit::TrackFields { volume_db: Some(r.volume_db), pan: Some(r.pan), mute: Some(r.mute), color: Some(r.color), ..Default::default() });
            copy_fx(&mut o.ed, r, &id);
        }
        if !sg.tracks.is_empty() { o.ed.copy_template_tracks(&src.ed)?; }
        let files: Vec<String> = o.ed.song().files.iter().filter(|f| !f.deleted).map(|f| f.hash.clone()).collect();
        if !files.is_empty() { o.ed.delete_files(&files); }
        if let Some(m) = &sg.main {
            o.ed.set_master_volume(m.volume_db);
            if let Some(dm) = o.ed.song().main.as_ref().map(|d| d.id.clone()) { copy_fx(&mut o.ed, m, &dm); }
        }
        if a.has("sections") { for k in &sg.markers { o.ed.add_marker(k.tick, &k.name); } }
        o.plugins = src.plugins.clone();
        o.ed.commit();
    }
    // Made by an agent: until a person edits it, the agents' runs on it are one edit in Comments.
    o.ed.doc.get_map("meta").insert("madeBy", agent)?;
    // (togeda.ts records no commit times for `new`, so neither does this.)
    let msg = format!("{agent}: new {name}");
    let sub = o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }));
    o.ed.commit();
    save(&mut o)?;
    drop(sub);
    let s = o.ed.song();
    Ok(info(&o, &s))
}

// ---------- run ----------

/// An opened project, left to the OS when the process ends after its command (it is freed piece by piece otherwise),
/// but freed when `togeda serve` runs the command: that process goes on.
struct Hold(std::mem::ManuallyDrop<Open>);
impl Hold {
    /// The project itself, to be kept (a Hold is only for leaving it to the OS).
    fn take(self) -> Open { let o = unsafe { std::ptr::read(&*self.0) }; std::mem::forget(self); o }
}
impl std::ops::Deref for Hold { type Target = Open; fn deref(&self) -> &Open { &self.0 } }
impl std::ops::DerefMut for Hold { fn deref_mut(&mut self) -> &mut Open { &mut self.0 } }
impl Drop for Hold { fn drop(&mut self) { if SERVING.load(Ordering::Relaxed) { unsafe { std::mem::ManuallyDrop::drop(&mut self.0) } } } }

pub(crate) fn run(mut argv: Vec<String>) -> Result<String> {
    // (a serve runs many commands in one process: nothing of the last one's options stays)
    ops_alt::reset_alt();
    ops_alt::take_alt(&mut argv)?;
    let linked = ops_alt::take_links(&mut argv)?;
    // A run asked from a comment keeps to the asked project (guard.rs, agent guardrails recs 3-5).
    if let Some(g) = guard::guard_of() { guard::check_run(&g, &argv, &guard::read_roots(), &linked)?; }
    guard::set_linked(linked);
    let agent = {
        let given = argv.iter().position(|x| x == "--agent").map(|i| { let v = argv.get(i + 1).cloned(); argv.drain(i..(i + 2).min(argv.len())); v });
        let raw = given.flatten().or_else(|| std::env::var("TOGEDA_AGENT").ok()).unwrap_or_else(|| "agent".into());
        let a = raw.replace([':', '\n'], " ");
        if a.trim().is_empty() { "agent".to_string() } else { a.trim().to_string() }
    };
    let mut flag = |f: &str| -> bool { match argv.iter().position(|x| x == f) { Some(i) => { argv.remove(i); true } None => false } };
    let as_json = flag("--json");
    let dry = flag("--dry-run");
    JSON_OUT.store(as_json, Ordering::Relaxed);
    let icon = ops_alt::take_icon(&mut argv)?;
    frames::DRY.store(dry, Ordering::Relaxed);
    let Some(cmd) = argv.first().cloned() else { return Ok(help(&[])) };
    let rest: Vec<String> = argv[1..].to_vec();
    let wrap = |v: J, chg: Option<&Vec<Change>>| -> String {
        if as_json {
            let mut o = vec![("ok", J::Bool(true)), ("command", s(cmd.clone())), ("result", v)];
            if let Some(c) = chg { o.push(("changes", arr(c.iter().map(|x| s(change_line(x))).collect()))); }
            if dry { o.push(("dryRun", J::Bool(true))); }
            return obj(o).compact();
        }
        // as togeda.ts: a read under --dry-run says "would change nothing" too
        if dry { return match chg { Some(c) if !c.is_empty() => format!("would change:\n{}", c.iter().map(change_line).collect::<Vec<_>>().join("\n")), _ if cmd == "video" => format!("dry run, nothing saved:\n{}", Out::Json(v.clone()).plain_of(&v)), _ => "would change nothing".into() }; }
        Out::Json(v.clone()).plain_of(&v)
    };
    if cmd == "help" { return Ok(help(&rest)); }
    if cmd == "new" { return new_project(&Args::parse(&rest), &agent); }
    if cmd == "plugins" { return Ok(ops_fx::plugins(&rest)); }
    if cmd == "library" { return library::library(&rest, as_json, &agent); }
    if cmd == "alt" { return ops_alt::alt(&rest, as_json, &wrap); }
    if cmd == "fold" { return ops_alt::fold_cmd(&rest, as_json, &wrap); }
    if cmd == "find-audio" { return ops_alt::find_audio_cmd(&rest, as_json, &wrap); }
    if cmd == "__dump" {
        // Hidden, for parity/run.mjs: the project's documents as Loro holds them (song and comments), as JSON.
        let o = open(rest.first().map_or("", |x| x))?;
        let v = serde_json::json!({ "song": serde_json::to_value(o.ed.doc.get_deep_value())?, "comments": o.ed.comments.as_ref().map(|c| serde_json::to_value(c.get_deep_value())).transpose()? });
        return Ok(v.to_string());
    }
    if let Some(r) = ops_hear::global(&cmd, &rest, &agent, dry, as_json, &wrap) { return r; }
    if cmd == "picture" { return ops_picture::picture(&rest, &agent, as_json, dry); }
    if let Some(r) = ops_taste::global(&cmd, &rest, &agent, as_json) { return r; }
    if cmd == "batch" { return batch(&rest, &agent, as_json, dry, &icon, &wrap); }
    if let Some(r) = ops_project::global(&cmd, &rest) { return r; } // (their text is printed as it is, --json and --dry-run or not, as in togeda.ts)
    if cmd == "loop" && rest.iter().any(|x| x == "--in") { return Ok(match ops_loop::loop_folder(&rest, dry)? { Out::Json(j) => wrap(j, None), Out::Text(t) => t }); }
    if cmd == "loop" && rest.first().is_some_and(|x| ops_loop::is_audio_file(x)) {
        return Ok(match ops_loop::loop_file(&rest, as_json, &agent, dry)? { Out::Json(j) => wrap(j, None), Out::Text(t) => t });
    }
    let Some(op) = find_op(&cmd) else {
        if ["auto", "warp", "send"].contains(&cmd.as_str()) {
            bail!("togeda {cmd} isn't ported to the Rust CLI yet (see crates/cli/README.md)");
        }
        bail!("no command \"{cmd}\": togeda help");
    };
    let mut a = Args::parse(&rest);
    if a.pos.is_empty() { bail!("usage: togeda {}", op.usage); }
    let path = a.pos.remove(0);
    let file = song_file_of(&path)?;
    let _run = if op.write { Some(run_lock(&file)?) } else { None };
    // The process ends after this command: leave the opened project to the OS instead of freeing it piece by piece.
    let mut o = Hold(std::mem::ManuallyDrop::new(kept::take(&path, &file)?));
    o.agent = agent.clone();
    o.what = what_of(&cmd, &rest.iter().filter(|x| **x != path).cloned().collect::<Vec<_>>());
    o.ed.doc.set_record_timestamp(true);
    let _names = if op.write {
        let t = std::env::var("TOGEDA_THREAD").ok().filter(|t| !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
        let re = t.map_or(String::new(), |t| format!(" (re: comment {t})"));
        let full = format!("{agent}: {}", o.what);
        let keep = (NAME_MAX + 50).saturating_sub(re.len());
        let msg = format!("{}{re}", full.chars().take(keep).collect::<String>());
        Some(o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true })))
    } else { None };
    o.ed.doc.commit();
    let before = o.ed.doc.oplog_vv();
    let look = if op.write && (dry || as_json) { let sg = o.ed.song(); Some(data(&o, &sg)) } else { None };
    // Bars locked from Claude in the Plan row: a write run that changes them is refused, nothing saved.
    let guard = if op.write { ops_project::lock_guard(&o) } else { None };
    if op.write { ops_alt::set_icon(&mut o, &agent, &icon); }
    let r = (op.run)(&mut o, &a)?;
    if let Some(g) = guard { g.check(&o)?; }
    o.ed.doc.commit();
    let chg = match &look { Some(l) if !o.read_only => { let sg = o.ed.song(); Some(changes(l, &data(&o, &sg))) } _ => None };
    if op.write && !o.read_only {
        if dry { return Ok(wrap(r.to_j(), chg.as_ref())); }
        if o.ed.doc.oplog_vv() == before && !o.comments_changed && !o.parts_changed { bail!("nothing changed (a protected track, or the same value)"); }
        save(&mut o)?;
    }
    let out = if as_json && cmd == "info" { let sg = o.ed.song(); wrap(data(&o, &sg), chg.as_ref()) }
        else if !as_json && !dry { r.plain() } else { wrap(r.to_j(), chg.as_ref()) };
    // Under a serve the project stays open for the next command: saved, or not changed at all.
    if !dry && ((op.write && !o.read_only) || o.ed.doc.oplog_vv() == before) { kept::put(o.take()); }
    Ok(out)
}

/// `words()` of togeda.ts: a line split like a shell does (quotes, backslashes).
fn words(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut any) = (Vec::new(), String::new(), None::<char>, false);
    let c: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if let Some(qc) = q {
            if ch == qc { q = None; } else if ch == '\\' && qc == '"' && i + 1 < c.len() { i += 1; cur.push(c[i]); } else { cur.push(ch); }
            i += 1; continue;
        }
        if ch == '"' || ch == '\'' { q = Some(ch); any = true; i += 1; continue; }
        if ch == '\\' && i + 1 < c.len() { i += 1; cur.push(c[i]); any = true; i += 1; continue; }
        if ch.is_whitespace() { if !cur.is_empty() || any { out.push(std::mem::take(&mut cur)); } any = false; i += 1; continue; }
        cur.push(ch); i += 1;
    }
    if !cur.is_empty() || any { out.push(cur); }
    out
}

/// togeda batch <project> [<file> | - | --lines '<line>\n<line>']: many commands, one open and one save.
fn batch(rest: &[String], agent: &str, as_json: bool, dry: bool, icon: &Option<String>, wrap: &dyn Fn(J, Option<&Vec<Change>>) -> String) -> Result<String> {
    let mut a = Args::parse(rest);
    if a.pos.is_empty() { bail!("usage: togeda batch <project> [<file> | - | --lines '<line>\\n<line>…']"); }
    let path = a.pos.remove(0);
    let from = if a.pos.is_empty() { "-".to_string() } else { a.pos.remove(0) };
    let lines_flag = a.flags.get("lines").and_then(|v| v.clone());
    let body = match &lines_flag {
        Some(l) => l.clone(),
        None if from == "-" => read_stdin()?,
        None => std::fs::read_to_string(resolve(&from))?,
    };
    let body = if lines_flag.is_some() { body.replace("\\n", "\n") } else { body };
    let lines: Vec<String> = body.split('\n').map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let file = song_file_of(&path)?;
    let _run = run_lock(&file)?;
    // The process ends after this command: leave the opened project to the OS instead of freeing it piece by piece.
    let mut o = Hold(std::mem::ManuallyDrop::new(open(&path)?));
    o.agent = agent.to_string();
    o.what = if lines.len() == 1 { lines[0].clone() } else { format!("batch of {}", lines.len()) };
    let said: Vec<String> = lines.iter().map(|l| { let w = words(l); what_of(w.first().map_or("", |x| x), w.get(1..).unwrap_or(&[])) }).collect();
    let all = if said.len() == 1 { said[0].clone() } else {
        let mut full = format!("batch of {}: {}", said.len(), said.join("; "));
        if full.encode_utf16().count() > NAME_MAX {
            let mut k = said.len();
            while k > 1 && format!("batch of {}: {}; …", said.len(), said[..k].join("; ")).encode_utf16().count() > NAME_MAX { k -= 1; }
            full = format!("batch of {}: {}; …", said.len(), said[..k].join("; "));
        }
        full
    };
    o.ed.doc.set_record_timestamp(true);
    let t = std::env::var("TOGEDA_THREAD").ok().filter(|t| !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    let re = t.map_or(String::new(), |t| format!(" (re: comment {t})"));
    let keep = (NAME_MAX + 50).saturating_sub(re.len());
    let msg = format!("{}{re}", format!("{agent}: {all}").chars().take(keep).collect::<String>());
    let _names = o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }));
    o.ed.doc.commit();
    let before = o.ed.doc.oplog_vv();
    ops_alt::set_icon(&mut o, agent, icon);
    let look = if dry || as_json { let sg = o.ed.song(); Some(data(&o, &sg)) } else { None };
    let mut results: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let w = words(line);
        let c = w.first().cloned().unwrap_or_default();
        let op2 = if c == "batch" { None } else { find_op(&c) };
        let Some(op2) = op2 else { bail!("line {}: no command \"{c}\" (nothing saved)", i + 1) };
        let args = Args::parse(&w[1..]);
        // Each line passes the same guard as a command of its own (guard.rs).
        if let Some(g) = guard::guard_of() {
            let mut line_argv = vec![c.clone(), path.clone()]; line_argv.extend(w[1..].iter().cloned());
            if let Err(e) = guard::check_run(&g, &line_argv, &guard::read_roots(), &guard::linked()) { bail!("line {} ({line}): {e:#} (nothing saved)", i + 1) }
        }
        let step = (|| { let guard = if op2.write { ops_project::lock_guard(&o) } else { None }; let r = (op2.run)(&mut o, &args)?; if let Some(g) = guard { g.check(&o)?; } Ok::<_, anyhow::Error>(r) })();
        match step { Ok(r) => results.push(r.plain()), Err(e) => bail!("line {} ({line}): {e:#} (nothing saved)", i + 1) }
    }
    o.ed.doc.commit();
    let chg = match &look { Some(l) => { let sg = o.ed.song(); Some(changes(l, &data(&o, &sg))) } None => None };
    if dry { return Ok(wrap(arr(results.into_iter().map(J::Str).collect()), chg.as_ref())); }
    if o.ed.doc.oplog_vv() != before { save(&mut o)?; }
    Ok(if as_json { wrap(arr(results.into_iter().map(J::Str).collect()), chg.as_ref()) } else { results.join("\n") })
}

impl Out {
    fn plain_of(&self, v: &J) -> String { match v { J::Str(t) => t.clone(), j => j.pretty() } }
}

/// mimalloc: `info` on 5,000 clips 30 → 23 ms on a Mac, same peak memory (the editor keeps the system allocator).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// A command line run to its end, as `main` does: the text for stdout (or, failed, the --json envelope or the words
/// for stderr) and the exit code.
pub fn execute(argv: Vec<String>) -> serve::Done {
    let command = argv.first().cloned();
    let as_json = argv.iter().any(|x| x == "--json");
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(argv))) {
        Ok(Ok(text)) => serve::Done { ok: true, text, exit: 0 },
        Ok(Err(e)) => {
            let msg = format!("{e:#}");
            let (code, exit) = e.downcast_ref::<ops_project::CliError>().map_or_else(|| error_code(&msg), |c| (c.0, c.exit()));
            let text = if as_json { obj(vec![("ok", J::Bool(false)), ("command", command.map_or(J::Null, J::Str)), ("error", J::Str(msg)), ("code", J::Str(code.into()))]).compact() } else { msg };
            serve::Done { ok: false, text, exit }
        }
        // (a panic under --json answers in the envelope too, so a caller that parses it can read the failure)
        Err(_) => serve::Done { ok: false, text: if as_json { obj(vec![("ok", J::Bool(false)), ("command", command.map_or(J::Null, J::Str)), ("error", s("togeda: internal error")), ("code", s("failed"))]).compact() } else { "togeda: internal error".into() }, exit: 1 },
    }
}

fn out_line(to_err: bool, text: &str) {
    use std::io::Write;
    if to_err { let _ = writeln!(std::io::stderr(), "{text}"); } else { let _ = writeln!(std::io::stdout(), "{text}"); }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let as_json = argv.iter().any(|x| x == "--json");
    // watch, serve and tui are long-running and never go to a serve; the others do, when one of this binary is up.
    if let Some(c) = argv.first().filter(|c| ["watch", "serve", "tui"].contains(&c.as_str())) {
        // serve and tui start programs of their own: not from a run asked from a comment (TOGEDA_GUARD).
        let guarded = std::env::var("TOGEDA_GUARD").is_ok_and(|g| !g.is_empty());
        // (`watch` too keeps to the asked project's places: the same path check as any other command)
        let watch_ok = if guarded && c == "watch" { guard::guard_of().map_or(Ok(()), |g| guard::check_run(&g, &argv, &guard::read_roots(), &[])) } else { Ok(()) };
        let r = if let Err(e) = watch_ok { Err(e) } else if guarded && c != "watch" { Err(anyhow::anyhow!("This run was asked from a comment, so it keeps to the asked project: `togeda {c}` isn't available here.")) } else {
            match c.as_str() { "watch" => live::watch_cmd(&argv[1..]), "serve" => serve::serve_cmd(&argv[1..]), _ => tui::tui_cmd(&argv[1..]) }
        };
        match r {
            Ok(()) => std::process::exit(0),
            Err(e) => { out_line(true, &format!("{e:#}")); std::process::exit(1) }
        }
    }
    if let Some((code, text)) = serve::via_serve(&argv) {
        use std::io::Write;
        let to_err = code != 0 && !as_json;
        if to_err { let _ = std::io::stderr().write_all(text.as_bytes()); } else { let _ = std::io::stdout().write_all(text.as_bytes()); }
        std::process::exit(code);
    }
    serve::start_serve(&argv);
    let d = execute(argv);
    if d.ok { out_line(false, &d.text); } else { out_line(!as_json, &d.text); std::process::exit(d.exit); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn js_numbers() {
        assert_eq!(num(2.0), "2"); assert_eq!(num(-0.5), "-0.5"); assert_eq!(num(0.1 + 0.2), "0.30000000000000004"); assert_eq!(num(1e21), "1e+21");
        assert_eq!(to_fixed(0.0625, 3), "0.063"); assert_eq!(to_fixed(-0.0, 1), "0.0"); assert_eq!(to_fixed(-6.0, 1), "-6.0"); assert_eq!(to_fixed(2.5, 0), "3"); assert_eq!(to_fixed(0.04, 1), "0.0");
    }
    #[test]
    fn error_codes() {
        assert_eq!(error_code("usage: togeda info <project>").0, "usage");
        assert_eq!(error_code("no track \"x\"; tracks: 1 a").0, "not_found");
        assert_eq!(error_code("nothing changed (a protected track, or the same value)").0, "failed");
        assert_eq!(error_code("--alt: the alternative's name").0, "usage"); assert_eq!(error_code("--sig 3=7/9: <bar>=<n>/<d>, like 25=7/8").0, "failed");
    }
    #[test]
    fn json_writer() {
        let j = obj(vec![("a", arr(vec![n(1.0), J::Null])), ("b", obj(vec![]))]);
        assert_eq!(j.compact(), r#"{"a":[1,null],"b":{}}"#);
        assert_eq!(j.pretty(), "{\n  \"a\": [\n    1,\n    null\n  ],\n  \"b\": {}\n}");
    }
}
