//! Render with Plug-in (Pro Tools' AudioSuite; web process.ts processClips, ui/ProcessView.tsx): a plug-in rendered
//! onto a clip's audio by the app, so everyone hears it without the plug-in. Each render adds a version (a step) on top
//! of the one playing in the clip's `pv`; the original is always kept. Clips cut or copied from one recording carry the
//! same versions and are rendered together. `plan` says what to render, the app renders it (timeline_process.rs), and
//! `place` puts the new file in as one Undo step.
use project::edit::Editor;
use project::types::Clip;
use std::sync::Arc;
use project::Song;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The frame rate every clip's source frames count in.
pub const RATE: f64 = 48000.0;
/// Audio around the clip rendered too, so it can still be trimmed and faded (Pro Tools' handles).
pub const HANDLE: f64 = 2.0 * RATE;
/// Settings this small stay in the project's step (the bucket the web keeps larger ones in isn't here).
pub const INLINE_STATE: usize = 64 << 10;

/// The plug-in a step was made with.
#[derive(Clone, Debug, PartialEq)]
pub struct Plug { pub id: String, pub name: String, pub vendor: String, pub format: String }

/// What a step renders with: the plug-in, its settings (base64, None: its own defaults) and values.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub plug: Plug, pub state: Option<String>, pub params: BTreeMap<String, f64> }

/// A stretch of a project file the app renders from (frames, channel None: its first two).
#[derive(Clone, Debug, PartialEq)]
pub struct Src { pub hash: String, pub ch: Option<i64>, pub from: f64, pub to: f64 }

/// What to render.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// The clips that play this audio with these versions: they all move onto the new one.
    pub clips: Vec<String>,
    /// The first clip's name and track.
    pub name: String,
    pub track: String,
    /// The original's file, the channel the clip played, and the versions up to the one playing.
    pub ob: String,
    pub ch: Option<i64>,
    pub kept: Vec<Value>,
    pub src: Src,
    /// Where the rendered file starts in the original's frames, and where the playing file started before.
    pub at: f64,
    pub before_at: f64,
    /// The file ends where the original does: the plug-in's reverb or delay rings out (the app cuts it where it falls silent).
    pub tail: bool,
    /// The BWF time stamp of the new file's first frame (seconds).
    pub stamp: f64,
    /// Selected clips that play other audio: this render leaves them out.
    pub left_out: usize,
}

struct Pv { ob: String, ch: Option<i64>, on: usize, steps: Vec<Value> }
fn read_pv(v: &Value) -> Option<Pv> {
    let steps = v.get("steps")?.as_array()?.clone();
    let on = v.get("on")?.as_u64()? as usize;
    let ob = v.get("ob").and_then(Value::as_str)?.to_string();
    (on <= steps.len()).then(|| Pv { ob, ch: v.get("ch").and_then(Value::as_i64), on, steps })
}

fn num(v: &Value, k: &str) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(0.0) }

/// Where the clip's playing file starts in the original's frames (model.ts procAt).
fn proc_at(pv: Option<&Pv>) -> f64 { pv.filter(|p| p.on > 0).map_or(0.0, |p| num(&p.steps[p.on - 1], "at")) }

/// The clips Render with Plug-in works on: the selected clips, else the audio clips the selected time touches.
pub fn picked<'a>(song: &'a Song, ids: &[String], range: Option<(f64, f64, &[String])>) -> Vec<&'a Arc<Clip>> {
    if !ids.is_empty() {
        let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect(); // Select All: thousands
        return song.clips.iter().filter(|c| ids.contains(c.id.as_str()) && c.lane.is_none()).collect();
    }
    let Some((s, e, tracks)) = range else { return vec![] };
    song.clips.iter().filter(|c| c.lane.is_none() && c.notes.is_none() && tracks.contains(&c.span.t) && c.end_tick > s && c.span.s < e).collect()
}

/// Why these clips can't be rendered, or the job (process.ts processProblem and processClips). `frames` is a file's
/// length when known.
pub fn plan(song: &Song, ids: &[String], range: Option<(f64, f64, &[String])>, frames: &dyn Fn(&str) -> Option<f64>) -> Result<Job, String> {
    plan_for(song, ids, range, frames, true)
}

/// The clips that play the same audio with the same versions as `c` (split pieces and copies), `c` first
/// (process.ts `sharing`).
pub fn sharing<'a>(song: &'a Song, c: &Clip) -> Vec<&'a Arc<Clip>> {
    let mut v: Vec<&Arc<Clip>> = song.clips.iter().filter(|x| x.notes.is_none() && x.blob == c.blob && x.ch == c.ch && x.pv == c.pv).collect();
    v.sort_by_key(|x| x.id != c.id);
    v
}

