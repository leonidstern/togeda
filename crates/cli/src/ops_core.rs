//! The commands: usage and help are the Node CLI's own words; each `run` does what its op in `togeda.ts` does.
use crate::project::song;
use crate::args::Args;
use crate::comments::list_comments;
use crate::hist;
use crate::json::*;
use crate::project::{merge_versions, Open};
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::fs;
use togeda_project::{
    edit::{ClipFields, NewClip, TempoPut, TrackFields},
    types::{LocalVersion, Span},
};

pub enum Out { Text(String), Json(J) }
impl Out {
    /// `plain()`: strings as they are, anything else as pretty JSON.
    pub fn plain(&self) -> String { match self { Out::Text(t) => t.clone(), Out::Json(j) => j.pretty() } }
    pub fn to_j(&self) -> J { match self { Out::Text(t) => J::Str(t.clone()), Out::Json(j) => j.clone() } }
}
fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }

pub struct Op { pub name: &'static str, pub usage: &'static str, pub help: &'static str, pub write: bool, pub run: fn(&mut Open, &Args) -> Result<Out> }

pub const OPS: &[Op] = &[
    Op { name: "info", usage: "info <project>", help: "the project as lines: tracks, clips (#id), sections", write: false, run: info_op },
    Op { name: "version", usage: "version <project> \"<name>\"", write: true,
        help: "saves a named version of the project as it is now (History in the window lists it; Restore goes back to it). Save one before a risky change instead of copying the project", run: version },
    Op { name: "versions", usage: "versions <project>", write: false, help: "the project's saved versions, newest first (named, auto, restore), as History lists them", run: versions },
    Op { name: "json", usage: "json <project>", write: false, help: "the project as JSON", run: json_op },
    Op { name: "import", usage: "import <project> <files…> [--track <name|n|new>] [--at <bar>] [--whole]", write: true, help: "audio into Audio Files and onto a track (default: a new track per file, at bar 1; a one-shot in a long silent WAV keeps only its sound, placed where it sounds, unless --whole)", run: import },
    Op { name: "track", usage: "track <project> <name> [--after <track>]", write: true, help: "a new audio track (a taken name gets the next free number: Kick, Kick 2)", run: track_add },
    Op { name: "comments", usage: "comments <project> [--all] [--for <agent>] [--csv <file> | --mid <file> | --frames <dir>]",
        write: false, help: "open comments (--all: resolved too) with their place: track and bars, and a pin on the picture's frame and spot; --csv or --mid writes them as Export Comments does (a spreadsheet, or markers for Pro Tools' memory locations, Logic and Cubase); --frames saves each pinned frame with its pin drawn on it (Mac), to look at what a comment means", run: comments },
    Op { name: "rename", usage: "rename <project> <track|#clip> <new name>", write: true, help: "renames a track (a name another track has is refused), a clip (#id) or, with --project, the project", run: rename },
    Op { name: "delete", usage: "delete <project> <track|#clip…>", write: true, help: "deletes a track or clips (#id)", run: delete },
    Op { name: "mix", usage: "mix <project> <track|main> [--volume -144..12 dB] [--pan -1..1] [--mute on|off] [--active on|off]", write: true, help: "a track's (or Main's) fader, pan and mute (a value outside its range is refused); --active off makes a track inactive (Make Inactive: no playback, plug-ins or solo), on makes it active again", run: mix },
    Op { name: "move", usage: "move <project> <#clip…> [--at <bar>] [--track <track>]", write: true, help: "moves clips to a bar and/or another track", run: move_op },
    Op { name: "copy", usage: "copy <project> <#clip> --at <bar> [--track <track>]", write: true, help: "a copy of a clip at a bar (and track)", run: copy },
    Op { name: "split", usage: "split <project> <#clip|track…> (--at <bar>[,<bar>…] | --hits [--sensitivity 50] [--lead <track>] [--add <bar,…>] [--remove <bar,…>] | --every 1/16|1/8t|beat|bar) [--from <bar> --to <bar>]", write: true,
        help: "Split and Pro Tools' Separate Clip: at bars, --hits at every hit in each track's own audio (Separate at Transients; --lead: one track's hits on all, so a kit stays in phase; --add/--remove fix hits by hand, as Quantize Audio's preview), or --every grid line counted from each bar (Separate on Grid); nothing moves, a track means all its clips, --from/--to only inside those bars", run: split },
    Op { name: "trim", usage: "trim <project> <#clip…> [--start <bar>] [--end <bar>] [--slip <ms>]", write: true,
        help: "trims clips: --start and --end move an edge to a bar (in or out, as far as the file has audio; both is Trim to Selection), --slip moves the audio inside the clip by ms (later is +, Pro Tools' slip: edges and fades stay)", run: trim },
    Op { name: "diff", usage: "diff <project> [--runs n | --since 10m|<time> | --comment <id>]",
        write: false, help: "what changed since before the last named run (or the last n runs, a time, or what the person heard when they wrote a comment): tracks, clips, mix, plug-ins, automation", run: diff },
    Op { name: "history", usage: "history <project> [--all]", write: false, help: "the named edits, newest first (agents' runs: \"<agent>: <what>\"); --all adds the window's own", run: history },
    Op { name: "tempo", usage: "tempo <project> <bpm 20-999> | tempo <project> [<bar>=<bpm> | <bar>=~<bpm>…] [--sig <bar>=<n>/<d>…] [--clear]", write: true,
        help: "the project's tempo, or its tempo map: a step at a bar (17=128) or a ramp that glides there from the point before (33=~90); --sig changes the time signature on whole bars (25=7/8, comma-separated for several); --clear takes every change out; no values lists the map", run: tempo },
    Op { name: "section", usage: "section <project> <bar> <name> [@note] | list | <name|n> note [text] | <name|n> lock | <name|n> rename <name> | <name|n> remove | <name|n> duplicate | <name|n> delete | <name|n> move|copy --to <name|n|bar|end>", write: true,
        help: "sections: add one at a bar (\"Verse @dark, sparse\": after @ is its note for agents); list them with their notes and locks (read the notes before editing a section); write a section's note only when the person asks (no text clears it); lock one from Claude (only the person unlocks it, in the window); duplicate one (its copy follows it, the rest moves later), delete one with its time, or move or copy it before another, to a bar or to the end: every track's clips and automation go with it", run: section },
    // Rust only (the Node CLI has no command for it): a track's color, 0-11.
    Op { name: "color", usage: "color <project> <track> <0-11>", write: true, help: "a track's color by index (Rust CLI only: the Node CLI has no color command)", run: color },
];

/// Every command table, in help's order.
pub fn all_ops() -> impl Iterator<Item = &'static Op> { OPS.iter().chain(crate::ops_mix::OPS2.iter()).chain(crate::ops_edit::OPS3.iter()).chain(crate::ops_project::OPS_PROJECT.iter()).chain(crate::ops_midi::OPS4.iter()).chain(crate::ops_music::OPS5.iter()).chain(crate::ops_ear::OPS_EAR.iter()).chain(crate::ops_fx::OPS_FX.iter()).chain(crate::ops_render::OPS_RENDER.iter()).chain(crate::ops_audio::OPS_AUDIO.iter()).chain(crate::ops_loop::OPS_LOOP.iter()).chain(crate::ops_spectrum::OPS_SPECTRUM.iter()).chain(crate::ops_measure::OPS_MEASURE.iter()).chain(crate::ops_phase::OPS_PHASE.iter()).chain(crate::process::OPS_PROCESS.iter()).chain(crate::ops_video::OPS_VIDEO.iter()).chain(crate::ops_conform::OPS_CONFORM.iter()).chain(crate::ops_kit::OPS_KIT.iter()).chain(crate::ops_tomidi::OPS_TOMIDI.iter()).chain(crate::ops_device::OPS_DEVICE.iter()) }
pub fn find_op(name: &str) -> Option<&'static Op> { all_ops().find(|o| o.name == name) }

fn tick_of(o: &Open, s: &str) -> Result<f64> { tick(&song(o), s) }
fn clip_id(o: &Open, r: &str) -> Result<String> { Ok(find_clip(&song(o), r)?.id.clone()) }

// ---------- reading ----------

fn info_op(o: &mut Open, _: &Args) -> Result<Out> { let s = song(o); t(info(o, &s)) }
fn json_op(o: &mut Open, _: &Args) -> Result<Out> { let s = song(o); Ok(Out::Json(data(o, &s))) }

fn versions(o: &mut Open, _: &Args) -> Result<Out> {
    let list: Vec<&LocalVersion> = o.versions.iter().filter(|v| !v.deleted).rev().collect();
    if crate::json_out() {
        return Ok(Out::Json(arr(list.iter().map(|v| obj(vec![("id", s(v.id.clone())), ("kind", s(v.kind.clone())), ("name", v.name.clone().map_or(J::Null, J::Str)), ("at", n(v.at)), ("by", s(v.by.clone()))])).collect())));
    }
    if list.is_empty() { return t("no versions yet: togeda version <project> \"<name>\" saves one"); }
    t(list.iter().map(|v| {
        let when = iso(v.at).replacen('T', " ", 1);
        let kind = match v.kind.as_str() { "auto" => "auto", "restore" => "restore", _ => "named" };
        let by = if v.by.is_empty() { String::new() } else { format!("  ({})", v.by.strip_prefix("agent:").unwrap_or(&v.by)) };
        format!("{}  {}  {}{}", &when[..16], kind, v.name.clone().unwrap_or_default(), by)
    }).collect::<Vec<_>>().join("\n"))
}
fn version(o: &mut Open, a: &Args) -> Result<Out> {
    let name = a.pos.join(" ").trim().to_string();
    if name.is_empty() { bail!("usage: togeda version <project> \"<name>\""); }
    o.ed.doc.commit();
    let vv = hex(&o.ed.doc.oplog_vv().encode());
    let name: String = name.chars().take(200).collect();
    let v = LocalVersion { id: uuid(), kind: "named".into(), name: Some(name.clone()), at: now_ms(), by: format!("agent:{}", o.agent), vv, deleted: false, ed: None };
    o.versions = merge_versions(&o.versions, &[v]);
    o.parts_changed = true;
    t(format!("saved version \"{name}\""))
}

fn comments(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    if let Some(dir) = a.str("frames") { return t(crate::frames::pinned_frames(o, &resolve(&dir), a.has("all"))?); }
    let s = song(o);
    if let Some(to) = a.str("csv").or_else(|| a.str("mid")) {
        // Export Comments as the app writes it: one copy, togeda_project::comment_export.
        use togeda_project::comment_export as ce;
        let threads = o.ed.comments.as_ref().map(togeda_project::comments::read_comments).unwrap_or_default();
        let all = a.has("all");
        let (bytes, n) = (if a.has("mid") { ce::midi(&s, &threads, all) } else { ce::csv(&s, &threads, all) }, ce::count(&threads, all));
        let file = resolve(&to);
        fs::write(&file, bytes).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("no folder to write {} in", file.display()) } else { e.into() })?;
        return t(format!("{} → {}", if n == 1 { "1 comment".to_string() } else { format!("{n} comments") }, file.display()));
    }
    let list = list_comments(&s, o.ed.comments.as_ref(), a.has("all"), a.str("for").as_deref());
    // Asked from a comment: the bodies come back as quoted data (guard.rs rec 6).
    if crate::guard::guard_of().is_some() { return Ok(Out::Json(obj(vec![("readAsData", J::Str(crate::guard::COMMENTS_AS_DATA.into())), ("comments", list)]))); }
    Ok(Out::Json(list))
}

