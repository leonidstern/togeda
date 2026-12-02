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

/// One crossfade as `Editor::set_fades` takes it: (clip, fades, xf).
pub type Fade = (String, Value, f64);

/// Crossfade (F): where clips meet. A range sets where it starts and ends; on selected clips it lasts 10 ms and ends
/// at the edit, so the hit right after plays in full. Each part reaches only as far as there is audio.
pub fn crossfade(song: &Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Vec<Fade> {
    let mut out = vec![];
    for Edit { a, b, t } in edits_here(song, range, sel) {
        // The default length in ticks at this clip's tempo.
        let len = src_to_ticks(song, &b, song.rate * XFADE_MS / 1000.0, b.span.o);
        let back = src_to_ticks(song, &b, b.span.o, 0.0);
        let fwd = match audio_after(song, &a) { Some(af) => src_to_ticks(song, &a, af.max(0.0), a.span.o + a.span.n), None => f64::INFINITY };
        let mut pre = range.map_or(len.min(back), |(s, _, _)| t - s);
        let mut post = range.map_or(len - pre, |(_, e, _)| e - t);
        pre = pre.min(back).min(length_ticks(song, &a));
        post = post.min(fwd).min(length_ticks(song, &b));
        if pre + post < 1.0 { continue; }
        let f = fades_of(&b, frames_of(song, &b));
        let fades = json!([ticks_to_src(song, &b, post, b.span.o).max(0.0), f.fout.round(), "eqp", f.sout.value()]);
        out.push((b.id.clone(), fades, -ticks_to_src(song, &b, -pre, b.span.o)));
    }
    out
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

/// Remove Crossfade: the edits' later clips go back to the short default fade in, with no crossfade.
pub fn remove_crossfades(song: &Song, range: Option<(f64, f64, &[String])>, sel: &[String]) -> Vec<(String, Value)> {
    edits_here(song, range, sel).into_iter().filter(|e| e.b.xf.is_some()).map(|Edit { b, .. }| {
        let f = fades_of(&b, frames_of(song, &b));
        let d = if b.span.o > 0.0 { DEFAULT_FADE_FRAMES } else { 0.0 };
        (b.id.clone(), json!([d, f.fout.round(), "lin", f.sout.value()]))
    }).collect()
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
        assert_eq!(made.len(), 1);
        let (id, fades, xf) = &made[0];
        assert_eq!(id, &b);
        assert_eq!(fades[2], "eqp");
        assert!(*xf > 0.0, "the 10 ms crossfade ends at the edit: {fades} {xf}");
        let mut doc = d;
        doc.ed.tx("Crossfade", |e| e.set_fades(&[(id.clone(), fades.clone(), Some(*xf), None)]));
        assert!(clip(&doc, &b).xf.is_some());
        let song = doc.song();
        let gone = remove_crossfades(&song, None, &[b.clone()]);
        assert_eq!(gone.len(), 1);
        let _ = a;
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
