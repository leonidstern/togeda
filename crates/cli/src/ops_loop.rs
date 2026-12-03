#![allow(clippy::needless_range_loop, clippy::manual_range_contains, clippy::neg_cmp_op_on_partial_ord, clippy::too_many_arguments)]
//! `loop`: a clean loop from a long recording (web/src/arrange/loops.ts through loopPlace.ts, togeda.ts `loopsIn`).
//! `loop <project> <#clip>` lists a clip's loops and `--pick` makes one; `loop <audio file>` lists a recording's
//! loops (`--import <project> --pick <n>` brings it in first). `loop --in <folder> --save <folder>` saves a folder's best loops as WAVs.
use crate::args::Args;
use crate::hits::{audio_paths, pcm_of, render_json, RATE};
use crate::json::{arr, n, num, obj, s, J};
use crate::loops::{alike_in, best_loops, find_loops, Loop, LoopInput};
use crate::ops_core::{Op, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::Path;
use togeda_project::edit::{is_warped, length_ticks, map_of, src_to_ticks, ClipFields};
use togeda_project::tempo::{WarpMap, WarpMarker, PPQ};
use togeda_project::types::{Span, Warp};

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }
fn r1(x: f64) -> f64 { round_to(x, 1) }

pub const OPS_LOOP: &[Op] = &[
    Op { name: "loop", usage: "loop <project> <#clip> | loop <audio file> [--import <project>] | loop --in <folder> --save <folder> [--per 2] [--min 85] … [--bars 1,2,3,4,6,8,12,16] [--beats 4] [--max 8] [--pick <n> [--track <name|new>] [--at <bar>] [--times 4 | --to <bar>] [--xf 15 | --wrap [ms]] [--mode complex|repitch|beats] [--no-warp]]", write: true,
        help: "a clean loop from a long recording: the take's bars (the beat finder's, beat 1 chosen by where chords, sound and kicks change, each line moved onto its hit), its 1-16 bar loops ranked by how clean the seam is (no cut tail, no tail carried in, no level, tone, chord or click jump, steady tempo, kicks on its beats, a phrase that comes round again), the seam's waveforms lined up; --pick makes one: the loop as a clip on a new track (or --track), warped to exactly its bars at the project's tempo with a warp marker on each bar line, repeated --times (or to --to) with a --xf ms crossfade into each repeat from the take's own audio before the loop, or --wrap: the take plays on past each seam and crossfades into the repeat over a beat (or ms), so a tail rings over instead of being cut; --in/--save: the best clean loops of every take in a folder saved as WAVs that loop seamlessly, named with their bars, tempo and key, for sounds to find", run: loop_op },
];

/// Beats to a bar: --beats, else the project's signature (n * 4 / d), else 4.
fn beats_of(a: &Args, sig: Option<(f64, f64)>) -> Result<usize> {
    if let Some(v) = a.flags.get("beats") {
        let v = v.clone().unwrap_or_else(|| "true".into());
        let b = if v == "true" { 1.0 } else { num_of(&v, "beats")? };
        if !(b >= 2.0 && b <= 12.0 && b.fract() == 0.0) { bail!("--beats: whole beats a bar, 2 to 12"); }
        return Ok(b as usize);
    }
    Ok(sig.map_or(4, |(n, d)| js_round(n * 4.0 / d).max(2.0) as usize))
}
fn loop_lengths(a: &Args) -> Result<Option<Vec<usize>>> {
    let Some(v) = a.flags.get("bars") else { return Ok(None) };
    let v = v.clone().unwrap_or_else(|| "true".into());
    let mut out = vec![];
    for x in v.split(',') {
        let k = num_of(x, "bars")?;
        if !(k >= 1.0 && k <= 64.0 && k.fract() == 0.0) { bail!("--bars {x}: whole bars, 1 to 64"); }
        out.push(k as usize);
    }
    Ok(Some(out))
}
fn flag_num(a: &Args, k: &str, d: f64) -> Result<f64> {
    match a.flags.get(k) { None => Ok(d), Some(v) => { let v = v.clone().unwrap_or_else(|| "true".into()); if v == "true" { Ok(1.0) } else { num_of(&v, k) } } }
}

pub struct LoopsRead { pub loops: Vec<Loop>, pub bpm: f64, pub stretches: Value, pub stretches_j: crate::json::J, pub keys: Vec<(f64, String)> }
impl LoopsRead {
    /// The key at a frame (the last key whose bar has started).
    pub fn key_at(&self, f: f64) -> Option<String> { let mut k = None; for x in &self.keys { if x.0 <= f { k = Some(x.1.clone()); } } k }
}

