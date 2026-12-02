//! Quantize Audio (Pro Tools' Beat Detective, Logic's audio quantize; web quantize.ts, model.ts sliceAudio and
//! setWarpMarkers, main.tsx pinHits): the hits in a range, from one lead track or all of them, moved onto the grid
//! with the same cuts on every track so a multitrack kit stays in phase. Slices cuts the audio at each hit and moves
//! the pieces; Warp Markers pins each hit with a marker instead.
use super::*;
use crate::tempo::{WarpMap, WarpMarker, MAX_MARKERS};
use crate::types::Warp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method { Slices, Warp }

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub method: Method,
    /// The track whose hits decide, or None for the hits of all of them.
    pub lead: Option<String>,
    /// The grid step in ticks (a quarter is 960).
    pub grid: f64,
    /// 0 to 1: how far each hit moves toward its grid line.
    pub strength: f64,
    /// 0 to 1: how late every other grid line sits (1: a triplet feel).
    pub swing: f64,
    /// 0 to 1: how quiet a hit may be and still count (1: the quietest).
    pub sensitivity: f64,
    /// Slices: fill the gaps the moves leave and crossfade every cut.
    pub fill: bool,
    /// The crossfade at each cut, ms.
    pub xfade_ms: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { method: Method::Slices, lead: None, grid: PPQ / 4.0, strength: 1.0, swing: 0.0, sensitivity: 0.5, fill: true, xfade_ms: 5.0 }
    }
}

/// A cut and where it goes (ticks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move { pub from: f64, pub to: f64 }

/// Where a hit at tick t goes: the nearest grid line counted from its bar, every other line late by `swing` thirds
/// of a step, then moved `strength` of the way.
pub fn target(t: f64, bar_start: f64, s: &Settings) -> f64 {
    let g = s.grid;
    let k0 = ((t - bar_start) / g).floor() as i64;
    let line = |k: i64| bar_start + k as f64 * g + if k % 2 != 0 { s.swing * g / 3.0 } else { 0.0 };
    let mut best = line(k0);
    for k in [k0 - 1, k0 + 1] { if (line(k) - t).abs() < (best - t).abs() { best = line(k); } }
    js_round(t + (best - t) * s.strength.clamp(0.0, 1.0))
}

/// The moves for a range: each cut and where it goes, in order. A cut whose target would land on or before the one
/// before it is left out, so pieces never swap places.
pub fn moves(points: &[f64], bar_start: impl Fn(f64) -> f64, s: &Settings) -> Vec<Move> {
    let mut out: Vec<Move> = vec![];
    for &p in points {
        let to = target(p, bar_start(p), s);
        if out.last().is_some_and(|l| to <= l.to) { continue; }
        out.push(Move { from: p, to });
    }
    out
}

/// The start of the bar tick t is in.
pub fn bar_start(song: &Song, t: f64) -> f64 { let m = map_of(song); m.tick_of_bar((m.bar_at(t.max(0.0)) + 1e-9).floor()) }

struct Piece { id: String, src: std::rc::Rc<Clip>, s: f64, o: f64, n: f64, prev: Option<usize> }