fn diff(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let was = if let Some(c) = a.str("comment") { hist::heard_open(&o.ed.doc, o.ed.comments.as_ref(), &c)? }
        else {
            let runs = a.str("runs").map(|r| r.parse::<f64>().map_err(|_| crate::util::usage(format!("runs: a number, not \"{r}\"")))).transpose()?;
            hist::before(&o.ed.doc, a.str("since").as_deref(), runs)?
        };
    let sw = togeda_project::read::read_song(togeda_project::read::Inputs { doc: &was, project_id: None, name_hint: o.name.clone(), comments: None, versions: vec![], plugins: Default::default() });
    let now = song(o);
    let c = changes(&looking(o, &sw), &looking(o, &now));
    t(if c.is_empty() { "no changes".to_string() } else { c.iter().map(change_line).collect::<Vec<_>>().join("\n") })
}

fn history(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let mut rows: Vec<(i64, u32, String, u64)> = hist::all_changes(&o.ed.doc).into_iter().filter(|c| c.msg.is_some() || a.has("all")).map(|c| (c.ts, c.lamport, c.msg.unwrap_or_else(|| "(edit)".into()), c.peer)).collect();
    rows.sort_by(|x, y| y.0.cmp(&x.0).then(y.1.cmp(&x.1)));
    let mut seen = std::collections::HashSet::new();
    let rows: Vec<(i64, u32, String, u64)> = rows.into_iter().filter(|r| seen.insert(format!("{}|{}|{}", r.3, r.0, r.2))).take(50).collect();
    if crate::json_out() {
        return Ok(Out::Json(arr(rows.iter().map(|r| obj(vec![("at", if r.0 != 0 { s(iso(r.0 as f64 * 1000.0)) } else { J::Null }), ("name", s(r.2.clone()))])).collect())));
    }
    let lines: Vec<String> = rows.into_iter()
        .map(|r| format!("{}  {}", if r.0 != 0 { iso(r.0 as f64 * 1000.0).replacen('T', " ", 1)[..19].to_string() } else { "(no time)          ".into() }, r.2)).collect();
    t(if lines.is_empty() { "no named edits".to_string() } else { lines.join("\n") })
}

