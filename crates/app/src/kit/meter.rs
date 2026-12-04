//! Level meters (web/src/arrange/ui/Session.tsx Meter): two bars in the meter well, green to the level. Levels come
//! in linear 0..1 and are shown on the fader's scale (`values::db_to_pos`), so the bar meets the fader's marks.
use super::theme;
use crate::mixer::values::db_to_pos;
use gpui::{Bounds, Pixels, Window, fill, point, px, size};

/// Linear peak to the 0..1 fader scale.
pub fn level(peak: f64) -> f32 {
    if peak <= 0.00001 { 0.0 } else { db_to_pos(20.0 * peak.log10()) as f32 }
}

/// Two bars filling `b`, 1 px apart, each lit to `levels` (left, right) on the fader scale; red above 0 dB.
pub fn paint(window: &mut Window, b: Bounds<Pixels>, levels: (f32, f32)) {
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let bw = ((w - 1.0) / 2.0).max(1.0);
    for (i, lv) in [levels.0, levels.1].into_iter().enumerate() {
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
    }
}