/// How many clips a render of `clip` reaches with All Copies (1: no copies, so no This Clip / All Copies choice).
pub fn copies(song: &Song, clip: &str) -> usize {
    song.clips.iter().find(|c| c.id == clip).map_or(0, |c| sharing(song, c).len())
}

/// As `plan`; `all` false renders only the first clip (This Clip), not the copies that play the same audio.
pub fn plan_for(song: &Song, ids: &[String], range: Option<(f64, f64, &[String])>, frames: &dyn Fn(&str) -> Option<f64>, all: bool) -> Result<Job, String> {
    let sel = picked(song, ids, range);
    let Some(&c) = sel.first() else { return Err("Select a clip to render.".into()) };
    if sel.iter().any(|c| c.notes.is_some()) { return Err("Render with Plug-in works on audio clips.".into()); }
    if sel.iter().any(|c| c.blob.is_none()) { return Err("That clip has no audio yet.".into()); }
    // The clips that play the same audio with the same versions as the first (split pieces and copies).
    let mut group = sharing(song, c);
    if !all { group.truncate(1); }
    let pv = c.pv.as_ref().and_then(read_pv);
    let ob = pv.as_ref().map_or_else(|| c.blob.clone().unwrap_or_default(), |p| p.ob.clone());
    let ch = if pv.is_some() { pv.as_ref().and_then(|p| p.ch) } else { c.ch };
    let end = frames(&ob).unwrap_or(f64::INFINITY);
    let top = pv.as_ref().filter(|p| p.on > 0).map(|p| &p.steps[p.on - 1]);
    let (src, at) = match top {
        Some(t) => (Src { hash: t.get("b").and_then(Value::as_str).unwrap_or("").into(), ch: None, from: 0.0, to: num(t, "n") }, num(t, "at")),
        None => {
            let lo = group.iter().map(|x| x.span.o).fold(f64::INFINITY, f64::min);
            let hi = group.iter().map(|x| x.span.o + x.span.n).fold(0.0, f64::max);
            let (lo, hi) = ((lo - HANDLE).max(0.0), (hi + HANDLE).min(end));
            (Src { hash: ob.clone(), ch, from: lo, to: hi }, lo)
        }
    };
    if src.hash.is_empty() || src.to <= src.from { return Err("There is no audio to render.".into()); }
    let before_at = proc_at(pv.as_ref());
    let stamp = (crate::export::start_seconds(song) + (crate::export::frames_at(song, c.span.s) - (c.span.o + before_at - at)) / RATE).max(0.0);
    let left_out = if all { let g: std::collections::HashSet<&str> = group.iter().map(|g| g.id.as_str()).collect(); sel.iter().filter(|x| !g.contains(x.id.as_str())).count() } else { 0 };
    Ok(Job {
        clips: group.iter().map(|x| x.id.clone()).collect(), name: c.name.clone(), track: c.span.t.clone(), ob, ch,
        kept: pv.map_or(vec![], |p| p.steps[..p.on].to_vec()), tail: at + (src.to - src.from) >= end, src, at, before_at, stamp, left_out,
    })
}

/// The file's name: "Clip Plug-in", at most 60 characters, nothing a Mac or Windows refuses.
pub fn file_name(job: &Job, plug: &Plug) -> String {
    crate::export::safe_name(&format!("{} {}", job.name, plug.name), "Render")
}

/// Why these settings can't go in a step, or None (process.ts keep).
pub fn settings_problem(s: &Settings) -> Option<String> {
    s.state.as_ref().filter(|x| x.len() > INLINE_STATE)
        .map(|_| "The plug-in's settings are too big to save with this step. The clip stays as it was.".into())
}

/// What the app made: its file's hash, frames and BWF stamp is the job's.
#[derive(Clone, Debug)]
pub struct Made { pub hash: String, pub frames: f64 }

/// Writes the new version and moves the clips onto it (inside one Undo step; process.ts apply). Versions after the one
/// that played are dropped (Undo brings them back).
pub fn place(ed: &mut Editor, job: &Job, s: &Settings, made: &Made, by: &str, now_ms: f64) {
    let step = json!({
        "b": made.hash, "at": job.at, "n": made.frames,
        "p": { "id": s.plug.id, "name": s.plug.name, "vendor": s.plug.vendor, "format": s.plug.format },
        "sh": null, "st": s.state, "v": s.params, "by": by, "t": now_ms,
    });
    let mut steps = job.kept.clone();
    steps.push(step);
    let mut pv = json!({ "ob": job.ob, "on": steps.len(), "steps": steps });
    if let Some(ch) = job.ch { pv["ch"] = json!(ch); }
    ed.add_file(&made.hash, &format!("{}.wav", file_name(job, &s.plug)), made.frames, None, true);
    ed.set_file_stamp(&made.hash, job.stamp, false);
    ed.set_clip_audio(&job.clips, &made.hash, job.before_at - job.at, Some(&pv), None);
}