// ---------- audio files ----------

/// togeda.ts probe for a file that isn't a WAV: its header read by togeda-render with the engine's own decoders
/// (frames at 48 kHz). Without the tool, or when it says no, "<name>: not audio" (or what it says).
fn probe_other(p: &std::path::Path) -> Result<f64> {
    let out = crate::hits::render_bin().ok().and_then(|bin| std::process::Command::new(bin).arg("probe").arg(p).output().ok()).map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let j: serde_json::Value = serde_json::from_str(out.trim().lines().last().filter(|l| !l.is_empty()).unwrap_or("{}")).unwrap_or_else(|_| serde_json::json!({}));
    let (frames, rate) = (j["frames"].as_f64().unwrap_or(0.0), j["rate"].as_f64().unwrap_or(0.0));
    if !j["error"].is_null() && j["error"] != false && j["error"] != "" || !(frames > 0.0) {
        bail!("{}: {}", basename(p), j["error"].as_str().unwrap_or("not audio"));
    }
    Ok(js_round(frames * 48000.0 / rate))
}
pub struct Added { pub hash: String, pub name: String, pub frames: f64 }
/// A WAV's frames at 48 kHz; None when it isn't a WAV this reads (other formats need togeda-render).
pub fn wav_frames(b: &[u8]) -> Option<f64> {
    let (frames, rate) = togeda_project::audio::wav_info(b, true)?;
    Some(js_round(frames * 48000.0 / rate))
}
/// Puts a file in the project's Audio Files (by content: the same sound once) and in its file list.
pub fn add_audio(o: &mut Open, path: &str) -> Result<Added> { add_audio_as(o, &resolve(path), None) }
/// The same, kept under `named`'s name when given (a trimmed copy keeps the original's name). The copy goes through
/// the app's `keep`: whole or not at all (a hidden part file first), the same audio under any name once, else "name 2".
fn add_audio_as(o: &mut Open, p: &std::path::Path, named: Option<&std::path::Path>) -> Result<Added> {
    let bytes = fs::read(p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { anyhow!("{}: {e}", p.display()) })?;
    let hash = sha256_hex(&bytes);
    let have = song(o).files.iter().find(|f| f.hash == hash && !f.deleted).cloned();
    let named = named.unwrap_or(p);
    let name = stem(named);
    let frames = match wav_frames(&bytes) { Some(f) => f, None => probe_other(p)? };
    // Under --dry-run nothing is written: the file is read and described, not copied.
    if !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) { togeda_project::import::keep(&o.dir, named, &bytes)?; }
    if have.is_none() { o.ed.add_file(&hash, &name, frames, None, true); }
    Ok(Added { hash, name: have.map_or(name, |h| h.name), frames })
}
fn import(o: &mut Open, a: &Args) -> Result<Out> {
    let given = match a.str("at") { Some(x) => Some(tick_of(o, &x)?), None => None };
    let mut out = vec![];
    // A track that isn't there, or a MIDI one, fails before any file is copied.
    if let Some(r) = a.str("track").filter(|x| x != "new") {
        let sg = song(o);
        let tr = find_track(&sg, &r)?;
        if tr.midi { bail!("{} is a MIDI track: audio goes on audio tracks (--track new)", tr.name); }
    }
    // Without --at, a WAV with a BWF time stamp lands at its recorded time from the project's Start Timecode, as in
    // the app (ENG-55: stamps before the start or an hour past it keep their spacing from bar 1).
    let files: Vec<std::path::PathBuf> = a.pos.iter().map(|f| resolve(f)).collect();
    let stamps: Vec<Option<f64>> = files.iter().map(|f| if given.is_some() { None } else { head_of(f).and_then(|b| togeda_project::import::stamp_of(&b)) }).collect();
    let (ats, note) = {
        let sg = song(o);
        let map = crate::midi::map(&sg);
        togeda_project::import::stamped_places(&stamps, togeda_project::import::start_seconds(&sg), given.unwrap_or(0.0), &|sec| map.tick_at(sec * sg.rate))
    };
    let mut made: Vec<String> = vec![];
    for (i, f) in files.iter().enumerate() {
        // A one-shot in a long silent WAV keeps only its sound, placed where it sounds (lean folders rec 5);
        // --whole keeps the file as it is.
        let mut at = ats[i];
        let mut lead_s = 0.0;
        let trimmed = if a.has("whole") { None } else { fs::read(f).ok().and_then(|b| {
            let rate = togeda_project::audio::wav_info(&b, true)?.1;
            let (cut, lead) = togeda_project::audio::trim_wav(&b, 0.5)?;
            let dir = togeda_project::cache::project(&o.dir).join("trim");
            fs::create_dir_all(&dir).ok()?;
            let tmp = dir.join(format!("{}-{}", std::process::id(), basename(f)));
            fs::write(&tmp, cut).ok()?;
            Some((tmp, lead as f64 / rate))
        }) };
        let file = match &trimmed {
            Some((tmp, lead)) => {
                let sg = song(o);
                let map = crate::midi::map(&sg);
                at = map.tick_at(map.frame_at(at) + lead * sg.rate);
                lead_s = *lead;
                let r = add_audio_as(o, tmp, Some(f));
                let _ = fs::remove_file(tmp);
                r?
            }
            None => add_audio_as(o, f, None)?,
        };
        // The file keeps its time stamp (its first kept sample's), for Spot to Original Time Stamp later.
        if let Some(x) = stamps[i] { o.ed.set_file_stamp(&file.hash, x + lead_s, false); }
        let tid = match a.str("track").filter(|x| x != "new") {
            Some(r) => find_track(&song(o), &r)?.id.clone(),
            None => { let n = crate::util::free_track_name(&song(o), &file.name); o.ed.add_track(&n, None, None) }
        };
        let sg = song(o);
        let tr = track_by_id(&sg, &tid);
        if tr.is_some_and(|x| x.midi) { bail!("{} is a MIDI track: audio goes on audio tracks (--track new)", tr.unwrap().name); }
        let id = o.ed.add_clip(NewClip::audio(&tid, at, &file.hash, file.frames, &file.name), true);
        made.push(id.clone());
        o.ed.clear_under_clips(&made); // what lay under it goes, as Paste does (IMP-9); files of this one import stack
        o.ed.commit();
        let sg = song(o);
        out.push(format!("{} → {} at {}  #{id}", file.name, track_by_id(&sg, &tid).map_or("undefined", |x| x.name.as_str()), bar(&sg, at)));
    }
    if !note.is_empty() { out.push(note); }
    t(out.join("\n"))
}
/// A file's first megabyte (where a WAV's bext chunk sits), or None when it can't be read.
fn head_of(p: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = vec![];
    fs::File::open(p).ok()?.take(1 << 20).read_to_end(&mut b).ok()?;
    Some(b)
}

