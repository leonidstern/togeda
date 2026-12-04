//! The roll's scroll and zoom (web PianoRoll: the clip with a beat on either side at first; Cmd+scroll zooms around the
//! pointer, scroll moves through the pitches, Shift+scroll along the clip, Option+scroll changes the row height; a drag
//! down or up on the ruler zooms, sideways scrolls). Pure, so the rules are tested.
use super::layout::{clamp_row, KEYS};
use project::PPQ;

/// 1.28x a wheel notch, as the timeline.
pub const ZOOM_NOTCH: f64 = 1.28;
/// Zoom limits, px per tick: a quarter note across 3 px .. a sixteenth across 600.
pub const MIN_PPT: f64 = 3.0 / 960.0;
pub const MAX_PPT: f64 = 600.0 / 240.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// Timeline tick at the grid's left edge, px per tick; None until the first frame fits the clip.
    pub x: Option<(f64, f64)>,
    /// The pitch at the top row (kept as a pitch so a fold change doesn't jump).
    pub top_p: Option<i64>,
    /// The clip the view was fitted to.
    pub fitted: Option<String>,
}

/// The clip edge to edge across a grid `w` px wide: (v0, ppt). No shaded beat either side (Leo 2026-12-04,
/// "why here is empty?" → "yes": the roll opens on the clip itself).
pub fn fit(start: f64, end: f64, w: f32) -> (f64, f64) {
    let v0 = start.max(0.0);
    let v1 = end;
    (v0, (w.max(1.0) as f64 / (v1 - v0).max(PPQ)).clamp(MIN_PPT, MAX_PPT))
}

/// The pitch at the top that centers the notes (or C3 up an octave for an empty clip) with `rows` rows showing.
pub fn top_pitch(pitches: &[i64], rows: usize) -> i64 {
    let (lo, hi) = match (pitches.iter().min(), pitches.iter().max()) { (Some(a), Some(b)) => (*a, *b), _ => (60, 72) };
    (((lo + hi) as f64 / 2.0 + rows as f64 / 2.0).round() as i64).clamp(rows as i64 - 1, 127)
}

/// Index of the first row at or under `top_p`, kept so the view stays full.
pub fn top_index(list: &[u8], top_p: i64, rows: usize) -> usize {
    let i = list.iter().position(|p| (*p as i64) <= top_p).unwrap_or(list.len().saturating_sub(1));
    i.min(list.len().saturating_sub(rows))
}

/// Z (Live, pick 39): the time from `a` to `b` (timeline ticks) across a grid `w` px wide, with a little room each side.
pub fn zoom_to(a: f64, b: f64, w: f32) -> (f64, f64) {
    // At the widest zoom the view holds `most` ticks: the padding shrinks so the notes themselves still fit.
    let most = w.max(1.0) as f64 / MIN_PPT;
    let pad = (PPQ / 4.0).max((b - a) * 0.08).min(((most - (b - a)) / 2.0).max(0.0));
    let (v0, v1) = ((a - pad).max(0.0), b + pad);
    (v0, (w.max(1.0) as f64 / (v1 - v0).max(1.0)).clamp(MIN_PPT, MAX_PPT))
}

/// Zooms the time axis by `factor` keeping the tick under px `x` where it is.
pub fn zoom_at(v0: f64, ppt: f64, x: f32, factor: f64) -> (f64, f64) {
    let at = v0 + (x - KEYS) as f64 / ppt;
    let ppt2 = (ppt * factor).clamp(MIN_PPT, MAX_PPT);
    ((at - (x - KEYS) as f64 / ppt2).max(0.0), ppt2)
}

/// How many bars apart the ruler's numbers (`min_px` 36) or the bar lines (`min_px` 12) go when a bar is `bar_px`
/// wide (Live): 1, 2, 4, 8 … so zoomed out they never crowd.
pub fn bars_every(bar_px: f64, min_px: f64) -> i64 {
    let mut n = 1i64;
    while (bar_px * n as f64) < min_px && n < 1 << 16 { n *= 2; }
    n
}
/// The ruler's numbers and the bar lines, `min_px` apart at least.
pub const LABEL_PX: f64 = 36.0;
pub const LINE_PX: f64 = 12.0;