/// The versions a clip has, newest last: the plug-ins' names, as the clip shows them ("Bass (Test Gain)").
pub fn version_label(c: &Clip) -> String {
    let Some(pv) = c.pv.as_ref().and_then(read_pv) else { return String::new() };
    pv.steps[..pv.on].iter().filter_map(|s| s.get("p")?.get("name")?.as_str().map(String::from)).collect::<Vec<_>>().join(", ")
}

/// A clip's versions as the Clip View lists them: "Original" then each render's plug-in name, and the one playing
/// (0 is the original). None for a clip that was never rendered.
pub fn versions(c: &Clip) -> Option<(Vec<String>, usize)> {
    let pv = c.pv.as_ref().and_then(read_pv)?;
    let mut names = vec!["Original".to_string()];
    names.extend(pv.steps.iter().enumerate().map(|(i, s)| {
        let n = s.get("p").and_then(|p| p.get("name")).and_then(Value::as_str).unwrap_or("Render");
        format!("{}. {n}", i + 1)
    }));
    Some((names, pv.on))
}

/// A step's plug-in and settings, as it was rendered (process.ts stepSettings). Err when its settings were kept
/// online by hash (`sh`) rather than in the project: this editor can't render it again.
fn step_settings(v: &Value) -> Result<Settings, String> {
    let p = v.get("p").ok_or("A version lost its plug-in.")?;
    let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let plug = Plug { id: text("id"), name: text("name"), vendor: text("vendor"), format: text("format") };
    let state = v.get("st").and_then(Value::as_str).map(String::from);
    if state.is_none() && v.get("sh").and_then(Value::as_str).is_some() {
        return Err(format!("{}'s settings for a version are kept online, so it can't be rendered again here.", plug.name));
    }
    let params = v.get("v").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_f64()?))).collect()).unwrap_or_default();
    Ok(Settings { plug, state, params })
}

/// Version `k`'s plug-in and the settings it was rendered with (1-based).
pub fn version_settings(c: &Clip, k: usize) -> Result<Settings, String> {
    let pv = c.pv.as_ref().and_then(read_pv).ok_or("This clip has no versions.")?;
    step_settings(pv.steps.get(k.wrapping_sub(1)).ok_or("That version is gone.")?)
}

/// One render of a redo: the settings, and who made the step and when (kept for versions rendered again as they were).
#[derive(Clone, Debug, PartialEq)]
pub struct RedoJob { pub settings: Settings, pub by: String, pub t: f64 }

/// Versions rendered again from version `from` on (process.ts rerender): Edit Settings (version `from` with new
/// settings, the later ones as they were) or Delete Version (`from` taken out, the later ones again without it).
#[derive(Clone, Debug, PartialEq)]
pub struct Redo {
    pub clips: Vec<String>, pub name: String,
    pub ob: String, pub ch: Option<i64>,
    /// The version playing before, and the steps under `from` that stay.
    on: usize, from: usize, drop: bool, kept: Vec<Value>, before_at: f64,
    /// Each render in order: the first renders from `src`, each next one from the file the one before made.
    pub jobs: Vec<RedoJob>,
    pub src: Src,
    pub at: f64,
    /// The original's length (frames): a render reaching it rings out (`tail`).
    pub end: f64,
    pub stamp: f64,
}

/// Plans Edit Settings (`first` Some: version `from`'s new settings) or Delete Version (`first` None) of `clip`'s
/// version `from` (1-based), for every clip that plays this audio.
pub fn redo_plan(song: &Song, clip: &str, from: usize, first: Option<Settings>, by: &str, now_ms: f64, frames: &dyn Fn(&str) -> Option<f64>) -> Result<Redo, String> {
    let c = song.clips.iter().find(|c| c.id == clip).ok_or("Select a clip.")?;
    let pv = c.pv.as_ref().and_then(read_pv).ok_or("This clip has no versions.")?;
    if from < 1 || from > pv.steps.len() { return Err("That version is gone.".into()); }
    let drop = first.is_none();
    let group = sharing(song, c);
    let later = &pv.steps[if drop { from } else { from - 1 }..];
    let mut jobs = vec![];
    if let Some(s) = first { jobs.push(RedoJob { settings: s, by: by.to_string(), t: now_ms }); }
    for st in later.iter().skip(if drop { 0 } else { 1 }) {
        jobs.push(RedoJob { settings: step_settings(st)?, by: st.get("by").and_then(Value::as_str).unwrap_or("").into(), t: num(st, "t") });
    }
    let kept = pv.steps[..from - 1].to_vec();
    let end = frames(&pv.ob).unwrap_or(f64::INFINITY);
    let before_at = proc_at(Some(&pv));
    let (src, at) = match kept.last() {
        Some(prev) => (Src { hash: prev.get("b").and_then(Value::as_str).unwrap_or("").into(), ch: None, from: 0.0, to: num(prev, "n") }, num(prev, "at")),
        None => {
            // Version 1 is cut again to the clips' length now, with handles, from the original.
            let lo = group.iter().map(|x| x.span.o + before_at).fold(f64::INFINITY, f64::min);
            let hi = group.iter().map(|x| x.span.o + before_at + x.span.n).fold(0.0, f64::max);
            let (lo, hi) = ((lo - HANDLE).max(0.0), (hi + HANDLE).min(end));
            (Src { hash: pv.ob.clone(), ch: pv.ch, from: lo, to: hi }, lo)
        }
    };
    if !jobs.is_empty() && (src.hash.is_empty() || src.to <= src.from) { return Err("There is no audio to render.".into()); }
    let stamp = (crate::export::start_seconds(song) + (crate::export::frames_at(song, c.span.s) - (c.span.o + before_at - at)) / RATE).max(0.0);
    Ok(Redo { clips: group.iter().map(|x| x.id.clone()).collect(), name: c.name.clone(), ob: pv.ob.clone(), ch: pv.ch, on: pv.on, from, drop, kept, before_at, jobs, src, at, end, stamp })
}

