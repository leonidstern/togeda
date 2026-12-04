//! Warp markers edited on Clip View's waveform (web ui/ClipEditor.tsx `markerAt`, `markerBeat`, `addMarker`,
//! `deleteMarker`; Live's moves). The pane shows the whole clip: its left edge is the beat the clip starts on, its
//! right edge the beat it ends on, and a marker sits where its source frame plays. Pure geometry and plans: the
//! pane (`crates/app/src/panels/clip_wave.rs`) draws them and writes the result through `Editor::set_warp_markers`.
use project::tempo::{WarpMap, WarpMarker};
use project::types::Span;

/// No segment shorter than this many beats between two markers (web warpmap.ts MIN_MARKER_BEATS).
pub const MIN_MARKER_BEATS: f64 = 1.0 / 64.0;
/// A marker's line is grabbed this many px either side (`hit::REACH`, Leo 2026-12-04, hit size).
pub const GRAB_PX: f32 = crate::hit::REACH;

/// The pane's mapping between pixels and the clip's beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    /// Pane width in px.
    pub w: f32,
    /// The beat at the pane's left edge (the clip's first beat) and how many beats the pane holds.
    pub b0: f64,
    pub beats: f64,
}

impl Geo {
    /// The pane for a clip's `span` under `map` (the clip's own markers).
    pub fn of(map: &WarpMap, span: &Span, w: f32) -> Geo {
        let b0 = map.beat(span.o);
        Geo { w, b0, beats: (map.beat(span.o + span.n) - b0).max(1e-9) }
    }
    pub fn ppb(&self) -> f64 { self.w as f64 / self.beats }
    pub fn x_of_beat(&self, b: f64) -> f32 { ((b - self.b0) * self.ppb()) as f32 }
    pub fn beat_at(&self, x: f32) -> f64 { self.b0 + x as f64 / self.ppb() }
    /// Where a source frame plays.
    pub fn x_of_frame(&self, map: &WarpMap, f: f64) -> f32 { self.x_of_beat(map.beat(f)) }
    /// The source frame playing at pixel `x`.
    pub fn frame_at(&self, map: &WarpMap, x: f32) -> f64 { map.frame(self.beat_at(x)) }
}

/// Clip View zoomed in (web ClipEditor `view`, `zoomAt`; Leo 2026-11-08, picks Z1, Z2, Z4): the part of the clip the
/// pane shows, as a beat and a length in the clip's own beats. None shows the whole clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub b0: f64, pub beats: f64 }

/// Pixels of a ruler drag (up or down) that zoom 2x (web RULER_ZOOM_PX).
pub const RULER_ZOOM_PX: f32 = 80.0;

impl Geo {
    /// The pane showing `view` of the clip (`self` is the whole clip), else the whole clip.
    pub fn within(self, view: Option<View>) -> Geo {
        match view { Some(v) => Geo { w: self.w, b0: v.b0, beats: v.beats }, None => self }
    }
}

/// `b0` for `beats` kept inside the whole clip and no shorter than `least` beats (about 4 px a sample); None when
/// it comes to the whole clip again.
pub fn view(whole: &Geo, b0: f64, beats: f64, least: f64) -> Option<View> {
    let len = beats.clamp(least.min(whole.beats), whole.beats);
    if len >= whole.beats - 1e-9 { return None; }
    let start = (b0 + (beats - len) / 2.0).clamp(whole.b0, whole.b0 + whole.beats - len);
    Some(View { b0: start, beats: len })
}

/// Zooms by `k` (over 1: in) keeping the beat under pane px `x` where it is (Cmd+scroll, a pinch, the ruler drag).
pub fn zoom_at(whole: &Geo, now: &Geo, x: f32, k: f64, least: f64) -> Option<View> {
    let at = now.beat_at(x);
    let len = now.beats / k.max(1e-6);
    let start = at - x as f64 / now.w.max(1.0) as f64 * len;
    view(whole, start, len, least)
}

/// Moves a zoomed view along by `dx` px (scroll); the whole clip stays whole.
pub fn scroll_by(whole: &Geo, now: &Geo, dx: f32, least: f64) -> Option<View> {
    if now.beats >= whole.beats - 1e-9 { return None; }
    view(whole, now.b0 + dx as f64 / now.ppb(), now.beats, least)
}

