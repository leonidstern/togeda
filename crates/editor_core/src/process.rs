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
    if !ids.is_empty() { return song.clips.iter().filter(|c| ids.contains(&c.id) && c.lane.is_none()).collect(); }
    let Some((s, e, tracks)) = range else { return vec![] };
    song.clips.iter().filter(|c| c.lane.is_none() && c.notes.is_none() && tracks.contains(&c.span.t) && c.end_tick > s && c.span.s < e).collect()
}

/// Why these clips can't be rendered, or the job (process.ts processProblem and processClips). `frames` is a file's
/// length when known.
pub fn plan(song: &Song, ids: &[String], range: Option<(f64, f64, &[String])>, frames: &dyn Fn(&str) -> Option<f64>) -> Result<Job, String> {
    let sel = picked(song, ids, range);
    let Some(&c) = sel.first() else { return Err("Select a clip to render.".into()) };
    if sel.iter().any(|c| c.notes.is_some()) { return Err("Render with Plug-in works on audio clips.".into()); }
    if sel.iter().any(|c| c.blob.is_none()) { return Err("That clip has no audio yet.".into()); }
    // The clips that play the same audio with the same versions as the first (split pieces and copies).
    let group: Vec<&Arc<Clip>> = song.clips.iter().filter(|x| x.notes.is_none() && x.blob == c.blob && x.ch == c.ch && x.pv == c.pv).collect();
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
    let left_out = sel.iter().filter(|x| !group.iter().any(|g| g.id == x.id)).count();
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
}