/// + and − (Live's zoom keys): in or out a key's step (1.5x, as the timeline's keys) around the grid's middle.
pub const ZOOM_KEY: f64 = 1.5;

/// The wheel with Option held: a row height one px a notch-ish step taller or shorter.
pub fn row_after(row: f32, dy: f32) -> f32 { clamp_row(row - dy / 20.0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoomed_out_the_bar_numbers_go_2_4_8_bars_apart_and_never_crowd() {
        assert_eq!(bars_every(80.0, LABEL_PX), 1);
        assert_eq!(bars_every(20.0, LABEL_PX), 2);
        assert_eq!(bars_every(12.0, LABEL_PX), 4, "a bar 12 px wide (the widest zoom): every 4th bar");
        assert_eq!(bars_every(3.0, LABEL_PX), 16);
        assert_eq!(bars_every(12.0, LINE_PX), 1);
        assert_eq!(bars_every(0.0, LINE_PX), 1 << 16, "never loops forever");
    }

    #[test]
    fn z_fits_the_notes_with_room_each_side() {
        let (v0, ppt) = zoom_to(1920.0, 9600.0, 400.0);
        let pad = (9600.0f64 - 1920.0) * 0.08;
        assert_eq!(v0, 1920.0 - pad);
        assert!((ppt - 400.0 / (7680.0 + 2.0 * pad)).abs() < 1e-9);
        assert_eq!(zoom_to(1920.0, 2000.0, 400.0).0, 1920.0 - PPQ / 4.0, "a sixteenth's room at least");
        assert_eq!(zoom_to(0.0, 10.0, 400.0).0, 0.0, "never before the start");
        // A span almost as wide as the widest view: the padding gives way so all of it shows.
        let (v0, ppt) = zoom_to(100_000.0, 220_000.0, 400.0);
        assert!(v0 <= 100_000.0 && v0 + 400.0 / ppt >= 220_000.0, "the whole span in view");
    }

    #[test]
    fn fits_the_clip_edge_to_edge() {
        let (v0, ppt) = fit(3840.0, 7680.0, 480.0);
        assert_eq!(v0, 3840.0);
        assert!((ppt - 480.0 / 3840.0).abs() < 1e-9);
        assert_eq!(fit(0.0, 960.0, 100.0).0, 0.0, "never before 0");
    }

    #[test]
    fn centers_the_notes() {
        assert_eq!(top_pitch(&[60, 72], 20), 76);
        assert_eq!(top_pitch(&[], 20), 76, "an empty clip: C3 up an octave");
        assert_eq!(top_pitch(&[127], 20), 127);
        assert_eq!(top_pitch(&[0], 20), 19, "the lowest rows keep the view full");
    }

    #[test]
    fn the_top_row_keeps_the_view_full() {
        let all: Vec<u8> = (0..=127u8).rev().collect();
        assert_eq!(top_index(&all, 127, 20), 0);
        assert_eq!(top_index(&all, 100, 20), 27);
        assert_eq!(top_index(&all, 5, 20), 108, "at most len - rows");
        let folded = vec![72u8, 67, 64, 60];
        assert_eq!(top_index(&folded, 66, 3), 1);
        assert_eq!(top_index(&folded, 10, 3), 1);
    }

    #[test]
    fn zoom_keeps_the_pointer_tick() {
        let (v0, ppt) = (1000.0, 0.1);
        let x = KEYS + 100.0;
        let at = v0 + 100.0 / ppt;
        let (n0, np) = zoom_at(v0, ppt, x, ZOOM_NOTCH);
        assert!((n0 + 100.0 / np - at).abs() < 1e-6);
        assert!(np > ppt);
        assert_eq!(zoom_at(v0, MAX_PPT, x, 10.0).1, MAX_PPT);
        assert_eq!(zoom_at(0.0, MIN_PPT, x, 0.1).1, MIN_PPT);
    }

    #[test]
    fn option_scroll_changes_rows() {
        assert_eq!(row_after(10.0, -40.0), 12.0);
        assert_eq!(row_after(10.0, 400.0), 6.0);
        assert_eq!(row_after(47.0, -400.0), 48.0);
    }
}
