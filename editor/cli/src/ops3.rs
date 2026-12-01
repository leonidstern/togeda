//! More commands from `togeda.ts`: fade, split (several bars, --every), the rest of `section`. Same words as the Node CLI.
use crate::args::Args;
use crate::ops::{Op, Out};
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use togeda_project::edit::{is_warped, length_ticks, map_of, src_to_ticks, ticks_to_src};
use togeda_project::tempo::PPQ;
use togeda_project::types::Clip;

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }

pub const OPS3: &[Op] = &[
    Op { name: "fade", usage: "fade <project> <#clip|track…> [--in seconds] [--out seconds] [--shape lin|eqp|fast|slow] [--in-shape …] [--out-shape …] [--xf ms [--place before|center|after] [--link auto|eqp|lin]]", write: true,
        help: "fades as the Fades dialog makes them: in and out lengths and shapes (Linear, Equal Power, Fast Start, Slow Start); --xf crossfades the edits where these clips meet their neighbors (between them when several), before, centered on or after the cut, equal power or gain (auto: gain inside one recording); a track means all its clips", run: fade },
];

const DEFAULT_FADE_FRAMES: f64 = 192.0;

/// A clip's source frame count at 48 kHz from the file (WAV headers only), None when unknown.
fn frames_of(files: &HashMap<String, f64>, c: &Clip) -> Option<f64> { c.blob.as_ref().and_then(|b| files.get(b).copied()) }

#[derive(Clone)]
struct Edit { fades: Vec<Value>, xf: Option<f64>, xs: Option<Option<String>> }

fn fades_of(c: &Clip, frames: Option<f64>) -> Vec<Value> {
    if let Some(Value::Array(a)) = &c.fades { return a.clone(); }
    vec![json!(if c.span.o > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 }),
         json!(if frames.is_some_and(|f| c.span.o + c.span.n < f) { DEFAULT_FADE_FRAMES } else { 0.0 }), json!("lin"), json!("lin")]
}
fn jf(v: &Value) -> f64 { v.as_f64().unwrap_or(0.0) }
fn warp_speed(s: &togeda_project::Song, c: &Clip) -> f64 { if is_warped(c) { map_of(s).bpm_at(c.span.s) / c.wb.unwrap() } else { 1.0 } }

