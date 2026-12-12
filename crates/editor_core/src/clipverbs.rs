//! Clip verbs of Pro Tools' Edit menu that need no audio: Crossfade, Remove Crossfade, Trim Clip ▸ (to Selection,
//! Start or End to the insert line, End to Next, Start to Previous), Lock Clips (Time Lock) and the numbers behind
//! Normalize and Reverse. Each plans edits from the song and gives them back; the timeline writes them as one named
//! Undo step. Web main.tsx `crossfade`, `removeCrossfades`, `trimToRange`, `trimToEdit`, `trimToNeighbor`, `movable`,
//! clipTools.ts, cutting.ts. Nothing here draws.
use crate::clipprops::{fades_of, frames_of, DEFAULT_FADE_FRAMES};
use project::edit::{length_ticks, src_to_ticks, ticks_to_src};
use project::types::{Clip, Span};
use project::Song;
use serde_json::{json, Value};

/// A crossfade is 10 ms up to each edit when the selection is clips (Pro Tools' default).
pub const XFADE_MS: f64 = 10.0;

/// Lock Clips (Pro Tools' Time Lock, Leo 2026-10-29): a locked clip can't be moved, nudged or trimmed. Returns the
/// clips that may change and how many were refused.
pub fn movable(song: &Song, ids: &[String]) -> (Vec<String>, usize) {
    let locked = |id: &String| song.clips.iter().any(|c| &c.id == id && c.lock);
    let ok: Vec<String> = ids.iter().filter(|i| !locked(i)).cloned().collect();
    let n = ids.len() - ok.len();
    (ok, n)
}
/// What the status line says when locked clips stayed.
pub fn locked_words(n: usize) -> String {
    format!("{n} locked clip{} stayed: Lock Clip in the Clip menu unlocks {}", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" })
}

fn audio(c: &Clip) -> bool { c.blob.is_some() && c.notes.is_none() }

/// Frames of a clip's file after the clip's end; None when the file's length isn't known.
pub(crate) fn audio_after(song: &Song, c: &Clip) -> Option<f64> { frames_of(song, c).map(|f| f - (c.span.o + c.span.n)) }

/// The clip's span cut to the ticks [s, e): None when nothing is left or nothing changes (web `trimmed`).
pub fn trimmed(song: &Song, c: &Clip, s: f64, e: f64) -> Option<Span> {
    let (c0, c1) = (c.span.s, c.span.s + length_ticks(song, c));
    let (a, b) = (s.max(c0), e.min(c1));
    if b - a < 1.0 || (a == c0 && b == c1) { return None; }
    let off = if a > c0 { ticks_to_src(song, c, a - c0, c.span.o) } else { 0.0 };
    let end = if b < c1 { ticks_to_src(song, c, b - c0, c.span.o) } else { c.span.n };
    (end - off > 0.0).then(|| Span { s: a, o: c.span.o + off, n: end - off, ..c.span.clone() })
}

/// A clip's span to play ticks [a, b), reaching past its edges as far as its file has audio (web `spanTo`).
pub fn span_to(song: &Song, c: &Clip, a: f64, b: f64) -> Option<Span> {
    let c0 = c.span.s;
    let frames = frames_of(song, c).unwrap_or(c.span.o + c.span.n);
    let (mut o, mut s0) = (c.span.o, c0);
    if a < c0 {
        let back = o.min(-ticks_to_src(song, c, a - c0, c.span.o));
        o -= back;
        s0 = c0 - src_to_ticks(song, c, back, o);
    } else if a > c0 {
        o += ticks_to_src(song, c, a - c0, c.span.o);
        s0 = a;
    }
    let n = (frames - o).min(ticks_to_src(song, c, b - s0, o));
    if n < 1.0 { return None; }
    let span = Span { s: s0.round(), o, n, ..c.span.clone() };
    if span == c.span { None } else { Some(span) }
}

/// Trim to Selection (Option+Shift+T): the clips the range touches lose what lies outside it.
pub fn trim_to_range(song: &Song, clips: &[&Clip], s: f64, e: f64) -> Vec<(String, Span)> {
    clips.iter().filter_map(|c| trimmed(song, c, s, e).map(|sp| (c.id.clone(), sp))).collect()
}
/// Trim Start / End to Insert Line: the clip's start (or end) moves to `at`.
pub fn trim_to_edge(song: &Song, clips: &[&Clip], at: f64, start: bool) -> Vec<(String, Span)> {
    clips.iter().filter_map(|c| (if start { trimmed(song, c, at, f64::INFINITY) } else { trimmed(song, c, f64::NEG_INFINITY, at) }).map(|sp| (c.id.clone(), sp))).collect()
}
/// Trim End to Next Clip / Start to Previous Clip: each clip meets its neighbor in its lane. Returns the new spans and
/// how many ran out of audio before they met.
pub fn trim_to_neighbor(song: &Song, clips: &[&Clip], next: bool) -> (Vec<(String, Span)>, usize) {
    let mut short = 0;
    let mut out = vec![];
    for c in clips {
        let mates = song.clips.iter().filter(|m| m.id != c.id && m.span.t == c.span.t && m.lane == c.lane && m.notes.is_none() == c.notes.is_none());
        if next {
            // The next clip starts at or after this one's start (its end may overlap a clip that starts inside it).
            let to = mates.filter(|m| m.span.s > c.span.s).map(|m| m.span.s).fold(f64::INFINITY, f64::min);
            if !to.is_finite() { continue; }
            if let Some(span) = span_to(song, c, c.span.s, to) {
                let moved = Clip { span: span.clone(), ..(*c).clone() };
                if span.s + length_ticks(song, &moved) < to - 1.0 { short += 1; }
                out.push((c.id.clone(), span));
            }
        } else {
            let to = mates.map(|m| m.span.s + length_ticks(song, m)).filter(|e| *e <= c.span.s + 1.0).fold(f64::NEG_INFINITY, f64::max);
            if !to.is_finite() { continue; }
            if let Some(span) = span_to(song, c, to, c.span.s + length_ticks(song, c)) {
                if span.s > to + 1.0 { short += 1; }
                out.push((c.id.clone(), span));
            }
        }
    }
    (out, short)
}

/// Close Gaps (Pro Tools' Close Clip Gaps, web `closeGaps`): on each track's lane, every picked clip reaches the start
/// of the next one (or the next one reaches back to it when the first one's file ends too soon). Overlaps close too.
/// (clip, new span) for `set_span`; the caller crossfades the new edits.
pub fn close_gaps(song: &Song, clips: &[&Clip]) -> Vec<(String, Span)> {
    use std::collections::BTreeMap;
    let mut lanes: BTreeMap<(String, String), Vec<&Clip>> = BTreeMap::new();
    for c in clips.iter().filter(|c| c.notes.is_none()) { lanes.entry((c.span.t.clone(), c.lane.clone().unwrap_or_default())).or_default().push(c); }
    let mut out: Vec<(String, Span)> = vec![];
    for cs in lanes.values_mut() {
        cs.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
        for w in cs.windows(2) {
            let (a, b) = (w[0], w[1]);
            let end = a.span.s + length_ticks(song, a);
            if (b.span.s - end).abs() < 1.0 { continue; }
            let mut span = span_to(song, a, a.span.s, b.span.s);
            // The first clip's file ends too soon: the next one reaches back instead.
            let fits = span.as_ref().is_some_and(|sp| (sp.s + length_ticks(song, &Clip { span: sp.clone(), ..(*a).clone() }) - b.span.s).abs() <= 1.0);
            if !fits {
                if let Some(back) = span_to(song, b, end, b.span.s + length_ticks(song, b)) {
                    if (back.s - end).abs() <= 1.0 { out.push((b.id.clone(), back)); span = None; }
                }
            }
            if let Some(sp) = span { out.push((a.id.clone(), sp)); }
        }
    }
    out
}

/// Two clips end to end on a track's main lane: `a` before the edit, `b` after it, at tick `t`.
#[derive(Clone, Debug)]
pub struct Edit { pub a: Clip, pub b: Clip, pub t: f64 }

/// Every edit on these tracks (web `edits`).
pub fn edits(song: &Song, tracks: &[String]) -> Vec<Edit> {
    let cs: Vec<&Clip> = song.clips.iter().map(|c| &**c).filter(|c| c.lane.is_none() && audio(c) && tracks.contains(&c.span.t)).collect();
    let mut ends: std::collections::HashMap<(String, i64), &Clip> = std::collections::HashMap::new();
    for c in &cs { ends.insert((c.span.t.clone(), (c.span.s + length_ticks(song, c)).round() as i64), c); }
    let mut out = vec![];
    for b in &cs {
        let at = b.span.s.round() as i64;
        if let Some(a) = [0, -1, 1].iter().find_map(|d| ends.get(&(b.span.t.clone(), at + d)).filter(|x| x.id != b.id)) {
            out.push(Edit { a: (**a).clone(), b: (*b).clone(), t: b.span.s });
        }
    }
    out
}

/// The edits a crossfade command works on: inside the range, or next to the selected clips (between them when there
/// are several).
pub fn edits_here(song: &Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Vec<Edit> {
    let tracks: Vec<String> = match range {
        Some((_, _, t)) => t.to_vec(),
        None => { let mut v: Vec<String> = song.clips.iter().filter(|c| sel.contains(&c.id)).map(|c| c.span.t.clone()).collect(); v.sort(); v.dedup(); v }
    };
    edits(song, &tracks).into_iter().filter(|e| match range {
        Some((s, en, _)) => e.t >= s && e.t <= en,
        None => if sel.len() > 1 { sel.contains(&e.a.id) && sel.contains(&e.b.id) } else { sel.contains(&e.a.id) || sel.contains(&e.b.id) },
    }).collect()
}

/// One clip's fades as `Editor::set_fades` takes them: (clip, fades, xf).
pub type Fade = (String, Value, Option<f64>);

/// One crossfade to write, in ticks (#849): `a` ends where `b` starts; `b` starts `pre` early and keeps fading in
/// `post` past the edit; `a` fades out over its last `out` (it plays on past the edit as far as its file has audio,
/// up to the end of `b`'s fade-in: project edit/xfade.rs).
#[derive(Clone, Debug)]
pub struct XPlan { pub a: Clip, pub b: Clip, pub pre: f64, pub post: f64, pub out: f64 }

/// Plans as `set_fades` rows: the clip after gets `xf` and its fade-in, the clip before its fade-out; a clip in two
/// plans (between two edits) gets both ends. Each clip's other end and shapes stay.
pub fn xrows(song: &Song, plans: &[XPlan]) -> Vec<Fade> {
    let mut order: Vec<String> = vec![];
    let mut at: std::collections::HashMap<String, (crate::clipprops::Fades, Option<f64>, Clip)> = std::collections::HashMap::new();
    let mut get = |c: &Clip, order: &mut Vec<String>| { if !at.contains_key(&c.id) { order.push(c.id.clone()); at.insert(c.id.clone(), (fades_of(c, frames_of(song, c)), c.xf, c.clone())); } };
    for p in plans { get(&p.b, &mut order); get(&p.a, &mut order); }
    for p in plans {
        let e = at.get_mut(&p.b.id).unwrap();
        let b = &e.2;
        e.0.fin = ticks_to_src(song, b, p.post.max(0.0), b.span.o).clamp(0.0, b.span.n).round();
        e.0.fout = e.0.fout.min(b.span.n - e.0.fin);
        e.1 = Some((-ticks_to_src(song, b, -p.pre.max(0.0), b.span.o)).max(0.0).round());
        let e = at.get_mut(&p.a.id).unwrap();
        let a = &e.2;
        e.0.fout = (-ticks_to_src(song, a, -p.out.max(0.0), a.span.o + a.span.n)).clamp(0.0, a.span.n).round();
        e.0.fin = e.0.fin.min(a.span.n - e.0.fout);
    }
    order.into_iter().map(|id| { let (f, xf, _) = at.remove(&id).unwrap(); (id, f.value(), xf) }).collect()
}

/// Crossfade (F, Cmd+Option+F in the Live set): where clips meet. On selected clips it lasts 10 ms and ends at the
/// edit, so the hit right after plays in full. A range is the crossfade (#849): the clip before fades out over the
/// range's part before the edit and the clip after fades in over its part after it, each reaching across the edit as
/// far as its file has audio. Gives `set_fades` rows for both clips of each edit.
pub fn crossfade(song: &Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Vec<Fade> {
    let mut plans = vec![];
    for Edit { a, b, t } in edits_here(song, range, sel) {
        // The default length in ticks at this clip's tempo.
        let len = src_to_ticks(song, &b, song.rate * XFADE_MS / 1000.0, b.span.o);
        let back = src_to_ticks(song, &b, b.span.o, 0.0);
        let fwd = match audio_after(song, &a) { Some(af) => src_to_ticks(song, &a, af.max(0.0), a.span.o + a.span.n), None => f64::INFINITY };
        let (la, lb) = (length_ticks(song, &a), length_ticks(song, &b));
        let (pre, post, out) = match range {
            Some((s, e, _)) => { let out = (t - s).clamp(0.0, la); (out.min(back), (e - t).clamp(0.0, lb), out) }
            None => { let pre = len.min(back).min(la); let post = (len - len.min(back)).min(fwd).min(lb); (pre, post, pre) }
        };
        if pre + post + out < 1.0 { continue; }
        plans.push(XPlan { a, b, pre, post, out });
    }
    xrows(song, &plans)
}

/// A micro crossfade's whole length (#848): where two audio clips sit end to end after a move, half before the edit,
/// half after, as far as each file has audio.
pub const MICRO_MS: f64 = 4.0;

/// The crossfades a move or copy makes by itself (#848), as `set_fades` rows: `placed` are the clips now where the
/// hand put them (`after`), `before` the song before the move. Where a placed audio clip lies over the end of one
/// that stays, that overlap becomes the crossfade (the clip under it plays on, fading out, while the placed one fades
/// in); over its start, likewise the other way round. Where a placed clip meets one end to end (also each end of a
/// clip it was dropped inside), a 4 ms equal power crossfade. Main lanes only; clips moved together keep the fades
/// between them.
pub fn auto_crossfades(before: &Song, after: &Song, placed: &[String]) -> Vec<Fade> {
    let moved: std::collections::HashSet<&str> = placed.iter().map(String::as_str).collect();
    let here = |c: &Clip| c.lane.is_none() && audio(c);
    let find = |id: &str| after.clips.iter().find(|c| c.id == id).map(|c| (**c).clone());
    let mut plans: Vec<XPlan> = vec![];
    let mut done: std::collections::HashSet<(String, String)> = Default::default();
    for m in after.clips.iter().filter(|c| moved.contains(c.id.as_str()) && here(c)) {
        let (m0, m1) = (m.span.s, m.span.s + length_ticks(after, m));
        for e in before.clips.iter().filter(|e| e.span.t == m.span.t && here(e) && !moved.contains(e.id.as_str())) {
            let (e0, e1) = (e.span.s, e.span.s + length_ticks(before, e));
            if e1 <= m0 + 2.0 || e0 >= m1 - 2.0 { continue; }
            // Covered whole: gone. Dropped inside it: its two pieces meet the placed clip end to end (below).
            let Some(ea) = find(&e.id) else { continue };
            if e0 < m0 - 2.0 && e1 <= m1 + 2.0 {
                let lb = length_ticks(after, m);
                plans.push(XPlan { a: ea.clone(), b: (**m).clone(), pre: 0.0, post: (e1 - m0).min(lb), out: 0.0 });
                done.insert((ea.id.clone(), m.id.clone()));
            } else if e0 >= m0 - 2.0 && e1 > m1 + 2.0 {
                let la = length_ticks(after, m);
                let back = src_to_ticks(after, &ea, ea.span.o, 0.0);
                let ov = (m1 - e0).min(la);
                plans.push(XPlan { a: (**m).clone(), b: ea.clone(), pre: ov.min(back), post: 0.0, out: ov });
                done.insert((m.id.clone(), ea.id.clone()));
            }
        }
    }
    let ids: Vec<String> = after.clips.iter().filter(|c| moved.contains(c.id.as_str())).map(|c| c.span.t.clone()).collect();
    for Edit { a, b, .. } in edits(after, &ids) {
        if !(moved.contains(a.id.as_str()) ^ moved.contains(b.id.as_str())) || done.contains(&(a.id.clone(), b.id.clone())) { continue; }
        let len = src_to_ticks(after, &b, after.rate * MICRO_MS / 1000.0, b.span.o);
        let back = src_to_ticks(after, &b, b.span.o, 0.0);
        let fwd = audio_after(after, &a).map_or(f64::INFINITY, |af| src_to_ticks(after, &a, af.max(0.0), a.span.o + a.span.n));
        let (la, lb) = (length_ticks(after, &a), length_ticks(after, &b));
        let pre = (len / 2.0).min(back).min(la);
        let post = (len - pre).min(fwd).min(lb);
        let pre = (len - post).min(back).min(la);
        if pre + post < 1.0 { continue; }
        plans.push(XPlan { a, b, pre, post, out: pre });
    }
    xrows(after, &plans)
}

/// Short fades on new audio clips (#847): dropped or imported files and pasted pieces start and end with the same
/// 4 ms fades as a cut edge (`DEFAULT_FADE_FRAMES`), stored as the clip's own so they show and can be changed. A longer
/// fade a pasted clip brings stays, a crossfade's start too; a clip too short for both gets half its length each.
/// `set_fades` rows.
pub fn micro_fades(song: &Song, ids: &[String]) -> Vec<Fade> {
    song.clips.iter().filter(|c| ids.contains(&c.id) && audio(c)).filter_map(|c| {
        let f = fades_of(c, frames_of(song, c));
        let half = (c.span.n / 2.0).floor();
        let fin = if c.xf.is_some() { f.fin } else { f.fin.max(DEFAULT_FADE_FRAMES.min(half)) };
        let fout = f.fout.max(DEFAULT_FADE_FRAMES.min(half)).min((c.span.n - fin).max(0.0));
        if c.fades.is_some() && fin == f.fin && fout == f.fout { return None; }
        Some((c.id.clone(), json!([fin, fout, f.sin.value(), f.sout.value()]), c.xf))
    }).collect()
}

/// F on a range with no edit in it (Pro Tools' Crossfade With No Dialog): clips that start in it fade in to its end,
/// clips that end in it fade out from its start. (clip, fades) for `set_fades` with the clip's own `xf` kept.
pub fn fade_range(song: &Song, s: f64, e: f64, tracks: &[String]) -> Vec<(String, Value, Option<f64>)> {
    let mut out = vec![];
    for c in song.clips.iter().filter(|c| c.lane.is_none() && audio(c) && tracks.contains(&c.span.t)) {
        let (cs, ce) = (c.span.s, c.span.s + length_ticks(song, c));
        let f = fades_of(c, frames_of(song, c));
        let (mut fin, mut fout) = (f.fin, f.fout);
        if cs >= s && cs < e { fin = ticks_to_src(song, c, ce.min(e) - cs, c.span.o); }
        if ce > s && ce <= e { fout = c.span.n - ticks_to_src(song, c, s.max(cs) - cs, c.span.o); }
        if fin == f.fin && fout == f.fout { continue; }
        if fin + fout > c.span.n { if fin != f.fin { fin = c.span.n - fout } else { fout = c.span.n - fin } }
        out.push((c.id.clone(), json!([fin.max(0.0), fout.max(0.0), f.sin.value(), f.sout.value()]), c.xf));
    }
    out
}

/// Remove Crossfade: the edits' later clips go back to the short default fade in, with no crossfade, and the clips
/// before them to the short default fade out. Rows for `set_fades` (the clip before keeps its own `xf`).
pub fn remove_crossfades(song: &Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Vec<Fade> {
    let mut out = vec![];
    for Edit { a, b, .. } in edits_here(song, range, sel).into_iter().filter(|e| e.b.xf.is_some()) {
        let f = fades_of(&b, frames_of(song, &b));
        let d = if b.span.o > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 };
        out.push((b.id.clone(), json!([d, f.fout.round(), "lin", f.sout.value()]), None));
        let g = fades_of(&a, frames_of(song, &a));
        let d = if audio_after(song, &a).is_some_and(|x| x > 0.0) { DEFAULT_FADE_FRAMES.min(a.span.n - g.fin) } else { 0.0 };
        out.push((a.id.clone(), json!([g.fin.round(), d, g.sin.value(), "lin"]), a.xf));
    }
    out
}

/// Normalize's gains: each clip to the peak, or the loudest of them with the rest keeping their balance. Clamped to
/// -60..+36 dB; a silent clip keeps its gain.
pub fn normal_gains(gains: &[f64], peaks: &[f64], target: f64, each: bool) -> Vec<f64> {
    let clamp = |db: f64| (db.clamp(-60.0, 36.0) * 10.0).round() / 10.0;
    let loudest = gains.iter().zip(peaks).filter(|(_, p)| p.is_finite()).map(|(g, p)| g + p).fold(f64::NEG_INFINITY, f64::max);
    gains.iter().zip(peaks).map(|(g, p)| {
        if !p.is_finite() || !loudest.is_finite() { return *g; }
        if each { clamp(target - p) } else { clamp(g + target - loudest) }
    }).collect()
}
/// A clip's peak in dB over the part it plays, from a file's levels (the peak of every `block` frames at 48 kHz); the
/// clip's own gain is not in it. -inf when silent or when the levels don't reach it.
pub fn peak_db(levels: &[f32], block: f64, c: &Clip) -> f64 {
    let (a, b) = ((c.span.o / block).floor().max(0.0) as usize, ((c.span.o + c.span.n) / block).ceil() as usize);
    let peak = levels.iter().take(b).skip(a).fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 0.0 { 20.0 * (peak as f64).log10() } else { f64::NEG_INFINITY }
}

/// Points of a gain line or warp markers: (source frame, dB or beat).
pub type Points = Vec<(f64, f64)>;

/// Where a reversed clip plays from: the file's frames [lo, hi) written backwards as a new file, so a place f in the
/// old file is at hi - f in the new one. (new offset, mirrored gain points, mirrored warp markers (frame, beat)).
pub fn reversed_place(c: &Clip, lo: f64, hi: f64) -> (f64, Points, Points) {
    let at = |f: f64| hi - f;
    // The line's value at both edges stays (points outside [lo, hi] go with the cut-off audio).
    let mut gp: Vec<(f64, f64)> = c.gp.iter().filter(|(f, _)| *f > lo && *f < hi).map(|(f, db)| (at(*f), *db)).collect();
    if !c.gp.is_empty() { gp.push((at(lo), gain_at(&c.gp, lo))); gp.push((at(hi), gain_at(&c.gp, hi))); }
    gp.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let inside: Vec<_> = c.wm.iter().filter(|w| w.f >= lo && w.f <= hi).collect();
    let k = match (inside.first(), inside.last()) { (Some(a), Some(b)) => a.b + b.b, _ => 0.0 };
    let mut wm: Vec<(f64, f64)> = inside.iter().map(|w| (at(w.f), k - w.b)).collect();
    wm.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    (at(c.span.o + c.span.n), gp, wm)
}
/// A gain line's dB at source frame `f`: straight between points, held before the first and after the last.
fn gain_at(gp: &[(f64, f64)], f: f64) -> f64 {
    let mut pts = gp.to_vec();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    match pts.iter().position(|p| p.0 >= f) {
        None => pts.last().map_or(0.0, |p| p.1),
        Some(0) => pts[0].1,
        Some(i) => { let (a, b) = (pts[i - 1], pts[i]); if b.0 == a.0 { b.1 } else { a.1 + (b.1 - a.1) * (f - a.0) / (b.0 - a.0) } }
    }
}
/// The handles Reverse keeps either side of the clip's audio (2 s at 48 kHz) so it can still be trimmed.
pub const HANDLE: f64 = 96_000.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;
    use project::PPQ;

    /// A project whose first audio clip is split in two, end to end.
    fn split() -> (tempfile::TempDir, EditDoc, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Verbs").unwrap().togeda;
        let mut d = EditDoc::open(&path, "t").unwrap();
        let c = d.song().clips.iter().find(|c| c.notes.is_none()).unwrap().clone();
        let at = c.span.s + PPQ * 4.0;
        let right = d.ed.tx("Split", |e| e.split(&[c.id.clone()], at));
        (dir, d, c.id.clone(), right[0].clone())
    }
    fn clip(d: &EditDoc, id: &str) -> Clip { (**d.song().clips.iter().find(|c| c.id == id).unwrap()).clone() }

    #[test]
    fn crossfade_overlaps_the_edit_and_remove_undoes_it() {
        let (_d, d, a, b) = split();
        let song = d.song();
        let made = crossfade(&song, None, &[a.clone(), b.clone()]);
        assert_eq!(made.len(), 2, "both clips of the edit: {made:?}");
        let (id, fades, xf) = &made[0];
        assert_eq!(id, &b);
        assert!(xf.is_some_and(|x| x > 0.0), "the 10 ms crossfade ends at the edit: {fades} {xf:?}");
        assert_eq!(made[1].0, a);
        assert_eq!(made[1].1[1].as_f64(), *xf, "the clip before fades out over the same part");
        let mut doc = d;
        let rows: Vec<_> = made.iter().map(|(i, f, x)| (i.clone(), f.clone(), *x, None)).collect();
        doc.ed.tx("Crossfade", |e| e.set_fades(&rows));
        assert!(clip(&doc, &b).xf.is_some());
        let song = doc.song();
        let gone = remove_crossfades(&song, None, &[b.clone()]);
        assert_eq!(gone.len(), 2);
        assert_eq!(gone[0].2, None, "the crossfade goes");
    }

    /// The crossfade (as `project::edit::crossfades` reads it) into clip `b`.
    fn cross(d: &EditDoc, b: &str) -> project::edit::Cross { project::edit::crossfades(&d.song()).into_iter().find(|x| x.1 == b).expect("a crossfade into b").2 }

    // #848: a clip dragged over the end of another crossfades over the overlap, in the move's own Undo step.
    #[test]
    fn a_move_over_a_clip_crossfades_the_overlap() {
        let (_d, mut d, a, b) = split();
        let t = clip(&d, &b).span.s;
        d.move_clips(&[b.clone()], 1.0, 0, false);
        let into = |d: &EditDoc| project::edit::crossfades(&d.song()).into_iter().filter(|x| x.1 == b).count();
        assert_eq!(into(&d), 0, "apart: no crossfade");
        d.move_clips(&[b.clone()], -2.0, 0, false);
        let x = cross(&d, &b);
        assert!((x.edit - (t - PPQ)).abs() <= 2.0, "the clip before is cut where the moved one starts: {x:?}");
        assert!((x.fin.0 - x.edit).abs() <= 1.0 && (x.fin.1 - t).abs() <= 2.0, "it fades in over the overlap: {x:?}");
        assert!((x.out.1 - t).abs() <= 2.0, "the clip before plays on over the overlap, fading out: {x:?}");
        assert_eq!(d.undo().as_deref(), Some("Move Clips"));
        assert!(into(&d) == 0 && clip(&d, &b).span.s == t + PPQ, "one Undo step takes the move and its crossfade");
        let _ = a;
    }

    // #848: clips dropped end to end get a 4 ms crossfade, half each side of the edit.
    #[test]
    fn clips_dropped_end_to_end_get_a_micro_crossfade() {
        let (_d, mut d, _a, b) = split();
        let t = clip(&d, &b).span.s;
        d.move_clips(&[b.clone()], 1.0, 0, false);
        d.move_clips(&[b.clone()], -1.0, 0, false);
        let song = d.song();
        let len = src_to_ticks(&song, &clip(&d, &b), song.rate * MICRO_MS / 1000.0, clip(&d, &b).span.o);
        let x = cross(&d, &b);
        assert_eq!(x.edit, t);
        assert!((x.fin.1 - x.out.0 - len).abs() <= 2.0 && x.out.0 < t && x.fin.1 > t, "4 ms across the edit: {x:?} {len}");
        // A MIDI clip moved next to another gets none.
        let midi: Vec<String> = song.clips.iter().filter(|c| c.notes.is_some()).map(|c| c.id.clone()).collect();
        assert!(auto_crossfades(&song, &song, &midi).is_empty());
    }

    // #849: Cmd+Option+F over a selection across two clips crossfades over the whole selection on both clips.
    #[test]
    fn a_range_is_the_crossfade_on_both_clips() {
        let (_d, mut d, a, b) = split();
        let t = clip(&d, &b).span.s;
        let tracks = vec![clip(&d, &a).span.t.clone()];
        let rows = crossfade(&d.song(), Some((t - PPQ, t + 2.0 * PPQ, &tracks)), &[]);
        let rows: Vec<_> = rows.into_iter().map(|(i, f, x)| (i, f, x, None)).collect();
        d.ed.tx("Crossfade", |e| e.set_fades(&rows));
        let x = cross(&d, &b);
        assert_eq!(x.edit, t);
        assert!((x.out.0 - (t - PPQ)).abs() <= 1.0 && (x.out.1 - (t + 2.0 * PPQ)).abs() <= 1.0, "the clip before fades out over the range: {x:?}");
        assert!((x.fin.0 - (t - PPQ)).abs() <= 1.0 && (x.fin.1 - (t + 2.0 * PPQ)).abs() <= 1.0, "the clip after fades in over it: {x:?}");
        // The clip after has no audio before its start: it fades in over the range's part after the edit, and the clip
        // before still fades out from the range's start (it used to make only the fade-in).
        let (_d2, mut d, a, b) = split();
        let mut sp = clip(&d, &b).span.clone();
        sp.o = 0.0;
        d.ed.tx("Slip", |e| e.set_span(&b, sp, true));
        let rows = crossfade(&d.song(), Some((t - PPQ, t + PPQ, &tracks)), &[]);
        assert_eq!(rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>(), vec![b.clone(), a.clone()]);
        let rows: Vec<_> = rows.into_iter().map(|(i, f, x)| (i, f, x, None)).collect();
        d.ed.tx("Crossfade", |e| e.set_fades(&rows));
        let x = cross(&d, &b);
        assert!((x.out.0 - (t - PPQ)).abs() <= 1.0, "the clip before fades out from the range's start: {x:?}");
        assert!((x.fin.0 - t).abs() <= 1.0 && (x.fin.1 - (t + PPQ)).abs() <= 1.0, "the clip after fades in from the edit: {x:?}");
    }

    #[test]
    fn trims_reach_the_edge_and_a_neighbor() {
        let (_d, d, a, b) = split();
        let song = d.song();
        let (ca, cb) = (clip(&d, &a), clip(&d, &b));
        // The start moves up to the insert line, the audio stays.
        let at = cb.span.s + PPQ;
        let t = trim_to_edge(&song, &[&cb], at, true);
        assert_eq!(t[0].1.s, at);
        assert_eq!(t[0].1.o, cb.span.o + ticks_to_src(&song, &cb, PPQ, cb.span.o));
        // A range inside the clip cuts both ends.
        let r = trim_to_range(&song, &[&ca], ca.span.s + PPQ, ca.span.s + 2.0 * PPQ);
        assert_eq!((r[0].1.s, r[0].1.n > 0.0), (ca.span.s + PPQ, true));
        // Nothing to do when the range holds the whole clip.
        assert!(trim_to_range(&song, &[&ca], 0.0, 1e9).is_empty());
        // The first clip's end reaches the second's start: already there, nothing changes.
        assert!(trim_to_neighbor(&song, &[&ca], true).0.is_empty());
    }

    #[test]
    fn close_gaps_makes_each_clip_meet_the_next() {
        let (_d, mut d, a, b) = split();
        let cb = clip(&d, &b);
        let mut moved = cb.span.clone();
        moved.s += PPQ * 2.0;
        d.ed.tx("Move", |e| e.set_span(&b, moved.clone(), true));
        let song = d.song();
        let (ca, cb) = (clip(&d, &a), clip(&d, &b));
        let list = close_gaps(&song, &[&ca, &cb]);
        assert_eq!(list.len(), 1, "one gap, one clip changes: {list:?}");
        let (id, span) = &list[0];
        let after = if id == &a { Clip { span: span.clone(), ..ca.clone() } } else { Clip { span: span.clone(), ..cb.clone() } };
        let (left, right) = if id == &a { (&after, &cb) } else { (&ca, &after) };
        assert!((left.span.s + length_ticks(&song, left) - right.span.s).abs() <= 1.0, "they meet now");
    }

    #[test]
    fn locked_clips_stay() {
        let (_d, mut d, a, b) = split();
        d.ed.tx("Lock Clip", |e| e.set_clip_look(&[a.clone()], None, None, Some(true)));
        let song = d.song();
        let (ok, n) = movable(&song, &[a.clone(), b.clone()]);
        assert_eq!((ok, n), (vec![b], 1));
        assert!(locked_words(1).starts_with("1 locked clip stayed"));
    }

    #[test]
    fn heal_joins_pieces_of_one_recording() {
        let (_d, mut d, a, b) = split();
        let left = d.ed.tx("Heal", |e| e.heal(&[a.clone(), b.clone()]));
        assert_eq!(left, vec![a.clone()]);
        let whole = clip(&d, &a);
        assert!(d.song().clips.iter().all(|c| c.id != b));
        assert_eq!(whole.span.n, clip_n_before(&whole));
        // A second heal has nothing to join.
        assert!(d.ed.tx("Heal", |e| e.heal(&[a.clone()])).is_empty());
    }
    fn clip_n_before(c: &Clip) -> f64 { c.span.n }

    #[test]
    fn normalize_sets_gain_to_the_peak() {
        assert_eq!(normal_gains(&[0.0], &[-7.0], -1.0, true), vec![6.0]);
        // Two clips: the loudest reaches the target, the other keeps its balance.
        assert_eq!(normal_gains(&[0.0, 0.0], &[-10.0, -4.0], -1.0, false), vec![3.0, 3.0]);
        assert_eq!(normal_gains(&[2.0], &[f64::NEG_INFINITY], -1.0, true), vec![2.0]);
        let mut c = Clip { ..(*split().1.song().clips[0]).clone() };
        c.span.o = 0.0; c.span.n = 256.0;
        let lv = [0.5f32, 0.25, 1.0];
        assert!((peak_db(&lv, 128.0, &c) - 20.0 * 0.5f64.log10()).abs() < 1e-9);
    }

    #[test]
    fn a_reversed_place_mirrors_the_file() {
        let (_d, d, a, _b) = split();
        let c = clip(&d, &a);
        let (o, _, _) = reversed_place(&c, 0.0, c.span.o + c.span.n + 1000.0);
        assert_eq!(o, 1000.0);
    }
}
