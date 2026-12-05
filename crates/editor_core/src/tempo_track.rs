//! Tempo on Main, as Live does it (Leo 2026-12-04): the tempo is an automation lane of Main ("Song Tempo", over Main's
//! row or in its own row), a line (flat, a jump at a step, straight along a ramp) with its changes as squares; time
//! signatures are tags in a thin strip under the ruler (Live's signature markers). Geometry and the edits' numbers
//! here; no window. The data stays the project's tempo map (root `tempo`, `sigs`).
use project::tempo::{MAX_BPM, MIN_BPM};

/// The signature strip under the ruler.
pub const SIG_H: f32 = 18.0;
/// Room above and below the tempo line inside its lane.
pub const TOP: f32 = 6.0;
pub const BOTTOM: f32 = 6.0;
/// Main's lane target that is the song's tempo (its points are the tempo map's, not an automation lane's).
pub const LANE: &str = "tempo";
/// How near (px) a press must be to a change's square to take it.
pub const GRAB: f32 = crate::hit::REACH;

/// The signature strip shows when the person turned it on, or, until they choose, when the project has signature changes.
pub fn shown(choice: Option<bool>, changes: bool) -> bool { choice.unwrap_or(changes) }

/// The tempo range the row shows: the project's tempos with room above and below.
pub fn range(bpms: impl IntoIterator<Item = f64>) -> (f64, f64) {
    let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in bpms { a = a.min(x); b = b.max(x); }
    if !a.is_finite() { return (100.0, 140.0); }
    let pad = (8.0f64).max((b - a) * 0.2);
    ((a - pad).max(MIN_BPM), (b + pad).min(MAX_BPM))
}

/// The line's span in a lane `h` px tall from `top`: (highest, lowest) y.
fn span(top: f32, h: f32) -> (f32, f32) { let pad = (h * 0.15).min(TOP); (top + pad, top + h - pad.min(BOTTOM)) }
/// The line's y for `bpm` in the lane from `top`, `h` tall (px).
pub fn y_of(bpm: f64, (lo, hi): (f64, f64), top: f32, h: f32) -> f32 {
    let (a, b) = span(top, h);
    b - ((bpm - lo) / (hi - lo).max(1e-9)) as f32 * (b - a)
}
/// The tempo at y, the inverse of `y_of`.
pub fn bpm_at_y(y: f32, (lo, hi): (f64, f64), top: f32, h: f32) -> f64 {
    let (a, b) = span(top, h);
    lo + ((b - y) / (b - a).max(1.0)) as f64 * (hi - lo)
}
/// The px a drag covers for the whole range in a lane `h` tall.
pub fn drag_span(h: f32) -> f32 { let (a, b) = span(0.0, h); b - a }

/// The point nearest (x, y) within GRAB px, of points at (x, y) px.
pub fn nearest(points: impl IntoIterator<Item = (f32, f32)>, x: f32, y: f32) -> Option<usize> {
    let mut best = None;
    let mut bd = GRAB;
    for (i, (px, py)) in points.into_iter().enumerate() {
        let d = (px - x).hypot(py - y);
        if d <= bd { bd = d; best = Some(i); }
    }
    best
}

/// A drag of a tempo change: its new tick stays between its neighbours (`prev`, `next` ticks), its tempo follows the
/// pointer by the row's scale (`dy` px up, `span` px for the range `lo..hi`; Shift: a tenth), rounded to 0.01.
pub fn dragged(tick: f64, prev: f64, next: f64, bpm0: f64, dy: f32, span: f32, (lo, hi): (f64, f64), fine: bool) -> (f64, f64) {
    let t = tick.min(next - 1.0).max(prev + 1.0); // never panics on changes closer than two ticks
    let db = (dy / span.max(1.0)) as f64 * (hi - lo) * if fine { 0.1 } else { 1.0 };
    (t, (((bpm0 + db) * 100.0).round() / 100.0).clamp(MIN_BPM, MAX_BPM))
}

/// A tempo as shown: whole numbers without decimals, else up to two.
pub fn fmt_bpm(b: f64) -> String {
    let r = (b * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{r:.0}") } else { format!("{r}") }
}
/// A typed tempo: a number in range, a comma taken as a point.
pub fn parse_bpm(s: &str) -> Result<f64, String> {
    let b: f64 = s.trim().replace(',', ".").parse().map_err(|_| "Type a tempo in BPM.".to_string())?;
    if !(MIN_BPM..=MAX_BPM).contains(&b) { return Err(format!("A tempo is {MIN_BPM} to {MAX_BPM} BPM.")); }
    Ok(b)
}
/// A typed signature as 7/8: 1 to 32 beats of 1, 2, 4, 8, 16 or 32.
pub fn parse_sig(s: &str) -> Result<(u32, u32), String> {
    let bad = || "Type a signature as 4/4 or 7/8: 1 to 32 beats of 1, 2, 4, 8, 16 or 32.".to_string();
    let (n, d) = s.split_once('/').ok_or_else(bad)?;
    let (n, d): (u32, u32) = (n.trim().parse().map_err(|_| bad())?, d.trim().parse().map_err(|_| bad())?);
    if !(1..=32).contains(&n) || ![1, 2, 4, 8, 16, 32].contains(&d) { return Err(bad()); }
    Ok((n, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_maps_tempo_to_height_and_back() {
        let r = range([120.0]);
        assert_eq!(r, (112.0, 128.0));
        assert_eq!(range([100.0, 200.0]), (80.0, 220.0));
        assert_eq!(y_of(112.0, r, 0.0, 64.0), 64.0 - BOTTOM);
        assert_eq!(y_of(128.0, r, 0.0, 64.0), TOP);
        assert!((bpm_at_y(y_of(121.5, r, 10.0, 40.0), r, 10.0, 40.0) - 121.5).abs() < 1e-3);
        assert!(y_of(128.0, r, 0.0, 20.0) > 0.0 && y_of(112.0, r, 0.0, 20.0) < 20.0, "a short lane keeps the line inside");
        assert_eq!(nearest([(10.0, 10.0), (14.0, 10.0)], 13.0, 11.0), Some(1));
        assert_eq!(nearest([(10.0, 10.0)], 30.0, 10.0), None);
    }

    #[test]
    fn a_drag_stays_between_its_neighbours() {
        let (t, b) = dragged(50.0, 100.0, 900.0, 120.0, 10.0, 38.0, (100.0, 138.0), false);
        assert_eq!((t, b), (101.0, 130.0));
        let (_, b) = dragged(500.0, 0.0, 900.0, 120.0, 10.0, 38.0, (100.0, 138.0), true);
        assert_eq!(b, 121.0);
        assert_eq!(dragged(500.0, 0.0, 900.0, 30.0, -500.0, 38.0, (20.0, 60.0), false).1, MIN_BPM);
    }

    #[test]
    fn typed_tempos_and_signatures() {
        assert_eq!(fmt_bpm(120.0), "120");
        assert_eq!(fmt_bpm(87.456), "87.46");
        assert_eq!(parse_bpm("87,5"), Ok(87.5));
        assert!(parse_bpm("5").is_err());
        assert_eq!(parse_sig(" 7 / 8"), Ok((7, 8)));
        assert!(parse_sig("4/3").is_err());
        assert!(parse_sig("44").is_err());
        assert!(shown(None, true) && !shown(Some(false), true) && shown(Some(true), false));
    }
}