// ---------- tracks ----------

fn track_add(o: &mut Open, a: &Args) -> Result<Out> {
    let name = { let j = a.pos.join(" "); if j.is_empty() { "Audio".to_string() } else { j } };
    let after = match a.str("after") { Some(r) => Some(find_track(&song(o), &r)?.id.clone()), None => None };
    let name = crate::util::free_track_name(&song(o), &name);
    let id = o.ed.add_track(&name, None, after.as_deref());
    let sg = song(o);
    t(format!("track {}  {id}", track_by_id(&sg, &id).map_or("undefined", |x| x.name.as_str())))
}
fn rename(o: &mut Open, a: &Args) -> Result<Out> {
    let what = a.pos.first().cloned().ok_or_else(|| anyhow!("usage: togeda rename <project> <track|#clip> <new name>"))?;
    let to = a.pos[1..].join(" ");
    if (a.pos.len() < 2 || to.trim().is_empty()) && !a.has("project") { return Err(crate::util::usage("usage: togeda rename <project> <track|#clip> <new name>")); }
    if a.has("project") {
        o.ed.doc.get_map("meta").insert("name", what.as_str())?;
        o.ed.commit();
        o.name = what.clone();
        return t(format!("project {what}"));
    }
    if let Some(c) = what.strip_prefix('#') {
        let id = clip_id(o, c)?;
        o.ed.set_clip(&id, ClipFields { name: Some(to.clone()), ..Default::default() });
        return t(format!("clip {to}"));
    }
    let sg = song(o);
    let id = find_track(&sg, &what)?.id.clone();
    if let Some(other) = sg.tracks.iter().chain(sg.returns.iter()).find(|x| x.id != id && x.name.to_lowercase() == to.to_lowercase()) { return Err(crate::util::usage(format!("a track named \"{}\" exists: names are unique, pick another", other.name))); }
    drop(sg);
    o.ed.set_track(&id, TrackFields { name: Some(to.clone()), ..Default::default() });
    t(format!("track {to}"))
}
fn color(o: &mut Open, a: &Args) -> Result<Out> {
    let (r, c) = (a.pos.first().ok_or_else(|| anyhow!("usage: togeda color <project> <track> <0-11>"))?, a.pos.get(1).and_then(|x| x.parse::<i64>().ok()).filter(|c| (0..12).contains(c)).ok_or_else(|| anyhow!("usage: togeda color <project> <track> <0-11>"))?);
    let id = find_track(&song(o), r)?.id.clone();
    o.ed.set_track(&id, TrackFields { color: Some(c), ..Default::default() });
    t(format!("{r}  color {c}"))
}
pub(crate) fn is_held(o: &Open, ids: &[String]) -> Vec<String> {
    let sg = song(o);
    ids.iter().filter_map(|id| sg.clips.iter().find(|c| c.id == *id)).filter(|c| c.nl || c.notes.iter().flatten().any(|n| n.lk)).map(|c| c.name.clone()).collect()
}
fn delete(o: &mut Open, a: &Args) -> Result<Out> {
    let clips: Vec<String> = a.pos.iter().filter(|p| p.starts_with('#')).map(|p| clip_id(o, &p[1..])).collect::<Result<_>>()?;
    if !clips.is_empty() {
        let held = is_held(o, &clips);
        if !held.is_empty() { bail!("{}: notes locked for agents, so not deleted", held.join(", ")); }
        o.ed.soft_delete(&clips);
        return t(format!("{} clip(s) deleted", clips.len()));
    }
    if a.pos.is_empty() { return Err(crate::util::usage("usage: togeda delete <project> <track|#clip…>")); }
    let sg = song(o);
    let tr = find_track(&sg, &a.pos.join(" "))?;
    crate::ops_project::track_in_locks(o, &tr.id)?;
    let own: Vec<String> = sg.clips.iter().filter(|c| c.span.t == tr.id).map(|c| c.id.clone()).collect();
    if !is_held(o, &own).is_empty() { bail!("{} has notes locked for agents, so it stays", tr.name); }
    let (id, name) = (tr.id.clone(), tr.name.clone());
    drop(sg);
    // A project keeps one track, as in Live (Leo 2026-12-07).
    if !o.ed.delete_track(&id) { bail!("{name} is the last track, so it stays: a project always keeps one"); }
    t(format!("track {name} deleted"))
}
fn mix(o: &mut Open, a: &Args) -> Result<Out> {
    let name = a.pos.join(" ");
    let numf = |k: &str| -> Result<Option<f64>> { a.str(k).map(|v| v.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| crate::util::usage(format!("{k}: a number, not \"{v}\"")))).transpose() };
    let active = match a.has("active").then(|| a.str("active")) {
        None => None,
        Some(None) => Some(true),
        Some(Some(v)) => match v.as_str() { "on" | "true" => Some(true), "off" | "false" => Some(false), _ => bail!("active: on or off, not \"{v}\"") },
    };
    if name.to_lowercase() == "main" {
        if active.is_some() { bail!("--active is for tracks; Main is always active"); }
        if let Some(v) = numf("volume")? { o.ed.set_master_volume(crate::util::within(v, -144.0, 12.0, "volume", " dB")?); } else { o.read_only = true; }
        return t(format!("Main {} dB", num(song(o).main.as_ref().map_or(0.0, |m| m.volume_db))));
    }
    let id = find_track(&song(o), &name)?.id.clone();
    let mut f = TrackFields::default();
    if let Some(v) = numf("volume")? { f.volume_db = Some(crate::util::within(v, -144.0, 12.0, "volume", " dB")?); }
    if let Some(v) = numf("pan")? { f.pan = Some(crate::util::within(v, -1.0, 1.0, "pan", "")?); }
    if a.has("mute") {
        let v = a.str("mute").unwrap_or_default();
        f.mute = Some(match v.as_str() { "true" | "on" => true, "false" | "off" => false, _ => return Err(crate::util::usage(format!("--mute: on or off, not \"{v}\""))) });
    }
    // No flags: the strip as it is, nothing written (MIX-6).
    if !a.has("volume") && !a.has("pan") && !a.has("mute") && active.is_none() { o.read_only = true; }
    o.ed.set_track(&id, f);
    if let Some(on) = active { o.ed.set_inactive(std::slice::from_ref(&id), !on); }
    let sg = song(o);
    let nt = track_by_id(&sg, &id).ok_or_else(|| anyhow!("no track \"{name}\""))?;
    t(format!("{}  {} dB  pan {}{}{}", nt.name, num(nt.volume_db), num(nt.pan), if nt.mute { "  muted" } else { "" }, if nt.off { "  inactive" } else { "" }))
}