impl Editor {
    /// Slices (model.ts sliceAudio): the audio on `tracks` between s and e cut at each move's `from` and each piece
    /// moved by its distance; where pieces of one clip now meet, an overlap is trimmed, a gap filled from earlier
    /// audio (`fill`) and the cut crossfaded over `xf` frames. Returns the clips made.
    pub fn slice_audio(&mut self, tracks: &[String], s: f64, e: f64, mv: &[Move], fill: bool, xf: f64) -> Vec<String> {
        let tracks = self.open_tracks(tracks);
        let mut bounds = vec![(s, 0.0)];
        bounds.extend(mv.iter().filter(|m| m.from > s && m.from < e).map(|m| (m.from, m.to - m.from)));
        bounds.push((e, 0.0));
        let d_of = |x: f64| { let mut d = 0.0; for &(at, dd) in &bounds { if at > x { break; } d = dd; } d };
        let song = self.song();
        let mut made = vec![];
        for t in &tracks {
            let mut pieces: Vec<Piece> = vec![];
            let clips: Vec<std::rc::Rc<Clip>> = song.clips.iter().filter(|c| c.lane.is_none() && &c.span.t == t && c.blob.is_some() && !c.lock)
                .map(|c| std::rc::Rc::new((**c).clone())).collect();
            for c in clips {
                let (c0, c1) = (c.span.s, c.span.s + length_ticks(&song, &c));
                if c1 <= s || c0 >= e { continue; }
                let mut edges = vec![c0];
                edges.extend(bounds.iter().map(|b| b.0).filter(|&x| x > c0 && x < c1));
                edges.push(c1);
                if edges.len() == 2 && d_of(c0) == 0.0 { continue; }
                let mut prev: Option<usize> = None;
                for k in 0..edges.len() - 1 {
                    let (a, b, last) = (edges[k], edges[k + 1], k + 2 == edges.len());
                    let off = if k > 0 { ticks_to_src(&song, &c, a - c0, c.span.o) } else { 0.0 };
                    let end = if last { c.span.n } else { ticks_to_src(&song, &c, b - c0, c.span.o) };
                    let n = end - off;
                    if n <= 0.0 { continue; }
                    let at = a + d_of(a);
                    let fades = match &c.fades {
                        Some(Value::Array(f)) if f.len() >= 4 => Some(Value::Array(vec![
                            if k == 0 { f[0].clone() } else { Value::from(0) }, if last { f[1].clone() } else { Value::from(0) }, f[2].clone(), f[3].clone(),
                        ])),
                        _ => None,
                    };
                    let id = if k == 0 {
                        let span = Span { s: at, o: c.span.o, n, t: c.span.t.clone() };
                        let m = self.clip(&c.id).unwrap();
                        m.insert("span", self.stored(&c.id, &span)).unwrap();
                        if let Some(f) = &fades { m.insert("fades", lv(f)).unwrap(); }
                        c.id.clone()
                    } else {
                        let id = self.add_clip(NewClip { track: t.clone(), tick: at, blob: c.blob.clone(), frames: n, name: c.name.clone(), offset: c.span.o + off, lane: None, ch: c.ch }, false);
                        self.copy_sound(&id, &c, false);
                        if let (Some(f), Some(m)) = (&fades, self.clip(&id)) { m.insert("fades", lv(f)).unwrap(); }
                        made.push(id.clone());
                        id
                    };
                    pieces.push(Piece { id, src: c.clone(), s: at, o: c.span.o + off, n, prev });
                    prev = Some(pieces.len() - 1);
                }
            }
            // Where neighbours from one clip now meet: trim an overlap, fill a gap, crossfade the cut.
            let as_clip = |p: &Piece| -> Clip { let mut c = (*p.src).clone(); c.span.s = p.s; c.span.o = p.o; c.span.n = p.n; c };
            for bi in 0..pieces.len() {
                let Some(ai) = pieces[bi].prev else { continue };
                let a_end = pieces[ai].s + src_to_ticks(&song, &as_clip(&pieces[ai]), pieces[ai].n, pieces[ai].o);
                if pieces[bi].s < a_end - 0.5 {
                    let ac = as_clip(&pieces[ai]);
                    pieces[ai].n = ticks_to_src(&song, &ac, pieces[bi].s - pieces[ai].s, ac.span.o).max(1.0);
                    let span = as_clip(&pieces[ai]).span;
                    if let Some(m) = self.clip(&pieces[ai].id) { m.insert("span", self.stored(&pieces[ai].id, &span)).unwrap(); }
                } else if fill && pieces[bi].s > a_end + 0.5 {
                    let bc = as_clip(&pieces[bi]);
                    let gap = pieces[bi].s - a_end;
                    let want = ticks_to_src(&song, &bc, gap, (bc.span.o - ticks_to_src(&song, &bc, gap, bc.span.o)).max(0.0));
                    let need = bc.span.o.min(want.max(0.0));
                    if need > 0.0 {
                        let back = src_to_ticks(&song, &bc, need, bc.span.o - need);
                        let b = &mut pieces[bi];
                        b.s = js_round(b.s - back); b.o -= need; b.n += need;
                        let span = as_clip(&pieces[bi]).span;
                        if let Some(m) = self.clip(&pieces[bi].id) { m.insert("span", self.stored(&pieces[bi].id, &span)).unwrap(); }
                    }
                }
                if fill && xf > 0.0 {
                    let x = xf.min(pieces[bi].o).min((pieces[ai].n / 2.0).floor());
                    if x > 0.0 {
                        if let Some(m) = self.clip(&pieces[bi].id) {
                            let (fout, sout) = match getv(&m, "fades") {
                                Some(LoroValue::List(l)) if l.len() >= 4 => (l[1].clone(), l[3].clone()),
                                _ => (LoroValue::from(0), LoroValue::from("eqp")),
                            };
                            m.insert("fades", llist(vec![LoroValue::from(0), fout, LoroValue::from("eqp"), sout])).unwrap();
                            m.insert("xf", lnum(x)).unwrap();
                        }
                    }
                }
            }
        }
        self.commit();
        made
    }