/// The loops in a file (or in frames [from, to) of it, a clip's span), best first.
pub fn loops_in(path: &Path, from: Option<f64>, to: Option<f64>, lengths: Option<Vec<usize>>, xf_ms: f64, bpb: usize) -> Result<LoopsRead> {
    // Node reads these with the async execFile, whose "Command failed: …" always has a line for the stderr, empty or not.
    let lined = |e: anyhow::Error| { let m = e.to_string(); if m.starts_with("Command failed: ") && !m.contains('\n') { anyhow::anyhow!("{m}\n") } else { e } };
    let (mu, mu_text) = crate::hits::render_json_text(&["music", &path.to_string_lossy()]).map_err(lined)?;
    let on = render_json(&["onsets", &path.to_string_lossy()]).map_err(lined)?;
    let nums = |v: &Value| -> Option<Vec<f64>> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()) };
    let Some(bars) = nums(&mu["barStarts"]) else { bail!("loop: this togeda-render is older than togeda: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)") };
    if !mu["barsAreBeats"].as_bool().unwrap_or(false) || bars.len() < 2 { bail!("{}: free time (no steady beat found in it), so no bars to loop", basename(path)); }
    let ch = pcm_of(path)?;
    let sections: Vec<f64> = mu["sections"].as_array().map(|a| a.iter().filter_map(|x| x["fromBar"].as_f64()).filter_map(|fb| bars.get((fb as i64 - 1).max(0) as usize).copied()).filter(|f| *f > 0.0).collect()).unwrap_or_default();
    let loops = find_loops(&LoopInput { ch: &ch, rate: RATE, bars: bars.clone(), beats: nums(&mu["beatStarts"]), downbeat: mu["downbeat"].as_f64(), onsets: nums(&on["onsets"]).unwrap_or_default(),
        beats_per_bar: bpb, from, to, lengths, sections, xf_ms });
    let keys: Vec<(f64, String)> = mu["key"].as_array().map(|a| a.iter().filter_map(|x| {
        let fb = x["fromBar"].as_f64()?;
        let at = if fb >= 1.0 { bars.get(fb as usize - 1).copied().unwrap_or(f64::INFINITY) } else { f64::INFINITY };
        Some((at, x["key"].as_str()?.to_string()))
    }).collect()).unwrap_or_default();
    Ok(LoopsRead { loops, bpm: mu["bpm"].as_f64().unwrap_or(0.0), stretches: mu.get("stretches").cloned().unwrap_or(json!([])), stretches_j: ordered_stretches(&mu_text), keys })
}

fn clock(frames: f64) -> String {
    let t = frames / RATE;
    let m = (t / 60.0).floor();
    let sec = to_fixed(t - m * 60.0, 2);
    format!("{}:{}{}", num(m), "0".repeat(5usize.saturating_sub(sec.len())), sec)
}
/// One candidate as a line: its bars in the recording, its time, tempo, score and what's wrong at its seam.
fn loop_line(x: &Loop, k: usize, whr: Option<&str>) -> String {
    let sm = &x.seam;
    format!("{k}  {} ({} bar{})  {}-{}  {} BPM  score {}  repeats {}{}{}\n   seam{}: tail {} dB, carry-in {} dB, level {}{} dB, tone {} dB, drift {} ms  {}",
        if x.bars == 1 { format!("bar {}", x.bar + 1) } else { format!("bars {}-{}", x.bar + 1, x.bar + x.bars) }, x.bars, if x.bars == 1 { "" } else { "s" },
        clock(x.s), clock(x.e), num(x.bpm), num(x.score), num(x.repeats), whr.map_or(String::new(), |w| format!("  {w}")),
        match &x.also { Some(a) if !a.is_empty() => format!("  also at bar{} {}", if a.len() == 1 { "" } else { "s" }, a.iter().map(|b| (b + 1).to_string()).collect::<Vec<_>>().join(", ")), _ => String::new() },
        if x.shift != 0.0 { format!(" (end moved {} ms to line up, {}% alike)", num(r1(x.shift / RATE * 1000.0)), num(js_round(x.match_ * 100.0))) } else { String::new() },
        num(sm.cut_tail_db), num(sm.carry_in_db), if sm.level_db > 0.0 { "+" } else { "" }, num(sm.level_db), num(sm.tone_db), num(x.drift_ms),
        if x.notes.is_empty() { "clean".to_string() } else { x.notes.join("; ") })
}
fn off_grid_warning(loops: &[Loop]) -> Vec<String> {
    let off = loops.iter().filter(|x| x.notes.iter().any(|n| n.starts_with("its kicks drift"))).count();
    if off as f64 > loops.len() as f64 / 3.0 { vec![format!("WARNING: {off} of {} loops have kicks drifting across their beats: the tempo found may be wrong for this take, or it changes. Look at a steady part (a clip of it, or --bars), or check the tempo.", loops.len())] } else { vec![] }
}
/// A loop as JSON, its bars counted from 1 as the text says them.
fn loop_json(x: &Loop, k: usize, at: Option<String>) -> J {
    let mut o = vec![("n", n(k as f64)), ("bar", n((x.bar + 1) as f64)), ("bars", n(x.bars as f64)), ("s", n(x.s)), ("e", n(x.e)), ("lines", arr(x.lines.iter().map(|v| n(*v)).collect())),
        ("bpm", n(x.bpm)), ("score", n(x.score)),
        ("seam", obj(vec![("cutTailDb", n(x.seam.cut_tail_db)), ("carryInDb", n(x.seam.carry_in_db)), ("levelDb", n(x.seam.level_db)), ("toneDb", n(x.seam.tone_db)), ("clickDb", n(x.seam.click_db))])),
        ("repeats", n(x.repeats)), ("driftMs", n(x.drift_ms)), ("chordMatch", n(x.chord_match)), ("seamHarmony", n(x.seam_harmony)), ("match", n(x.match_)), ("shift", n(x.shift)), ("onHits", n(x.on_hits as f64)),
        ("notes", arr(x.notes.iter().map(|v| s(v.clone())).collect()))];
    if let Some(a) = &x.also { o.push(("also", arr(a.iter().map(|b| n((*b + 1) as f64)).collect()))); }
    if let Some(a) = at { o.push(("at", s(a))); }
    obj(o)
}