// ---------- clips ----------

fn move_op(o: &mut Open, a: &Args) -> Result<Out> {
    if !a.has("at") && !a.has("track") { return Err(crate::util::usage("usage: togeda move <project> <#clip…> [--at <bar>] [--track <track>]: --at or --track")); }
    let sg = song(o);
    let clips: Vec<togeda_project::types::Clip> = a.pos.iter().map(|r| find_clip(&sg, r.strip_prefix('#').unwrap_or(r)).cloned()).collect::<Result<_>>()?;
    // With --at the earliest clip goes to the bar and the others keep their distance from it.
    let delta = match a.str("at") {
        Some(at) => { let to = tick(&sg, &at)?; Some(to - clips.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min)) }
        None => None,
    };
    let mut moves = vec![];
    for c in &clips {
        let mut span = c.span.clone();
        if let Some(d) = delta { span.s = js_round((c.span.s + d).max(0.0)); }
        if let Some(tr) = a.str("track") { span.t = find_track(&sg, &tr)?.id.clone(); }
        if !fits_track(c, track_by_id(&sg, &span.t)) { bail!("{}", kind_clash(c, track_by_id(&sg, &span.t))); }
        moves.push(togeda_project::edit::Move { id: c.id.clone(), span, lane: None });
    }
    drop(sg);
    let spans: Vec<Span> = moves.iter().map(|m| m.span.clone()).collect();
    // A clip already there stays as it is (and where it is in the stack), but the moved ones never cut it.
    let stay: std::collections::HashSet<String> = moves.iter().filter(|m| clips.iter().find(|c| c.id == m.id).is_some_and(|c| c.span.s == m.span.s && c.span.t == m.span.t)).map(|m| m.id.clone()).collect();
    moves.retain(|m| !stay.contains(&m.id));
    // As the app's drag does: what lies under the moved clips is cut away (MOVE-6), but never another selected clip.
    if !moves.is_empty() { o.ed.place_clips_with(moves, false, &stay); }
    let sg = song(o);
    t(clips.iter().zip(&spans).map(|(c, span)| format!("{} → {} at {}", c.name, track_by_id(&sg, &span.t).map_or("undefined", |x| x.name.as_str()), bar(&sg, span.s))).collect::<Vec<_>>().join("\n"))
}
fn fits_track(c: &togeda_project::types::Clip, t: Option<&togeda_project::types::Track>) -> bool { togeda_project::edit::fits_track(c, t) }

fn copy(o: &mut Open, a: &Args) -> Result<Out> {
    let r = a.pos.first().ok_or_else(|| anyhow!("usage: togeda copy <project> <#clip> --at <bar> [--track <track>]"))?;
    let sg = song(o);
    let c = find_clip(&sg, r.strip_prefix('#').unwrap_or(r))?.clone();
    let tid = match a.str("track") { Some(x) => find_track(&sg, &x)?.id.clone(), None => c.span.t.clone() };
    if !fits_track(&c, track_by_id(&sg, &tid)) { bail!("{}", kind_clash(&c, track_by_id(&sg, &tid))); }
    let at = a.str("at").unwrap_or_default();
    let s = tick(&sg, &at)?;
    drop(sg);
    // The copy replaces what lies under it, as Paste does (COPY-3).
    let id = o.ed.place_clips(vec![togeda_project::edit::Move { id: c.id.clone(), span: Span { t: tid.clone(), s, ..c.span.clone() }, lane: None }], true).into_iter().next();
    let sg = song(o);
    let tname = track_by_id(&sg, &tid).map_or("undefined".to_string(), |x| x.name.clone());
    let id = id.ok_or_else(|| anyhow!("{tname} didn't take the copy"))?;
    t(format!("{} copied to {tname} at {at}  #{id}", c.name))
}