/// The ruler dragged from (x0, y0) to (x, y) on a view that was `from`: down zooms in, up out, around where the drag
/// began; sideways moves the view with the pointer (Live).
pub fn ruler_drag(whole: &Geo, from: &Geo, x0: f32, y0: f32, x: f32, y: f32, least: f64) -> Option<View> {
    let k = 2f64.powf(((y - y0) / RULER_ZOOM_PX) as f64);
    let at = from.beat_at(x0);
    let len = from.beats / k;
    view(whole, at - x as f64 / from.w.max(1.0) as f64 * len, len, least)
}

/// The marker whose line is within `GRAB_PX` of `x` (the nearest one).
pub fn hit_marker(xs: &[f32], x: f32) -> Option<usize> { nearest(xs, x).filter(|&i| (xs[i] - x).abs() <= GRAB_PX) }

/// The marker nearest `x`, however far.
pub fn nearest(xs: &[f32], x: f32) -> Option<usize> {
    xs.iter().enumerate().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map(|(i, _)| i)
}

/// A marker's new beat for a pointer that asks for `want`: between its neighbours, no segment slower than 20 BPM or
/// past 8x the project's tempo (web `markerBeat`). The marker stays put when no beat fits.
pub fn clamp_beat(wm: &[WarpMarker], i: usize, want: f64, bpm: f64, rate: f64) -> f64 {
    let m = wm[i];
    let lo = 20f64.max(bpm / 8.0) / (60.0 * rate); // beats per frame, slowest and fastest
    let hi = 999f64.min(bpm * 8.0) / (60.0 * rate);
    let (mut min, mut max) = (f64::NEG_INFINITY, f64::INFINITY);
    if i > 0 {
        let p = wm[i - 1];
        min = min.max(p.b + MIN_MARKER_BEATS).max(p.b + (m.f - p.f) * lo);
        max = max.min(p.b + (m.f - p.f) * hi);
    }
    if let Some(n) = wm.get(i + 1) {
        max = max.min(n.b - MIN_MARKER_BEATS).min(n.b - (n.f - m.f) * lo);
        min = min.max(n.b - (n.f - m.f) * hi);
    }
    if min > max { return m.b; }
    want.clamp(min, max)
}

/// The beat a pointer at `want` drags a marker to: on the grid `step` (beats), or free with Shift held (web
/// `app.snap(t, ev.shiftKey)`). Clamp it afterwards with `clamp_beat`.
pub fn snap_beat(want: f64, step: f64, free: bool) -> f64 {
    if free || !(step > 0.0) { want } else { (want / step).round() * step }
}

/// A new marker's grab of a hit: within this many px (web ClipEditor `d <= 8`).
pub const HIT_SNAP_PX: f32 = 8.0;

/// The source frame a new marker goes on for a click at pane px `x`: the nearest detected hit (a source frame in
/// `hits`) within `HIT_SNAP_PX` of it, else the frame playing under the pointer (web ClipEditor).
pub fn snap_to_hit(hits: &[f64], g: &Geo, map: &WarpMap, span: &Span, x: f32) -> f64 {
    let mut best: Option<(f32, f64)> = None;
    for &h in hits.iter().filter(|h| **h >= span.o && **h < span.o + span.n) {
        let d = (g.x_of_frame(map, h) - x).abs();
        if d <= HIT_SNAP_PX && best.is_none_or(|b| d < b.0) { best = Some((d, h)); }
    }
    best.map_or_else(|| g.frame_at(map, x), |b| b.1)
}

/// The markers with marker `i` on beat `b`.
pub fn moved(wm: &[WarpMarker], i: usize, b: f64) -> Vec<WarpMarker> {
    wm.iter().enumerate().map(|(j, m)| if j == i { WarpMarker { f: m.f, b } } else { *m }).collect()
}