const UNSURE: f64 = 0.2;
fn min_sec(sec: f64) -> String { format!("{}:{:0>2}", num((sec / 60.0).floor()), num((sec % 60.0).floor())) }
/// A tempo in words: "136 BPM", "136 BPM (unsure: 87 fits almost as well)", the stretches when it changes, or free time.
fn tempo_words(bpm: f64, stretches: &Value) -> String {
    if bpm == 0.0 || bpm.is_nan() { return "free time (no steady beat)".into(); }
    let st: Vec<&Value> = stretches.as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    let one = |x: &Value, bpm: f64| format!("{} BPM{}", num(r1(bpm)), if f(x, "sure") < UNSURE { format!(" (unsure: {} fits almost as well)", num(r1(f(x, "rival")))) } else { String::new() });
    let long: Vec<&Value> = st.iter().enumerate().filter(|(i, x)| st.get(i + 1).map_or(f64::INFINITY, |y| f(y, "at")) - f(x, "at") >= 12.0 || *i == st.len() - 1).map(|(_, x)| *x).collect();
    if long.len() <= 1 { return match long.first() { Some(x) => one(x, bpm), None => format!("{} BPM", num(bpm)) }; }
    long.iter().map(|x| format!("{} from {}", one(x, f(x, "bpm")), min_sec(f(x, "at")))).collect::<Vec<_>>().join(", ")
}

// ---------- loop <project> <#clip> ----------

