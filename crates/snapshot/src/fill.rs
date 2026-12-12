//! `Engine.fill` (web/src/arrange/engine.ts (deleted with the web editor)) in Rust: the snapshot of the project as the engine hears it, the
//! clips, warped ones as their renders (warp.rs), takes playing through their comp (`SnapshotInput::comps`). Launched
//! launched warped Session clips play their renders too. Where a line says "as the TypeScript", the order of operations is kept so the floats match.

use crate::input::*;
use crate::tempo::{js_round, PPQ};
use crate::writer::SnapshotWriter;
use crate::warp::{is_warped, warp_tempo, Job};
use togeda_project::tempo::{WarpMap, WarpMarker};
use std::collections::HashMap;

const DEFAULT_FADE_FRAMES: f64 = 192.0; // 4 ms at 48 kHz (PUX-69)

pub use togeda_project::fader::{db_to_gain, db_to_pos};

pub use togeda_project::music::roll;

struct Part {
    ti: i32, a: f64, len: f64, src: i32, fo: f64, ci: usize,
    f: (f64, f64, Shape, Shape), d: (f64, f64), x: u8,
    env: bool, head: bool, tail: bool, pre: f64, after: f64,
    /// The gain line's share key and points, in timeline frames.
    env_key: String, env_pts: Vec<(f64, f64)>,
}

struct Sources<'a> { files: &'a HashMap<String, f64>, ids: Vec<String>, at: HashMap<&'a str, i32> }
impl Sources<'_> {
    /// A warped clip's render: an id of its own the first time its key is met (engine.ts `source`, "warp:" keys).
    fn render(&mut self, key: &str) -> i32 {
        if let Some(i) = self.ids.iter().position(|k| k == key) { return i as i32; }
        self.ids.push(key.to_string());
        self.ids.len() as i32 - 1
    }
    /// The engine source of a file: ids in the order files are first met; -1 for a file not known.
    fn source(&mut self, key: Option<&str>) -> i32 {
        let Some(k) = key else { return -1 };
        let Some((k, _)) = self.files.get_key_value(k).filter(|(_, f)| **f != 0.0) else { return -1 };
        if let Some(i) = self.at.get(k.as_str()) { return *i; }
        self.ids.push(k.clone());
        self.at.insert(k.as_str(), self.ids.len() as i32 - 1);
        self.ids.len() as i32 - 1
    }
}

