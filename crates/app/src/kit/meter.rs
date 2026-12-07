//! Level meters (web/src/arrange/ui/Session.tsx (deleted with the web editor) Meter): two bars in the meter well, green to the level. Levels come
//! in linear 0..1 and are shown on the fader's scale (`values::db_to_pos`), so the bar meets the fader's marks.
use super::theme;
use crate::mixer::values::db_to_pos;
use gpui::{Bounds, Pixels, Window, fill, point, px, size};

/// Linear peak to the 0..1 fader scale.
pub fn level(peak: f64) -> f32 {
    if peak <= 0.00001 { 0.0 } else { db_to_pos(20.0 * peak.log10()) as f32 }
}

/// A meter's two levels and their peak-hold marks (left, right), on the fader scale (0..1). A mark of 0 isn't drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels { pub l: f32, pub r: f32, pub ml: f32, pub mr: f32 }

impl From<(f32, f32)> for Levels {
    fn from((l, r): (f32, f32)) -> Levels { Levels { l, r, ml: 0.0, mr: 0.0 } }
}

/// How long a peak-hold mark stays at its peak, and how fast it falls after (fader scale a second), as Bitwig's and
/// Live's mixer meters (Leo 2026-12-05, motion rec 6).
pub const HOLD: std::time::Duration = theme::M_PULSE;
pub const FALL: f32 = 0.5;

/// A mark set at `peak` `age` ago, now: at its peak for HOLD, then falling at FALL, never under 0.
pub fn mark_now(peak: f32, age: std::time::Duration) -> f32 {
    if age <= HOLD { return peak; }
    (peak - (age - HOLD).as_secs_f32() * FALL).max(0.0)
}

/// Two bars filling `b`, 1 px apart, each lit to its level on the fader scale, red above 0 dB; a 1 pt peak-hold mark
/// over each in its zone's color.
pub fn paint(window: &mut Window, b: Bounds<Pixels>, levels: impl Into<Levels>) {
    let lv = levels.into();
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let bw = ((w - 1.0) / 2.0).max(1.0);
    for (i, (lv, mark)) in [(lv.l, lv.ml), (lv.r, lv.mr)].into_iter().enumerate() {
        let bx = x + i as f32 * (bw + 1.0);
        window.paint_quad(fill(Bounds::new(point(px(bx), px(y)), size(px(bw), px(h))), theme::c(theme::SUNK)));
        let lv = lv.clamp(0.0, 1.0);
        if lv > 0.0 {
            let lh = h * lv;
            window.paint_quad(fill(Bounds::new(point(px(bx), px(y + h - lh)), size(px(bw), px(lh))), theme::c(theme::METER)));
            if lv > 0.8 {
                let top = h * (lv - 0.8);
                window.paint_quad(fill(Bounds::new(point(px(bx), px(y + h - lh)), size(px(bw), px(top))), theme::c(theme::METER_CLIP)));
            }
        }
        let mark = mark.clamp(0.0, 1.0);
        if mark > lv && mark > 0.0 {
            let my = (y + h - h * mark).min(y + h - theme::LINE_W);
            window.paint_quad(fill(Bounds::new(point(px(bx), px(my)), size(px(bw), px(theme::LINE_W))), theme::c(if mark > 0.8 { theme::METER_CLIP } else { theme::METER })));
        }
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_peak_mark_holds_then_falls_to_nothing() {
        assert_eq!(mark_now(0.8, Duration::ZERO), 0.8);
        assert_eq!(mark_now(0.8, HOLD), 0.8);
        assert!((mark_now(0.8, HOLD + Duration::from_secs(1)) - (0.8 - FALL)).abs() < 1e-5);
        assert_eq!(mark_now(0.8, HOLD + Duration::from_secs(10)), 0.0);
    }
}
