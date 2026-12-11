//! `togeda`, the Rust command line (crates/cli): the Node CLI's core commands on the project crate's `Editor`.
//! Same words, flags and `--json` shapes as web/scripts/headless/togeda.ts; see README.md for what is not ported.
mod args;
mod player;
mod comments;
mod dawproject;
mod ops_device;
mod ops_look;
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
mod ops_tomidi;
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
mod ops_phase;
mod schema_cmd;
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
use ops_core::{find_op, Out};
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
    if word("busy") || word("in use") || word("is taken") { return ("busy", 5); }
    if (lower.starts_with("no ") && m.chars().nth(3).is_some_and(|c| !c.is_whitespace())) || lower.contains("not found") || lower.contains("no such file") || lower.contains("doesn't exist") || lower.contains("isn't there") || m.contains("ENOENT") { return ("not_found", 3); }
    ("failed", 1)
}
const CODES: &str = "2 usage, 3 not_found, 4 locked, 5 busy, 1 failed";
/// What an agent does next for each code (Leo 2026-12-03, "do recs" on the Stratawright comparison, rec 2): sent as
/// `hint` with every --json failure (plain runs keep their one line of words on stderr).
pub const EXIT_CODES: [(&str, i32, &str); 5] = [
    ("usage", 2, "togeda help <command> shows what it takes; togeda schema commands lists every command and flag as JSON"),
    ("not_found", 3, "togeda info <project> lists the tracks, clips (#id) and sections, togeda comments <project> the comments; check the path or name"),
    ("locked", 4, "leave those bars as they are: edit around them, or ask the person in a reply (togeda reply) to unlock them"),
    ("busy", 5, "wait a few seconds and run the same command again"),
    ("failed", 1, "read the error: it says what went wrong; togeda help <command> for what the command takes"),
];
pub fn hint_of(code: &str) -> &'static str { EXIT_CODES.iter().find(|c| c.0 == code).map_or(EXIT_CODES[4].2, |c| c.2) }

// ---------- help ----------

const PLUGINS_LINE: &str = "togeda plugins [<search>]   the plug-ins on this Mac (AU, VST3, CLAP), for fx add";
/// What `alt` and `--alt` answer since alternatives became groups.
const GONE_ALT: &str = "usage: alternatives are groups in the project now: togeda info <project> lists them (Inactive ones too), togeda mix <project> <group> --active on makes one heard, and its tracks are edited by name";
const NEW_LINE: &str = "togeda new <folder> [--name <name>] [--from <project> [--sections] | --from <set.als>] [--force]   a new project folder (Audio 1, 120 BPM), a template's tracks, plug-ins and mix with no audio, or an Ableton Live Set opened as a project (tracks, clips, MIDI, plug-ins, Session View; a line on what was left out); refuses a name like an existing project's (a variant is a group in the project)";