pub fn build(inp: &SnapshotInput) -> Built {
    // Looping audio clips play as the pieces they are made of (each loop pass its own clip).
    let looped = audio_loops(inp);
    let inp = looped.as_ref().unwrap_or(inp);
    let mut sw = SnapshotWriter::new();
    let map = crate::tempo::map(inp.bpm, &inp.tempo, inp.rate);
    let ticks_to_frames = |t: f64| js_round(map.frame_at(t));
    let rate = inp.rate;
    let fpt = (60.0 / 120.0 / PPQ) * rate; // a MIDI clip's source frames per tick
    // model.ts srcToTicks / ticksToSrc. Warped audio follows its warp map; unwarped audio runs at its own speed, so
    // source frame `from` is heard that many frames after the clip's start, whatever the tempo map does.
    let src_per_tick = |c: &ClipIn| 60.0 / map.bpm_at(c.span.s) / PPQ * rate;
    let wmap = |c: &ClipIn| -> Option<(Vec<WarpMarker>, f64)> { is_warped(c).then(|| (c.wm.iter().map(|&(f, b)| WarpMarker { f, b }).collect(), c.wb.unwrap())) };
    let src_to_ticks = |c: &ClipIn, frames: f64, from: f64| -> f64 {
        if let Some((m, wb)) = wmap(c) { let w = WarpMap::new(&m, wb, rate); return (w.beat(from + frames) - w.beat(from)) * PPQ; }
        if map.steady() { return frames / src_per_tick(c); }
        let f = map.frame_at(c.span.s) + from - c.span.o;
        map.tick_at(f + frames) - map.tick_at(f)
    };
    let ticks_to_src = |c: &ClipIn, ticks: f64, from: f64| -> f64 {
        if let Some((m, wb)) = wmap(c) { let w = WarpMap::new(&m, wb, rate); return js_round(w.frame(w.beat(from) + ticks / PPQ) - from); }
        if map.steady() { return js_round(ticks * src_per_tick(c)); }
        let f = map.frame_at(c.span.s) + from - c.span.o;
        js_round(map.frame_at(map.tick_at(f) + ticks) - f)
    };
    // Warped clips' renders (warp.rs): the jobs this pass plays, by key, in the order first met.
    let mut jobs_made: Vec<(Job, f64)> = vec![];
    let all: Vec<&TrackIn> = inp.tracks.iter().chain(inp.returns.iter()).collect();
    let index: HashMap<&str, usize> = all.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
    let by_id: HashMap<&str, &TrackIn> = inp.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let solo: std::collections::HashSet<&str> = inp.solo.iter().map(|s| s.as_str()).collect();
    sw.begin(all.len() as u32, inp.clips.len() as u32);

    let vca_of = |t: &TrackIn| -> Option<&TrackIn> { t.vca_of.as_deref().and_then(|v| by_id.get(v)).copied().filter(|v| v.vca) };
    let solo_t = inp.tracks.iter().any(|t| !t.off && solo.contains(t.id.as_str()));
    let solo_r = inp.returns.iter().any(|t| !t.off && solo.contains(t.id.as_str()));
    let lifted = solo_lifts(inp);
    for (i, t) in all.iter().enumerate() {
        let v = vca_of(t);
        let gain = if t.vca { 0.0 } else { db_to_gain(t.volume_db) };
        // A soloed track keeps its own Mute (#855) but a muted VCA doesn't hold it; what it plays into is lifted.
        let own_solo = solo.contains(t.id.as_str());
        let mute = t.off || (!lifted.contains(&t.id) && (t.mute || (!own_solo && v.is_some_and(|v| v.mute))));
        let soloed = !t.off && (solo.contains(t.id.as_str())
            || v.is_some_and(|v| !v.off && solo.contains(v.id.as_str()))
            || (t.safe && if t.ret { solo_r } else { solo_t }));
        sw.track(i as u32, gain, t.pan, mute, soloed, inp.links.get(&t.id).copied().unwrap_or(-1));
        if let Some(v) = v { sw.vca(i as u32, db_to_gain(v.volume_db)); }
    }
    for (ri, r) in inp.returns.iter().enumerate() {
        sw.ret((inp.tracks.len() + ri) as u32, ri as u32);
        for (i, t) in inp.tracks.iter().enumerate() {
            if let Some((_, db, pre)) = t.sends.iter().find(|s| s.0 == r.id) { sw.send(i as u32, ri as u32, db_to_gain(*db), *pre); }
        }
    }
    // Automation: lanes in Read with points.
    let lane = |node: &str, target: &str| inp.autos.iter().find(|a| a.node == node && a.target == target && !a.pts.is_empty());
    let auto = |sw: &mut SnapshotWriter, i: i32, kind: u8, node: &str, target: &str| {
        let Some(l) = lane(node, target) else { return };
        let pts: Vec<(f64, f64)> = l.pts.iter().map(|&(tick, v)| (ticks_to_frames(tick), if target == "vol" { db_to_pos(v) } else { v })).collect();
        sw.auto(i, kind, &pts);
    };
    for (i, t) in all.iter().enumerate() {
        auto(&mut sw, i as i32, 0, &t.id, "vol");
        auto(&mut sw, i as i32, 1, &t.id, "pan");
        if let Some(v) = vca_of(t) { auto(&mut sw, i as i32, 2, &v.id, "vol"); }
    }
    if let Some(m) = &inp.main_id { auto(&mut sw, -1, 0, m, "vol"); }
    for (id, to) in &inp.routes {
        let i = index.get(id.as_str());
        let to = to.as_ref().and_then(|t| index.get(t.as_str()));
        if let (Some(i), Some(to)) = (i, to) { sw.out(*i as u32, *to as i32); }
    }
    for (i, t) in all.iter().enumerate() {
        if let Some(from) = t.side.as_deref().and_then(|f| index.get(f)).filter(|f| **f != i) { sw.side(i as u32, *from as i32); }
    }
    // Cue (pre-listen): only while a track or return that plays has it on, so a snapshot without one keeps its bytes.
    let mut cued = false;
    for (i, t) in all.iter().enumerate() {
        if t.off || t.vca { continue; }
        let only = inp.cue_only.contains(&t.id);
        if only || inp.cue.contains(&t.id) { sw.cue(i as u32, only); cued = true; }
    }
    if cued { sw.cue_bus(if inp.cue_db <= -60.0 { 0.0 } else { 10f64.powf(inp.cue_db / 20.0) }); }

    // Clips.
    let mut src = Sources { files: &inp.files, ids: vec![], at: HashMap::new() };
    let off: std::collections::HashSet<&str> = inp.tracks.iter().filter(|t| t.off).map(|t| t.id.as_str()).collect();
    let mut pieces: Vec<Part> = vec![];
    let note_seed = inp.note_seed;
    let midi_notes = |sw: &mut SnapshotWriter, ti: i32, c: &ClipIn, s: f64, e: f64| {
        let tr = by_id.get(c.span.t.as_str()).copied().or_else(|| inp.returns.iter().find(|r| r.id == c.span.t));
        let inst = tr.is_some_and(|t| t.instrument);
        let quiet = |p: f64| inst && tr.is_some_and(|t| t.quiet_pitches.iter().any(|q| *q as f64 == p));
        let o = c.span.o / fpt;
        let a = o + (s - c.span.s);
        let b = (o + c.span.n / fpt).min(o + (e - c.span.s));
        for n in &c.notes {
            if n.off || n.c.is_some_and(|ch| roll(note_seed, &n.id, n.t) >= ch) { continue; }
            if quiet(n.p) { continue; }
            let v = match n.r {
                Some(r) if r != 0.0 => (n.v - js_round(roll(((note_seed as i32) ^ 0x5bd1e995u32 as i32) as i64, &n.id, n.t) * r)).max(1.0),
                _ => n.v,
            };
            let t0 = c.span.s + n.t.max(a) - o;
            let t1 = c.span.s + (n.t + n.d).min(b) - o;
            let (f0, f1) = (ticks_to_frames(t0), ticks_to_frames(t1));
            if f1 > f0 {
                sw.note(ti, f0, f1 - f0, 440.0 * crate::pow::pitch_pow(n.p) / rate, 0.3 * (v / 127.0), n.p as i64, v as i64, inst);
            }
        }
        if inst {
            let own;
            let evs: &[crate::input::CcIn] = match &c.cc_lanes {
                Some(l) => { own = crate::cc::cc_events(l, c.ml, a, b, 0.002 * rate / fpt); &own }
                None => &c.cc,
            };
            for x in evs { sw.ctrl(ti, ticks_to_frames(c.span.s + x.t - o), x.st, x.d1, x.d2); }
        }
    };
    // What plays: every clip not on a take lane over its whole length, then each track's comp (engine.ts: the
    // track's takes play through `Model.compPieces`), each as (track, clip, from tick, to tick).
    let by_clip: HashMap<&str, usize> = inp.clips.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    let mut jobs: Vec<(usize, usize, f64, f64)> = vec![];
    for (ci, c) in inp.clips.iter().enumerate() {
        let Some(&ti) = index.get(c.span.t.as_str()) else { continue };
        if c.lane.is_some() || off.contains(c.span.t.as_str()) { continue; } // lane clips play through the comp below
        let len = if c.midi { c.length_ticks.unwrap_or(c.span.n / fpt) } else { src_to_ticks(c, c.span.n, c.span.o) };
        jobs.push((ti, ci, c.span.s, c.span.s + len));
    }
    for p in &inp.comps {
        let (Some(&ti), Some(&ci)) = (index.get(p.track.as_str()), by_clip.get(p.clip.as_str())) else { continue };
        if off.contains(p.track.as_str()) { continue; }
        jobs.push((ti, ci, p.s, p.e));
    }
    for (ti, ci, s, e) in jobs {
        let c = &inp.clips[ci];
        if c.mute { continue; }
        let ti = ti as i32;
        if c.midi {
            // Bars a launched Session clip takes over are left out, as on audio.
            match inp.cuts.get(c.span.t.as_str()).copied() {
                None => midi_notes(&mut sw, ti, c, s, e),
                Some(cut) => {
                    let (f0, f1) = (ticks_to_frames(s), ticks_to_frames(e));
                    for (a, b) in crate::launch::uncut(f0, f1 - f0, Some(cut)) {
                        let s1 = if a == f0 { s } else { map.tick_at(a) };
                        let e1 = if b == f1 { e } else { map.tick_at(b) };
                        midi_notes(&mut sw, ti, c, s1, e1);
                    }
                }
            }
            continue;
        }
        // A warped clip plays its render (warp.ts Warps.play): its key, and where in it each source frame is heard.
        let job = if is_warped(c) {
            let blob_frames = c.blob.as_deref().and_then(|b| inp.files.get(b)).copied().filter(|f| *f > 0.0);
            let tempo = warp_tempo(&map, c, rate, blob_frames.unwrap_or(c.span.o + c.span.n));
            Job::of(c, &map, tempo, rate).filter(|_| blob_frames.is_some()).map(|j| {
                if !jobs_made.iter().any(|(x, _)| x.key == j.key) { jobs_made.push((j.clone(), blob_frames.unwrap())); }
                j
            })
        } else { None };
        let at = |f: f64| match &job { Some(j) => j.at(&map, rate, f), None => f };
        // A Time clip's start to the frame (model.ts Clip.tf); a comp piece inside the clip starts on its tick.
        let whole_start = s == c.span.s;
        let start = if whole_start { c.frame.unwrap_or_else(|| ticks_to_frames(s)) } else { ticks_to_frames(s) };
        let o = c.span.o;
        let so = o + ticks_to_src(c, s - c.span.s, o);
        let key = match &job { Some(j) => Some(j.key.as_str()), None => c.blob.as_deref() };
        let (r0, f0) = (js_round(at(so)), js_round(at(so)));
        // To the clip's end: all of its audio; a piece of it: to the tick it ends on.
        let len_ticks = src_to_ticks(c, c.span.n, o);
        let to_end = e >= c.span.s + len_ticks;
        let length = (js_round(at(o + c.span.n)) - r0).min(if to_end { f64::INFINITY } else { ticks_to_frames(e) - start });
        if length <= 0.0 { continue; }
        // Saved fades, measured where they sit in the render.
        let (fin, fout) = match c.fades {
            Some(f) => (js_round(at(o + f.0) - at(o)), js_round(at(o + c.span.n) - at(o + c.span.n - f.1))),
            None => (0.0, 0.0),
        };
        // Only a clip with a gain line has one to share.
        let env_key = if c.gp.is_empty() { String::new() } else { format!("{}|{}|{:?}", key.unwrap_or("null"), js_round(start - at(so)), c.gp) };
        let env_pts: Vec<(f64, f64)> = c.gp.iter().map(|g| (start + at(g.0) - at(so), g.1)).collect();
        let key_frames = key.and_then(|k| inp.files.get(k)).copied().filter(|f| *f != 0.0).unwrap_or(f64::INFINITY);
        // Frames a launched Session clip takes over are left out, with declicks on the new edges.
        let frames = key.and_then(|k| inp.files.get(k)).copied().unwrap_or(f64::INFINITY);
        let source = if job.is_some() { src.render(key.unwrap()) } else { src.source(key) };
        for (a, b) in crate::launch::uncut(start, length, inp.cuts.get(c.span.t.as_str()).copied()) {
            let fo = f0 + (a - start);
            let d = (if fo > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 }, if fo + (b - a) < frames { DEFAULT_FADE_FRAMES } else { 0.0 });
            // The saved fades belong to the clip's own edges; a comp piece cut inside the clip takes the cut's fade there.
            let head = a == start && whole_start && c.fades.is_some();
            let tail = b == start + length && to_end && c.fades.is_some();
            let f = (
                if head { fin } else { d.0 }, if tail { fout } else { d.1 },
                if head { c.fades.unwrap().2 } else { Shape::LIN }, if tail { c.fades.unwrap().3 } else { Shape::LIN },
            );
            let whole = a == start && whole_start;
            let pre = match c.xf { Some(xf) if whole => fo.min(js_round(at(o) - at((o - xf).max(0.0)))), _ => 0.0 };
            pieces.push(Part { ti, a, len: b - a, src: source, fo, ci, f, d, x: 0, env: !c.gp.is_empty(), head: whole,
                tail: b == start + length && e == c.span.s + len_ticks, pre,
                after: key_frames - (fo + (b - a)), env_key: env_key.clone(), env_pts: env_pts.clone() });
        }
    }

    // Crossfades (#849; project edit/xfade.rs draws the same): the clip after the edit starts early by the part before
    // it (`xf`) and fades in over that and its own fade-in; the clip before fades out from its own fade-out or `xf`
    // (the longer) before the edit and plays on after it as far as it has audio, up to where the fade-in ends. So a
    // crossfade over a selection covers it on both sides even where one clip has no audio past the edit.
    let mut ends: HashMap<(i32, i64), usize> = HashMap::new();
    for (pi, p) in pieces.iter().enumerate() { if p.tail { ends.insert((p.ti, (p.a + p.len) as i64), pi); } }
    for bi in 0..pieces.len() {
        let bc = &inp.clips[pieces[bi].ci];
        if !pieces[bi].head || bc.xf.is_none() { continue; }
        let near = |d: i64| ends.get(&(pieces[bi].ti, (pieces[bi].a + d as f64) as i64)).copied();
        let ai = near(0).or_else(|| near(-1)).or_else(|| near(1)).or_else(|| near(-2)).or_else(|| near(2));
        let (pre, post) = match ai {
            Some(ai) if ai != bi => (
                pieces[bi].pre.min(pieces[ai].len),
                (if bc.fades.is_some() { pieces[bi].f.0 } else { 0.0 }).min(pieces[bi].len),
            ),
            _ => (0.0, 0.0),
        };
        let Some(ai) = ai.filter(|_| pre + post > 0.0) else {
            pieces[bi].f.0 = pieces[bi].f.0.max(pieces[bi].d.0); // no clip to cross into: declick as any edit
            continue;
        };
        let ac = &inp.clips[pieces[ai].ci];
        // How far the clip before plays on past the edit, and its own fade-out before it (saved fades only).
        let on = post.min(pieces[ai].after.max(0.0));
        let own = if ac.fades.is_some() { pieces[ai].f.1 } else { 0.0 };
        let same = ac.blob == bc.blob && ac.ch == bc.ch && !is_warped(ac) && !is_warped(bc) && (pieces[ai].fo + pieces[ai].len - pieces[bi].fo).abs() <= 2.0;
        if same { pieces[bi].fo = pieces[ai].fo + pieces[ai].len; }
        let shape = bc.xs.unwrap_or(if same { Shape::LIN } else { Shape::EQP });
        let b = &mut pieces[bi];
        b.a -= pre; b.len += pre; b.fo -= pre;
        b.f.0 = pre + post; b.f.2 = shape; b.x |= 1;
        let a = &mut pieces[ai];
        a.len += on; a.f.1 = (pre.max(own) + on).min(a.len); a.f.3 = shape; a.x |= 2;
    }

    let mut envs: HashMap<String, i32> = HashMap::new();
    for p in pieces.iter_mut() {
        if let Some(until) = inp.until {
            if p.a >= until { continue; }
            if p.a + p.len > until {
                p.len = until - p.a;
                p.f.1 = p.len.min(DEFAULT_FADE_FRAMES);
                p.f.3 = Shape::LIN;
                p.x &= !2;
            }
        }
        let c = &inp.clips[p.ci];
        let env = if p.env {
            *envs.entry(p.env_key.clone()).or_insert_with(|| sw.env(&p.env_pts))
        } else { -1 };
        sw.clip(p.ti, p.a, p.len, p.src, p.fo, c.ch.unwrap_or(-1), db_to_gain(c.gain_db), p.f.0 as i32, p.f.1 as i32,
            p.f.2.code(), p.f.3.code(), c.ct, env, p.x, -1, 0.0);
    }
    // Launched Session clips (engine.ts: after the arrangement's clips).
    for p in &inp.launch {
        let Some(&ti) = index.get(p.track.as_str()) else { continue };
        if off.contains(p.track.as_str()) { continue; }
        if p.midi {
            // A launched MIDI clip: this pass's notes, as if a MIDI clip sat on the timeline from the piece's start.
            let (s, e) = (map.tick_at(p.start), map.tick_at(p.start + p.length));
            if e > s {
                let at = ClipIn {
                    id: String::new(), span: Span { t: p.track.clone(), s, o: p.src_tick * fpt, n: (e - s) * fpt },
                    lane: None, mute: false, midi: true, warp: None, wb: None, wm: vec![], frame: None, blob: None, ch: None, gain_db: 0.0,
                    fades: None, ct: 0.0, gp: vec![], xf: None, xs: None, length_ticks: None, notes: p.notes.clone(), cc: vec![], cc_lanes: None, ml: None,
                };
                midi_notes(&mut sw, ti as i32, &at, s, e);
            }
            continue;
        }
        // A warped piece plays its render (engine.ts: `warps.play` at the tempo where the piece starts), else its source.
        let blob_frames = p.blob.as_deref().and_then(|b| inp.files.get(b)).copied().filter(|f| *f > 0.0);
        let job = if p.warped && blob_frames.is_some() {
            let at = ClipIn {
                id: String::new(), span: Span { t: p.track.clone(), s: map.tick_at(p.start), o: p.offset, n: p.length },
                lane: None, mute: false, midi: false, warp: p.warp.clone(), wb: p.wb, wm: p.wm.clone(), frame: None, blob: p.blob.clone(),
                ch: p.ch, gain_db: p.gain_db, fades: None, ct: 0.0, gp: vec![], xf: None, xs: None, length_ticks: None, notes: vec![], cc: vec![], cc_lanes: None, ml: None,
            };
            Job::of(&at, &map, crate::warp::Tempo::Bpm(map.bpm_at(at.span.s)), rate).map(|j| {
                if !jobs_made.iter().any(|(x, _)| x.key == j.key) { jobs_made.push((j.clone(), blob_frames.unwrap())); }
                j
            })
        } else { None };
        let key = match &job { Some(j) => Some(j.key.as_str()), None => p.blob.as_deref() };
        let ro = js_round(match &job { Some(j) => j.at(&map, rate, p.offset), None => p.offset });
        let frames = key.and_then(|k| inp.files.get(k)).copied().unwrap_or(f64::INFINITY);
        let d = (if ro > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 }, if ro + p.length < frames { DEFAULT_FADE_FRAMES } else { 0.0 });
        let source = if job.is_some() { src.render(key.unwrap()) } else { src.source(key) };
        sw.clip(ti as i32, p.start, p.length, source, ro, p.ch.unwrap_or(-1), db_to_gain(p.gain_db), d.0 as i32, d.1 as i32, 0.0, 0.0, p.order, -1, 0, -1, 0.0);
    }
    if let Some(k) = inp.main_link { sw.master_link(k); }
    if let Some(db) = inp.master_db { sw.master(db_to_gain(db)); }
    let sources = src.ids.iter().enumerate().map(|(i, h)| (i as u32, h.clone())).collect();
    // The renders the snapshot names, for the app to make (engine.ts sendSong: renderSpec of each warp key).
    let renders = src.ids.iter().filter_map(|k| jobs_made.iter().find(|(j, _)| &j.key == k).map(|(j, frames)| j.spec(&map, rate, *frames))).collect();
    Built { bytes: sw.into_bytes(), sources, renders }
}