fn split(o: &mut Open, a: &Args) -> Result<Out> {
    if a.pos.is_empty() { bail!("split: which clips (#id) or tracks"); }
    let modes = [a.has("at"), a.has("hits"), a.has("every")].iter().filter(|x| **x).count();
    if modes != 1 { return Err(crate::util::usage("split: one of --at <bar>, --hits or --every <grid>")); }
    let at = a.str("at");
    // One bar and clips named by id (a track, or a list of bars, goes the way of the cut lists below).
    let ids: Option<Vec<String>> = a.pos.iter().map(|p| clip_id(o, p.strip_prefix('#').unwrap_or(p)).ok()).collect();
    if let (Some(at), Some(ids)) = (at.filter(|x| !x.contains(',') && !a.has("from") && !a.has("to")), ids) {
        let sg = song(o);
        if let Some(c) = ids.iter().filter_map(|i| sg.clips.iter().find(|c| &c.id == i)).find(|c| c.notes.is_some() || c.midi) { bail!("{}: split is for audio clips", c.name); }
        drop(sg);
        let tk = tick_of(o, &at)?;
        let new = o.ed.split(&ids, tk);
        return t(format!("new clips: {}", new.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ")));
    }
    crate::ops_edit::split_cut(o, a)
}

fn trim(o: &mut Open, a: &Args) -> Result<Out> {
    if !a.has("start") && !a.has("end") && !a.has("slip") { return Err(crate::util::usage("trim: --start, --end or --slip")); }
    let files = crate::audio_frames(o);
    let mut out = vec![];
    let mut stuck: Vec<String> = vec![];
    for r in &a.pos {
        let sg = song(o);
        let c = find_clip(&sg, r.strip_prefix('#').unwrap_or(r))?.clone();
        if c.lock { bail!("{} is locked (Lock Clip): unlock it first", c.name); }
        let total = c.blob.as_ref().and_then(|h| files.get(h).copied()).unwrap_or(f64::INFINITY);
        let mut span = c.span.clone();
        let (c0, c1) = (c.span.s, c.end_tick);
        let with = |sp: &Span| { let mut cc = c.clone(); cc.span = sp.clone(); cc };
        let ts = |sp: &Span, ticks: f64| { let cc = with(sp); togeda_project::edit::ticks_to_src(&sg, &cc, ticks, cc.span.o) };
        let st = |sp: &Span, frames: f64| { let cc = with(sp); togeda_project::edit::src_to_ticks(&sg, &cc, frames, cc.span.o) };
        if let Some(x) = a.str("start") {
            let tk = tick(&sg, &x)?;
            if tk >= c1 { bail!("--start {x} is at or after {}'s end ({})", c.name, bar(&sg, c1)); }
            let off = ts(&span, tk - c0);
            let o2 = (span.o + off).max(0.0);
            let s2 = if o2 == span.o + off { tk } else { c0 + st(&span, o2 - span.o) };
            span = Span { s: js_round(s2), o: o2, n: span.n - (o2 - span.o), t: span.t.clone() };
        }
        if let Some(x) = a.str("end") {
            let tk = tick(&sg, &x)?;
            if tk <= span.s { bail!("--end {x} is at or before {}'s start", c.name); }
            span.n = (total - span.o).min(ts(&span, tk - span.s)).max(1.0);
        }
        let before = span.o;
        if let Some(x) = a.str("slip") {
            let ms = x.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| crate::util::usage(format!("slip: a number, not \"{x}\"")))?;
            let d = js_round(ms / 1000.0 * RATE);
            span.o = (total - span.n).min(span.o - d).max(0.0);
        }
        drop(sg);
        o.ed.set_span(&c.id, span, true);
        let sg = song(o);
        let nc = sg.clips.iter().find(|x| x.id == c.id).ok_or_else(|| anyhow!("no clip \"{}\"", c.id))?;
        let moved = (before - nc.span.o) / RATE * 1000.0;
        let mut line = format!("{}  {} to {}", nc.name, bar(&sg, nc.span.s), bar(&sg, nc.end_tick));
        if let Some(x) = a.str("slip") {
            let want = x.parse::<f64>().unwrap_or(0.0);
            let stop = if (moved - want).abs() > 0.05 { if nc.span.o == 0.0 { " (the file starts there)" } else { " (the file ends there)" } } else { "" };
            if moved == 0.0 && want != 0.0 { stuck.push(format!("{}: the file {} there: the audio can't slip any further", nc.name, if nc.span.o == 0.0 { "starts" } else { "ends" })); }
            line += &format!(", audio {} by {} ms{stop}", if moved >= 0.0 { "later" } else { "earlier" }, to_fixed(moved.abs(), 1));
        }
        out.push(line);
    }
    if !stuck.is_empty() && stuck.len() == out.len() && !a.has("start") && !a.has("end") { return crate::util::nothing_because(stuck.join("\n")); }
    t(out.join("\n"))
}

// ---------- tempo and sections ----------

fn digits(s: &str) -> bool { !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) }
/// `^\d+(\.\d+)?$`
fn plain_number(s: &str) -> bool { match s.split_once('.') { Some((a, b)) => digits(a) && digits(b), None => digits(s) } }

