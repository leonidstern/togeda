//! The tempo map comes from `togeda_project::tempo` (same operations, same order, as this crate's old copy; the
//! snapshot only reads frame_at, tick_at, bpm_at and steady). Signatures don't move frames, so `map` gives none.

pub use togeda_project::tempo::{TempoMap, TempoPoint, PPQ};

/// The tempo map for frames: steady 4/4, no signature changes.
pub fn map(bpm0: f64, points: &[TempoPoint], rate: f64) -> TempoMap { TempoMap::new(bpm0, points, rate, (4, 4), &[]) }

/// `Math.round`: halves go up (Rust's `round` sends them away from zero). Differs from the project's `js_round`
/// only in keeping a negative zero (`-0.0`), which the snapshot's bytes would show, so it stays here on top of it.
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() { return x; }
    let r = togeda_project::util::js_round(x);
    if r == 0.0 && (x < 0.0 || (x == 0.0 && x.is_sign_negative())) { -0.0 } else { r }
}
