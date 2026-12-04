//! Hit size apart from drawn size (Leo 2026-12-04, "do recs" 5 of the gaps list): every small mark (a fade handle, a
//! brace end, a flag, a warp marker, a point, an edge, a scroll bar) keeps the size it is drawn at, but a press counts
//! over at least `HIT` px, centered on the mark. Zones never overlap: where two marks' zones meet, the nearest mark
//! wins, and a zone never reaches into a neighbor's body (a clip, a note, a header's control).
//! `HIT` is design/tokens.json `part.hit` (theme::P_HIT in the app; a test there keeps the two equal).

/// The smallest clickable size, px.
pub const HIT: f32 = 16.0;
/// How far from a mark's center a press still takes it: half of `HIT`.
pub const REACH: f32 = HIT / 2.0;

/// Within reach of a mark `d` px away.
pub fn near(d: f32) -> bool { d.abs() <= REACH }

/// How far a mark's zone reaches into a body `w` px wide (a clip or a note): `REACH`, but never more than a third of
/// it, so the body keeps its own middle.
pub fn reach_in(w: f32) -> f32 { REACH.min(w / 3.0) }

/// The nearest of `marks` (each with its distance from the press, px) within `REACH`; a tie goes to the first.
pub fn nearest<T>(marks: impl IntoIterator<Item = (T, f32)>) -> Option<T> {
    let mut best: Option<(T, f32)> = None;
    for (m, d) in marks {
        let d = d.abs();
        if d > REACH { continue; }
        if best.as_ref().is_none_or(|b| d < b.1) { best = Some((m, d)); }
    }
    best.map(|b| b.0)
}

/// `nearest` by distance in two dimensions (a point mark).
pub fn nearest_xy<T>(marks: impl IntoIterator<Item = (T, f32, f32)>, x: f32, y: f32) -> Option<T> {
    let mut best: Option<(T, f32)> = None;
    for (m, mx, my) in marks {
        let d = (mx - x).hypot(my - y);
        if d > REACH { continue; }
        if best.as_ref().is_none_or(|b| d < b.1) { best = Some((m, d)); }
    }
    best.map(|b| b.0)
}

/// A small mark: what it is, the size it is drawn at and how far its zone reaches from its center (px). The app's
/// `hit_tests` lists every mark here and fails one drawn under `HIT` whose zone is narrower.
#[derive(Clone, Copy, Debug)]
pub struct Mark { pub name: &'static str, pub drawn: f32, pub reach: f32 }

impl Mark {
    /// Its zone is at least `HIT` across.
    pub fn widened(&self) -> bool { self.drawn >= HIT || 2.0 * self.reach >= HIT }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_mark_within_reach_wins() {
        assert_eq!(nearest([("a", 7.0), ("b", -3.0)]), Some("b"));
        assert_eq!(nearest([("a", 9.0)]), None, "out of reach");
        assert_eq!(nearest([("a", 5.0), ("b", 5.0)]), Some("a"), "a tie goes to the first");
        assert_eq!(nearest_xy([(1, 0.0, 0.0), (2, 10.0, 0.0)], 6.0, 0.0), Some(2));
        assert_eq!(reach_in(12.0), 4.0, "a narrow body keeps its middle");
        assert_eq!(reach_in(90.0), REACH);
    }
}