/// The markers without marker `i`.
/// Marker `i` with the audio under it slid (Live's Shift-drag): it keeps its beat and plays source frame `f`, kept
/// between its neighbors' frames.
pub fn slid(wm: &[WarpMarker], i: usize, f: f64) -> Vec<WarpMarker> {
    let mut out = wm.to_vec();
    let lo = if i > 0 { wm[i - 1].f + 1.0 } else { 0.0 };
    let hi = wm.get(i + 1).map_or(f64::INFINITY, |m| m.f - 1.0);
    if let Some(m) = out.get_mut(i) { m.f = f.clamp(lo, hi.max(lo)).round(); }
    out
}
pub fn removed(wm: &[WarpMarker], i: usize) -> Vec<WarpMarker> {
    wm.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, m)| *m).collect()
}

/// A marker at source frame `f`, where it plays now, so no timing changes. As in Live the first marker comes with one
/// on the clip's start, so dragging it stretches the audio between them instead of sliding all of it. None when `f`
/// is the start or end of the sound or already has a marker.
pub fn added(wm: &[WarpMarker], map: &WarpMap, span: &Span, f: f64, src_frames: f64) -> Option<Vec<WarpMarker>> {
    let f = f.round();
    if f <= 0.0 || f >= src_frames || wm.iter().any(|w| w.f == f) { return None; }
    let o = span.o;
    let mut next = wm.to_vec();
    if !wm.iter().any(|w| w.f <= o) && o < f { next.push(WarpMarker { f: o, b: map.beat(o) }); }
    next.push(WarpMarker { f, b: map.beat(f) });
    next.sort_by(|a, b| a.f.total_cmp(&b.f));
    // Too close to a neighbor (the start marker too), it could never move: refuse rather than shift its beat.
    if next.windows(2).any(|p| p[1].b - p[0].b < MIN_MARKER_BEATS) { return None; }
    Some(next)
}

