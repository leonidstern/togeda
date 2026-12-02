//! The project as an AAF sequence for `write.rs` (Export > AAF; web aaf/sequence.ts): each audio track's clips as they
//! play (takes as their comp), a warped clip as its render at the project tempo (so the other app hears what plays
//! here), fades and crossfades, clip gain and gain lines, muted clips, volume and pan with their automation, markers,
//! and the picture's timecode at the start. Plug-ins, sends, routing and Main stay here: AAF has no place for them.
//!
//! The audio comes in as `Media` (the samples of each file the clips play, and of each warp render), read before: the
//! app decodes and renders them (`needs_files`, `needs_warps`), this module only decides what plays where.
use super::write::{AafOut, AafOutClip, AafOutSource, AafOutTrack, Part, TcOut};
use project::edit::{is_warped, js_round, length_ticks, src_to_ticks, ticks_to_src, Editor};
use project::tempo::TempoMap;
use project::types::{AutoPt, Clip, Song, Track};
use project::gain_line_db;
use snapshot::input::{ClipIn, Span as SpanIn};
use snapshot::warp::{warp_tempo, Job, WarpIn};
use std::collections::HashMap;
use std::sync::Arc;

/// Points per volume ramp, so the fader-law curve survives (as the DAWproject export).
const VOL_STEPS: i32 = 8;

/// The samples of the files and renders the sequence plays, by file hash (a warp render by its job key): planar float,
/// a `Vec` per channel, at the project's rate.
#[derive(Default)]
pub struct Media { pub pcm: HashMap<String, Arc<Vec<Vec<f32>>>> }

/// What the sequence is: the file's content, what to tell the person, and what could not go in.
pub struct Sequence { pub out: AafOut, pub report: Vec<String>, pub missing: Vec<String>, pub bytes: usize }

fn jr(x: f64) -> i64 { js_round(x) as i64 }

/// A clip's fades: in and out in source frames, and whether each is equal power.
fn fades_of(c: &Clip) -> Option<(f64, f64, bool, bool)> {
    let a = c.fades.as_ref()?.as_array()?;
    let n = |i: usize| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let eqp = |i: usize| a.get(i).and_then(|v| v.as_str()) == Some("eqp");
    Some((n(0), n(1), eqp(2), eqp(3)))
}

/// A clip as the warp job reads it.
fn clip_in(c: &Clip) -> ClipIn {
    ClipIn {
        id: c.id.clone(), span: SpanIn { t: c.span.t.clone(), s: c.span.s, o: c.span.o, n: c.span.n }, lane: c.lane.clone(), mute: c.mute, midi: false,
        warp: c.warp.as_ref().map(|w| WarpIn { on: w.on, mode: w.mode.clone(), transpose: w.transpose, formants: w.formants }),
        wb: c.wb, wm: c.wm.iter().map(|m| (m.f, m.b)).collect(), frame: None, blob: c.blob.clone(), ch: None, gain_db: 0.0, fades: None, ct: c.ct,
        gp: vec![], xf: None, xs: None, length_ticks: None, notes: vec![], cc: vec![], cc_lanes: None, ml: None,
    }
}
/// The render a warped clip wants at the project's tempo, or None when it plays its source as it is.
pub fn warp_job(song: &Song, map: &TempoMap, c: &Clip, src_frames: f64) -> Option<Job> {
    if !is_warped(c) { return None; }
    let ci = clip_in(c);
    let tempo = warp_tempo(map, &ci, song.rate, src_frames);
    Job::of(&ci, map, tempo, song.rate)
}

/// Every arrangement clip that plays audio: the track's own clips, then the parts of its take lanes the comp plays.
fn played(song: &Song) -> Vec<(&Track, &Clip, f64, f64, bool)> {
    let mut out = vec![];
    for t in &song.tracks {
        for c in song.clips.iter().filter(|c| c.lane.is_none() && c.span.t == t.id && !c.midi && c.blob.is_some()) {
            out.push((t, &**c, c.span.s, c.span.s + length_ticks(song, c), true));
        }
        for (c, s, e) in Editor::comp_pieces(song, t, None) { if !c.midi && c.blob.is_some() { out.push((t, c, s, e, false)); } }
    }
    out
}

/// The files the sequence plays, by hash.
pub fn needs_files(song: &Song) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for (_, c, ..) in played(song) { let b = c.blob.clone().unwrap(); if !v.contains(&b) { v.push(b); } }
    v
}

