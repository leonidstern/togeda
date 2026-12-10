//! Moving around (guide 05 "Moving around", web main.tsx `zoomTo`, `fitSong`, `zoomToSelection`, `zoomOut`, the
//! Back/Forward One Bar keys and Follow Playback): the view's numbers after a zoom key, a fit or a page turn, and the
//! bar the playhead goes to. Beats (quarter notes) and pixels per beat (`ppb`); no window in here.
use project::tempo::{TempoMap, PPQ};

/// One press of a zoom key (the wheel's notch is 1.28; keys are bolder).
pub const ZOOM_KEY: f64 = 1.5;
/// Room left round a fitted range, as a share of it.
pub const FIT_MARGIN: f64 = 0.02;
/// The most earlier zooms Zoom Back remembers.
pub const HISTORY: usize = 20;

/// A view: the first beat shown and the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom { pub x_beats: f64, pub ppb: f64 }

/// Zoom by `factor` with the beat `anchor` staying where it is on screen (the pointer, or the playhead).
pub fn zoom_at(z: Zoom, anchor: f64, factor: f64, min: f64, max: f64) -> Zoom {
    let ppb = (z.ppb * factor).clamp(min, max);
    let at = (anchor - z.x_beats) * z.ppb; // pixels from the left edge
    Zoom { x_beats: (anchor - at / ppb).max(0.0), ppb }
}

/// Beats `s` to `e` across `width` px (Fit Project, Zoom to Selection), with a little room round them.
pub fn fit(s: f64, e: f64, width: f64, min: f64, max: f64) -> Zoom {
    let len = (e - s).max(1e-6);
    let pad = len * FIT_MARGIN;
    let ppb = (width.max(1.0) / (len + 2.0 * pad)).clamp(min, max);
    Zoom { x_beats: (s - pad).max(0.0), ppb }
}

/// Keeps a zoom on the project (Leo 2026-12-02, Z2 + Z3 on the lab: "iam always happening in the middle of nowhere"):
/// zooming out stops where the whole project fits (`end` beats, at least four bars), the view starts no earlier than
/// bar 1 and no later than half a screen before the project's end.
pub fn limit(z: Zoom, end: f64, width: f64, min: f64, max: f64) -> Zoom {
    let end = end.max(16.0);
    let least = fit(0.0, end, width, min, max).ppb;
    let ppb = z.ppb.clamp(least.min(max), max);
    let span = width.max(1.0) / ppb;
    Zoom { x_beats: z.x_beats.clamp(0.0, (end - span * 0.5).max(0.0)), ppb }
}

/// Where a pointer zoom holds still: the beat under the pointer, or the project's end when the pointer is past it.
pub fn anchor_on_project(at: f64, end: f64) -> f64 { at.clamp(0.0, end.max(16.0)) }

/// Earlier zooms, newest last (Zoom Back, and Zoom Toggle's way back).
#[derive(Clone, Debug, Default)]
pub struct History(Vec<Zoom>);

impl History {
    /// Remembers `z` before a zoom changes it (not twice in a row).
    pub fn note(&mut self, z: Zoom) {
        if self.0.last() == Some(&z) { return; }
        self.0.push(z);
        if self.0.len() > HISTORY { self.0.remove(0); }
    }
    pub fn back(&mut self) -> Option<Zoom> { self.0.pop() }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}

/// Back/Forward One Bar: the bar line before the playhead (a bar back from one that is on a line), or the next one.
/// `bar_beats` is the bar's length when there is no tempo map. Positions in beats.
pub fn bar_step(map: Option<&TempoMap>, at: f64, forward: bool, bar_beats: f64) -> f64 {
    let Some(m) = map else {
        let b = (at / bar_beats + 1e-9).floor();
        return ((if forward { b + 1.0 } else if (at / bar_beats - b).abs() < 1e-6 { b - 1.0 } else { b }) * bar_beats).max(0.0);
    };
    let bar = m.bar_at(at * PPQ);
    let line = (bar + 1e-6).floor();
    let to = if forward { line + 1.0 } else if bar - line < 1e-4 { line - 1.0 } else { line };
    m.tick_of_bar(to.max(0.0)) / PPQ
}

/// Follow Playback, page by page: when the playhead leaves the window the view jumps so it sits near the left edge
/// again. `span` is the beats shown. None while it is in view (or behind the left edge by less than a margin).
pub fn page_follow(x_beats: f64, span: f64, playhead: f64) -> Option<f64> {
    // Margins from what's in view: deep in, the window holds less than a beat.
    let right = x_beats + span;
    if playhead > right - (span * 0.1).min(1.0) || playhead < x_beats { Some((playhead - (span * 0.1).min(2.0)).max(0.0)) } else { None }
}

/// Whether the view was scrolled or zoomed since Follow Playback left it at `at` (x_beats, ppb).
pub fn view_moved(at: (f64, f64), now: (f64, f64)) -> bool {
    (at.0 - now.0).abs() > 1e-9 || (at.1 / now.1 - 1.0).abs() > 1e-9
}