/// The most loop passes one audio clip plays (a 1-beat loop over 1,000 bars stays well under it).
pub const MAX_LOOP_PASSES: usize = 8192;

/// Looping audio clips (Live's Loop on an audio clip, Leo 2026-12-02 pick 28): an audio clip with `ml` (its loop's
/// start and length in source frames, as a MIDI clip's is in source ticks) plays from its offset to the loop's end, then the loop again and again until the
/// clip ends. Each pass becomes a clip of its own here, so the writer, renders and fades need nothing new: the first
/// keeps the clip's id, fade in and crossfade, the last its fade out; unwarped passes start on frames (the audio runs
/// at its own speed), warped ones on beats. None when no audio clip loops.
pub fn audio_loops(inp: &SnapshotInput) -> Option<SnapshotInput> {
    if !inp.clips.iter().any(|c| !c.midi && c.ml.is_some()) { return None; }
    let map = crate::tempo::map(inp.bpm, &inp.tempo, inp.rate);
    let mut out = inp.clone();
    out.clips = Vec::with_capacity(inp.clips.len());
    for c in &inp.clips {
        let Some((a, len)) = c.ml.filter(|&(a, len)| !c.midi && len >= 16.0 && a >= 0.0) else {
            out.clips.push(ClipIn { ml: if c.midi { c.ml } else { None }, ..c.clone() });
            continue;
        };
        let b = a + len;
        // The passes: (source offset, frames, frames played before it).
        let mut passes: Vec<(f64, f64, f64)> = vec![];
        let mut o = if c.span.o < a || c.span.o >= b { a + (c.span.o - a).rem_euclid(len) } else { c.span.o };
        let mut done = 0.0;
        while done < c.span.n - 0.5 && passes.len() < MAX_LOOP_PASSES {
            let n = (b - o).min(c.span.n - done).round().max(1.0);
            passes.push((o, n, done));
            done += n;
            o = a;
        }
        let warp = is_warped(c).then(|| (c.wm.iter().map(|&(f, b)| WarpMarker { f, b }).collect::<Vec<_>>(), c.wb.unwrap()));
        let start_frame = c.frame.unwrap_or_else(|| map.frame_at(c.span.s));
        let last = passes.len().saturating_sub(1);
        let mut beats = 0.0;
        for (k, &(o, n, before)) in passes.iter().enumerate() {
            let mut p = c.clone();
            p.ml = None;
            if k > 0 { p.id = format!("{}~{k}", c.id); p.xf = None; }
            p.span.o = o;
            p.span.n = n;
            match &warp {
                Some((m, wb)) => {
                    p.span.s = c.span.s + beats * PPQ;
                    p.frame = None;
                    let w = WarpMap::new(m, *wb, inp.rate);
                    beats += w.beat(o + n) - w.beat(o);
                }
                None if k == 0 => {}
                None => {
                    let f = start_frame + before;
                    p.frame = Some(f);
                    p.span.s = map.tick_at(f);
                }
            }
            if let Some((fin, fout, si, so)) = c.fades.clone() {
                p.fades = Some((if k == 0 { fin.min(n) } else { 0.0 }, if k == last { fout.min(n) } else { 0.0 }, si, so));
            }
            out.clips.push(p);
        }
    }
    Some(out)
}

