//! Commands that read a clip's audio and cut it: `hits` (the hits Separate at Transients finds), `strip` (Strip
//! Silence) and `quantize-audio` (Beat Detective). Same words as togeda.ts; the hits come from togeda-render
//! `onsets` (see hits.rs), the levels from the file's samples.
use crate::json::{arr, obj, J};
use crate::args::Args;
use crate::hits::{audio_paths, pcm_of, RATE};
use crate::json::num;
use crate::ops_core::{Op, Out};
use crate::ops_edit::audio_clips_of;
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use togeda_project::edit::{cutting, is_warped, length_ticks, map_of, quantize, strip};
use togeda_project::tempo::{WarpMap, WarpMarker, PPQ};
use togeda_project::types::{Clip, Warp};

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }

pub const OPS_AUDIO: &[Op] = &[
    Op { name: "hits", usage: "hits <project> <#clip|track…> [--from <bar> --to <bar>] [--sensitivity 50] [--lead <track>]", write: false,
        help: "the hits Separate at Transients and Quantize Audio find: per track (or the lead's), each as bar, seconds and attack level; read-only", run: hits },
    Op { name: "strip", usage: "strip <project> <#clip|track…> [--from <bar> --to <bar>] [--db -48] [--silence 250] [--min 50] [--pre 10] [--post 80] [--separate]", write: true,
        help: "Strip Silence (Pro Tools'): keeps the clips' stretches louder than --db (after clip gain), quiet gaps under --silence ms joined, loud bits under --min ms dropped, --pre/--post ms kept round each; --separate cuts there and keeps everything; a track means all its clips; --from/--to only inside those bars", run: strip_op },
    Op { name: "quantize-audio", usage: "quantize-audio <project> <track…> [--from <bar> --to <bar>] [--lead <track>] [--grid 1/16] [--strength 100] [--swing 0] [--sensitivity 50] [--add <bar,…>] [--remove <bar,…>] [--warp] [--no-fill] [--xfade 5]", write: true,
        help: "Quantize Audio (Beat Detective): the hits in those tracks' audio (the lead track's, else all of them) moved onto the grid, the same cuts on every track so a kit stays in phase; slices with the gaps filled and crossfaded, or --warp for warp markers; strength, swing and sensitivity in percent; --add/--remove fix the hits by hand (as the window's preview; `hits` lists them); whole clips' span when no bars are given", run: quantize_audio },
];

fn bar_list(sg: &togeda_project::Song, v: Option<String>) -> Result<Vec<f64>> {
    match v { None => Ok(vec![]), Some(v) if v == "true" => Ok(vec![]), Some(v) => v.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| tick(sg, x)).collect() }
}
fn plural(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }
fn r1(x: f64) -> f64 { round_to(x, 1) }

// ---------- hits ----------

fn hits(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let sg = song(o);
    let cs = audio_clips_of(o, &a.pos, "hits")?;
    let mut tracks: Vec<String> = vec![];
    for c in &cs { if !tracks.contains(&c.span.t) { tracks.push(c.span.t.clone()); } }
    let s = match a.str("from") { Some(v) => tick(&sg, &v)?, None => cs.iter().fold(f64::INFINITY, |m, c| m.min(c.span.s)) };
    let e = match a.str("to") { Some(v) => tick(&sg, &v)?, None => cs.iter().fold(f64::NEG_INFINITY, |m, c| m.max(length_ticks(&sg, c) + c.span.s)) };
    let sens = match a.str("sensitivity") { Some(v) => num_of(&v, "sensitivity")?.clamp(0.0, 100.0) / 100.0, None => 0.5 };
    let lead = match a.str("lead") { Some(l) => Some(find_track(&sg, &l)?.id.clone()), None => None };
    // From just before the first clip, so a hit on its very start counts here (a cut there would do nothing).
    let s0 = s - 1.0;
    let hits = crate::hits::hits_in(o, &sg, &tracks, s0, e)?;
    let merge = crate::hits::ticks_for(&sg, s0, RATE * 0.03);
    let map = map_of(&sg);
    let mut out: Vec<String> = vec![];
    let mut rows: Vec<J> = vec![]; // (--json: {"hits":[{track, bar, seconds, db}]}, HITS-2)
    for tr in lead.as_ref().map_or(tracks.clone(), |l| vec![l.clone()]) {
        let ts = cutting::cuts(&hits, Some(&tr), sens, merge, s0, e);
        let name = togeda_project::edit::find_track(&sg, &tr).map_or("undefined".to_string(), |x| x.name.clone());
        out.push(format!("{name}: {} hit{} (sensitivity {}%)", ts.len(), plural(ts.len()), num(js_round(sens * 100.0))));
        for x in ts {
            let db = hits.iter().find(|y| y.track == tr && (y.tick - x).abs() < 2.0).map(|y| y.db);
            out.push(format!("  {}  {} s{}", bar(&sg, x), to_fixed(map.frame_at(x) / RATE, 3), db.map_or(String::new(), |d| format!("  {} dB", num(r1(d))))));
            rows.push(obj(vec![("track", J::Str(name.clone())), ("bar", J::Str(bar(&sg, x))), ("seconds", J::Num(js_round(map.frame_at(x) / RATE * 1000.0) / 1000.0)), ("db", db.map_or(J::Null, |d| J::Num(r1(d))))]));
        }
    }
    if crate::json_out() { return Ok(Out::Json(obj(vec![("hits", arr(rows))]))); }
    t(out.join("\n"))
}

