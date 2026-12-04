//! The knob drawing shared by the mixer and plug-in cards (web/src/arrange/ui/Knob.tsx KnobFace; Leo 2026-10-28
//! "use same knobs"): a 270° arc in the button grey, the part from `zero` to the value in the accent (grey when the
//! knob can't be changed), and a 1.5 px pointer. Knobs, never faders, for anything but a track's volume (Leo
//! 2026-11-30). `paint` draws it into a canvas; `drag` turns a vertical drag into a value.
use super::states::{self, Control, State};
use super::theme;
use gpui::{Bounds, PathBuilder, Pixels, Window, point, px};

const A0: f32 = -135.0;
const SWEEP: f32 = 270.0;
const R: f32 = super::theme::P_KNOB / 2.0 - 2.0; // 11 at the knob token's 26 px

/// The knob in `b` (square), value `v` 0..1, lit from `zero` (0.5 for pan).
pub fn paint(window: &mut Window, b: Bounds<Pixels>, v: f32, zero: f32, disabled: bool) {
    paint_lit(window, b, v, zero, disabled, theme::c(theme::ACCENT));
}

/// `paint` with the lit part in `lit`: a plug-in card's knobs are neutral until held (C9, Leo 2026-12-04).
pub fn paint_lit(window: &mut Window, b: Bounds<Pixels>, v: f32, zero: f32, disabled: bool, lit: gpui::Hsla) {
    paint_in(window, b, v, zero, if disabled { State::Disabled } else { State::Rest }, lit);
}

/// The knob drawn in state `s` (the state contract), the lit part in `lit`: a hover or pressed disc behind it, the
/// pointer in the accent when on or the keyboard is on it (with the ring), the whole arc in the mixed grey and no
/// pointer when the picked tracks differ, the lit part grey and the knob dimmed when it can't be changed.
pub fn paint_in(window: &mut Window, b: Bounds<Pixels>, v: f32, zero: f32, s: State, lit: gpui::Hsla) {
    let l = states::look(Control::Knob, s);
    let disabled = s == State::Disabled;
    let size = f32::from(b.size.width).min(f32::from(b.size.height));
    let (cx, cy) = (f32::from(b.origin.x) + size / 2.0, f32::from(b.origin.y) + size / 2.0);
    let r = R * size / 26.0;
    let at = |deg: f32, rr: f32| {
        let a = (deg - 90.0).to_radians();
        point(px(cx + rr * a.cos()), px(cy + rr * a.sin()))
    };
    let arc = |window: &mut Window, a: f32, z: f32, color: gpui::Hsla| {
        let (d0, d1) = (A0 + a * SWEEP, A0 + z * SWEEP);
        // Lines thin with the knob (Leo 2026-12-04, "dial can be slimmer lines for this size"): 2 pt at 26 pt, 1 pt small.
        let mut pb = PathBuilder::stroke(px((2.0 * size / 26.0).clamp(1.0, 2.0)));
        pb.move_to(at(d0, r));
        // Short steps instead of an arc command: same look at these sizes, no flag bookkeeping.
        let n = (((d1 - d0) / 6.0).ceil() as i32).max(1);
        for i in 1..=n {
            pb.line_to(at(d0 + (d1 - d0) * i as f32 / n as f32, r));
        }
        if let Ok(p) = pb.build() {
            window.paint_path(p, color.opacity(l.opacity));
        }
    };
    if let Some(c) = l.layer {
        let d = Bounds::new(point(px(cx - size / 2.0), px(cy - size / 2.0)), gpui::size(px(size), px(size)));
        window.paint_quad(gpui::fill(d, theme::c(c)).corner_radii(px(size / 2.0)));
    }
    if l.ring {
        let d = Bounds::new(point(px(cx - size / 2.0), px(cy - size / 2.0)), gpui::size(px(size), px(size)));
        window.paint_quad(gpui::outline(d, theme::c(theme::ACCENT), gpui::BorderStyle::Solid).corner_radii(px(size / 2.0)));
    }
    if s == State::Mixed {
        // A value that differs across the picked tracks: the whole arc in the mixed grey, no pointer.
        arc(window, 0.0, 1.0, theme::c(l.mark.unwrap_or(theme::FILL_3_SOLID)));
        return;
    }
    arc(window, 0.0, 1.0, theme::c(theme::FILL_3_SOLID));
    let v = v.clamp(0.0, 1.0);
    if (v - zero).abs() > 0.004 {
        arc(window, v.min(zero), v.max(zero), if disabled { theme::c(theme::FILL_4_SOLID) } else { lit });
    }
    let d = A0 + v * SWEEP;
    let mut pb = PathBuilder::stroke(px((1.5 * size / 26.0).clamp(1.0, 1.5)));
    pb.move_to(at(d, 3.0 * size / 26.0));
    pb.line_to(at(d, 10.0 * size / 26.0));
    if let Ok(p) = pb.build() {
        // On (and with the keyboard on it): the pointer in the accent.
        let on = matches!(s, State::On | State::Focus);
        window.paint_path(p, theme::c(if on { l.mark.unwrap_or(theme::FG) } else { theme::FG }).opacity(l.opacity));
    }
}