/// Commands outside the op tables (each has its own dispatch in `run`).
const GLOBAL_LINES: &[&str] = &[
    r#"togeda help [<command>]   every command, or one command's usage and what it does"#,
    r#"togeda similar <audio file | project> [--in <folder>] [--by timbre|rhythm|harmony] [--max n]   the closest files in your library (sound places, ~/Music, Freesound downloads) by sound, rhythm and harmony"#,
    r#"togeda sounds <words…> [--in dir] [--bpm n] [--key Am] [--min s] [--max s] [--tempo] [--like <file> [--by timbre|rhythm|harmony]] [--import <project> [--pick 1,3] [--track t] [--at bar] [--no-warp] [--no-key]]   find audio in your Places, ~/Music, ~/Splice; imported loops follow the project's tempo and key"#,
    r#"togeda listen <project | audio file> [--every 4|8] [--stock]   the song as a listener hears it, a line per 8 bars (in, out, lifts, drops, new, nothing new); the whole: contrast, hook, tension and release, register, feel (--stock: audio tracks that all but match a library sound); then monotony and what happens at each section change"#,
    r#"togeda taste add <name> <files|folders|links… --on-request> [--players 5] [--refresh] [--limit 50] | list | show <name> | remove <name> [<song>…] | check <project|file> <name> | decide <project> keep|revert [<edit>] | learn [<project>…] | rank <project> <comment id | #clip --a … --b … | other projects…>   taste profiles (a label, album or playlist in numbers and ranges) and what the person keeps and reverts. Links (only when the person asked: --on-request): played, never downloaded, by up to 5 hidden muted players through the sites' own pages, whole tracks at 1x; each track once ever, 50 a day per site"#,
    r#"togeda music <audio file> [--sections-to <project>] [--build <project>] [--groove-to <project> [--groove-name n]] [--drums-to <project> [--bars n] [--at bar]]   a reference as music: tempo, key, chords by bar, sections, groove with accents, drum fills and breaks, energy (builds, drops), bass, top line and its motifs; --build: a skeleton of MIDI tracks; --groove-to: its groove for Quantize"#,
    r#"togeda picture <video> [--frames <dir>] [--to <project> [--attach] [--markers]]   a video's rate, timecode, cuts and a still per shot (Mac); cuts as bars, the project's picture, sections; an .svg or .html animation goes into the project (same name again: updated in place)"#,
    r#"togeda patterns [<words>] [--kind drums|bass|chords] [--source s] [--fill] [--bpm n] [--all] | sources | fill <source> | clean <source> | repeats   material to place (pattern) or use in a score file: real drummers' takes and fills (Groove MIDI, CC BY 4.0, fetched on request) and parts saved by hand"#,
    r#"togeda library [map <plug-in> | export <plug-in> --private [--with-tags] [--out dir] | import <file.jsonl.gz>… | fx-sounds <plug-in> <words…> | sound-map <plug-in> [--first] [--only words] [--max n] [--batch 6] | sounds <plug-in> <words…> [--role pad] [--max 5] | map-all <plug-in> | fx-vibes <plug-in> [--only words] | search <words> [--plugin p] [--max n] | find <plug-in> [words] [--category … --mood … --genre … …] [--kind rack] [--max n] | filters <plug-in> [--filter <name>] | forget <plug-in>]   a plug-in's sounds mapped when you ask (its presets; Omnisphere's library files too), searchable by name, folder, tags; find by the library's own filters"#,
    r#"togeda watch <project> [--once] [--timeout s] [--json]   what changes as it happens: your edits in the window and agents' runs"#,
    r#"togeda watch <project> --window [--once] [--timeout s] [--json]   the Togeda window live: the person's edits, comments, play, stop, the bar playing, selection"#,
    r#"togeda tui <project>   the project in the terminal: arrangement, mix, comments with the agent (ask Claude, pick its choices, keep or revert, listen, Before/After); / asks Claude about the track, notes or plug-in under the cursor; Space plays live through togeda-play on a Mac; live as the window or an agent edits"#,
    r#"togeda play <project> [--from <bar>] [--solo <track>] [--json]   plays the project live to the Mac's output through the app's engine and plug-ins, no window and no bounce (togeda-play, in the npm CLI for Mac; with the app, play there); an edit is heard from the next bar; type play [<bar>], stop, solo <track>|-, quit"#,
    r#"togeda serve [--port <n>] [--idle <minutes>]   keeps projects open: POST ["<command>", "<project>", …] as JSON to it (curl), a few ms a command; the first togeda command starts one by itself (TOGEDA_AUTOSERVE=0 doesn't), which ends after 30 idle minutes"#,
];
pub fn help_lines() -> Vec<String> {
    let mut l = vec![NEW_LINE.to_string()];
    l.push(ops_alt::FOLD_LINE.into());
    l.push(PLUGINS_LINE.into());
    l.push(ops_look::LOOK_LINE.into());
    l.push(ops_alt::FIND_AUDIO_LINE.into());
    l.push(ops_alt::CLEAN_LINE.into());
    l.push(ops_alt::COLLECT_LINE.into());
    l.extend(ops_core::all_ops().filter(|o| o.name != "color").map(|o| format!("togeda {:<62} {}", o.usage, o.help)));
    l.extend(GLOBAL_LINES.iter().map(|x| x.to_string()));
    l.push("togeda batch <project> [<file> | - | --lines '<line>\\n<line>…']   many commands in one open and save: lines of \"<command> <args…>\" without the project".into());
    l.push("togeda guide [<section> | --sections]   how to work as an agent: notation, commands, checking a bounce (the repo's togeda skill); one section by a word of its heading".into());
    l.push("togeda schema <command> | commands [<command>]   the JSON Schema of a command's --json result; commands: every command's arguments and flags as JSON, the global flags and the exit codes".into());
    l.push("togeda agent-brief [--full]   the system prompt of an agent asked from the app or togeda tui: the rules and every command's usage (--full: the whole guide and help)".into());
    l.push("togeda color <project> <track> <0-11>   a track's color by index (Rust CLI only)".into());
    l.extend([
        String::new(),
        "<project> is a project folder or its .togeda, or its link (togeda://project/<id>/<name>, from Copy Link for Agent); edits save at once. --agent <name> names the edits; --dry-run says what a".into(),
        "write would change and saves nothing; --json answers {ok, command, result, changes} (errors: {ok: false, error, code, hint}, exiting".into(),
        format!("{CODES}; the hint says what to do next); togeda schema <command> gives its --json result's JSON Schema, togeda schema commands every command and flag;"),
        "--icon <svg|png> (or TOGEDA_AGENT_ICON) shows your own picture for --agent in the person's toolbar.".into(),
    ]);
    l
}
fn help(rest: &[String]) -> Result<String> {
    let Some(w) = rest.first() else { return Ok(help_lines().join("\n")) };
    let want = w.to_lowercase();
    if let Some(op) = find_op(&want) { return Ok(format!("togeda {}\n  {}", op.usage, op.help)); }
    let hits: Vec<String> = help_lines().into_iter().filter(|l| l.to_lowercase().starts_with(&format!("togeda {want} ")) || l.to_lowercase() == format!("togeda {want}")).map(|l| {
        // `l.replace(/ {2,}/, "\n  ")`: the first run of two or more spaces
        match l.find("  ") { Some(i) => { let rest = l[i..].trim_start_matches(' '); format!("{}\n  {rest}", &l[..i]) } None => l }
    }).collect();
    if hits.is_empty() { return Err(util::usage(format!("no command \"{w}\": togeda help lists them all"))); }
    Ok(hits.join("\n"))
}