// ---------- strip ----------

/// strip.ts levels: the loudest sample of every block of 128 frames, of channel `ch` or of all.
fn levels(channels: &[Vec<f32>], ch: Option<i64>) -> Vec<f32> {
    let block = cutting::LEVEL_BLOCK as usize;
    let one;
    let use_: &[Vec<f32>] = match ch { Some(c) if c >= 0 && (c as usize) < channels.len() => { one = [channels[c as usize].clone()]; &one } _ => channels };
    let frames = use_.first().map_or(0, Vec::len);
    let mut out = vec![0f32; frames.div_ceil(block)];
    for x in use_ {
        for (b, m) in out.iter_mut().enumerate() {
            let (i, end) = (b * block, frames.min(b * block + block));
            for v in &x[i..end] { let v = v.abs(); if v > *m { *m = v; } }
        }
    }
    out
}

fn clip_pcm(files: &HashMap<String, std::path::PathBuf>, c: &Clip) -> Result<Vec<Vec<f32>>> {
    let path = c.blob.as_ref().and_then(|b| files.get(b)).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?;
    pcm_of(path)
}

fn strip_op(o: &mut Open, a: &Args) -> Result<Out> {
    if a.pos.is_empty() { bail!("strip: which clips (#id) or tracks"); }
    let sg = song(o);
    let mut set = strip::Settings::default();
    for (k, f) in [("db", "db"), ("silence", "silence"), ("clip", "min"), ("pre", "pre"), ("post", "post")] {
        if let Some(v) = a.str(f) {
            let x = num_of(&v, f)?;
            match k { "db" => set.db = x, "silence" => set.silence = x, "clip" => set.clip = x, "pre" => set.pre = x, _ => set.post = x }
        }
    }
    let r0 = match a.str("from") { Some(v) => Some(tick(&sg, &v)?), None => None };
    let r1 = match a.str("to") { Some(v) => Some(tick(&sg, &v)?), None => None };
    let mut cs: Vec<Clip> = vec![];
    for r in &a.pos {
        if let Some(id) = r.strip_prefix('#') {
            let c = find_clip(&sg, id)?.clone();
            match cs.iter().position(|x| x.id == c.id) { Some(i) => cs[i] = c, None => cs.push(c) }
            continue;
        }
        let tr = find_track(&sg, r)?;
        for c in sg.clips.iter().map(|c| &**c) {
            if c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty() && c.blob.is_some() && c.notes.is_none() {
                match cs.iter().position(|x| x.id == c.id) { Some(i) => cs[i] = c.clone(), None => cs.push(c.clone()) }
            }
        }
    }
    let separate = a.has("separate");
    let files = audio_paths(o);
    let mut pieces: Vec<(String, Vec<(f64, f64)>)> = vec![];
    let (mut cut, mut before) = (0.0, 0usize);
    for c in &cs {
        if c.notes.is_some() || c.blob.is_none() { bail!("{}: Strip Silence is for audio clips", c.name); }
        let (o0, end, len) = (c.span.o, c.span.o + c.span.n, length_ticks(&sg, c));
        let from = match r0 { Some(r) => o0 + togeda_project::edit::ticks_to_src(&sg, c, (r - c.span.s).max(0.0), o0), None => o0 };
        let to = match r1 { Some(r) => end.min(o0 + togeda_project::edit::ticks_to_src(&sg, c, len.min(r - c.span.s), o0)), None => end };
        if to <= from { continue; }
        let lv = levels(&clip_pcm(&files, c)?, c.ch);
        let keep = strip::loud_parts(&lv, cutting::LEVEL_BLOCK, from, to, &set, sg.rate, c.gain_db);
        let part = strip::Part { clip: c.id.clone(), track: c.span.t.clone(), from, to, keep };
        let Some(p) = strip::pieces(&sg, &[part], separate).into_iter().next() else { continue };
        let gone = c.span.n - p.1.iter().map(|(x, y)| y - x).sum::<f64>();
        match pieces.iter().position(|x| x.0 == p.0) {
            Some(i) => { cut += gone; pieces[i] = p; }
            None => { before += 1; cut += gone; pieces.push(p); }
        }
    }
    if pieces.is_empty() { bail!("strip: no audio clips there"); }
    let rate = sg.rate;
    drop(sg);
    let ids = o.ed.cut_into(&pieces);
    let list = ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ");
    t(if separate { format!("separated {before} clip{} into {}: {list}", plural(before), ids.len()) }
        else if cut > 0.0 { format!("stripped {} s of silence (under {} dB): {} clip{} left: {list}", to_fixed(cut / rate, 1), num(set.db), ids.len(), plural(ids.len())) }
        else { return crate::util::nothing_because(format!("nothing under {} dB to strip", num(set.db))) })
}