fn fade(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let shape_of = |f: &str| -> Result<Option<Value>> {
        let given = a.has(f);
        let Some(v) = a.str(f).or_else(|| a.str("shape")) else { return Ok(None) };
        Ok(Some(match v.to_lowercase().as_str() {
            "lin" | "linear" => json!("lin"), "eqp" | "power" => json!("eqp"), "fast" => json!(0.5), "slow" => json!(-0.5),
            _ => bail!("--{} {v}: lin, eqp, fast or slow", if given { f } else { "shape" }),
        }))
    };
    let mut cs: Vec<Clip> = vec![];
    let mut add = |c: &Clip, cs: &mut Vec<Clip>| { if let Some(i) = cs.iter().position(|x| x.id == c.id) { cs[i] = c.clone(); } else { cs.push(c.clone()); } };
    for p in &a.pos {
        if p.starts_with('#') || sg.clips.iter().any(|c| &c.id == p) { let c = find_clip(&sg, p.strip_prefix('#').unwrap_or(p))?; add(c, &mut cs); continue; }
        let tr = find_track(&sg, p)?;
        let mut lane: Vec<&Clip> = sg.clips.iter().filter(|c| c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty()).collect();
        lane.sort_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap());
        for c in lane { if c.blob.is_some() { add(c, &mut cs); } }
    }
    if cs.is_empty() { bail!("fade: which clips (#id) or tracks"); }
    let files = crate::audio_frames(o);
    let mut next: Vec<(String, Edit)> = vec![];
    let get = |next: &Vec<(String, Edit)>, c: &Clip| -> Edit { next.iter().find(|(i, _)| *i == c.id).map(|x| x.1.clone()).unwrap_or_else(|| Edit { fades: fades_of(c, frames_of(&files, c)), xf: c.xf, xs: None }) };
    let put = |next: &mut Vec<(String, Edit)>, id: &str, e: Edit| { match next.iter().position(|(i, _)| i == id) { Some(i) => next[i].1 = e, None => next.push((id.to_string(), e)) } };
    let mut crossed = 0;
    let xf_ms = match a.str("xf") { Some(x) => Some(num_of(&x, "xf")?), None => None };
    let (mut after, mut before): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    if let Some(ms) = xf_ms {
        let place = a.str("place").unwrap_or_else(|| "before".into());
        let link = a.str("link").unwrap_or_else(|| "auto".into());
        if !["before", "center", "after"].contains(&place.as_str()) { bail!("--place {place}: before, center or after"); }
        if !["auto", "eqp", "lin"].contains(&link.as_str()) { bail!("--link {link}: auto, eqp or lin"); }
        let map = map_of(&sg);
        let len = map.tick_at(sg.rate * ms / 1000.0);
        let sel: HashSet<&String> = cs.iter().map(|c| &c.id).collect();
        let mut tracks: Vec<&String> = vec![];
        for c in &cs { if !tracks.contains(&&c.span.t) { tracks.push(&c.span.t); } }
        for tr in tracks {
            let mut lane: Vec<&Clip> = sg.clips.iter().filter(|c| &c.span.t == tr && c.lane.as_deref().unwrap_or("").is_empty() && c.blob.is_some()).collect();
            lane.sort_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap());
            let mut ends: HashMap<i64, &Clip> = HashMap::new();
            for c in &lane { ends.insert(js_round(c.end_tick) as i64, c); }
            for bc in &lane {
                let at = js_round(bc.span.s) as i64;
                let Some(ac) = [0i64, -1, 1].iter().filter_map(|d| ends.get(&(at + d))).find(|x| x.id != bc.id).copied() else { continue };
                let ok = if sel.len() > 1 { sel.contains(&ac.id) && sel.contains(&bc.id) } else { sel.contains(&ac.id) || sel.contains(&bc.id) };
                if !ok { continue; }
                let af = match frames_of(&files, ac) { None => f64::INFINITY, Some(fa) => fa - (ac.span.o + ac.span.n) };
                let back = src_to_ticks(&sg, bc, bc.span.o, 0.0);
                let fwd = if af.is_finite() { src_to_ticks(&sg, ac, af.max(0.0), ac.span.o + ac.span.n) } else { f64::INFINITY };
                let mut pre = match place.as_str() { "before" => len, "center" => len / 2.0, _ => 0.0 };
                let mut post = len - pre;
                pre = pre.min(back).min(length_ticks(&sg, ac));
                post = post.min(fwd).min(length_ticks(&sg, bc));
                if pre + post < 1.0 { continue; }
                let mut e = get(&next, bc);
                e.fades = vec![json!(ticks_to_src(&sg, bc, post, bc.span.o).max(0.0)), e.fades[1].clone(), json!("eqp"), e.fades[3].clone()];
                e.xf = Some(-ticks_to_src(&sg, bc, -pre, bc.span.o));
                e.xs = Some(if link == "auto" { None } else { Some(link.clone()) });
                put(&mut next, &bc.id, e);
                before.insert(ac.id.clone()); after.insert(bc.id.clone());
                crossed += 1;
            }
        }
    }
    let (in_shape, out_shape) = (shape_of("in-shape")?, shape_of("out-shape")?);
    let set_in = a.has("in") || in_shape.is_some();
    let set_out = a.has("out") || out_shape.is_some();
    let mut faded = 0;
    for c in &cs {
        let do_in = set_in && !after.contains(&c.id);
        let do_out = set_out && !before.contains(&c.id);
        if !do_in && !do_out { continue; }
        let mut e = get(&next, c);
        let n = c.span.n;
        let fr = |sec: f64| js_round(sec * sg.rate * warp_speed(&sg, c));
        let mut fin = if do_in && a.has("in") { fr(num_of(&a.str("in").unwrap(), "in")?) } else { jf(&e.fades[0]) };
        let mut fout = if do_out && a.has("out") { fr(num_of(&a.str("out").unwrap(), "out")?) } else { jf(&e.fades[1]) };
        if fin + fout > n { let want = fin + fout; fin = ((fin / want) * n).floor(); fout = ((fout / want) * n).floor(); }
        e.fades = vec![json!(fin), json!(fout),
            if do_in && in_shape.is_some() { in_shape.clone().unwrap() } else { e.fades[2].clone() },
            if do_out && out_shape.is_some() { out_shape.clone().unwrap() } else { e.fades[3].clone() }];
        put(&mut next, &c.id, e);
        faded += 1;
    }
    if next.is_empty() { bail!(if xf_ms.is_some() { "fade --xf: no clips meet here (a crossfade goes where one clip ends and the next starts)" } else { "fade: give --in, --out, a --shape or --xf" }); }
    drop(sg);
    let edits: Vec<(String, Value, Option<f64>, Option<Option<String>>)> = next.into_iter().map(|(id, e)| (id, Value::Array(e.fades), e.xf, e.xs)).collect();
    o.ed.set_fades(&edits);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    t([if crossed > 0 { format!("crossfaded {crossed} edit{}", plural(crossed)) } else { String::new() }, if faded > 0 { format!("faded {faded} clip{}", plural(faded)) } else { String::new() }]
        .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" and "))
}

#[allow(dead_code)]
fn unused(_: f64) -> f64 { PPQ }

// ---------- split: several bars, --from/--to, --every ----------

const MIN_PIECE: f64 = 480.0;