fn tempo(o: &mut Open, a: &Args) -> Result<Out> {
    // `--clear 11=90`: the point after the flag is a point, not the flag's value.
    let mut fixed = a.clone();
    if let Some(Some(v)) = a.flags.get("clear").cloned() { fixed.flags.insert("clear".into(), None); fixed.pos.insert(0, v); }
    let a = &fixed;
    // A tempo outside 20-999 is refused before anything is written, never clamped (TEMPO-2).
    for x in &a.pos {
        let bpm = if plain_number(x) { Some(x.as_str()) } else { x.trim().split_once('=').map(|(_, r)| r.strip_prefix('~').unwrap_or(r)).filter(|r| plain_number(r)) };
        if let Some(b) = bpm { crate::util::within(b.parse()?, 20.0, 999.0, "tempo", " BPM")?; }
    }
    let list = |o: &Open| -> String {
        let sg = song(o);
        let map = sg.tempo.as_ref().unwrap();
        let mut l = vec![format!("bar 1: {} BPM, {}/{}", num(sg.bpm), sg.sig.0, sg.sig.1)];
        l.extend(map.points.iter().map(|p| format!("{}: {}{} BPM", bar(&sg, p.tick), if p.ramp { "ramps to " } else { "" }, num(p.bpm))));
        l.extend(map.sigs.iter().map(|x| format!("bar {}: {}/{}", num(x.bar), x.n, x.d)));
        l.join("\n")
    };
    if a.pos.len() == 1 && plain_number(&a.pos[0]) && !a.has("clear") {
        // The tempo it has already: no write, its own reason (COM-9: still exit 1, as every write that changes nothing).
        let bpm: f64 = a.pos[0].parse()?;
        if song(o).bpm == bpm { return crate::util::nothing_because(format!("the tempo is already {} BPM: nothing changed", num(bpm))); }
        o.ed.set_tempo(bpm, 0.0);
        return t(format!("{} BPM", num(song(o).bpm)));
    }
    let sigs: Vec<String> = a.str("sig").map(|s| s.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default();
    if a.pos.is_empty() && sigs.is_empty() && !a.has("clear") { o.read_only = true; return t(list(o)); }
    if a.has("clear") {
        let sg = song(o);
        let map = sg.tempo.as_ref().unwrap();
        let (pts, sgs): (Vec<String>, Vec<String>) = (map.points.iter().map(|p| p.id.clone()).collect(), map.sigs.iter().map(|x| x.id.clone()).collect());
        drop(sg);
        if !pts.is_empty() { o.ed.edit_tempo(&[], &pts)?; }
        if !sgs.is_empty() { o.ed.edit_sigs(&[], &sgs); }
    }
    // Signatures first: they move where later bars start.
    let mut put: Vec<(f64, f64, u32)> = vec![];
    for x in &sigs {
        let bad = || crate::util::usage(format!("--sig {x}: <bar>=<n>/<d>, like 25=7/8"));
        let (b, rest) = x.trim().split_once('=').ok_or_else(bad)?;
        let (nn, d) = rest.split_once('/').ok_or_else(bad)?;
        if !digits(b) || !digits(nn) || !["1", "2", "4", "8", "16", "32"].contains(&d) { return Err(bad()); }
        let (b, nn): (f64, f64) = (b.parse()?, nn.parse()?);
        if b < 1.0 { return Err(crate::util::usage(format!("--sig {x}: bars start at 1"))); }
        crate::util::within(nn, 1.0, 32.0, &format!("--sig {x}: beats in a bar"), "")?;
        put.push((b, nn, d.parse()?));
    }
    // A tempo change stays on its bar line when a signature change before it moves the bars (TEMPO-6).
    let on_bars: Vec<(String, f64)> = if put.is_empty() { vec![] } else { let sg = song(o); let m = sg.tempo.as_ref().unwrap(); m.points.iter().map(|p| (p.id.clone(), m.bar_at(p.tick))).collect() };
    for x in put.iter().filter(|x| x.0 == 1.0) { o.ed.set_sig(x.1 as u32, x.2); }
    let later_sigs: Vec<(Option<String>, f64, f64, u32)> = put.iter().filter(|x| x.0 > 1.0).map(|x| (None, x.0, x.1, x.2)).collect();
    if !later_sigs.is_empty() { o.ed.edit_sigs(&later_sigs, &[]); }
    if !on_bars.is_empty() {
        let sg = song(o);
        let m = sg.tempo.as_ref().unwrap();
        let back: Vec<TempoPut> = on_bars.iter().filter_map(|(id, b)| { let p = m.points.iter().find(|p| &p.id == id)?; let tk = js_round(m.tick_of_bar(*b)); (tk != p.tick).then(|| TempoPut { id: Some(id.clone()), tick: Some(tk), ..Default::default() }) }).collect();
        drop(sg);
        if !back.is_empty() { o.ed.edit_tempo(&back, &[])?; }
    }
    let mut steps: Vec<(f64, f64, bool)> = vec![];
    for x in &a.pos {
        if plain_number(x) && a.has("clear") { steps.push((0.0, x.parse()?, false)); continue; } // `--clear 100`: clear, then bar 1's tempo
        let bad = || crate::util::usage(format!("\"{x}\": <bar>=<bpm> for a step, <bar>=~<bpm> for a ramp"));
        let (b, rest) = x.trim().split_once('=').ok_or_else(bad)?;
        let (ramp, bpm) = match rest.strip_prefix('~') { Some(r) => (true, r), None => (false, rest) };
        if b.is_empty() || !b.bytes().all(|c| c.is_ascii_digit() || c == b'.') || !plain_number(bpm) { return Err(bad()); }
        steps.push((tick_of(o, b)?, bpm.parse()?, ramp));
    }
    for x in steps.iter().filter(|x| x.0 == 0.0) { o.ed.set_tempo(x.1, 0.0); }
    let later: Vec<_> = steps.iter().filter(|x| x.0 > 0.0).collect();
    if !later.is_empty() {
        let have = song(o).tempo.as_ref().unwrap().points.clone();
        let put: Vec<TempoPut> = later.iter().map(|x| match have.iter().find(|p| p.tick == x.0) {
            Some(p) => TempoPut { id: Some(p.id.clone()), bpm: Some(x.1), ramp: Some(x.2), ..Default::default() },
            None => TempoPut { tick: Some(x.0), bpm: Some(x.1), ramp: Some(x.2), ..Default::default() },
        }).collect();
        o.ed.edit_tempo(&put, &[])?;
    }
    t(list(o))
}

fn section_span(s: &togeda_project::Song, key: &str) -> Option<(f64, f64)> {
    let sec = s.sections.iter().find(|x| x.key == key)?;
    s.markers.iter().find(|m| m.id == key)?;
    let map = s.tempo.as_ref().unwrap();
    let e = match sec.end { Some(e) => e, None => map.tick_of_bar((map.bar_at(song_end(s).max(sec.start + 1.0)) - 1e-9).ceil()) };
    if e > sec.start { Some((sec.start, e)) } else { None }
}
fn section(o: &mut Open, a: &Args) -> Result<Out> {
    let first = a.pos.first().cloned();
    let list = |o: &Open| -> Vec<togeda_project::types::Section> { song(o).sections.iter().filter(|x| x.key != "all" && x.key != "start").cloned().collect() };
    if first.as_deref() == Some("list") || first.is_none() {
        o.read_only = true;
        let sg = song(o);
        let l: Vec<String> = list(o).iter().enumerate().map(|(i, x)| {
            let m = sg.markers.iter().find(|m| m.id == x.key);
            let note = m.and_then(|m| m.about.as_ref()).map_or(String::new(), |a| format!("  @{a}"));
            let lock = if m.is_some_and(|m| m.no_agent) { "  (locked from Claude)" } else { "" };
            format!("{} {}  bars {}-{}{note}{lock}", i + 1, x.name, bar(&sg, x.start), section_span(&sg, &x.key).map_or("end".to_string(), |(_, e)| bar(&sg, e)))
        }).collect();
        return t(if l.is_empty() { "no sections".to_string() } else { l.join("\n") });
    }
    let first = first.unwrap();
    let op = a.pos.get(1).cloned();
    if !matches!(op.as_deref(), Some("duplicate" | "delete" | "move" | "copy" | "note" | "lock" | "unlock" | "remove" | "rename")) {
        let words: Vec<String> = a.pos[1..].iter().filter(|x| !x.is_empty()).cloned().collect();
        let tk = tick_of(o, &first)?;
        let typed = words.join(" ");
        let (name, note) = togeda_project::edit::split_note(&typed);
        let name = name.unwrap_or_else(|| "Section".to_string());
        let id = o.ed.add_marker(tk, &name);
        if let Some(Some(n)) = note { o.ed.set_marker_about(&id, Some(&n)); }
        return t(format!("section {name} at {first}"));
    }
    let op = op.unwrap();
    let find = |sg: &togeda_project::Song, r: &str| -> Result<togeda_project::types::Section> {
        let all: Vec<&togeda_project::types::Section> = sg.sections.iter().filter(|x| x.key != "all" && x.key != "start").collect();
        let x = if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) { r.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| all.get(n).copied()) } else { all.iter().copied().find(|y| y.name.to_lowercase() == r.to_lowercase()) };
        match x { Some(x) => Ok(x.clone()), None => bail!("no section {r}; there are: {}", if all.is_empty() { "none".to_string() } else { all.iter().enumerate().map(|(i, y)| format!("{} {}", i + 1, y.name)).collect::<Vec<_>>().join(", ") }) }
    };
    let sg = song(o);
    let sec = find(&sg, &first)?;
    if op == "remove" || op == "rename" {
        let mk = sg.markers.iter().find(|m| m.id == sec.key).cloned().unwrap();
        if mk.no_agent { return Err(crate::ops_project::CliError("locked", format!("{} is locked from Claude", mk.name)).into()); }
        if op == "remove" { o.ed.delete_marker(&mk.id); return t(format!("section {} removed (its music stays)", mk.name)); }
        let typed = a.pos[2..].join(" ");
        if typed.trim().is_empty() { return Err(crate::util::usage("rename: give the new name")); }
        o.ed.rename_marker_typed(&mk.id, &typed);
        return t(format!("{} renamed {}", mk.name, typed));
    }
    let Some((ts, te)) = section_span(&sg, &sec.key) else { bail!("{} has no length", sec.name) };
    let mk = sg.markers.iter().find(|m| m.id == sec.key).cloned().unwrap();
    if op == "note" {
        let text = a.pos[2..].join(" ");
        o.ed.set_marker_about(&mk.id, Some(&text));
        let now = song(o).markers.iter().find(|m| m.id == mk.id).and_then(|m| m.about.clone());
        return t(match now { Some(n) => format!("{} @{n}", mk.name), None => format!("{}: no note", mk.name) });
    }
    if op == "lock" { o.ed.set_marker_no_agent(&[mk.id.clone()], true); return t(format!("{} is locked from Claude", mk.name)); }
    if op == "unlock" { return Err(crate::ops_project::CliError("locked", format!("{} is locked by the person: only they unlock it (Lock from Claude in the section's menu)", mk.name)).into()); }
    o.ed.settle_auto_all();
    if op == "duplicate" { o.ed.copy_song_range(ts, te, te, Some(&mk)); }
    else if op == "delete" { o.ed.delete_song_range(Some(&sec.key), ts, te); }
    else {
        let to = a.str("to").unwrap_or_default();
        if to.is_empty() { return Err(crate::util::usage(format!("{op}: say where with --to <section|bar|end>"))); }
        let lst: Vec<&togeda_project::types::Section> = sg.sections.iter().filter(|x| x.key != "all" && x.key != "start").collect();
        let map = sg.tempo.as_ref().unwrap();
        let last_end = lst.iter().map(|y| section_span(&sg, &y.key).map_or(0.0, |x| x.1)).fold(f64::NEG_INFINITY, f64::max);
        let bar_like = { let parts: Vec<&str> = to.split('.').collect(); parts.len() <= 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) };
        let at = if to == "end" { last_end.max(map.tick_of_bar((map.bar_at(song_end(&sg)) - 1e-9).ceil())) }
            else if bar_like && !lst.iter().any(|y| y.name == to) && js_number(&to) > lst.len() as f64 { tick(&sg, &to)? }
            else { match find(&sg, &to) { Ok(x) => x.start, Err(_) => tick(&sg, &to)? } };
        if at > ts && at < te { bail!("--to is inside {}", sec.name); }
        if op == "move" && (at == ts || at == te) { return crate::util::nothing_because(format!("{} is already there: nothing moved", sec.name)); }
        o.ed.copy_song_range(ts, te, at, Some(&mk));
        if op == "move" { let len = te - ts; let s0 = if ts >= at { ts + len } else { ts }; o.ed.delete_song_range(Some(&sec.key), s0, s0 + len); }
    }
    let sg = song(o);
    let lst: Vec<String> = sg.sections.iter().filter(|x| x.key != "all" && x.key != "start").enumerate().map(|(i, x)| format!("{} {}  bar {}", i + 1, x.name, bar(&sg, x.start))).collect();
    t(format!("{} {}\n{}", match op.as_str() { "duplicate" => "duplicated", "delete" => "deleted", "move" => "moved", _ => "copied" }, sec.name, lst.join("\n")))
}