// ---------- quantize-audio ----------

fn quantize_audio(o: &mut Open, a: &Args) -> Result<Out> {
    if a.pos.is_empty() { bail!("quantize-audio: which tracks"); }
    let sg = song(o);
    let mut ts = vec![];
    for r in &a.pos { ts.push(find_track(&sg, r)?.clone()); }
    for tr in &ts { if tr.kind != "audio" || tr.midi || tr.group || tr.vca { bail!("{}: Quantize Audio is for audio tracks (MIDI notes: transform … quantize)", tr.name); } }
    let ids: Vec<String> = ts.iter().map(|x| x.id.clone()).collect();
    let clips: Vec<Clip> = sg.clips.iter().map(|c| (**c).clone()).filter(|c| c.lane.as_deref().unwrap_or("").is_empty() && c.blob.is_some() && !c.mute && ids.contains(&c.span.t)).collect();
    if clips.is_empty() { bail!("quantize-audio: no audio clips on those tracks"); }
    let s = match a.str("from") { Some(v) => tick(&sg, &v)?, None => clips.iter().fold(f64::INFINITY, |m, c| m.min(c.span.s)) };
    let e = match a.str("to") { Some(v) => tick(&sg, &v)?, None => clips.iter().fold(f64::NEG_INFINITY, |m, c| m.max(c.span.s + length_ticks(&sg, c))) };
    if e <= s { return Err(crate::util::usage("quantize-audio: --to must be after --from")); }
    let pct = |f: &str, d: f64| -> Result<f64> { match a.str(f) { Some(v) => Ok(num_of(&v, f)?.clamp(0.0, 100.0) / 100.0), None => Ok(d) } };
    let gtext = a.str("grid").unwrap_or_else(|| "1/16".into());
    let g = gtext.to_lowercase();
    let q = g.strip_prefix("1/").and_then(|r| { let (d, tr) = match r.strip_suffix('t') { Some(d) => (d, true), None => (r, false) }; if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) { Some((d.parse::<f64>().unwrap(), tr)) } else { None } });
    let Some((den, trip)) = q else { return Err(crate::util::usage(format!("--grid {}: 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t", gtext))) };
    // (1/0 or 1/99999999: no grid at all, not a very wide or a zero-width one)
    let grid_ticks = js_round(PPQ * 4.0 / den * if trip { 2.0 / 3.0 } else { 1.0 });
    if !(grid_ticks.is_finite() && grid_ticks >= 1.0) { return Err(crate::util::usage(format!("--grid {}: 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t", gtext))) }
    let lead = match a.str("lead") { Some(l) => Some(find_track(&sg, &l)?.id.clone()), None => None };
    let v = quantize::Settings {
        method: if a.has("warp") { quantize::Method::Warp } else { quantize::Method::Slices }, lead,
        grid: js_round(PPQ * 4.0 / den * if trip { 2.0 / 3.0 } else { 1.0 }), strength: pct("strength", 1.0)?, swing: pct("swing", 0.0)?, sensitivity: pct("sensitivity", 0.5)?,
        fill: !a.has("no-fill"), xfade_ms: match a.str("xfade") { Some(x) => num_of(&x, "xfade")?, None => 5.0 },
    };
    if v.lead.as_ref().is_some_and(|l| !ids.contains(l)) { bail!("--lead must be one of the tracks quantized"); }
    // The hits, as the page finds them (togeda-render onsets), with their attack's level.
    let (hits, frames) = crate::hits::hits_in_frames(o, &sg, &ids, s, e)?;
    let tol = crate::hits::ticks_for(&sg, s, RATE * 0.03);
    let merge = tol.max(v.grid / 2.0);
    let add: Vec<f64> = bar_list(&sg, a.str("add"))?.into_iter().filter(|x| *x > s && *x < e).collect();
    let points = cutting::edit_hits(cutting::cuts(&hits, v.lead.as_deref(), v.sensitivity, merge, s, e), &add, &bar_list(&sg, a.str("remove"))?, tol);
    let mv = quantize::moves(&points, |x| quantize::bar_start(&sg, x), &v);
    if mv.is_empty() { bail!("quantize-audio: no hits found there (raise --sensitivity, or pick another --lead)"); }
    let warp = v.method == quantize::Method::Warp;
    let (bs, be) = (bar(&sg, s), bar(&sg, e));
    let names = ts.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ");
    if warp {
        for c0 in &clips {
            let (a0, a1) = (c0.span.s, c0.span.s + length_ticks(&sg, c0));
            if a1 <= s || a0 >= e { continue; }
            let inside: Vec<&quantize::Move> = mv.iter().filter(|x| x.from > s.max(a0) && x.from < e.min(a1)).collect();
            if inside.is_empty() { continue; }
            if !is_warped(c0) {
                let w = c0.warp.clone().map(|w| Warp { on: true, mode: if w.mode.is_empty() { "beats".into() } else { w.mode }, ..w })
                    .unwrap_or(Warp { on: true, mode: "beats".into(), transpose: 0.0, formants: false });
                o.ed.set_warp(&c0.id, &w, Some(map_of(&sg).bpm_at(a0)));
            }
            let now = song(o);
            let Some(c) = now.clips.iter().find(|c| c.id == c0.id).cloned() else { continue };
            if !is_warped(&c) { continue; }
            let rate = if now.rate > 0.0 { now.rate } else { 48000.0 };
            let w = WarpMap::new(&c.wm, c.wb.unwrap(), rate);
            let src_at = |tk: f64| c.span.o + togeda_project::edit::ticks_to_src(&now, &c, tk - a0, c.span.o);
            let b0 = w.beat(c.span.o);
            let beat_of = |tk: f64| b0 + (tk - a0) / PPQ;
            let (lo, hi) = (s.max(a0), e.min(a1));
            let (f_lo, f_hi) = (src_at(lo), src_at(hi));
            let mut next: Vec<WarpMarker> = c.wm.iter().copied().filter(|m| m.f < f_lo || m.f > f_hi).collect();
            next.push(WarpMarker { f: f_lo, b: beat_of(lo) });
            next.push(WarpMarker { f: f_hi, b: beat_of(hi) });
            for x in &inside { next.push(WarpMarker { f: src_at(x.from), b: beat_of(x.to) }); }
            let fr = c.blob.as_ref().and_then(|b| frames.get(b)).copied().filter(|n| n.is_finite());
            o.ed.set_warp_markers(&c.id, &next, fr);
        }
    } else {
        // Each cut a little ahead of its hit, so no attack is cut into (as the page does).
        let pre = crate::hits::ticks_for(&sg, s, RATE * 0.002);
        // (a hit at the range's own edge stays there: the outer edges don't move, QA-2)
        let shifted: Vec<quantize::Move> = mv.iter().map(|x| quantize::Move { from: x.from - pre, to: x.to - pre }).filter(|x| x.from > s && x.to > s && x.from < e && x.to < e).collect();
        o.ed.slice_audio(&ids, s, e, &shifted, v.fill, js_round(v.xfade_ms / 1000.0 * RATE));
    }
    let n = mv.iter().filter(|x| x.to != x.from).count();
    t(format!("quantized {n} hit{} of {} found on {names} ({bs} to {be}), {}", plural(n), hits.len(), if warp { "with warp markers" } else { "cut in the same places on each" }))
}