/// The clip pane's ruler: where each bar line inside a clip from tick `s` to `e` falls in a pane `w` px wide (the
/// clip fills it edge to edge), with the bar's number. Every `k`-th bar when they would sit under `min_px` apart.
pub fn bar_marks(map: &project::tempo::TempoMap, s: f64, e: f64, w: f32, min_px: f32) -> Vec<(f32, i64)> {
    if e <= s || w <= 0.0 { return vec![]; }
    let first = map.bar_at(s).ceil().max(0.0);
    let (b_end, mut out) = (map.bar_at(e), vec![]);
    let per_bar = w as f64 * map.ticks_per_bar_at(s) / (e - s);
    let step = ((min_px as f64 / per_bar.max(1e-6)).ceil().max(1.0)) as i64;
    let mut b = first;
    while b < b_end - 1e-9 && out.len() < 400 {
        let x = ((map.tick_of_bar(b) - s) / (e - s) * w as f64) as f32;
        out.push((x, b as i64 + 1));
        b += step as f64;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: f64 = 48000.0;
    fn span() -> Span { Span { t: "t".into(), s: 0.0, o: 0.0, n: 4.0 * 24000.0 } } // 4 beats at 120 BPM
    fn m(f: f64, b: f64) -> WarpMarker { WarpMarker { f, b } }

    #[test]
    fn the_ruler_numbers_the_bars_inside_the_clip() {
        let map = project::tempo::TempoMap::new(120.0, &[], RATE, (4, 4), &[]);
        let bar = project::PPQ * 4.0;
        let marks = bar_marks(&map, bar, bar * 5.0, 400.0, 20.0);
        assert_eq!(marks.iter().map(|m| m.1).collect::<Vec<_>>(), vec![2, 3, 4, 5]);
        assert_eq!(marks[1].0, 100.0);
        // close bars thin out
        assert!(bar_marks(&map, 0.0, bar * 40.0, 200.0, 20.0).len() < 20);
    }

    #[test]
    fn geo_maps_the_clip_across_the_pane() {
        let map = WarpMap::new(&[], 120.0, RATE);
        let g = Geo::of(&map, &span(), 400.0);
        assert!((g.beats - 4.0).abs() < 1e-9);
        assert_eq!(g.x_of_beat(2.0), 200.0);
        assert!((g.beat_at(100.0) - 1.0).abs() < 1e-9);
        assert!((g.frame_at(&map, 100.0) - 24000.0).abs() < 1e-6);
        assert!((g.x_of_frame(&map, 48000.0) - 200.0).abs() < 1e-3);
    }

    #[test]
    fn a_marker_moves_where_its_frame_plays() {
        let wm = [m(0.0, 0.0), m(48000.0, 2.0), m(96000.0, 4.0)];
        let map = WarpMap::new(&wm, 120.0, RATE);
        let g = Geo::of(&map, &span(), 400.0);
        let drawn = moved(&wm, 1, 1.5);
        let map2 = WarpMap::new(&drawn, 120.0, RATE);
        assert_eq!(g.x_of_frame(&map2, 48000.0), 150.0);
        assert_eq!(g.x_of_frame(&map2, 96000.0), 400.0); // the neighbours stay
    }

    #[test]
    fn hits_the_line_within_reach_else_the_nearest() {
        let xs = [10.0, 100.0, 300.0];
        assert_eq!(hit_marker(&xs, 103.5), Some(1));
        assert_eq!(hit_marker(&xs, 107.0), Some(1), "7 px off the line");
        assert_eq!(hit_marker(&xs, 110.0), None);
        assert_eq!(nearest(&xs, 250.0), Some(2));
        assert_eq!(nearest(&[], 5.0), None);
    }

    #[test]
    fn a_drag_stays_between_the_neighbours() {
        let wm = [m(0.0, 0.0), m(48000.0, 2.0), m(96000.0, 4.0)];
        let b = clamp_beat(&wm, 1, 10.0, 120.0, RATE);
        assert!(b < 4.0 && b > 3.0, "{b}");
        let b = clamp_beat(&wm, 1, -5.0, 120.0, RATE);
        assert!(b > 0.0 && b < 1.0, "{b}");
        assert_eq!(clamp_beat(&wm, 1, 2.5, 120.0, RATE), 2.5);
        // the first marker has no left neighbour
        assert!(clamp_beat(&wm, 0, -3.0, 120.0, RATE) < 0.0);
    }

    #[test]
    fn a_drag_snaps_to_the_grid_unless_shift_is_held() {
        assert_eq!(snap_beat(2.4, 0.5, false), 2.5);
        assert_eq!(snap_beat(2.4, 1.0, false), 2.0);
        assert_eq!(snap_beat(2.4, 0.5, true), 2.4);
        // snapping first, then the clamp keeps a marker between its neighbours
        let wm = [m(0.0, 0.0), m(48000.0, 2.0), m(96000.0, 4.0)];
        let b = clamp_beat(&wm, 1, snap_beat(3.99, 1.0, false), 120.0, RATE);
        assert!(b < 4.0 && b > 3.0, "{b}");
    }

    #[test]
    fn the_first_marker_brings_one_on_the_clips_start() {
        let map = WarpMap::new(&[], 120.0, RATE);
        let sp = Span { t: "t".into(), s: 0.0, o: 12000.0, n: 60000.0 };
        let next = added(&[], &map, &sp, 48000.0, 200000.0).unwrap();
        assert_eq!(next, vec![m(12000.0, 0.5), m(48000.0, 2.0)]);
        // a second one needs no start marker
        let again = added(&next, &map, &sp, 60000.0, 200000.0).unwrap();
        assert_eq!(again.len(), 3);
        assert_eq!(again[2], m(60000.0, 2.5));
    }

    #[test]
    fn nothing_added_at_the_ends_or_on_a_marker() {
        let map = WarpMap::new(&[], 120.0, RATE);
        let sp = span();
        assert!(added(&[], &map, &sp, 0.0, 96000.0).is_none());
        assert!(added(&[], &map, &sp, 96000.0, 96000.0).is_none());
        let wm = vec![m(0.0, 0.0), m(24000.0, 0.5)];
        assert!(added(&wm, &map, &sp, 24000.0, 96000.0).is_none());
    }

    #[test]
    fn a_new_marker_snaps_to_a_hit_within_eight_px() {
        let map = WarpMap::new(&[], 120.0, RATE);
        let sp = span();
        let g = Geo::of(&map, &sp, 400.0); // 1 px = 240 frames
        let hits = [24000.0, 24960.0, 96000.0]; // x = 100, 104, and one at the clip's end (outside)
        assert_eq!(snap_to_hit(&hits, &g, &map, &sp, 108.0), 24960.0); // 4 px off
        assert_eq!(snap_to_hit(&hits, &g, &map, &sp, 101.5), 24000.0); // nearer than the one at 104
        assert_eq!(snap_to_hit(&hits, &g, &map, &sp, 112.5), 27000.0); // 8.5 px from the hit at 104: where clicked
        assert_eq!(snap_to_hit(&hits, &g, &map, &sp, 150.0), 36000.0); // none near: where clicked
        assert_eq!(snap_to_hit(&hits, &g, &map, &sp, 399.5), 95880.0); // the hit at the clip's end is ignored
        assert_eq!(snap_to_hit(&[], &g, &map, &sp, 50.0), 12000.0);
    }

    #[test]
    fn removing_keeps_the_rest() {
        let wm = [m(0.0, 0.0), m(1.0, 1.0), m(2.0, 2.0)];
        assert_eq!(removed(&wm, 1), vec![m(0.0, 0.0), m(2.0, 2.0)]);
    }

    #[test]
    fn added_refuses_a_marker_too_close_to_the_start() {
        let map = WarpMap::new(&[], 120.0, RATE);
        // 30 frames past the start is 0.00125 beats: neither marker could ever move.
        assert!(added(&[], &map, &span(), 30.0, 4.0 * 24000.0).is_none());
        assert!(added(&[], &map, &span(), 24000.0, 4.0 * 24000.0).is_some());
    }

    #[test]
    fn the_clip_view_zooms_at_the_pointer_and_scrolls_inside_the_clip() {
        let map = WarpMap::new(&[], 120.0, RATE);
        let whole = Geo::of(&map, &span(), 400.0); // 4 beats
        // 2x in at the middle: beats 1 to 3.
        let v = zoom_at(&whole, &whole, 200.0, 2.0, 0.01).unwrap();
        assert!((v.b0 - 1.0).abs() < 1e-9 && (v.beats - 2.0).abs() < 1e-9, "{v:?}");
        let g = whole.within(Some(v));
        assert!((g.beat_at(200.0) - 2.0).abs() < 1e-9, "the beat under the pointer stays");
        // Out past the whole clip: whole again.
        assert_eq!(zoom_at(&whole, &g, 200.0, 0.25, 0.01), None);
        // Scrolling stops at the clip's ends.
        let s = scroll_by(&whole, &g, 1000.0, 0.01).unwrap();
        assert!((s.b0 - 2.0).abs() < 1e-9, "{s:?}");
        assert_eq!(scroll_by(&whole, &whole, 50.0, 0.01), None, "the whole clip doesn't scroll");
        // Never closer than `least`.
        let v = zoom_at(&whole, &whole, 0.0, 1000.0, 0.5).unwrap();
        assert!((v.beats - 0.5).abs() < 1e-9 && v.b0 == 0.0);
        // The ruler: 80 px down is 2x in around where the drag began.
        let v = ruler_drag(&whole, &whole, 100.0, 5.0, 100.0, 85.0, 0.01).unwrap();
        assert!((v.beats - 2.0).abs() < 1e-9 && (v.b0 - 0.5).abs() < 1e-9, "{v:?}");
    }
}

#[cfg(test)]
mod slide_tests {
    use super::*;
    #[test]
    fn shift_drag_slides_the_audio_and_stays_between_neighbors() {
        let wm = vec![WarpMarker { f: 0.0, b: 0.0 }, WarpMarker { f: 1000.0, b: 1.0 }, WarpMarker { f: 2000.0, b: 2.0 }];
        let s = slid(&wm, 1, 1200.4);
        assert_eq!((s[1].f, s[1].b), (1200.0, 1.0), "the beat stays, the frame moves");
        assert_eq!(slid(&wm, 1, 5000.0)[1].f, 1999.0, "never past the next marker");
        assert_eq!(slid(&wm, 1, -5.0)[1].f, 1.0, "nor before the one before");
    }
}