impl Redo {
    /// What a render of job `i` reads: the first from `src`, the next ones from the file the one before made.
    pub fn src_of(&self, i: usize, made: &[Made]) -> Src {
        match i.checked_sub(1).and_then(|k| made.get(k)) {
            Some(m) => Src { hash: m.hash.clone(), ch: None, from: 0.0, to: m.frames },
            None => self.src.clone(),
        }
    }
    /// The Undo step's name.
    pub fn step_name(&self) -> &'static str { if self.drop { "Delete Version" } else { "Edit Settings" } }
}

/// Puts the versions rendered again in (one Undo step): the same version keeps playing, one lower above a deleted
/// one; with none left the clips play their original again. `made[i]` is job `i`'s file.
pub fn redo_place(ed: &mut Editor, r: &Redo, made: &[Made]) {
    let mut steps = r.kept.clone();
    for (j, m) in r.jobs.iter().zip(made) {
        let s = &j.settings;
        steps.push(json!({
            "b": m.hash, "at": r.at, "n": m.frames,
            "p": { "id": s.plug.id, "name": s.plug.name, "vendor": s.plug.vendor, "format": s.plug.format },
            "sh": null, "st": s.state, "v": s.params, "by": j.by, "t": j.t,
        }));
        let job = Job { clips: vec![], name: r.name.clone(), track: String::new(), ob: r.ob.clone(), ch: r.ch, kept: vec![], src: r.src.clone(), at: r.at, before_at: r.before_at, tail: false, stamp: r.stamp, left_out: 0 };
        ed.add_file(&m.hash, &format!("{}.wav", file_name(&job, &s.plug)), m.frames, None, true);
        ed.set_file_stamp(&m.hash, r.stamp, false);
    }
    if steps.is_empty() {
        ed.set_clip_audio(&r.clips, &r.ob, r.before_at, None, r.ch);
        return;
    }
    let on = (if r.drop && r.on >= r.from { r.on - 1 } else { r.on }).min(steps.len());
    let mut pv = json!({ "ob": r.ob, "on": on, "steps": steps });
    if let Some(ch) = r.ch { pv["ch"] = json!(ch); }
    let next = read_pv(&pv).expect("a version list just made");
    let hash = if on == 0 { r.ob.clone() } else { next.steps[on - 1].get("b").and_then(Value::as_str).unwrap_or("").to_string() };
    ed.set_clip_audio(&r.clips, &hash, r.before_at - proc_at(Some(&next)), Some(&pv), if on == 0 { r.ch } else { None });
}

/// How many versions sit above the one playing (Delete Unused Versions drops them).
pub fn unused(c: &Clip) -> usize { c.pv.as_ref().and_then(read_pv).map_or(0, |p| p.steps.len() - p.on) }

/// Delete Unused Versions (process.ts removeLater): the versions above the one playing go, on every clip that plays
/// this audio (their files stay in the project's audio). The original playing: the clips are plain clips again.
pub fn remove_unused(ed: &mut Editor, song: &Song, clip: &str) -> Result<(), String> {
    let c = song.clips.iter().find(|c| c.id == clip).ok_or("Select a clip.")?;
    let pv = c.pv.as_ref().and_then(read_pv).ok_or("This clip has no versions.")?;
    if pv.on >= pv.steps.len() { return Ok(()); }
    let ids: Vec<String> = sharing(song, c).iter().map(|x| x.id.clone()).collect();
    if pv.on == 0 {
        ed.set_clip_audio(&ids, &pv.ob, 0.0, None, pv.ch);
    } else {
        let mut v = c.pv.clone().unwrap_or(Value::Null);
        v["steps"] = json!(pv.steps[..pv.on].to_vec());
        ed.set_clip_audio(&ids, c.blob.as_deref().unwrap_or(""), 0.0, Some(&v), None);
    }
    Ok(())
}