    /// Replaces a warped clip's markers (model.ts setWarpMarkers, warpEdit): the clip keeps the same beats of its
    /// audio in view; only the keys that change are written.
    pub fn set_warp_markers(&mut self, id: &str, next: &[WarpMarker], src_frames: Option<f64>) {
        if self.free(&[id.to_string()]).is_empty() { return; }
        self.keep_takes(&[id.to_string()]);
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == id).cloned() else { return };
        if !is_warped(&c) { return; }
        let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let old = WarpMap::new(&c.wm, c.wb.unwrap(), rate);
        let mut wm: Vec<WarpMarker> = next.to_vec();
        wm.sort_by(|a, b| a.f.total_cmp(&b.f));
        wm.truncate(MAX_MARKERS);
        let map = WarpMap::new(&wm, c.wb.unwrap(), rate);
        let (b0, b1) = (old.beat(c.span.o), old.beat(c.span.o + c.span.n));
        let (mut s, mut o) = (c.span.s, js_round(map.frame(b0)));
        if o < 0.0 { s += js_round((map.beat(0.0) - b0) * PPQ); o = 0.0; }
        let mut end = js_round(map.frame(b1));
        if let Some(n) = src_frames { end = end.min(n); }
        let Some(m) = self.clip(id) else { return };
        let keep: std::collections::HashMap<String, f64> = wm.iter().map(|w| (format!("wm:{}", w.f), w.b)).collect();
        for k in m.keys().map(|k| k.to_string()).collect::<Vec<_>>() { if k.starts_with("wm:") && !keep.contains_key(&k) { m.delete(&k).unwrap(); } }
        for (k, b) in &keep { m.insert(k, lnum(*b)).unwrap(); }
        m.insert("span", self.stored(id, &Span { s, o, n: (end - o).max(1.0), t: c.span.t.clone() })).unwrap();
        self.commit();
    }

    /// Warp Markers (main.tsx pinHits): on each clip in the range, a marker at every cut with its beat where the cut
    /// goes, and one at each edge of the range (or the clip) so the audio outside stays put. A clip that isn't warped
    /// is warped first at the tempo where it starts (Beats), so it plays as before.
    pub fn pin_hits(&mut self, tracks: &[String], s: f64, e: f64, mv: &[Move], src_frames: impl Fn(&str) -> Option<f64>) {
        let song = self.song();
        let ids: Vec<String> = song.clips.iter().filter(|c| c.lane.is_none() && c.blob.is_some() && tracks.contains(&c.span.t) && !c.lock).map(|c| c.id.clone()).collect();
        for id in ids {
            let song = self.song();
            let Some(c0) = song.clips.iter().find(|c| c.id == id).cloned() else { continue };
            let (a0, a1) = (c0.span.s, c0.span.s + length_ticks(&song, &c0));
            if a1 <= s || a0 >= e { continue; }
            let inside: Vec<&Move> = mv.iter().filter(|m| m.from > s.max(a0) && m.from < e.min(a1)).collect();
            if inside.is_empty() { continue; }
            if !is_warped(&c0) {
                let w = c0.warp.clone().map(|w| Warp { on: true, ..w }).unwrap_or(Warp { on: true, mode: "beats".into(), transpose: 0.0, formants: false });
                self.set_warp(&id, &w, Some(map_of(&song).bpm_at(a0)));
            }
            let song = self.song();
            let Some(c) = song.clips.iter().find(|c| c.id == id).cloned() else { continue };
            if !is_warped(&c) { continue; }
            let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
            let w = WarpMap::new(&c.wm, c.wb.unwrap(), rate);
            let src_at = |t: f64| c.span.o + ticks_to_src(&song, &c, t - a0, c.span.o);
            let b0 = w.beat(c.span.o);
            let beat_of = |t: f64| b0 + (t - a0) / PPQ;
            let (lo, hi) = (s.max(a0), e.min(a1));
            let (f_lo, f_hi) = (src_at(lo), src_at(hi));
            let mut next: Vec<WarpMarker> = c.wm.iter().copied().filter(|m| m.f < f_lo || m.f > f_hi).collect();
            next.push(WarpMarker { f: js_round(f_lo), b: beat_of(lo) });
            next.push(WarpMarker { f: js_round(f_hi), b: beat_of(hi) });
            for m in &inside { next.push(WarpMarker { f: js_round(src_at(m.from)), b: beat_of(m.to) }); }
            let frames = c.blob.as_deref().and_then(&src_frames);
            self.set_warp_markers(&id, &next, frames);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_go_to_the_nearest_line_with_strength_and_swing() {
        let s = Settings::default(); // sixteenths, 240 ticks
        assert_eq!(target(250.0, 0.0, &s), 240.0);
        assert_eq!(target(250.0, 0.0, &Settings { strength: 0.5, ..s.clone() }), 245.0);
        // Swing 1: every other sixteenth a third of a step late (240 → 320).
        assert_eq!(target(310.0, 0.0, &Settings { swing: 1.0, ..s.clone() }), 320.0);
        // Two hits to the same line: the second is left out.
        assert_eq!(moves(&[230.0, 250.0, 500.0], |_| 0.0, &s), vec![Move { from: 230.0, to: 240.0 }, Move { from: 500.0, to: 480.0 }]);
    }

    // The rest of web/scripts/quantize-test.mjs.
    #[test]
    fn the_grid_counts_from_the_bar_and_swing_moves_only_off_beats() {
        let (s16, bar) = (PPQ / 4.0, 4.0 * PPQ);
        let hard = Settings { grid: s16, strength: 1.0, swing: 0.0, ..Settings::default() };
        assert_eq!(target(s16 * 5.0 + 30.0, 0.0, &hard), s16 * 5.0);
        assert_eq!(target(s16 * 5.0 - 30.0, 0.0, &hard), s16 * 5.0);
        assert_eq!(target(s16 * 5.0 + 40.0, 0.0, &Settings { strength: 0.0, ..hard.clone() }), s16 * 5.0 + 40.0, "0% leaves it");
        assert_eq!(target(bar + 110.0, bar + 100.0, &Settings { grid: PPQ, ..hard.clone() }), bar + 100.0, "a 7/8 bar off the quarter grid");
        let sw = Settings { grid: PPQ / 2.0, swing: 1.0, ..hard.clone() };
        assert_eq!(target(PPQ / 2.0 + 5.0, 0.0, &sw), PPQ / 2.0 + PPQ / 6.0, "full swing puts the off-beat 8th on the triplet");
        assert_eq!(target(PPQ + 5.0, 0.0, &sw), PPQ, "swing leaves the on-beat 8th");
        assert_eq!(target(PPQ / 2.0 + PPQ / 6.0 + 3.0, 0.0, &sw), PPQ / 2.0 + PPQ / 6.0);
        let crowd = moves(&[100.0, 130.0], |_| 0.0, &Settings { grid: PPQ, ..hard.clone() });
        assert_eq!(crowd, vec![Move { from: 100.0, to: 0.0 }], "the second of two cuts on one line is left out");
        let mv = moves(&[10.0, 500.0, 990.0, 1500.0, 2000.0], |_| 0.0, &hard);
        assert!(mv.windows(2).all(|w| w[1].to > w[0].to), "moves are in order");
    }
}