fn loop_op(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let cref = a.pos.first().cloned().unwrap_or_default();
    let c = find_clip(&sg, cref.strip_prefix('#').unwrap_or(&cref))?.clone();
    if c.notes.is_some() || c.blob.is_none() { bail!("{}: loop is for audio clips (a MIDI clip's loop: midi --loop)", c.name); }
    let files = audio_paths(o);
    let path = files.get(c.blob.as_ref().unwrap()).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?.clone();
    let xf_ms = flag_num(a, "xf", 15.0)?;
    let lengths = loop_lengths(a)?;
    let bpb = beats_of(a, Some((sg.sig.0 as f64, sg.sig.1 as f64)))?;
    let loops = loops_in(&path, Some(c.span.o), Some(c.span.o + c.span.n), lengths, xf_ms, bpb)?.loops;
    if loops.is_empty() { bail!("{}: no loop found (too short for a whole bar, or quiet)", c.name); }
    let now_at = |x: &Loop| bar(&sg, c.span.s + src_to_ticks(&sg, &c, x.s - c.span.o, c.span.o));
    let max = flag_num(a, "max", 8.0)?;
    let top = best_loops(&loops, max);
    if !a.has("pick") {
        o.read_only = true;
        if crate::json_out() { return Ok(Out::Json(arr(top.iter().enumerate().map(|(i, x)| loop_json(x, i + 1, Some(now_at(x)))).collect()))); }
        let mut lines = vec![format!("{}: {} loops found; best:", c.name, loops.len())];
        lines.extend(off_grid_warning(&loops));
        lines.extend(top.iter().enumerate().map(|(i, x)| loop_line(x, i + 1, Some(&format!("now at {}", now_at(x))))));
        lines.push(format!("make one: togeda loop <project> #{} --pick <n>", c.id));
        return t(lines.join("\n"));
    }
    let pk = flag_num(a, "pick", 1.0)?;
    let pick = if pk.fract() == 0.0 && pk >= 1.0 && pk <= top.len() as f64 { top[pk as usize - 1].clone() } else { bail!("--pick {}: 1 to {}", a.str("pick").unwrap_or_else(|| "true".into()), top.len()) };
    let mode = a.str("mode").unwrap_or_else(|| "complex".into());
    if !["complex", "repitch", "beats"].contains(&mode.as_str()) { bail!("--mode complex, repitch or beats"); }
    let track = match a.str("track") { Some(x) if x != "new" => Some(find_track(&sg, &x)?.id.clone()), _ => None };
    if let Some(tr) = &track { if !togeda_project::edit::Editor::fits_at(&sg, &c.id, tr, true) { bail!("{}", kind_clash(&c, track_by_id(&sg, tr))); } }
    let wrap = a.has("wrap");
    let wrap_v: Option<f64> = if !wrap { None } else { match a.flags.get("wrap") { Some(Some(v)) => Some(num_of(v, "wrap")? / 1000.0 * RATE), _ => None } };
    let at = match a.str("at") { Some(v) => Some(tick(&sg, &v)?), None => None };
    let times = match a.str("times") { Some(v) => Some(num_of(&v, "times")?), None => None };
    let to = match a.str("to") { Some(v) => Some(tick(&sg, &v)?), None => None };
    let alike = if wrap { pcm_of(&path).ok() } else { None };
    // ----- placeLoop -----
    let (n_, d_) = (sg.sig.0 as f64, sg.sig.1 as f64);
    let bar_ticks = PPQ * 4.0 * n_ / d_;
    let at = at.unwrap_or_else(|| js_round((c.span.s + src_to_ticks(&sg, &c, pick.s - c.span.o, c.span.o)) / bar_ticks) * bar_ticks);
    drop(sg);
    let tr = match track.clone() { Some(x) => x, None => { let n = crate::util::free_track_name(&song(o), &format!("{} Loop", c.name)); o.ed.add_track(&n, None, None) } };
    let sg = song(o);
    if !togeda_project::edit::Editor::fits_at(&sg, &c.id, &tr, true) { bail!("{} can't hold {}", track_by_id(&sg, &tr).map_or("That track".to_string(), |x| x.name.clone()), c.name); }
    let Some(id) = o.ed.copy_clip(&c.id, Span { t: tr.clone(), s: at, o: pick.s, n: pick.e - pick.s }) else { bail!("{} didn't take the copy", track_by_id(&sg, &tr).map_or("undefined".to_string(), |x| x.name.clone())) };
    drop(sg);
    o.ed.set_fades(&[(id.clone(), json!([0, 0, "eqp", "eqp"]), None, None)]);
    o.ed.set_clip(&id, ClipFields { name: Some(format!("{} Loop", c.name)), ..Default::default() });
    let sg = song(o);
    let beats = pick.bars as f64 * n_ * (4.0 / d_);
    let proj = map_of(&sg).bpm_at(at);
    let fits = ((pick.e - pick.s) - (beats * 60.0 * RATE) / proj).abs() < RATE * 0.001;
    let mut warped = false;
    if !a.has("no-warp") && !fits {
        let w = Warp { on: true, mode: mode.clone(), transpose: c.warp.as_ref().map_or(0.0, |w| w.transpose), formants: c.warp.as_ref().is_some_and(|w| w.formants) };
        drop(sg);
        o.ed.set_warp(&id, &w, Some((beats * 60.0 * RATE) / (pick.e - pick.s)));
        let sg2 = song(o);
        if let Some(w0) = sg2.clips.iter().find(|x| x.id == id) {
            if is_warped(w0) && pick.drift_ms > 1.0 {
                let map = WarpMap::new(&w0.wm, w0.wb.unwrap(), if sg2.rate > 0.0 { sg2.rate } else { 48000.0 });
                let (b0, per) = (map.beat(pick.s), beats / pick.bars as f64);
                let mk: Vec<WarpMarker> = pick.lines.iter().enumerate().map(|(k, f)| WarpMarker { f: *f, b: b0 + k as f64 * per }).collect();
                drop(sg2);
                o.ed.set_warp_markers(&id, &mk, None);
            }
        }
        warped = true;
    } else { drop(sg); }
    let sg = song(o);
    let own = sg.clips.iter().find(|x| x.id == id).cloned().unwrap();
    let end = to.unwrap_or(at + times.unwrap_or(4.0) * length_ticks(&sg, &own));
    drop(sg);
    let reps = o.ed.loop_clip(&id, end);
    if !reps.is_empty() && wrap {
        let sg = song(o);
        let src = sg.clips.iter().find(|x| x.id == id).cloned().unwrap();
        let speed = if is_warped(&src) { map_of(&sg).bpm_at(src.span.s) / src.wb.unwrap() } else { 1.0 };
        let beat = js_round((pick.e - pick.s) / (pick.bars * bpb) as f64);
        let post = (match wrap_v { Some(w) => js_round(w * speed), None => beat }).min(((pick.e - pick.s) / 2.0).floor());
        let shape = if alike.as_ref().map_or(0.0, |ch| alike_in(ch, pick.s, pick.e, post)) >= 0.9 { "lin" } else { "eqp" };
        drop(sg);
        if post > 0.0 { o.ed.set_fades(&reps.iter().map(|r| (r.clone(), json!([post, 0, shape, "eqp"]), Some(0.0), Some(Some(shape.to_string())))).collect::<Vec<_>>()); }
    } else if !reps.is_empty() && xf_ms > 0.0 {
        let sg = song(o);
        let src = sg.clips.iter().find(|x| x.id == id).cloned().unwrap();
        let speed = if is_warped(&src) { map_of(&sg).bpm_at(src.span.s) / src.wb.unwrap() } else { 1.0 };
        let pre = js_round(xf_ms / 1000.0 * RATE * speed).min(pick.s).min(((pick.e - pick.s) / 4.0).floor());
        drop(sg);
        if pre > 0.0 { o.ed.set_fades(&reps.iter().map(|r| (r.clone(), json!([0, 0, "eqp", "eqp"]), Some(pre), None)).collect::<Vec<_>>()); }
    }
    if !reps.is_empty() {
        let sg = song(o);
        let fc = sg.clips.iter().find(|x| x.id == id).cloned().unwrap();
        drop(sg);
        o.ed.set_fades(&[(id.clone(), json!([js_round(0.002 * RATE).min((fc.span.n / 4.0).floor()), 0, "eqp", "eqp"]), None, None)]);
    }
    let last = reps.last().cloned().unwrap_or_else(|| id.clone());
    let sg = song(o);
    let lc = sg.clips.iter().find(|x| x.id == last).cloned().unwrap();
    let fd = |k: usize, d: Value| -> Value { match &lc.fades { Some(Value::Array(f)) => f.get(k).cloned().filter(|v| !v.is_null()).unwrap_or(d), _ => d } };
    let f0 = if last == id { js_round(0.002 * RATE).min((lc.span.n / 4.0).floor()) } else { fd(0, json!(0)).as_f64().unwrap_or(0.0) };
    drop(sg);
    o.ed.set_fades(&[(last.clone(), json!([f0, js_round(0.01 * RATE).min((lc.span.n / 4.0).floor()), fd(2, json!("eqp")), "eqp"]), lc.xf, None)]);
    // ----- the words -----
    let sg = song(o);
    let at_s = sg.clips.iter().find(|x| x.id == id).unwrap().span.s;
    let proj = map_of(&sg).bpm_at(at_s);
    let mut lines = vec![format!("{} {} → {} at {}  #{}", c.name, if pick.bars == 1 { format!("bar {}", pick.bar + 1) } else { format!("bars {}-{}", pick.bar + 1, pick.bar + pick.bars) },
        track_by_id(&sg, &tr).map_or("undefined".to_string(), |x| x.name.clone()), bar(&sg, at_s), id)];
    if warped { lines.push(format!("  warped ({mode}) from its own {} BPM to {}{}", num(pick.bpm), num(r1(proj)), if pick.drift_ms > 1.0 { format!(", its {} bar lines on the grid", pick.bars + 1) } else { String::new() })); }
    let lastc = sg.clips.iter().find(|x| x.id == last).unwrap();
    let end_at = bar(&sg, js_round(lastc.end_tick));
    lines.push(format!("  {} time{} to {}{}", reps.len() + 1, if reps.is_empty() { "" } else { "s" }, end_at,
        if reps.is_empty() { String::new() } else if wrap { ", the take playing on over each seam into the repeat".to_string() } else if xf_ms > 0.0 { format!(", {} ms crossfade into each repeat", num(xf_ms)) } else { String::new() }));
    if !wrap && pick.notes.iter().any(|x| x.starts_with("cuts a tail")) { lines.push("  it cuts a tail: --wrap lets the take ring on over each seam".into()); }
    if !pick.notes.is_empty() { lines.push(format!("  seam: {}", pick.notes.join("; "))); }
    t(lines.join("\n"))
}