/// Plays version `on` (0: the original) on every clip that plays this audio (process.ts playVersion). Err when a clip
/// would reach past what that version covers.
pub fn play_version(ed: &mut Editor, song: &Song, clip: &str, on: usize, frames: &dyn Fn(&str) -> Option<f64>) -> Result<(), String> {
    let c = song.clips.iter().find(|c| c.id == clip).ok_or("Select a clip.")?;
    let pv = c.pv.as_ref().and_then(read_pv).ok_or("This clip has no versions.")?;
    if on > pv.steps.len() || on == pv.on { return Ok(()); }
    let group: Vec<&Arc<Clip>> = song.clips.iter().filter(|x| x.notes.is_none() && x.blob == c.blob && x.ch == c.ch && x.pv == c.pv).collect();
    let next = Pv { ob: pv.ob.clone(), ch: pv.ch, on, steps: pv.steps.clone() };
    let shift = proc_at(Some(&pv)) - proc_at(Some(&next));
    let len = if on == 0 { frames(&pv.ob).unwrap_or(f64::INFINITY) } else { num(&pv.steps[on - 1], "n") };
    if let Some(x) = group.iter().find(|c| c.span.o + shift < 0.0 || c.span.o + shift + c.span.n > len) {
        return Err(format!("{} now reaches past what version {on} covers.", x.name));
    }
    let hash = if on == 0 { pv.ob.clone() } else { pv.steps[on - 1].get("b").and_then(Value::as_str).unwrap_or("").to_string() };
    let mut v = c.pv.clone().unwrap_or(Value::Null);
    v["on"] = json!(on);
    let ids: Vec<String> = group.iter().map(|x| x.id.clone()).collect();
    ed.set_clip_audio(&ids, &hash, shift, Some(&v), if on == 0 { pv.ch } else { None });
    Ok(())
}

// ---------- Preview and the plug-in's own window (ProcessView.tsx Preview, Plug-in Window) ----------
// The picked plug-in plays on a track of its own that only this window's engine hears: a copy of the clip being
// rendered, through that one plug-in. Its window opens on that copy, so the settings are tried while it loops, and
// Render reads them back from it. Preview (Pro Tools' AudioSuite Preview) loops the clip, or the time selection inside
// it, with the rest muted; the playhead stays where it was.

/// The preview's track in this window's engine (never in the project).
pub const PREVIEW_TRACK: &str = "preview:process";
/// Its one slot's key.
pub const PREVIEW_KEY: &str = "p";

/// What the open panel plays: the clip and the plug-in with its settings; `on` while Preview plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview { pub clip: String, pub settings: Settings, pub on: bool }

/// The project as this person hears it while the panel is open: the clip's copy on the preview track through the
/// plug-in (muted until Preview plays; then every other track is muted). None when the clip is gone.
pub fn preview_song(song: &Song, p: &Preview) -> Option<Song> {
    let c = song.clips.iter().find(|c| c.id == p.clip)?;
    let t = song.tracks.iter().find(|t| t.id == c.span.t)?;
    let mut out = song.clone();
    let s = &p.settings;
    let slot = project::types::FxSlot { key: PREVIEW_KEY.into(), plugin: s.plug.id.clone(), name: s.plug.name.clone(), vendor: s.plug.vendor.clone(),
        format: s.plug.format.clone(), state: s.state.clone(), params: s.params.clone(), ..Default::default() };
    let track = project::types::Track {
        id: PREVIEW_TRACK.into(), kind: t.kind.clone(), name: format!("{} (Preview)", t.name), color: t.color, volume_db: t.volume_db, pan: t.pan,
        mute: !p.on, fx: vec![slot], timebase: t.timebase.clone(), midi: t.midi, ..Default::default()
    };
    let mut copy = (**c).clone();
    copy.id = format!("{PREVIEW_TRACK}:{}", c.id);
    copy.span.t = PREVIEW_TRACK.into();
    copy.lane = None;
    copy.mute = false;
    if p.on { for x in out.tracks.iter_mut() { x.mute = true; } }
    out.tracks.push(track);
    out.clips.push(Arc::new(copy));
    Some(out)
}