/// A warp render to make: the job's key, the file it renders, its map (render frame, source frame pairs, flat) and how
/// playback renders it (mode: 0 Complex, 1 Re-Pitch, 2 Beats; transpose; formants), so the AAF sounds as it plays.
#[derive(Clone, Debug)]
pub struct WarpNeed { pub key: String, pub blob: String, pub name: String, pub map: Vec<f64>, pub mode: u8, pub transpose: f64, pub formants: bool }
/// The warp renders the sequence plays; `frames_of`: a file's frames at the project's rate.
pub fn needs_warps(song: &Song, frames_of: &dyn Fn(&str) -> Option<f64>) -> Vec<WarpNeed> {
    let Some(map) = song.tempo.as_ref() else { return vec![] };
    let mut v: Vec<WarpNeed> = vec![];
    for (_, c, ..) in played(song) {
        let Some(blob) = &c.blob else { continue };
        let Some(frames) = frames_of(blob).filter(|f| *f > 0.0) else { continue };
        let Some(j) = warp_job(song, map, c, frames) else { continue };
        if v.iter().any(|w| w.key == j.key) { continue; }
        let name = song.files.iter().find(|f| &f.hash == blob).map_or_else(|| c.name.clone(), |f| f.name.clone());
        let sp = j.spec(map, song.rate, frames);
        v.push(WarpNeed { key: sp.key, blob: blob.clone(), name, map: sp.map, mode: sp.mode, transpose: sp.transpose, formants: sp.formants });
    }
    v
}

/// The value of a lane at a tick (model.ts autoValueAt): dB lanes blend along the fader's own curve.
fn auto_value_at(pts: &[AutoPt], target: &str, tick: f64) -> f64 {
    fn db_to_pos(db: f64) -> f64 { if db <= -60.0 { 0.0 } else if db >= 0.0 { 0.8 + (db.min(6.0) / 6.0) * 0.2 } else { 0.8 * (1.0 + db / 60.0) } }
    fn pos_to_db(p: f64) -> f64 { if p <= 0.001 { -60.0 } else if p >= 0.8 { ((p - 0.8) / 0.2) * 6.0 } else { (p / 0.8 - 1.0) * 60.0 } }
    if pts.is_empty() { return 0.0; }
    let lo = pts.partition_point(|p| p.tick <= tick);
    if lo == 0 { return pts[0].v; }
    if lo == pts.len() { return pts[lo - 1].v; }
    let (a, b) = (&pts[lo - 1], &pts[lo]);
    let u = (tick - a.tick) / (b.tick - a.tick);
    if target != "vol" { return a.v + (b.v - a.v) * u; }
    let (pa, pb) = (db_to_pos(a.v), db_to_pos(b.v));
    pos_to_db(pa + (pb - pa) * u)
}

/// Where clips meet with a crossfade (`Clip.xf`), in ticks from its start to its end, as the engine plays it (model.ts
/// crossfades): each part reaches only as far as the audio does. `after(c)`: source frames of audio after c's end.
/// `lin`: a cut in one recording, crossfaded with equal gain (the same sound on both sides would add up louder with
/// equal power).
pub struct Xf { pub b: String, pub s: f64, pub e: f64, pub lin: bool }
pub fn crossfades(song: &Song, after: &dyn Fn(&Clip) -> f64) -> Vec<Xf> {
    let mut ends: HashMap<(&str, i64), &Clip> = HashMap::new();
    for c in song.clips.iter().filter(|c| c.lane.is_none()) { ends.insert((c.span.t.as_str(), jr(c.end_tick)), c); }
    let mut out = vec![];
    for b in song.clips.iter().filter(|c| c.lane.is_none()) {
        let (Some(bxf), Some((fin, ..))) = (b.xf, fades_of(b)) else { continue };
        let at = jr(b.span.s);
        let a = [0, -1, 1].iter().find_map(|d| ends.get(&(b.span.t.as_str(), at + d)).copied());
        let Some(a) = a else { continue };
        if a.id == b.id { continue; }
        let xf = bxf.min(b.span.o);
        let af = after(a);
        let pre = src_to_ticks(song, b, xf, b.span.o - xf).min(length_ticks(song, a));
        let post = src_to_ticks(song, b, fin, b.span.o).min(length_ticks(song, b))
            .min(if af.is_finite() { src_to_ticks(song, a, af.max(0.0), a.span.o + a.span.n) } else { f64::INFINITY });
        let lin = match &b.xs { Some(x) => x == "lin", None => a.blob == b.blob && a.ch == b.ch && (a.span.o + a.span.n - b.span.o).abs() <= 2.0 && !is_warped(a) && !is_warped(b) };
        if pre + post > 0.0 { out.push(Xf { b: b.id.clone(), s: b.span.s - pre, e: b.span.s + post, lin }); }
    }
    out
}

