//! More commands from `togeda.ts`: fade, split (several bars, --every), the rest of `section`. Same words as the Node CLI.
use crate::args::Args;
use crate::json::*;
use crate::ops_core::{Op, Out};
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
    Op { name: "scene", usage: "scene <project> list | from-sections | add <name> [--at n] | rename <scene> <name> | delete <scene> | <scene> --track <track> --clip <#clip> [--loop on|off] | <scene> --track <track> --clear | <scene> --to-arrangement --at <bar>", write: true,
        help: "Session View scenes (Leo 2026-11-28, \"ok do it\"): list them with their slots, make a scene per section (Make Scenes from Sections: each audio track's clip there, cut to the section), add, rename or delete one (by name or number), put an arrangement or Session clip in a slot (a copy; MIDI on MIDI tracks, audio on audio), or commit a scene to the timeline at a bar (a variant picked by launching it)", run: scene },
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
    let add = |c: &Clip, cs: &mut Vec<Clip>| { if let Some(i) = cs.iter().position(|x| x.id == c.id) { cs[i] = c.clone(); } else { cs.push(c.clone()); } };
    for p in &a.pos {
        if p.starts_with('#') || sg.clips.iter().any(|c| &c.id == p) { let c = find_clip(&sg, p.strip_prefix('#').unwrap_or(p))?; add(c, &mut cs); continue; }
        let tr = find_track(&sg, p)?;
        let mut lane: Vec<&Clip> = sg.clips.iter().map(|c| &**c).filter(|c| c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty()).collect();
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
            let mut lane: Vec<&Clip> = sg.clips.iter().map(|c| &**c).filter(|c| &c.span.t == tr && c.lane.as_deref().unwrap_or("").is_empty() && c.blob.is_some()).collect();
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


// ---------- split: several bars, --from/--to, --every ----------

const MIN_PIECE: f64 = 480.0;

/// Audio clips from refs: #clip ids (or names) and tracks (all their clips, takes left out).
pub fn audio_clips_of(o: &Open, refs: &[String], what: &str) -> Result<Vec<Clip>> {
    let sg = song(o);
    let mut cs: Vec<Clip> = vec![];
    let add = |c: &Clip, cs: &mut Vec<Clip>| { if let Some(i) = cs.iter().position(|x| x.id == c.id) { cs[i] = c.clone(); } else { cs.push(c.clone()); } };
    for r in refs {
        if r.starts_with('#') || sg.clips.iter().any(|c| &c.id == r) { add(find_clip(&sg, r.strip_prefix('#').unwrap_or(r))?, &mut cs); continue; }
        let tr = find_track(&sg, r)?;
        let mut lane: Vec<&Clip> = sg.clips.iter().map(|c| &**c).filter(|c| c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty()).collect();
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
    let sg = song(o);
    let cs = audio_clips_of(o, &a.pos, "split")?;
    let map = map_of(&sg);
    let r: Option<(f64, f64)> = if a.has("from") || a.has("to") {
        Some((match a.str("from") { Some(x) => tick(&sg, &x)?, None => 0.0 }, match a.str("to") { Some(x) => tick(&sg, &x)?, None => f64::INFINITY }))
    } else { None };
    let s = r.map_or(0.0, |r| r.0).max(cs.iter().fold(f64::INFINITY, |m, c| m.min(c.span.s)));
    let e = r.map_or(f64::INFINITY, |r| r.1).min(cs.iter().fold(f64::NEG_INFINITY, |m, c| m.max(c.end_tick)));
    if e <= s { bail!("split: --to must be after --from, inside the clips"); }
    // Where each clip is cut: one list for all (--at, --every), or per track (--hits: each track's own, or the lead's).
    let mut per: HashMap<String, Vec<f64>> = HashMap::new();
    let mut lead: Option<String> = None;
    let (ts, what): (Vec<f64>, String) = if a.has("at") {
        let ts = bar_list(&sg, a.str("at"))?;
        let w = format!("at {}", ts.iter().map(|t| bar(&sg, *t)).collect::<Vec<_>>().join(", "));
        (ts, w)
    } else if a.has("hits") {
        let mut tracks: Vec<String> = vec![];
        for c in &cs { if !tracks.contains(&c.span.t) { tracks.push(c.span.t.clone()); } }
        lead = match a.str("lead") { Some(l) => Some(find_track(&sg, &l)?.id.clone()), None => None };
        if lead.as_ref().is_some_and(|l| !tracks.contains(l)) { bail!("--lead must be one of the tracks split"); }
        let sens = match a.str("sensitivity") { Some(v) => num_of(&v, "sensitivity")?.clamp(0.0, 100.0) / 100.0, None => 0.5 };
        let hits = crate::hits::hits_in(o, &sg, &tracks, s, e)?;
        let (add, remove) = (bar_list(&sg, a.str("add"))?, bar_list(&sg, a.str("remove"))?);
        let tol = crate::hits::ticks_for(&sg, s, crate::hits::RATE * 0.03);
        let pre = crate::hits::ticks_for(&sg, s, crate::hits::PRE_HIT);
        for t in lead.as_ref().map_or(tracks.clone(), |l| vec![l.clone()]) {
            let found = crate::hits::cuts(&hits, Some(&t), sens, tol, s, e);
            per.insert(t, crate::hits::edit_hits(found, &add, &remove, tol).into_iter().map(|x| x - pre).collect());
        }
        let n: usize = per.values().map(Vec::len).sum();
        let lead_name = lead.as_ref().and_then(|l| togeda_project::edit::find_track(&sg, l)).map(|t| t.name.clone()).unwrap_or_default();
        (vec![], format!("at {n} hit{}{}", if n == 1 { "" } else { "s" }, if lead.is_some() { format!(" of {lead_name}, the same places on each track") } else { String::new() }))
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
        let at = if a.has("hits") { per.get(lead.as_ref().unwrap_or(&c.span.t)).map_or(&[][..], Vec::as_slice) } else { &ts[..] };
        for t in at {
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


// ---------- scene ----------

fn scene_slot<'a>(s: &'a togeda_project::Song, track: &str, sc: &str) -> Option<&'a togeda_project::types::SessionClip> {
    let id = s.session.slots.get(&format!("{track}/{sc}"))?;
    s.session.clips.iter().find(|c| &c.id == id)
}
fn scene_name(n: &str) -> String { if n.is_empty() { "(no name)".into() } else { n.into() } }
fn scene_list_text(s: &togeda_project::Song) -> String {
    if s.session.scenes.is_empty() { return "no scenes".into(); }
    s.session.scenes.iter().enumerate().map(|(i, sc)| {
        let slots: Vec<String> = s.tracks.iter().filter_map(|t| scene_slot(s, &t.id, &sc.id).map(|c| format!("{}: {} #{}", t.name, c.name, c.id))).collect();
        format!("{} {}{}", i + 1, scene_name(&sc.name), if slots.is_empty() { "  (empty)".to_string() } else { format!("  {}", slots.join(" \u{b7} ")) })
    }).collect::<Vec<_>>().join("\n")
}

fn scene(o: &mut Open, a: &Args) -> Result<Out> {
    let mut pos = a.pos.clone();
    let verb = if pos.is_empty() { None } else { Some(pos.remove(0)) };
    let rest = pos;
    let scene_of = |s: &togeda_project::Song, r: &str| -> Result<togeda_project::types::SceneRow> {
        let list = &s.session.scenes;
        let n = js_number(r);
        let by_idx = n.fract() == 0.0 && n >= 1.0 && n <= list.len() as f64 && !list.iter().any(|x| x.name == r);
        let sc = if by_idx { list.get(n as usize - 1) } else { list.iter().find(|x| x.name.to_lowercase() == r.to_lowercase()) };
        match sc {
            Some(x) => Ok(x.clone()),
            None => bail!("no scene \"{r}\": {}", if list.is_empty() { "none yet (scene <project> add <name> or from-sections)".to_string() } else { list.iter().enumerate().map(|(i, x)| format!("{} {}", i + 1, scene_name(&x.name))).collect::<Vec<_>>().join(", ") }),
        }
    };
    let verb = verb.unwrap_or_default();
    if verb.is_empty() || verb == "list" {
        o.read_only = true;
        let s = song(o);
        if crate::json_out() {
            let rows = s.session.scenes.iter().map(|sc| obj(vec![("id", J::Str(sc.id.clone())), ("name", J::Str(sc.name.clone())),
                ("slots", arr(s.tracks.iter().filter_map(|t| scene_slot(&s, &t.id, &sc.id).map(|c| obj(vec![("track", J::Str(t.name.clone())), ("clip", J::Str(c.id.clone())), ("name", J::Str(c.name.clone()))]))).collect()))])).collect();
            return Ok(Out::Json(arr(rows)));
        }
        return t(scene_list_text(&s));
    }
    if verb == "from-sections" {
        let made = from_sections(o)?;
        let s = song(o);
        return t(format!("made {made} scene{} from the project's sections (each track's clip there, MIDI with the notes heard there)\n{}", if made == 1 { "" } else { "s" }, scene_list_text(&s)));
    }
    if verb == "add" {
        let name = rest.join(" ");
        let at = match a.str("at") { Some(v) => Some((num_of(&v, "at")? - 1.0).max(0.0) as usize), None => None };
        let id = o.ed.add_scene(&name, at, true);
        let s = song(o);
        let idx = s.session.scenes.iter().position(|x| x.id == id).map_or(0, |i| i + 1);
        return t(format!("scene {} added ({idx})", if name.is_empty() { "(no name)".into() } else { name }));
    }
    if verb == "rename" {
        let (r, nm) = (rest.first().cloned().unwrap_or_default(), rest.get(1..).unwrap_or(&[]).join(" "));
        let sc = scene_of(&song(o), &r)?;
        o.ed.rename_scene(&sc.id, &nm);
        return t(format!("scene {r} is {nm}"));
    }
    if verb == "delete" {
        let r = rest.join(" ");
        let sc = scene_of(&song(o), &r)?;
        o.ed.delete_scenes(&[sc.id.clone()]);
        return t(format!("scene {} deleted", if sc.name.is_empty() { r } else { sc.name }));
    }
    let r = std::iter::once(verb.clone()).chain(rest.iter().cloned()).collect::<Vec<_>>().join(" ");
    let sg = song(o);
    let sc = scene_of(&sg, &r)?;
    if a.has("to-arrangement") {
        let at = tick(&sg, &a.str("at").unwrap_or_else(|| "1".into()))?;
        let order: Vec<&str> = sg.tracks.iter().map(|t| t.id.as_str()).collect();
        let mut clips: Vec<&togeda_project::types::SessionClip> = sg.session.slots.values().filter_map(|id| sg.session.clips.iter().find(|c| &c.id == id)).filter(|c| c.scene == sc.id && order.contains(&c.track.as_str())).collect();
        clips.sort_by_key(|c| order.iter().position(|x| *x == c.track).unwrap_or(0));
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        let made = o.ed.to_arrangement_ids(&ids, at);
        let sg = song(o);
        return t(format!("{} at {}: {} clip{} on the timeline (what lay under them went, as Paste does)", if sc.name.is_empty() { "the scene".to_string() } else { sc.name.clone() }, bar(&sg, at), made.len(), if made.len() == 1 { "" } else { "s" }));
    }
    let Some(tr) = a.str("track") else { bail!("scene <project> <scene> --track <track> --clip <#clip> (or --clear), or --to-arrangement --at <bar>") };
    let tk = find_track(&sg, &tr)?.clone();
    if a.has("clear") {
        let Some(c) = scene_slot(&sg, &tk.id, &sc.id).cloned() else { return t(format!("{} in {} was empty", tk.name, sc.name)) };
        o.ed.delete_slot_clips(&[c.id], true);
        return t(format!("{} in {} cleared", tk.name, sc.name));
    }
    let cref = a.str("clip").map(|c| c.trim_start_matches('#').to_string()).unwrap_or_default();
    if cref.is_empty() { bail!("--clip <#clip>: an arrangement clip (info) or a Session clip (scene list)"); }
    let id: Option<String> = if sg.session.clips.iter().any(|x| x.id == cref) {
        o.ed.place_slot(&cref, &tk.id, &sc.id, true)
    } else {
        let c = find_clip(&sg, &cref)?.clone();
        if let Some(there) = scene_slot(&sg, &tk.id, &sc.id) { o.ed.delete_slot_clips(&[there.id.clone()], false); }
        let nm = if c.name.is_empty() { tk.name.clone() } else { c.name.clone() };
        if let Some(ns) = &c.notes {
            let a0 = c.span.o / o.ed.midi_frames_per_tick();
            let len = length_ticks(&sg, &c);
            let notes: Vec<togeda_project::types::Note> = ns.iter().filter(|n| n.t >= a0 && n.t < a0 + len).map(|n| togeda_project::types::Note { t: n.t - a0, ..n.clone() }).collect();
            o.ed.add_slot_midi(&tk.id, &sc.id, len, &nm, &notes, Some(len), true)
        } else {
            let mut n = togeda_project::edit::NewSlotClip::audio(&tk.id, &sc.id, c.blob.as_deref().unwrap_or(""), c.span.n, &nm);
            n.blob = c.blob.clone(); n.offset = c.span.o; n.ch = c.ch; n.gain_db = c.gain_db; n.warp = c.warp.clone(); n.wb = c.wb; n.wm = c.wm.clone();
            o.ed.add_slot_clip(n, true)
        }
    };
    let s2 = song(o);
    let Some(id) = id.filter(|id| s2.session.clips.iter().any(|x| &x.id == id)) else { bail!("{} can't take that clip in {} (MIDI on MIDI tracks, audio on audio tracks; or it's protected)", tk.name, sc.name) };
    if let Some(l) = a.flags.get("loop") {
        let on = match l { None => true, Some(v) => v == "on" };
        o.ed.set_slot_clip(&id, togeda_project::edit::SlotFields { r#loop: Some(on), ..Default::default() });
    }
    let s3 = song(o);
    t(format!("{} in {}: {} #{}", tk.name, sc.name, s3.session.clips.iter().find(|x| x.id == id).map_or("", |x| x.name.as_str()), id))
}

/// Scenes from Sections (session.ts fromSections): a scene per section, each track's clip there cut to it.
fn from_sections(o: &mut Open) -> Result<usize> {
    let sg = song(o);
    if sg.tracks.iter().any(|t| !t.lanes.is_empty()) { bail!("scene from-sections: tracks with takes aren't ported to the Rust CLI yet"); }
    let end = song_end(&sg);
    let fpt = o.ed.midi_frames_per_tick();
    let mut made = 0;
    let first = sg.session.scenes.len();
    for sec in &sg.sections {
        let (s0, e0) = (sec.start, sec.end.unwrap_or(f64::INFINITY).min(end));
        if e0 <= s0 { continue; }
        let at = first + made;
        let scene = o.ed.add_scene(if sec.key == "all" { "Whole Project" } else { &sec.name }, Some(at), false);
        made += 1;
        for tr in &sg.tracks {
            let mut best: Option<(&Clip, f64, f64)> = None;
            for c in sg.clips.iter().filter(|c| c.span.t == tr.id && c.lane.as_deref().unwrap_or("").is_empty()) {
                let (st, en) = (s0.max(c.span.s), e0.min(c.span.s + length_ticks(&sg, c)));
                if en > st && best.map_or(true, |b| (en - st) > (b.2 - b.1)) { best = Some((c, st, en)); }
            }
            let Some((c, bs, be)) = best else { continue };
            let nm = if c.name.is_empty() { tr.name.clone() } else { c.name.clone() };
            if let Some(ns) = &c.notes {
                if !tr.midi { continue; }
                let (lo, hi) = (bs - c.span.s + c.span.o / fpt, be - c.span.s + c.span.o / fpt);
                let notes: Vec<togeda_project::types::Note> = togeda_project::edit::notes_in_range(ns, c.ml, lo, hi).into_iter().map(|n| togeda_project::types::Note { t: n.t - lo + (bs - s0), ..n }).collect();
                o.ed.add_slot_midi(&tr.id, &scene, e0 - s0, &nm, &notes, Some(e0 - s0), false);
                continue;
            }
            if tr.midi { continue; }
            let off = c.span.o + ticks_to_src(&sg, c, bs - c.span.s, c.span.o);
            let n = ticks_to_src(&sg, c, be - bs, off).min(c.span.o + c.span.n - off);
            if n <= 0.0 { continue; }
            let mut sl = togeda_project::edit::NewSlotClip::audio(&tr.id, &scene, c.blob.as_deref().unwrap_or(""), n, &nm);
            sl.blob = c.blob.clone(); sl.offset = off; sl.ch = c.ch; sl.gain_db = c.gain_db; sl.len = Some(e0 - s0); sl.warp = c.warp.clone(); sl.wb = c.wb; sl.wm = c.wm.clone();
            o.ed.add_slot_clip(sl, false);
        }
    }
    if made > 0 { o.ed.commit(); }
    Ok(made)
}