// ---------- loop <audio file> ----------

const AUDIO_EXT: [&str; 9] = ["wav", "wave", "aif", "aiff", "flac", "mp3", "m4a", "ogg", "caf"];
/// `AUDIO_EXT.test(file) && !file.endsWith(".togeda")`.
pub fn is_audio_file(p: &str) -> bool {
    let l = p.to_lowercase();
    !l.ends_with(".togeda") && AUDIO_EXT.iter().any(|e| l.ends_with(&format!(".{e}")))
}

/// `togeda loop <audio file> [--bars …] [--max 8] [--import <project> --pick n …]` (the file's loops, before it is in a project).
pub fn loop_file(rest: &[String], as_json: bool, agent: &str, dry: bool) -> Result<Out> {
    let a = Args::parse(rest);
    let file = resolve(a.pos.first().map_or("", |x| x));
    if !file.exists() { bail!("no file {}", a.pos.first().map_or("", |x| x)); }
    if a.has("import") {
        if !a.has("pick") { bail!("loop --import: say which loop with --pick <n> (togeda loop <file> lists them)"); }
        let project = a.str("import").unwrap_or_else(|| "true".into());
        let mut imp = vec!["import".to_string(), project.clone(), file.to_string_lossy().to_string(), "--track".into(), "new".into(), "--agent".into(), agent.into()];
        if dry { imp.push("--dry-run".into()); }
        // (the Node CLI's nested `run` keeps the --alt of this one: both calls go to the same alternative)
        let alt: Vec<String> = crate::project::current_alt().map(|a| vec!["--alt".to_string(), a]).unwrap_or_default();
        imp.extend(alt.clone());
        let done = crate::run(imp)?;
        let id = done.find('#').and_then(|i| { let r: String = done[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect(); if r.is_empty() { None } else { Some(r) } });
        let Some(id) = id.filter(|_| !dry) else { return t(done) };
        let mut pass: Vec<String> = vec![];
        for (i, x) in rest.iter().enumerate().skip(1) { if x == "--import" || rest[i - 1] == "--import" { continue; } pass.push(x.clone()); }
        let mut args = vec!["loop".to_string(), project, format!("#{id}")];
        args.extend(pass);
        args.extend(["--agent".to_string(), agent.to_string()]);
        args.extend(alt);
        let made = crate::run(args)?;
        return t(format!("{done}\n{made}"));
    }
    let max = flag_num(&a, "max", 8.0)?;
    let lengths = loop_lengths(&a)?;
    let xf = flag_num(&a, "xf", 15.0)?;
    let bpb = beats_of(&a, None)?;
    let r = loops_in(&file, None, None, lengths, xf, bpb)?;
    let top = best_loops(&r.loops, max);
    if as_json {
        return Ok(Out::Json(obj(vec![("bpm", n(r.bpm)), ("stretches", r.stretches_j.clone()), ("loops", arr(top.iter().enumerate().map(|(i, x)| loop_json(x, i + 1, None)).collect()))])));
    }
    let mut lines = vec![format!("{}: {}, {} loops found; best:", basename(&file), tempo_words(r.bpm, &r.stretches), r.loops.len())];
    lines.extend(off_grid_warning(&r.loops));
    lines.extend(top.iter().enumerate().map(|(i, x)| loop_line(x, i + 1, None)));
    lines.push(format!("make one: togeda loop {} --import <project> --pick <n>", a.pos[0]));
    t(lines.join("\n"))
}

/// An object that keeps its keys in file order.
struct OrdObj(Vec<(String, Value)>);
impl<'de> serde::Deserialize<'de> for OrdObj {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = OrdObj;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("an object") }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> std::result::Result<OrdObj, A::Error> {
                let mut v: Vec<(String, Value)> = vec![];
                while let Some((k, x)) = m.next_entry::<String, Value>()? { match v.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = x, None => v.push((k, x)) } }
                Ok(OrdObj(v))
            }
        }
        d.deserialize_map(V)
    }
}