/// Center Playhead (Option+C): the view that puts `playhead` in the middle.
pub fn centered(span: f64, playhead: f64) -> f64 { (playhead - span / 2.0).max(0.0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zoom_never_leaves_the_project() {
        // 32 bars (128 beats) across 1000 px: zooming out stops where it all fits.
        let z = limit(Zoom { x_beats: 0.0, ppb: 0.5 }, 128.0, 1000.0, 0.1, 400.0);
        assert!((z.ppb - fit(0.0, 128.0, 1000.0, 0.1, 400.0).ppb).abs() < 1e-9, "out no further than the whole project");
        // Zoomed in far past the end: back to half a screen before it.
        let z = limit(Zoom { x_beats: 500.0, ppb: 20.0 }, 128.0, 1000.0, 0.1, 400.0);
        assert_eq!(z.x_beats, 128.0 - 25.0);
        assert_eq!(limit(Zoom { x_beats: -8.0, ppb: 20.0 }, 128.0, 1000.0, 0.1, 400.0).x_beats, 0.0, "never before bar 1");
        assert_eq!(anchor_on_project(300.0, 128.0), 128.0, "a pointer past the clips zooms round the end");
        assert_eq!(anchor_on_project(40.0, 128.0), 40.0);
    }

    #[test]
    fn zooming_keeps_the_anchor_under_the_same_pixel() {
        let z = Zoom { x_beats: 10.0, ppb: 20.0 };
        let n = zoom_at(z, 14.0, 2.0, 0.1, 1000.0);
        assert_eq!(n.ppb, 40.0);
        assert!(((14.0 - n.x_beats) * n.ppb - (14.0 - z.x_beats) * z.ppb).abs() < 1e-9);
        assert_eq!(zoom_at(z, 14.0, 100.0, 0.1, 50.0).ppb, 50.0, "clamped");
        assert_eq!(zoom_at(Zoom { x_beats: 0.0, ppb: 20.0 }, 0.0, 0.5, 0.1, 50.0).x_beats, 0.0);
    }

    #[test]
    fn fit_shows_the_whole_range_with_a_margin() {
        let z = fit(0.0, 100.0, 1020.0, 0.1, 500.0);
        assert!((z.ppb - 1020.0 / 104.0).abs() < 1e-9);
        assert_eq!(z.x_beats, 0.0);
        let z = fit(40.0, 56.0, 800.0, 0.1, 500.0);
        assert!(z.x_beats < 40.0 && z.x_beats + 800.0 / z.ppb > 56.0);
        assert_eq!(fit(0.0, 0.0001, 800.0, 0.1, 500.0).ppb, 500.0, "a tiny range stops at the deepest zoom");
    }

    #[test]
    fn zoom_back_walks_earlier_views_and_keeps_a_bounded_list() {
        let mut h = History::default();
        let a = Zoom { x_beats: 0.0, ppb: 10.0 };
        h.note(a);
        h.note(a);
        h.note(Zoom { x_beats: 4.0, ppb: 30.0 });
        assert_eq!(h.back().unwrap().ppb, 30.0);
        assert_eq!(h.back(), Some(a));
        assert!(h.back().is_none() && h.is_empty());
        for i in 0..40 { h.note(Zoom { x_beats: i as f64, ppb: 1.0 }); }
        assert_eq!(h.0.len(), HISTORY);
    }

    #[test]
    fn bars_back_and_forward_without_and_with_signatures() {
        assert_eq!(bar_step(None, 9.5, true, 4.0), 12.0);
        assert_eq!(bar_step(None, 9.5, false, 4.0), 8.0);
        assert_eq!(bar_step(None, 8.0, false, 4.0), 4.0, "from a bar line, a whole bar back");
        assert_eq!(bar_step(None, 0.0, false, 4.0), 0.0);
        let m = TempoMap::new(120.0, &[], 48000.0, (3, 4), &[]);
        assert_eq!(bar_step(Some(&m), 4.0, true, 4.0), 6.0, "bars of 3 beats");
        assert_eq!(bar_step(Some(&m), 4.0, false, 4.0), 3.0);
        assert_eq!(bar_step(Some(&m), 3.0, false, 4.0), 0.0);
    }

    #[test]
    fn a_scroll_or_zoom_since_follow_left_the_view_counts_as_moved() {
        assert!(!view_moved((8.0, 40.0), (8.0, 40.0)));
        assert!(view_moved((8.0, 40.0), (9.5, 40.0)), "scrolled");
        assert!(view_moved((8.0, 40.0), (8.0, 52.0)), "zoomed");
    }

    #[test]
    fn page_follow_turns_the_page_only_when_the_playhead_leaves() {
        assert_eq!(page_follow(0.0, 40.0, 10.0), None);
        assert_eq!(page_follow(0.0, 40.0, 41.0), Some(39.0));
        assert_eq!(page_follow(20.0, 40.0, 3.0), Some(1.0));
        assert_eq!(centered(40.0, 100.0), 80.0);
        assert_eq!(centered(40.0, 5.0), 0.0);
    }
}