// ---------- new ----------

fn what_of(cmd: &str, args: &[String]) -> String {
    std::iter::once(cmd.to_string()).chain(args.iter().map(|x| if x.chars().any(char::is_whitespace) && !x.contains(['"', '\'']) { format!("\"{x}\"") } else { x.clone() })).collect::<Vec<_>>().join(" ")
}

fn new_project(a: &Args, agent: &str, as_json: bool, wrap: &dyn Fn(J, Option<&Vec<Change>>) -> String) -> Result<String> {
    use togeda_project::edit::{Editor, Env};
    if a.pos.is_empty() { bail!("usage: togeda new <folder> [--name <name>] [--from <project> [--sections] | --from <set.als>]"); }
    let dir = resolve(&a.pos[0]);
    let name = a.str("name").unwrap_or_else(|| basename(&dir));
    if dir.is_dir() && std::fs::read_dir(&dir)?.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().ends_with(".togeda")) { bail!("{} already has a project", dir.display()); }
    ops_alt::new_checks(&dir, a)?;
    // --from <set.als>: an Ableton Live Set opened as this project (the app's File › Open does the same).
    if let Some(Some(f)) = a.flags.get("from").filter(|f| f.as_deref().is_some_and(|f| f.to_lowercase().ends_with(".als"))) {
        if dir.exists() { bail!("{} already exists: a Live Set opens into a new folder", dir.display()); }
        if frames::DRY.load(Ordering::Relaxed) { return Ok(format!("would open {f} as the project \"{name}\" in {}", dir.display())); }
        let parent = dir.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| ".".into());
        let r = editor_core::als::import_as(&resolve(f), &parent, Some(&name))?;
        if let Some(folder) = r.file.parent() { editor_core::agentlink::write_agents_md(folder); }
        if as_json { return Ok(wrap(obj(vec![("file", s(r.file.display().to_string())), ("name", s(&r.name)), ("tracks", n(r.tracks as f64)), ("clips", n(r.clips as f64)), ("plugins", n(r.plugins as f64)), ("changed", arr(r.changed.iter().map(s).collect())), ("skipped", arr(r.skipped.iter().map(s).collect()))]), None)); }
        return Ok(format!("{} ({})", r.line(), r.file.display()));
    }
    // --from is read before anything is made: a project that isn't there leaves no folder behind.
    let from_src = match a.flags.get("from") { Some(from) => Some(open(&from.clone().unwrap_or_else(|| "true".into()))?), None => None };
    if frames::DRY.load(Ordering::Relaxed) { return Ok(format!("would make the project \"{name}\" in {}", dir.display())); }
    for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(dir.join(sub))?; }
    editor_core::agentlink::write_agents_md(&dir);
    let doc = loro::LoroDoc::new();
    togeda_project::edit::genesis(&doc, &name, true)?;
    let file = dir.join(format!("{}.togeda", basename(&dir)));
    let ed = Editor::new(doc, None, "agent", Env::real());
    let mut o = Open { file, dir: dir.clone(), own: dir, ed, project: uuid(), name: name.clone(), plugins: Default::default(), versions: vec![], read: None, agent: agent.into(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false, from_copy: false };
    // --from <project>: a template (as File › Save as Template… makes): its tracks, groups and returns with their
    // plug-ins and settings, sends, routing, faders, pans, Main's level and plug-ins, tempo and signature; no clips,
    // audio or automation past the start. --sections brings its sections too.
    if let Some(src) = from_src {
        o.ed.make_template_from(&src.ed, false, a.has("sections"));
        o.plugins = src.plugins.clone();
        o.ed.commit();
    }
    // Made by an agent: until a person edits it, the agents' runs on it are one edit in Comments.
    o.ed.doc.get_map("meta").insert("madeBy", agent)?;
    // Its time goes with it, as every other run's does: the Chat's card says when (a commit without one read "20790 days ago").
    o.ed.doc.set_record_timestamp(true);
    let msg = format!("{agent}: new {name}");
    let sub = o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }));
    o.ed.commit();
    save(&mut o)?;
    drop(sub);
    let s = o.ed.song();
    if as_json { return Ok(wrap(data(&o, &s), None)); }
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
    // Alternatives became groups in the project (Leo 2026-12-07): an agent still asking for one learns where it went.
    if argv.first().is_some_and(|c| c == "alt") || argv.iter().any(|x| x == "--alt") { bail!("{GONE_ALT}"); }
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
    // (a command's own --dry sets it again: a serve or tui runs many commands in one process)
    crate::render::DRY.store(false, Ordering::Relaxed);
    let Some(cmd) = argv.first().cloned() else { return help(&[]) };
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
    if cmd == "help" { return help(&rest); }
    if cmd == "new" { return new_project(&Args::parse(&rest), &agent, as_json, &wrap); }
    if cmd == "plugins" { return Ok(ops_fx::plugins(&rest)); }
    if cmd == "library" { return library::library(&rest, as_json, &agent); }
    if cmd == "device" { if let Some(r) = ops_device::global(&rest) { return r; } }
    if cmd == "look" { return ops_look::global(&rest).unwrap_or_else(|| Err(anyhow::anyhow!("usage: {}", ops_look::LOOK_LINE))); }
    if cmd == "fold" { return ops_alt::fold_cmd(&rest, as_json, &wrap); }
    if cmd == "find-audio" { return ops_alt::find_audio_cmd(&rest, as_json, &wrap); }
    if cmd == "clean" { return ops_alt::clean_cmd(&rest, as_json, &wrap); }
    if cmd == "collect" { return ops_alt::collect_cmd(&rest, as_json, &wrap); }
    if cmd == "__dump" {
        // Hidden, for tests: the project's documents as Loro holds them (song and comments), as JSON.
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
    let Some(op) = find_op(&cmd) else { bail!("no command \"{cmd}\": togeda help") };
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
    let _names = op.write.then(|| project::name_commits(&o, &agent, &o.what));
    o.ed.doc.commit();
    let before = o.ed.doc.oplog_vv();
    let look = if op.write && (dry || as_json) { let sg = o.ed.song(); Some(looking(&o, &sg)) } else { None };
    // Sections locked from Claude: a write run that changes them is refused, nothing saved.
    let guard = if op.write { ops_project::lock_guard(&o) } else { None };
    if op.write { ops_alt::set_icon(&mut o, &agent, &icon); }
    let _ = util::nothing_reason();
    let r = (op.run)(&mut o, &a)?;
    if let Some(g) = guard { g.check(&o)?; }
    o.ed.doc.commit();
    let chg = match &look { Some(l) if !o.read_only => { let sg = o.ed.song(); Some(changes(l, &looking(&o, &sg))) } _ => None };
    if op.write && !o.read_only {
        if dry {
            if cmd == "version" && !as_json { return Ok(r.plain().replacen("saved version", "would save version", 1)); }
            return Ok(wrap(r.to_j(), chg.as_ref()));
        }
        if o.ed.doc.oplog_vv() == before && !o.comments_changed && !o.parts_changed { bail!("{}", util::nothing_reason()); }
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
    let _names = project::name_commits(&o, agent, &all);
    o.ed.doc.commit();
    let before = o.ed.doc.oplog_vv();
    ops_alt::set_icon(&mut o, agent, icon);
    let look = if dry || as_json { let sg = o.ed.song(); Some(looking(&o, &sg)) } else { None };
    let mut results: Vec<String> = Vec::new();
    let _ = util::nothing_reason();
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
        match step { Ok(r) => results.push(r.plain()), Err(e) => {
            let msg = format!("{e:#}");
            let code = e.downcast_ref::<ops_project::CliError>().map_or_else(|| error_code(&msg).0, |c| c.0);
            return Err(ops_project::CliError(code, format!("line {} ({line}): {msg} (nothing saved)", i + 1)).into());
        }
        }
    }
    o.ed.doc.commit();
    let chg = match &look { Some(l) => { let sg = o.ed.song(); Some(changes(l, &looking(&o, &sg))) } None => None };
    if dry { return Ok(wrap(arr(results.into_iter().map(J::Str).collect()), chg.as_ref())); }
    let wrote = lines.iter().any(|l| words(l).first().and_then(|c| find_op(c)).is_some_and(|op| op.write));
    if o.ed.doc.oplog_vv() != before || o.comments_changed || o.parts_changed { save(&mut o)?; }
    else if wrote && !o.read_only { bail!("{}", util::nothing_reason()); }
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
            let (code, exit) = e.downcast_ref::<ops_project::CliError>().map(|c| (c.0, c.exit())).or_else(|| e.downcast_ref::<togeda_project::file::LockBusy>().map(|_| ("busy", 5))).unwrap_or_else(|| error_code(&msg));
            let text = if as_json { obj(vec![("ok", J::Bool(false)), ("command", command.map_or(J::Null, J::Str)), ("error", J::Str(msg)), ("code", J::Str(code.into())), ("hint", s(hint_of(code)))]).compact() } else { msg };
            serve::Done { ok: false, text, exit }
        }
        // (a panic under --json answers in the envelope too, so a caller that parses it can read the failure)
        Err(_) => serve::Done { ok: false, text: if as_json { obj(vec![("ok", J::Bool(false)), ("command", command.map_or(J::Null, J::Str)), ("error", s("togeda: internal error")), ("code", s("failed")), ("hint", s(hint_of("failed")))]).compact() } else { "togeda: internal error".into() }, exit: 1 },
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
    if let Some(c) = argv.first().filter(|c| ["watch", "serve", "tui", "play"].contains(&c.as_str())) {
        // serve and tui start programs of their own: not from a run asked from a comment (TOGEDA_GUARD).
        let guarded = std::env::var("TOGEDA_GUARD").is_ok_and(|g| !g.is_empty());
        // (`watch` too keeps to the asked project's places: the same path check as any other command)
        let watch_ok = if guarded && c == "watch" { guard::guard_of().map_or(Ok(()), |g| guard::check_run(&g, &argv, &guard::read_roots(), &[])) } else { Ok(()) };
        let r = if let Err(e) = watch_ok { Err(e) } else if guarded && c != "watch" { Err(anyhow::anyhow!("This run was asked from a comment, so it keeps to the asked project: `togeda {c}` isn't available here.")) } else {
            match c.as_str() { "watch" => live::watch_cmd(&argv[1..]), "serve" => serve::serve_cmd(&argv[1..]), "play" => player::play_cmd(&argv[1..]), _ => tui::tui_cmd(&argv[1..]) }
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
    fn a_commands_dry_does_not_carry_into_the_next_command_of_the_same_process() {
        crate::render::DRY.store(true, Ordering::Relaxed);
        let _ = execute(vec!["help".into()]);
        assert!(!crate::render::dry(), "a serve or tui's next bounce prints its plug-ins again");
    }
    #[test]
    fn js_numbers() {
        assert_eq!(num(2.0), "2"); assert_eq!(num(-0.5), "-0.5"); assert_eq!(num(0.1 + 0.2), "0.30000000000000004"); assert_eq!(num(1e21), "1e+21");
        assert_eq!(to_fixed(0.0625, 3), "0.063"); assert_eq!(to_fixed(-0.0, 1), "0.0"); assert_eq!(to_fixed(-6.0, 1), "-6.0"); assert_eq!(to_fixed(2.5, 0), "3"); assert_eq!(to_fixed(0.04, 1), "0.0");
    }
    #[test]
    fn error_codes() {
        assert_eq!(error_code("usage: togeda info <project>").0, "usage");
        assert_eq!(error_code("no track \"x\"; tracks: 1 a").0, "not_found");
        assert_eq!(error_code("nothing changed (the same value)").0, "failed");
        assert_eq!(error_code("--sig 3=7/9: <bar>=<n>/<d>, like 25=7/8").0, "failed");
    }
    #[test]
    fn json_writer() {
        let j = obj(vec![("a", arr(vec![n(1.0), J::Null])), ("b", obj(vec![]))]);
        assert_eq!(j.compact(), r#"{"a":[1,null],"b":{}}"#);
        assert_eq!(j.pretty(), "{\n  \"a\": [\n    1,\n    null\n  ],\n  \"b\": {}\n}");
    }
}