/// The part of the clip Preview loops (ticks): a time selection inside it on its track, else the whole clip.
pub fn preview_part(song: &Song, clip: &str, range: Option<(f64, f64, &[String])>) -> Option<(f64, f64)> {
    let c = song.clips.iter().find(|c| c.id == clip)?;
    let (s, e) = (c.span.s, c.end_tick.max(c.span.s));
    if let Some((a, b, tracks)) = range && tracks.iter().any(|t| *t == c.span.t) {
        let (a, b) = (a.max(s), b.min(e));
        let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let frames = |t: f64| song.tempo.as_ref().map_or(t / project::PPQ * 60.0 / song.bpm.max(1.0) * rate, |m| m.frame_at(t));
        if b > a && frames(b) - frames(a) >= rate * 0.05 { return Some((a, b)); }
    }
    Some((s, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> (tempfile::TempDir, crate::edit::EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let doc = crate::edit::EditDoc::open(&file, "t").unwrap();
        (dir, doc)
    }
    fn plug() -> Settings {
        Settings { plug: Plug { id: "AU:aufx:gain:appl".into(), name: "Test Gain".into(), vendor: "Apple".into(), format: "AU".into() }, state: None, params: BTreeMap::new() }
    }
    fn first_audio(song: &Song) -> Arc<Clip> { song.clips.iter().find(|c| c.notes.is_none() && c.blob.is_some() && c.lane.is_none()).unwrap().clone() }

    #[test]
    fn nothing_selected_or_no_audio_says_so() {
        let (_d, doc) = doc();
        let song = doc.song();
        assert_eq!(plan(&song, &[], None, &|_| None).unwrap_err(), "Select a clip to render.");
        let c = first_audio(&song);
        let j = plan(&song, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap();
        assert!(j.clips.contains(&c.id));
        assert!(j.src.from >= 0.0 && j.src.to <= 1.0e7 && j.src.to > j.src.from);
        assert_eq!(j.at, j.src.from, "the file starts where the handle starts");
        assert!(plan(&song, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap().kept.is_empty());
    }

    #[test]
    fn a_render_adds_a_version_and_the_clips_move_onto_it() {
        let (_d, mut doc) = doc();
        let song = doc.song();
        let c = first_audio(&song);
        let job = plan(&song, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap();
        let made = Made { hash: "ab".repeat(32), frames: job.src.to - job.src.from };
        doc.ed.tx("Render with Plug-in", |e| place(e, &job, &plug(), &made, "Viewer", 1.0));
        let after = doc.ed.song();
        let n = after.clips.iter().find(|x| x.id == c.id).unwrap();
        assert_eq!(n.blob.as_deref(), Some("ab".repeat(32).as_str()));
        assert_eq!(n.span.o, c.span.o - job.at, "its offset counts from the new file's start");
        assert_eq!(version_label(n), "Test Gain");
        // A second render goes on top of the first, from the first's file.
        let job2 = plan(&after, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap();
        assert_eq!(job2.src.hash, "ab".repeat(32));
        assert_eq!((job2.src.from, job2.at), (0.0, job.at));
        assert_eq!(job2.kept.len(), 1);
        let made2 = Made { hash: "cd".repeat(32), frames: made.frames };
        doc.ed.tx("Render with Plug-in", |e| place(e, &job2, &plug(), &made2, "Viewer", 2.0));
        let n = doc.ed.song().clips.iter().find(|x| x.id == c.id).unwrap().clone();
        assert_eq!(n.span.o, c.span.o - job.at, "same start: no shift");
        assert_eq!(version_label(&n), "Test Gain, Test Gain");
        // The Versions list: Original, 1, 2; picking one plays it and the offset follows its file.
        let (names, on) = versions(&n).unwrap();
        assert_eq!((names.len(), on), (3, 2));
        let song = doc.ed.song();
        doc.ed.tx("Play Version", |e| play_version(e, &song, &c.id, 0, &|_| Some(1.0e7)).unwrap());
        let o = doc.ed.song().clips.iter().find(|x| x.id == c.id).unwrap().clone();
        assert_eq!((o.blob.clone(), o.span.o), (c.blob.clone(), c.span.o), "the original plays at its own offset");
        assert_eq!(versions(&o).unwrap().1, 0);
        let song = doc.ed.song();
        doc.ed.tx("Play Version", |e| play_version(e, &song, &c.id, 1, &|_| Some(1.0e7)).unwrap());
        let n = doc.ed.song().clips.iter().find(|x| x.id == c.id).unwrap().clone();
        assert_eq!((n.blob.as_deref(), versions(&n).unwrap().1), (Some("ab".repeat(32).as_str()), 1));
        assert!(versions(&c).is_none());
    }

    #[test]
    fn midi_and_big_settings_are_refused() {
        let (_d, doc) = doc();
        let song = doc.song();
        if let Some(m) = song.clips.iter().find(|c| c.notes.is_some()) {
            assert!(plan(&song, &[m.id.clone()], None, &|_| None).unwrap_err().contains("audio clips"));
        }
        let mut s = plug();
        assert!(settings_problem(&s).is_none());
        s.state = Some("x".repeat(INLINE_STATE + 1));
        assert!(settings_problem(&s).is_some());
    }
    fn two_renders(doc: &mut crate::edit::EditDoc, c: &Clip) -> (Job, Made, Made) {
        let song = doc.song();
        let job = plan(&song, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap();
        let a = Made { hash: "ab".repeat(32), frames: job.src.to - job.src.from };
        doc.ed.tx("Render with Plug-in", |e| place(e, &job, &plug(), &a, "Viewer", 1.0));
        let song = doc.ed.song();
        let job2 = plan(&song, &[c.id.clone()], None, &|_| Some(1.0e7)).unwrap();
        let b = Made { hash: "cd".repeat(32), frames: a.frames };
        let mut p2 = plug();
        p2.plug.name = "Test Delay".into();
        doc.ed.tx("Render with Plug-in", |e| place(e, &job2, &p2, &b, "Viewer", 2.0));
        (job, a, b)
    }
    fn clip_now(doc: &crate::edit::EditDoc, id: &str) -> Arc<Clip> { doc.ed.song().clips.iter().find(|x| x.id == id).unwrap().clone() }

    #[test]
    fn delete_version_renders_the_later_ones_again_and_unused_ones_go() {
        let (_d, mut doc) = doc();
        let c = first_audio(&doc.song());
        let (job, a, _b) = two_renders(&mut doc, &c);
        // Delete version 1: version 2 (Test Delay) renders again from the original, and plays as version 1.
        let song = doc.ed.song();
        let r = redo_plan(&song, &c.id, 1, None, "Viewer", 3.0, &|_| Some(1.0e7)).unwrap();
        assert_eq!(r.jobs.len(), 1);
        assert_eq!((r.jobs[0].settings.plug.name.as_str(), r.jobs[0].by.as_str()), ("Test Delay", "Viewer"));
        assert_eq!((r.src.hash.as_str(), r.src.from, r.at), (c.blob.as_deref().unwrap(), job.src.from, job.at));
        let m = Made { hash: "ef".repeat(32), frames: a.frames };
        doc.ed.tx(r.step_name(), |e| redo_place(e, &r, std::slice::from_ref(&m)));
        let n = clip_now(&doc, &c.id);
        assert_eq!((version_label(&n), versions(&n).unwrap().1), ("Test Delay".to_string(), 1));
        assert_eq!((n.blob.as_deref(), n.span.o), (Some("ef".repeat(32).as_str()), c.span.o - job.at));
        // Delete the last one: nothing to render, the clip plays its original again.
        let song = doc.ed.song();
        let r = redo_plan(&song, &c.id, 1, None, "Viewer", 4.0, &|_| None).unwrap();
        assert!(r.jobs.is_empty());
        doc.ed.tx(r.step_name(), |e| redo_place(e, &r, &[]));
        let n = clip_now(&doc, &c.id);
        assert_eq!((n.blob.clone(), n.span.o, n.pv.is_none()), (c.blob.clone(), c.span.o, true));
    }

    #[test]
    fn edit_settings_renders_that_version_and_the_ones_after_it() {
        let (_d, mut doc) = doc();
        let c = first_audio(&doc.song());
        let (_job, a, b) = two_renders(&mut doc, &c);
        let song = doc.ed.song();
        let mut s = plug();
        s.params.insert("gain".into(), 0.25);
        let r = redo_plan(&song, &c.id, 1, Some(s), "Anna", 5.0, &|_| Some(1.0e7)).unwrap();
        assert_eq!(r.jobs.iter().map(|j| (j.settings.plug.name.as_str(), j.by.as_str())).collect::<Vec<_>>(), [("Test Gain", "Anna"), ("Test Delay", "Viewer")]);
        let made = [Made { hash: "11".repeat(32), frames: a.frames }, Made { hash: "22".repeat(32), frames: b.frames }];
        assert_eq!(r.src_of(1, &made).hash, "11".repeat(32), "each version renders from the one before");
        doc.ed.tx(r.step_name(), |e| redo_place(e, &r, &made));
        let n = clip_now(&doc, &c.id);
        assert_eq!((n.blob.as_deref(), versions(&n).unwrap().1), (Some("22".repeat(32).as_str()), 2));
        // Delete Unused: play version 1, then version 2 goes.
        let song = doc.ed.song();
        doc.ed.tx("Play Version", |e| play_version(e, &song, &c.id, 1, &|_| Some(1.0e7)).unwrap());
        assert_eq!(unused(&clip_now(&doc, &c.id)), 1);
        let song = doc.ed.song();
        doc.ed.tx("Delete Unused Versions", |e| remove_unused(e, &song, &c.id).unwrap());
        let n = clip_now(&doc, &c.id);
        assert_eq!((versions(&n).unwrap().0.len(), unused(&n), n.blob.as_deref()), (2, 0, Some("11".repeat(32).as_str())));
    }

    /// Seconds of CPU this thread has used: waiting for a core doesn't count.
    fn cpu_now() -> f64 {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
        t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
    }

    #[test]
    fn many_copies_picked_plan_in_one_pass() {
        // The Clip View asks for the plan on every redraw: thousands of copies picked froze the editor (monkey 2026-12-04).
        // Four times the copies may take about four times as long, not sixteen. Timed in this thread's CPU time: on a
        // runner with five copies busy, wall time put 20,000 copies at 100-250 times 2,000 though the plan is linear.
        let (_d, doc) = doc();
        let time = |n: usize| {
            let mut song = (*doc.song()).clone();
            let c = first_audio(&song);
            for i in 0..n { let mut x = (*c).clone(); x.id = format!("copy{i}"); song.clips.push(Arc::new(x)); }
            let ids: Vec<String> = song.clips.iter().filter(|x| x.blob == c.blob).map(|x| x.id.clone()).collect();
            // Best of three: a busy CI Mac (five runner copies) can stall any single run.
            (0..3).map(|_| {
                let t = cpu_now();
                let j = plan_for(&song, &ids, None, &|_| Some(1.0e7), true).unwrap();
                assert!(j.clips.len() > n);
                cpu_now() - t
            }).fold(f64::INFINITY, f64::min)
        };
        // A stall on a loaded runner can hit every run of one size; a quadratic plan is slow on every try, so measure
        // the pair again before failing.
        let mut seen = vec![];
        for _ in 0..5 {
            let (small, big) = (time(10_000), time(40_000));
            if big < small * 8.0 + 0.02 { return; }
            seen.push(format!("{small:.4} s / {big:.4} s"));
        }
        panic!("10,000 copies / 40,000 copies took {}", seen.join(", "));
    }

    #[test]
    fn this_clip_renders_one_copy_all_copies_every_one() {
        let (_d, mut doc) = doc();
        let c = first_audio(&doc.song());
        let id = c.id.clone();
        doc.ed.tx("Duplicate", |e| { e.duplicate(std::slice::from_ref(&id)); });
        let song = doc.ed.song();
        assert!(copies(&song, &c.id) >= 2, "the duplicate plays the same audio");
        assert_eq!(plan_for(&song, &[c.id.clone()], None, &|_| Some(1.0e7), false).unwrap().clips, vec![c.id.clone()]);
        assert!(plan_for(&song, &[c.id.clone()], None, &|_| Some(1.0e7), true).unwrap().clips.len() >= 2);
    }


    #[test]
    fn preview_plays_a_copy_through_the_plugin_heard_here_only() {
        let (_d, doc) = doc();
        let song = doc.song();
        let c = first_audio(&song);
        let mut p = Preview { clip: c.id.clone(), settings: plug(), on: false };
        let heard = preview_song(&song, &p).unwrap();
        let t = heard.tracks.iter().find(|t| t.id == PREVIEW_TRACK).unwrap();
        assert!(t.mute, "muted until Preview plays: its window can open meanwhile");
        assert_eq!((t.fx.len(), t.fx[0].key.as_str(), t.fx[0].plugin.as_str()), (1, PREVIEW_KEY, "AU:aufx:gain:appl"));
        let copy = heard.clips.iter().find(|x| x.span.t == PREVIEW_TRACK).unwrap();
        assert_eq!((copy.span.s, copy.span.o, copy.blob.clone()), (c.span.s, c.span.o, c.blob.clone()));
        assert_eq!(heard.clips.len(), song.clips.len() + 1);
        assert!(song.tracks.iter().all(|t| t.id != PREVIEW_TRACK), "the project itself is untouched");
        p.on = true;
        let heard = preview_song(&song, &p).unwrap();
        assert!(heard.tracks.iter().all(|t| t.mute == (t.id != PREVIEW_TRACK)), "Preview: only the copy plays");
        p.clip = "gone".into();
        assert!(preview_song(&song, &p).is_none());
    }

    #[test]
    fn preview_loops_the_selection_inside_the_clip() {
        let (_d, doc) = doc();
        let song = doc.song();
        let c = first_audio(&song);
        let whole = preview_part(&song, &c.id, None).unwrap();
        assert_eq!(whole, (c.span.s, c.end_tick));
        let tracks = vec![c.span.t.clone()];
        let mid = (c.span.s + c.end_tick) / 2.0;
        assert_eq!(preview_part(&song, &c.id, Some((mid, c.end_tick + 1e6, &tracks))).unwrap(), (mid, c.end_tick));
        // On another track, or too short: the whole clip.
        assert_eq!(preview_part(&song, &c.id, Some((mid, c.end_tick, &["x".to_string()]))).unwrap(), whole);
        assert_eq!(preview_part(&song, &c.id, Some((mid, mid + 1.0, &tracks))).unwrap(), whole);
    }
}