/// Every state the knob draws (hover and pressed come from the card under the pointer).
pub const DRAWN: [State; 7] = [State::Rest, State::Hover, State::Pressed, State::Focus, State::Disabled, State::On, State::Mixed];

/// Where a knob's value was (card system pick 5): a short tick just outside the ring at `w`, as the rows' edge marks.
pub fn paint_was(window: &mut Window, b: Bounds<Pixels>, w: f32) {
    let size = f32::from(b.size.width).min(f32::from(b.size.height));
    let (cx, cy) = (f32::from(b.origin.x) + size / 2.0, f32::from(b.origin.y) + size / 2.0);
    let r = R * size / 26.0;
    let a = (A0 + w.clamp(0.0, 1.0) * SWEEP - 90.0).to_radians();
    let mut pb = PathBuilder::stroke(px(1.0));
    pb.move_to(point(px(cx + (r + 2.0) * a.cos()), px(cy + (r + 2.0) * a.sin())));
    pb.line_to(point(px(cx + (r + 5.0) * a.cos()), px(cy + (r + 5.0) * a.sin())));
    if let Ok(p) = pb.build() {
        window.paint_path(p, theme::c(theme::FG_2));
    }
}

/// The ring round a knob something else moves (picks 5 and 18): a 1 px circle just outside its face in `color`, the
/// track's, so the knob and the modulator naming it show the link.
pub fn paint_ring(window: &mut Window, b: Bounds<Pixels>, color: gpui::Hsla) {
    let size = f32::from(b.size.width).min(f32::from(b.size.height));
    let (cx, cy) = (f32::from(b.origin.x) + size / 2.0, f32::from(b.origin.y) + size / 2.0);
    let r = R * size / 26.0 + 3.0;
    let mut pb = PathBuilder::stroke(px(1.0));
    let n = 48;
    for k in 0..=n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let p = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
        if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
    }
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}

/// A drag of `dy` px upward from value `v0`: 150 px for the whole travel, 600 with Shift (fine).
pub fn drag(v0: f32, dy: f32, fine: bool) -> f32 {
    (v0 + dy / if fine { 600.0 } else { 150.0 }).clamp(0.0, 1.0)
}

/// A key on a focused knob (the old sliders': arrows step, Shift finer, Home and End to the ends); `steps` is the
/// parameter's number of positions (a stepped one moves a position at a time).
pub fn key_step(v: f32, n: super::access::Nudge, fine: bool, steps: i64) -> f32 {
    use super::access::Nudge;
    let d = if steps > 2 { 1.0 / (steps - 1) as f32 } else if fine { 0.01 } else { 0.05 };
    match n {
        Nudge::Up => (v + d).clamp(0.0, 1.0), Nudge::Down => (v - d).clamp(0.0, 1.0),
        Nudge::PageUp => (v + 10.0 * d).clamp(0.0, 1.0), Nudge::PageDown => (v - 10.0 * d).clamp(0.0, 1.0),
        Nudge::Home => 0.0, Nudge::End => 1.0,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_step_a_knob() {
        use super::super::access::Nudge::*;
        assert_eq!(super::key_step(0.5, Up, false, 0), 0.55);
        assert!((super::key_step(0.5, Down, true, 0) - 0.49).abs() < 1e-6);
        assert_eq!(super::key_step(0.5, Up, false, 5), 0.75); // a 5-position parameter moves one position
        assert_eq!(super::key_step(0.98, Up, false, 0), 1.0);
        assert_eq!(super::key_step(0.3, Home, false, 0), 0.0);
    }
    #[test]
    fn drag_travel() {
        assert_eq!(super::drag(0.5, 75.0, false), 1.0);
        assert_eq!(super::drag(0.5, -60.0, true), 0.4);
    }
}