#[cfg(test)]
mod lean_tests {
    fn run(a: &[&str]) -> String { crate::run(a.iter().map(|s| s.to_string()).collect()).unwrap_or_else(|e| panic!("togeda {a:?}: {e}")) }

    #[test]
    fn a_one_shot_in_a_long_silent_wav_comes_in_short_and_where_it_sounds() {
        let dir = std::env::temp_dir().join(format!("togeda-lean-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Song");
        let p = p.to_str().unwrap();
        // 20 s of stereo silence with a 0.1 s click at 5 s, and the same file under another name.
        let rate = 48_000usize;
        let wav = togeda_project::audio::pcm_wav(2, rate as u32, 16, (20 * rate) as u32, &[], |i| if (5 * rate..5 * rate + rate / 10).contains(&(i / 4)) { 0x40 } else { 0 });
        std::fs::write(dir.join("Click.wav"), &wav).unwrap();
        std::fs::write(dir.join("Click copy.wav"), &wav).unwrap();
        run(&["new", p]);
        run(&["import", p, dir.join("Click.wav").to_str().unwrap()]);
        run(&["import", p, dir.join("Click copy.wav").to_str().unwrap()]);
        let kept: Vec<_> = std::fs::read_dir(dir.join("Song/Audio Files")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(kept.len(), 1, "the same sound once: {kept:?}");
        assert!(std::fs::metadata(&kept[0]).unwrap().len() < 200_000, "only the click and its tail");
        let o = crate::project::open(p).unwrap();
        let sg = o.ed.song();
        let map = sg.tempo.as_ref().unwrap();
        for c in &sg.clips {
            let at = map.frame_at(c.span.s) / 48_000.0;
            assert!((at - 4.99).abs() < 0.001, "{} starts at {at} s, where the click sounds", c.name);
        }
        run(&["import", p, dir.join("Click.wav").to_str().unwrap(), "--whole"]);
        assert_eq!(std::fs::read_dir(dir.join("Song/Audio Files")).unwrap().count(), 2, "--whole keeps the file as it is");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