/// Solo beats the activator (Leo 2026-12-08, "play solos even if group/track is off"; EB-R12): every group or track a
/// soloed track plays into by its Output is heard even while muted, and a muted VCA doesn't hold the soloed track.
/// The soloed track's own Mute still mutes it (#855). An Inactive track stays silent (its plug-ins aren't loaded).
pub fn solo_lifts(inp: &SnapshotInput) -> std::collections::HashSet<String> {
    let to: HashMap<&str, &str> = inp.routes.iter().filter_map(|(id, to)| Some((id.as_str(), to.as_deref()?))).collect();
    let mut lifted = std::collections::HashSet::new();
    for t in inp.tracks.iter().chain(inp.returns.iter()).filter(|t| !t.off && inp.solo.contains(&t.id)) {
        // The soloed track's own Mute holds (#855): only what it plays into is lifted.
        let mut at = to.get(t.id.as_str()).copied();
        while let Some(id) = at { if !lifted.insert(id.to_string()) { break; } at = to.get(id).copied(); }
    }
    lifted
}

#[cfg(test)]
mod solo_tests {
    use super::*;

    fn empty() -> SnapshotInput { serde_json::from_str(r#"{"rate":48000,"bpm":120,"tracks":[]}"#).unwrap() }
    fn track(id: &str, mute: bool) -> TrackIn { TrackIn { id: id.into(), mute, ..Default::default() } }

    #[test]
    fn a_soloed_track_is_heard_through_its_muted_group() {
        let mut inp = empty();
        inp.tracks = vec![track("tap", false), track("panel", false), track("ui", true), track("bus", true)];
        inp.routes = vec![("tap".into(), Some("ui".into())), ("panel".into(), Some("ui".into())), ("ui".into(), Some("bus".into())), ("bus".into(), None)];
        inp.solo = vec!["tap".into(), "ui".into()];
        let l = solo_lifts(&inp);
        assert!(l.contains("ui") && l.contains("bus"), "every group the soloed track plays into: {l:?}");
        assert!(!l.contains("panel"), "a sibling stays as it was");
        assert!(!l.contains("tap"), "the soloed track itself isn't lifted: its own Mute holds");
    }

    // #855: Solo on a track, then Mute on the same track: it's muted.
    #[test]
    fn mute_on_a_soloed_track_mutes_it() {
        let mut inp = empty();
        inp.tracks = vec![track("tap", true), track("bus", true)];
        inp.routes = vec![("tap".into(), Some("bus".into()))];
        inp.solo = vec!["tap".into()];
        let l = solo_lifts(&inp);
        assert!(!l.contains("tap") && l.contains("bus"), "{l:?}");
    }

    #[test]
    fn an_inactive_soloed_track_lifts_nothing() {
        let mut inp = empty();
        inp.tracks = vec![TrackIn { off: true, ..track("tap", true) }, track("ui", true)];
        inp.routes = vec![("tap".into(), Some("ui".into()))];
        inp.solo = vec!["tap".into()];
        assert!(solo_lifts(&inp).is_empty());
    }
}

#[cfg(test)]
mod xfade_tests {
    use super::*;

    /// (start, length, fade in, fade out) of each clip record, in the order written.
    fn clips(inp: &SnapshotInput) -> Vec<(f64, f64, i32, i32)> {
        let b = build(inp).bytes;
        let (mut at, mut out) = (8, vec![]);
        while at + 5 <= b.len() {
            let n = u32::from_le_bytes(b[at + 1..at + 5].try_into().unwrap()) as usize;
            let r = &b[at + 5..at + 5 + n];
            if b[at] == 11 {
                let f = |i: usize| f64::from_le_bytes(r[i..i + 8].try_into().unwrap());
                let k = |i: usize| i32::from_le_bytes(r[i..i + 4].try_into().unwrap());
                out.push((f(4), f(12), k(40), k(44)));
            }
            at += 5 + n;
        }
        out
    }

    // #849: a crossfade over a selection where the clip before has no audio past its end still fades it out over the
    // selection's part before the edit (its own fade-out), and the clip after fades in over the whole of its part.
    #[test]
    fn a_crossfade_covers_both_sides_when_one_clip_has_no_audio_past_the_edit() {
        let inp: SnapshotInput = serde_json::from_value(serde_json::json!({
            "rate": 48000, "bpm": 120, "tracks": [{ "id": "t" }],
            "files": { "A": 48000, "B": 96000 },
            "clips": [
                { "id": "a", "span": { "t": "t", "s": 0, "o": 0, "n": 48000 }, "blob": "A", "fades": [0, 18000, "lin", "lin"] },
                { "id": "b", "span": { "t": "t", "s": 1920, "o": 24000, "n": 48000 }, "blob": "B", "fades": [6000, 0, "lin", "lin"], "xf": 12000 },
            ],
        })).unwrap();
        let c = clips(&inp);
        assert_eq!(c.len(), 2, "{c:?}");
        let (a, b) = (c[0], c[1]);
        assert_eq!((a.0, a.1), (0.0, 48000.0), "the clip before has no audio to play on past the edit: {c:?}");
        assert_eq!(a.3, 18000, "it fades out from its own fade-out, 6000 frames before the clip after reaches back");
        assert_eq!((b.0, b.1), (36000.0, 60000.0), "the clip after starts 12000 frames early");
        assert_eq!(b.2, 18000, "and fades in over those and its own 6000 after the edit");
    }

    // The usual case is unchanged: both clips have audio, the crossfade is one span on both sides.
    #[test]
    fn a_crossfade_with_audio_on_both_sides_is_one_span() {
        let inp: SnapshotInput = serde_json::from_value(serde_json::json!({
            "rate": 48000, "bpm": 120, "tracks": [{ "id": "t" }],
            "files": { "A": 96000, "B": 96000 },
            "clips": [
                { "id": "a", "span": { "t": "t", "s": 0, "o": 0, "n": 48000 }, "blob": "A", "fades": [0, 0, "lin", "lin"] },
                { "id": "b", "span": { "t": "t", "s": 1920, "o": 24000, "n": 48000 }, "blob": "B", "fades": [480, 0, "lin", "lin"], "xf": 480 },
            ],
        })).unwrap();
        let c = clips(&inp);
        assert_eq!((c[0].1, c[0].3), (48480.0, 960), "{c:?}");
        assert_eq!((c[1].0, c[1].1, c[1].2), (47520.0, 48480.0, 960), "{c:?}");
    }
}