/// A WAV of one channel as 24-bit mono (web dawproject wavFile).
pub fn mono_wav_24(ch: &[f32], rate: u32) -> Vec<u8> {
    let size = ch.len() * 3;
    let mut out = super::pcm::wav_header(size, 1, rate, 24, false);
    out.reserve(size + 1);
    for &x in ch {
        let s = (js_round(x as f64 * 8388608.0)).clamp(-8388608.0, 8388607.0) as i32;
        out.extend_from_slice(&s.to_le_bytes()[..3]);
    }
    if size % 2 == 1 {
        // The data chunk's pad byte counts in the RIFF size.
        out.push(0);
        let riff = ((36 + size + 1) as u64).min(u32::MAX as u64) as u32;
        out[4..8].copy_from_slice(&riff.to_le_bytes());
    }
    out
}

pub fn sequence(song: &Song, media: &Media, title: &str) -> Sequence {
    let rate = song.rate;
    let mut report: Vec<String> = vec![];
    let mut missing: Vec<String> = vec![];
    let fallback = TempoMap::new(song.bpm, &[], rate, song.sig, &[]);
    let map: &TempoMap = song.tempo.as_ref().unwrap_or(&fallback);
    let frames = |tick: f64| jr(map.frame_at(tick));
    let name_of = |hash: &str| song.files.iter().find(|f| f.hash == hash).map(|f| f.name.clone());

    // Where the sequence starts: on a whole frame of the picture's timecode at or before the project's start; without
    // a picture, at the project's start timecode.
    let mut tc = TcOut { start: 0, fps: 25.0, df: false };
    let mut start = 0i64;
    let pic = &song.picture;
    let tuple = |v: &Option<serde_json::Value>| v.as_ref().and_then(|v| v.as_array()).cloned();
    let start_tc = tuple(&pic.start_tc).or_else(|| song.meta_extra.get("startTc").and_then(|v| v.as_array()).cloned());
    if pic.video.is_some() {
        let r = tuple(&pic.rate);
        let fps = r.as_ref().and_then(|a| a.first()).and_then(|v| v.as_f64()).unwrap_or(25.0);
        let df = r.as_ref().and_then(|a| a.get(1)).and_then(|v| v.as_bool()).unwrap_or(false);
        let ptc = start_tc.as_ref().and_then(|a| a.first()).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let f0 = ((0.0 - pic.at) * fps + 1e-3).floor().max(-ptc);
        tc = TcOut { start: (ptc + f0) as i64, fps, df };
        start = jr((pic.at + f0 / fps) * rate);
    } else if let Some(a) = &start_tc {
        let g = |i: usize| a.get(i);
        tc = TcOut { start: g(0).and_then(|v| v.as_f64()).unwrap_or(0.0) as i64, fps: g(1).and_then(|v| v.as_f64()).unwrap_or(25.0).clamp(10.0, 120.0), df: g(2).and_then(|v| v.as_bool()).unwrap_or(false) };
    }

    // ---------- Sources: one per file, with a mono WAV per channel ----------
    let mut sources: Vec<AafOutSource> = vec![];
    let mut bytes = 0usize;
    // The number of channels of the file (the source is made on first use, with its first `need` channels in it: the
    // first two for a clip that plays them all, up to the one a clip picks).
    let mut source = |key: &str, name: &str, need: usize| -> Option<usize> {
        let pcm = media.pcm.get(key).filter(|p| p.first().is_some_and(|c| !c.is_empty()))?;
        let want = need.clamp(1, pcm.len());
        let at = match sources.iter().position(|s| s.key == key) {
            Some(i) => i,
            None => { sources.push(AafOutSource { key: key.to_string(), name: name.to_string(), frames: pcm[0].len() as i64, channels: vec![] }); sources.len() - 1 }
        };
        let s = &mut sources[at];
        while s.channels.len() < want { let w = mono_wav_24(&pcm[s.channels.len()], rate as u32); bytes += w.len(); s.channels.push(w); }
        Some(pcm.len())
    };

    // ---------- Clips ----------
    let after = |c: &Clip| -> f64 {
        match c.blob.as_ref().and_then(|b| media.pcm.get(b)).and_then(|p| p.first()) { Some(ch) => ch.len() as f64 - (c.span.o + c.span.n), None => f64::INFINITY }
    };
    let x_in: HashMap<String, Xf> = crossfades(song, &after).into_iter().map(|x| (x.b.clone(), x)).collect();
    let mut warped_count = 0;

    // What clip `c` plays from tick s to e on its track. `whole`: the clip itself (its fades and crossfade apply), not a piece of a take.
    let mut piece = |t: &Track, c: &Clip, s: f64, e: f64, whole: bool| -> Option<AafOutClip> {
        let blob = c.blob.as_ref()?;
        let skip = ticks_to_src(song, c, s - c.span.s, c.span.o);
        let from = c.span.o + skip;
        let length = frames(e) - frames(s);
        if length <= 0 { return None; }
        let cname = if !c.name.is_empty() { c.name.clone() } else { name_of(blob).unwrap_or_else(|| "Clip".into()) };
        // A warped clip plays its render at the project tempo; the render's frames are timeline frames.
        let mut key = blob.clone();
        let mut src_name = strip_ext(&name_of(blob).unwrap_or_else(|| cname.clone()));
        let mut job: Option<Job> = None;
        if is_warped(c) {
            let src_frames = media.pcm.get(blob).and_then(|p| p.first()).map_or(c.span.o + c.span.n, |c| c.len() as f64);
            if let Some(j) = warp_job(song, map, c, src_frames) {
                if !media.pcm.contains_key(&j.key) { missing.push(format!("{cname} on {} (its warp is still being made)", t.name)); return None; }
                key = j.key.clone();
                src_name = format!("{src_name} warped");
                warped_count += 1;
                job = Some(j);
            }
        }
        let at = |f: f64| match &job { Some(j) => j.at(map, rate, f), None => f };
        let need = match c.ch { Some(ch) if ch >= 0 => ch as usize + 1, _ => 2 };
        let Some(nch) = source(&key, &src_name, need) else { missing.push(format!("{cname} on {}", t.name)); return None };
        let offset = jr(at(from));
        let to_clip = |f: f64| jr(at(f)) - offset; // a source frame as samples from the clip's start
        let parts: Vec<Part> = match c.ch {
            Some(ch) if ch >= 0 => vec![Part { source: key.clone(), ch: (ch as usize).min(nch - 1), offset }],
            _ => (0..nch.min(2)).map(|ch| Part { source: key.clone(), ch, offset }).collect(),
        };
        let fades = if whole { fades_of(c) } else { None };
        let fin = fades.map_or(0, |f| length.min(to_clip(c.span.o + f.0)));
        let fout = fades.map_or(0, |f| length.min(jr(at(c.span.o + c.span.n)) - jr(at(c.span.o + c.span.n - f.1))));
        // The gain line from the clip's first sample to its last, with the points between.
        let rel = |f: f64| gain_line_db(c.gain_db, &c.gp, f) - c.gain_db;
        let end = from + ticks_to_src(song, c, e - s, from);
        let line: Vec<(i64, f64)> = if c.gp.is_empty() { vec![] } else {
            let mut v = vec![(0, rel(from))];
            v.extend(c.gp.iter().map(|&(f, _)| (to_clip(f), rel(f))).filter(|&(f, _)| f > 0 && f < length));
            v.push((length, rel(end)));
            v
        };
        let mut clip = AafOutClip {
            name: cname, start: frames(s) - start, length, parts, gain_db: c.gain_db, gain: line,
            fade_in: fin, fade_out: fout, fade_in_lin: !fades.is_some_and(|f| f.2), fade_out_lin: !fades.is_some_and(|f| f.3),
            xf: None, xf_lin: false, mute: c.mute || t.mute,
        };
        if let Some(x) = whole.then(|| x_in.get(&c.id)).flatten() {
            clip.xf = Some(frames(c.span.s) - frames(x.s));
            clip.fade_in = frames(x.e) - frames(c.span.s);
            clip.xf_lin = x.lin;
        }
        Some(clip)
    };

    // ---------- Tracks ----------
    let mut tracks: Vec<AafOutTrack> = vec![];
    let lane_points = |node: &str, target: &str| -> Option<Vec<(i64, f64)>> {
        let lane = song.auto_lanes.iter().find(|l| l.node == node && l.target == target)?;
        if !lane.read || lane.pts.is_empty() { return None; }
        let pts = &lane.pts;
        let mut out: Vec<(i64, f64)> = vec![];
        for (i, pt) in pts.iter().enumerate() {
            out.push((frames(pt.tick) - start, pt.v));
            let Some(q) = pts.get(i + 1) else { continue };
            if target != "vol" || q.v == pt.v || q.tick == pt.tick { continue; }
            for k in 1..VOL_STEPS {
                let tick = pt.tick + (q.tick - pt.tick) * k as f64 / VOL_STEPS as f64;
                out.push((frames(tick) - start, auto_value_at(pts, "vol", tick)));
            }
        }
        // Points before the sequence's start go: the lane's value at the start is the first point.
        if out.iter().any(|p| p.0 < 0) {
            let mut v = vec![(0, auto_value_at(pts, target, map.tick_at(start as f64)))];
            v.extend(out.into_iter().filter(|p| p.0 > 0));
            return Some(v);
        }
        Some(out)
    };
    let mut muted_tracks = 0;
    for t in &song.tracks {
        let mut out: Vec<AafOutClip> = vec![];
        for c in song.clips.iter().filter(|c| c.lane.is_none() && c.span.t == t.id) {
            if let Some(x) = piece(t, c, c.span.s, c.span.s + length_ticks(song, c), true) { out.push(x); }
        }
        for (c, s, e) in Editor::comp_pieces(song, t, None) { if let Some(x) = piece(t, c, s, e, false) { out.push(x); } }
        if out.is_empty() { continue; }
        if t.mute { muted_tracks += 1; }
        // Clips before the sequence's start are trimmed there.
        let clips_in: Vec<AafOutClip> = out.into_iter().filter_map(|c| {
            if c.start >= 0 { return Some(c); }
            let cut = -c.start;
            if cut >= c.length { return None; }
            Some(AafOutClip { start: 0, length: c.length - cut, parts: c.parts.iter().map(|x| Part { offset: x.offset + cut, ..x.clone() }).collect(),
                gain: c.gain.iter().map(|&(f, d)| (f - cut, d)).collect(), fade_in: 0, xf: None, ..c })
        }).collect();
        tracks.push(AafOutTrack { name: t.name.clone(), volume_db: t.volume_db, pan: t.pan, clips: clips_in, volume: lane_points(&t.id, "vol"), pan_auto: lane_points(&t.id, "pan") });
    }

    // ---------- What stays here ----------
    let fx = song.tracks.iter().any(|t| !t.fx.is_empty()) || song.main.as_ref().is_some_and(|m| !m.fx.is_empty());
    let sends = !song.returns.is_empty();
    let routed = song.tracks.iter().any(|t| t.out.as_deref().is_some_and(|o| o != "master" && Some(o) != song.master_id.as_deref()));
    let left: Vec<&str> = [(fx, "plug-ins"), (sends, "sends and returns"), (routed, "Output routing")].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    if !left.is_empty() {
        let what = if left.len() > 1 { format!("{} and {}", left[..left.len() - 1].join(", "), left[left.len() - 1]) } else { left[0].to_string() };
        report.push(format!("AAF has no place for {what}: each track comes in dry, at its volume and pan."));
    }
    if muted_tracks > 0 {
        report.push(format!("AAF has no track mute, so the clips of {} come in muted.", if muted_tracks == 1 { "the muted track".to_string() } else { format!("{muted_tracks} muted tracks") }));
    }
    if warped_count > 0 {
        report.push(format!("{} in as rendered at the project's tempo.", if warped_count == 1 { "A warped clip comes".to_string() } else { format!("{warped_count} warped clips come") }));
    }
    if pic.video.is_some() && start > 0 { report.push("Audio before the picture's 00:00:00:00 was left out.".into()); }

    let markers = song.markers.iter().map(|m| (frames(m.tick) - start, m.name.clone())).filter(|m| m.0 >= 0).collect();
    let out = AafOut { name: title.to_string(), rate: rate as i64, tc, tracks, sources, markers, seed: None, now: None };
    Sequence { out, report, missing, bytes }
}

fn strip_ext(name: &str) -> String {
    let l = name.to_ascii_lowercase();
    for e in [".wav", ".wave", ".aif", ".aiff", ".flac", ".mp3", ".m4a", ".ogg", ".caf"] { if l.ends_with(e) { return name[..name.len() - e.len()].to_string(); } }
    name.to_string()
}