/// Audio clips from refs: #clip ids (or names) and tracks (all their clips, takes left out).
pub fn audio_clips_of(o: &Open, refs: &[String], what: &str) -> Result<Vec<Clip>> {
    let sg = song(o);
    let mut cs: Vec<Clip> = vec![];
    let mut add = |c: &Clip, cs: &mut Vec<Clip>| { if let Some(i) = cs.iter().position(|x| x.id == c.id) { cs[i] = c.clone(); } else { cs.push(c.clone()); } };
    for r in refs {
        if r.starts_with('#') || sg.clips.iter().any(|c| &c.id == r) { add(find_clip(&sg, r.strip_prefix('#').unwrap_or(r))?, &mut cs); continue; }
        let tr = find_track(&sg, r)?;
        let mut lane: Vec<&Clip> = sg.clips.iter().filter(|c| c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty()).collect();
        lane.sort_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap());
        for c in lane { if c.blob.is_some() && c.notes.is_none() { add(c, &mut cs); } }
    }
    for c in &cs { if c.notes.is_some() || c.blob.is_none() { bail!("{}: {what} is for audio clips", c.name); } }
    if cs.is_empty() { bail!("{what}: which clips (#id) or tracks"); }
    Ok(cs)
}

fn bar_list(sg: &togeda_project::Song, v: Option<String>) -> Result<Vec<f64>> {
    match v { None => Ok(vec![]), Some(v) if v == "true" => Ok(vec![]), Some(v) => v.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| tick(sg, x)).collect() }
}

pub fn split_cut(o: &mut Open, a: &Args) -> Result<Out> {
    if a.has("hits") { bail!("split: --hits needs togeda-render (not ported to the Rust CLI yet); --at and --every split"); }
    let sg = song(o);
    let cs = audio_clips_of(o, &a.pos, "split")?;
    let map = map_of(&sg);
    let r: Option<(f64, f64)> = if a.has("from") || a.has("to") {
        Some((match a.str("from") { Some(x) => tick(&sg, &x)?, None => 0.0 }, match a.str("to") { Some(x) => tick(&sg, &x)?, None => f64::INFINITY }))
    } else { None };
    let s = r.map_or(0.0, |r| r.0).max(cs.iter().fold(f64::INFINITY, |m, c| m.min(c.span.s)));
    let e = r.map_or(f64::INFINITY, |r| r.1).min(cs.iter().fold(f64::NEG_INFINITY, |m, c| m.max(c.end_tick)));
    if e <= s { bail!("split: --to must be after --from, inside the clips"); }
    let (ts, what): (Vec<f64>, String) = if a.has("at") {
        let ts = bar_list(&sg, a.str("at"))?;
        let w = format!("at {}", ts.iter().map(|t| bar(&sg, *t)).collect::<Vec<_>>().join(", "));
        (ts, w)
    } else {
        let every = a.str("every").unwrap();
        let g = every.to_lowercase();
        let q = g.strip_prefix("1/").and_then(|r| { let (d, t) = match r.strip_suffix('t') { Some(d) => (d, true), None => (r, false) }; if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) { Some((d.parse::<f64>().unwrap(), t)) } else { None } });
        let step = if g == "bar" { map.ticks_per_bar_at(s) } else if g == "beat" { map.beat_ticks_at(s) } else if let Some((d, t)) = q { js_round(PPQ * 4.0 / d * if t { 2.0 / 3.0 } else { 1.0 }) } else { f64::NAN };
        if !(step > 0.0) { bail!("--every {every}: bar, beat, 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t"); }
        // gridLines
        let mut out = vec![];
        let bar_start = |t: f64| map.tick_of_bar((map.bar_at(t) + 1e-9).floor());
        let mut b = bar_start(s.max(0.0));
        while b <= e {
            let tpb = map.ticks_per_bar_at(b);
            let mut t = b;
            while t < b + tpb - 0.5 && t <= e { if t >= s { out.push(js_round(t)); } t += step; }
            if !(tpb > 0.0) { break; }
            b += tpb;
        }
        (out, format!("on the {g} grid"))
    };
    // piecesAt
    let mut pieces: Vec<(String, Vec<(f64, f64)>)> = vec![];
    for c in &cs {
        let (o0, end, c0) = (c.span.o, c.span.o + c.span.n, c.span.s);
        let c1 = c0 + length_ticks(&sg, c);
        let (lo, hi) = (c0.max(r.map_or(f64::NEG_INFINITY, |r| r.0)), c1.min(r.map_or(f64::INFINITY, |r| r.1)));
        let mut frames: Vec<f64> = vec![];
        for t in &ts {
            if *t < lo || *t > hi { continue; }
            let f = js_round(o0 + ticks_to_src(&sg, c, t - c0, c.span.o));
            if f - o0 < MIN_PIECE || end - f < MIN_PIECE || frames.last().is_some_and(|l| f - l < MIN_PIECE) { continue; }
            frames.push(f);
        }
        if frames.is_empty() { continue; }
        let mut ps = vec![];
        let mut x = o0;
        for f in frames { ps.push((x, f)); x = f; }
        ps.push((x, end));
        pieces.push((c.id.clone(), ps));
    }
    if pieces.is_empty() { bail!("split: nothing to cut {what} (cuts within 10 ms of an edge are left out)"); }
    drop(sg);
    let n = pieces.len();
    let ids = o.ed.cut_into(&pieces);
    t(format!("separated {n} clip{} into {} {what}: {}", if n == 1 { "" } else { "s" }, ids.len(), ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ")))
}