/// The music read's `stretches` with each object's keys as togeda-render wrote them.
fn ordered_stretches(text: &str) -> crate::json::J {
    use crate::json::J;
    #[derive(serde::Deserialize)]
    struct Top { #[serde(default)] stretches: Vec<OrdObj> }
    let t: Top = serde_json::from_str(text).unwrap_or(Top { stretches: vec![] });
    J::Arr(t.stretches.into_iter().map(|o| J::Obj(o.0.into_iter().map(|(k, v)| (k, J::from_value(&v))).collect())).collect())
}

// ---------- loop --in <folder> --save <folder> ----------

/// A bext chunk (version 1, with its 8-byte header), even-sized (bwf.ts `bextChunk`), stamped now.
fn bext_chunk(description: &str, channels: usize) -> Vec<u8> {
    let history = format!("A=PCM_FLOAT,F=48000,W=32,M={},T=Togeda\r\n", if channels == 1 { "mono" } else if channels == 2 { "stereo" } else { "multi" });
    let size = 602 + history.len() + (history.len() % 2);
    let mut out = vec![0u8; 8 + size];
    let ascii = |out: &mut Vec<u8>, at: usize, text: &str, max: usize| {
        let b = text.as_bytes();
        let mut n = b.len().min(max);
        while n > 0 && n < b.len() && (b[n] & 0xc0) == 0x80 { n -= 1; }
        out[at..at + n].copy_from_slice(&b[..n]);
    };
    let secs = (now_ms() / 1000.0).floor() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    ascii(&mut out, 0, "bext", 4);
    out[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    ascii(&mut out, 8, description, 256);
    ascii(&mut out, 8 + 256, "Togeda", 32);
    ascii(&mut out, 8 + 320, &format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday), 10);
    ascii(&mut out, 8 + 330, &format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec), 8);
    out[8 + 346..8 + 348].copy_from_slice(&1u16.to_le_bytes());
    let h = history.as_bytes();
    out[8 + 602..8 + 602 + h.len()].copy_from_slice(h);
    out
}
/// togeda.ts `floatWav(chs, chunk)`: a 32-bit float WAV at 48 kHz with `chunk` before the data.
fn float_wav_with(chs: &[Vec<f32>], chunk: &[u8]) -> Vec<u8> {
    let (k, n) = (chs.len(), chs[0].len());
    let data = n * 4 * k;
    let total = 12 + 24 + chunk.len() + 8 + data;
    let mut b = Vec::with_capacity(total);
    b.extend(b"RIFF"); b.extend(((total - 8) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend((k as u16).to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend((48000u32 * 4 * k as u32).to_le_bytes()); b.extend((4 * k as u16).to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(chunk);
    b.extend(b"data"); b.extend((data as u32).to_le_bytes());
    for i in 0..n { for c in chs { b.extend(c[i].to_le_bytes()); } }
    b
}

fn walk_audio(d: &Path, to: &Path, takes: &mut Vec<std::path::PathBuf>) {
    if resolve(&d.to_string_lossy()) == resolve(&to.to_string_lossy()) { return; }
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let mut es: Vec<(String, bool)> = rd.filter_map(|e| e.ok()).map(|e| (e.file_name().to_string_lossy().to_string(), e.file_type().is_ok_and(|t| t.is_dir()))).collect();
    es.sort_by(|x, y| crate::ops_hear::locale_cmp(&x.0, &y.0));
    for (name, is_dir) in es {
        if name.starts_with('.') { continue; }
        let f = d.join(&name);
        if is_dir { walk_audio(&f, to, takes); } else if AUDIO_EXT.iter().any(|e| name.to_lowercase().ends_with(&format!(".{e}"))) { takes.push(f); }
    }
}

/// `togeda loop --in <folder> --save <folder> [--per 2] [--min 85] [--bars …] [--beats 4] [--xf 15]`: the best clean loops of
/// every take in a folder, each saved as a WAV exactly its bars long whose last --xf ms crossfades from the take's audio before
/// the loop, so it loops seamlessly; a file already saved is left alone (and the analysis is kept in the save folder).
pub fn loop_folder(rest: &[String], dry: bool) -> Result<Out> {
    let a = Args::parse(rest);
    let from = crate::ops_midi::home(&a.str("in").unwrap_or_default());
    let save = match a.flags.get("save") { Some(Some(s)) if !s.is_empty() => s.clone(), _ => bail!("loop --in: say where the loops go with --save <folder>") };
    let to = crate::ops_midi::home(&save);
    if !from.is_dir() { bail!("no folder {}", a.str("in").unwrap_or_default()); }
    let per = flag_num(&a, "per", 2.0)?;
    let min = flag_num(&a, "min", 85.0)?;
    let xf_ms = flag_num(&a, "xf", 15.0)?;
    let beats = beats_of(&a, None)?;
    let lengths = loop_lengths(&a)?;
    let mut takes: Vec<std::path::PathBuf> = vec![];
    walk_audio(&from, &to, &mut takes);
    if takes.is_empty() { bail!("no audio files in {}", a.str("in").unwrap_or_default()); }
    if !dry { std::fs::create_dir_all(&to)?; }
    // What each take gave last time, by its size and time and the options (in the save folder).
    let index_file = to.join(".togeda-loops.json");
    let opts = J::Arr(vec![n(11.0), lengths.as_ref().map_or(J::Null, |l| arr(l.iter().map(|x| n(*x as f64)).collect())), n(beats as f64), n(per), n(min), n(xf_ms)]).compact();
    let mut index: Vec<(String, J)> = match std::fs::read_to_string(&index_file).ok().and_then(|t| crate::jsonparse::parse_ordered(&t)) { Some(J::Obj(m)) => m, _ => vec![] };
    let put = |index: &mut Vec<(String, J)>, k: String, v: J| match index.iter_mut().find(|e| e.0 == k) { Some(e) => e.1 = v, None => index.push((k, v)) };
    let keep = |index: &Vec<(String, J)>| { if !dry { let _ = std::fs::write(&index_file, J::Obj(index.clone()).compact()); } };
    let rank = |f: &Path| { let e = format!(".{}", f.extension().map_or(String::new(), |x| x.to_string_lossy().to_lowercase())); [".wav", ".wave", ".aif", ".aiff", ".flac", ".caf", ".m4a", ".mp3", ".ogg"].iter().position(|x| *x == e).map_or(-1i64, |i| i as i64) };
    let stem_of = |f: &Path| { let b = basename(f); match b.rfind('.') { Some(i) => b[..i].to_string(), None => b } };
    let key_of = |f: &Path| f.parent().unwrap_or(Path::new("")).join(stem_of(f)).to_string_lossy().to_lowercase();
    let mut by_take: Vec<(String, std::path::PathBuf)> = vec![];
    let mut ranked = takes.clone();
    ranked.sort_by_key(|f| rank(f));
    for f in &ranked { let k = key_of(f); if !by_take.iter().any(|x| x.0 == k) { by_take.push((k, f.clone())); } }
    let mut lines: Vec<String> = vec![];
    let (mut saved, mut had, mut same, mut unchanged) = (0usize, 0usize, 0usize, 0usize);
    for f in &takes {
        let take = stem_of(f);
        if by_take.iter().find(|x| x.0 == key_of(f)).map(|x| &x.1) != Some(f) { same += 1; continue; }
        let md = std::fs::metadata(f)?;
        let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs() as f64 * 1000.0 + d.subsec_nanos() as f64 / 1e6);
        let size = md.len() as f64;
        let fk = resolve(&f.to_string_lossy()).to_string_lossy().to_string();
        if let Some(was) = index.iter().find(|e| e.0 == fk).map(|e| &e.1) {
            let files: Vec<String> = match was.get("files") { Some(J::Arr(l)) => l.iter().filter_map(|x| if let J::Str(t) = x { Some(t.clone()) } else { None }).collect(), _ => vec![] };
            if crate::ops_measure::nf(was, &["size"]) == Some(size) && crate::ops_measure::nf(was, &["mtime"]) == Some(mtime) && crate::ops_measure::sf(was, &["opts"]) == opts && files.iter().all(|x| to.join(x).exists()) {
                unchanged += 1; had += files.len(); continue;
            }
        }
        let entry = |files: Vec<String>| obj(vec![("size", n(size)), ("mtime", n(mtime)), ("opts", s(opts.clone())), ("files", arr(files.into_iter().map(J::Str).collect()))]);
        let mut made: Vec<String> = vec![];
        let r = (|| -> Result<()> {
            let read = loops_in(f, None, None, lengths.clone(), xf_ms, beats)?;
            let good: Vec<Loop> = best_loops(&read.loops, per).into_iter().filter(|x| x.score >= min && !x.notes.iter().any(|n| n.starts_with("its kicks drift"))).collect();
            if good.is_empty() {
                lines.push(format!("{take}: no loop scores {} or more{}", num(min), if read.loops.is_empty() { String::new() } else { format!(" (best {})", num(js_round(read.loops.iter().fold(f64::NEG_INFINITY, |m, x| m.max(x.score))))) }));
                put(&mut index, fk.clone(), entry(vec![]));
                return Ok(());
            }
            let ch = pcm_of(f)?;
            for x in &good {
                let k = read.key_at(x.s).map(|k| { let k = k.trim_end(); let l = k.to_lowercase(); if l.ends_with("major") { k[..k.len() - 5].trim_end().to_string() } else if l.ends_with("minor") { format!("{}m", k[..k.len() - 5].trim_end()) } else { k.to_string() } });
                let b1 = r1(x.bpm);
                let bpm_text = if b1.fract() == 0.0 { num(b1) } else { to_fixed(b1, 1) };
                let name = format!("{take} · {} · {} bar{} · {bpm_text} BPM{}.wav", if x.bars == 1 { format!("bar {}", x.bar + 1) } else { format!("bars {}-{}", x.bar + 1, x.bar + x.bars) }, x.bars, if x.bars > 1 { "s" } else { "" }, k.map_or(String::new(), |k| format!(" · {k}")));
                let out = to.join(name.replace(['/', '\\', ':'], "-"));
                made.push(basename(&out));
                if out.exists() { had += 1; continue; }
                if dry { lines.push(format!("would save {}  (score {})", basename(&out), num(js_round(x.score)))); continue; }
                // The end's last xf frames fade into the audio before the start, which plays on into the start itself.
                let len = x.e - x.s;
                let xf = js_round(xf_ms / 1000.0 * RATE).min(x.s).min((len / 4.0).floor()) as usize;
                let (s0, e0) = (x.s as usize, x.e as usize);
                let chs: Vec<Vec<f32>> = ch.iter().map(|c| {
                    let mut o2: Vec<f32> = c[s0..e0].to_vec();
                    let l = e0 - s0;
                    for i in 0..xf {
                        let t = (i as f64 + 0.5) / xf as f64;
                        let (out2, in2) = ((t * std::f64::consts::PI / 2.0).cos(), (t * std::f64::consts::PI / 2.0).sin());
                        o2[l - xf + i] = (c[e0 - xf + i] as f64 * out2 + c[s0 - xf + i] as f64 * in2) as f32;
                    }
                    o2
                }).collect();
                let chunk = bext_chunk(&format!("{take} bars {}-{}", x.bar + 1, x.bar + x.bars), chs.len());
                std::fs::write(&out, float_wav_with(&chs, &chunk))?;
                lines.push(format!("saved {}  (score {})", basename(&out), num(js_round(x.score))));
                saved += 1;
            }
            put(&mut index, fk.clone(), entry(made.clone()));
            Ok(())
        })();
        if let Err(e) = r {
            let m = e.to_string();
            lines.push(format!("{take}: {}", match m.find(": ") { Some(i) if !m[..i].contains(':') => m[i + 2..].to_string(), _ => m.clone() }));
            if ["no steady beat", "free time", "too short"].iter().any(|w| m.contains(w)) { put(&mut index, fk.clone(), entry(vec![])); }
        }
        if !dry && (saved + unchanged) % 20 == 0 { keep(&index); }
    }
    keep(&index);
    let nt = takes.len();
    lines.push(format!("{nt} take{}: {}{}{}{}; find them: togeda sounds --in {}", if nt > 1 { "s" } else { "" },
        if dry { "nothing saved (--dry-run)".to_string() } else { format!("{saved} loop{} saved to {save}", if saved == 1 { "" } else { "s" }) },
        if had > 0 { format!(", {had} already there") } else { String::new() },
        if unchanged > 0 { format!(", {unchanged} take{} unchanged since the last run", if unchanged > 1 { "s" } else { "" }) } else { String::new() },
        if same > 0 { format!(", {same} other format{} of the same take{} skipped", if same > 1 { "s" } else { "" }, if same > 1 { "s" } else { "" }) } else { String::new() },
        s(save).compact()));
    t(lines.join("\n"))
}
