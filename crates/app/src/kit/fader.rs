//! The fader's thumb (the session strips' volume: Knobs, never faders, for anything but a track's volume, Leo
//! 2026-11-30): a 9 px triangle pointing into the track and a 1 px line across it, at `y`. Its states come from the
//! state contract: a hover or pressed layer behind it, the accent when on or the keyboard is on it, the mixed grey
//! when the tracks picked differ, dimmed when it can't move.
use super::states::{self, Control, State};
use super::theme;
use gpui::{Bounds, PathBuilder, Window, fill, point, px, size};

/// The thumb's triangle: as wide as this, twice as tall.
pub const THUMB_W: f32 = 7.0; // 7 x 8, the playhead's size (Leo 2026-12-04, board pin 132 "smaller triangle pls?", "good use it"; was 9 x 12)

/// The thumb at `y` on a track from `x` that is `w` wide, drawn in state `s`.
pub fn thumb(window: &mut Window, x: f32, y: f32, w: f32, s: State) { thumb_in(window, x, y, w, s, false) }
/// The thumb, in the accent while automation drives it (motion rec 23).
pub fn thumb_in(window: &mut Window, x: f32, y: f32, w: f32, s: State, automated: bool) {
    let l = states::look(Control::Fader, s);
    if let Some(c) = l.layer {
        // A rounded box around the triangle: the hover and pressed layers.
        let b = Bounds::new(point(px(x - 2.0), px(y - THUMB_W + 1.0)), size(px(THUMB_W + 4.0), px(2.0 * THUMB_W - 2.0)));
        window.paint_quad(fill(b, theme::c(c)).corner_radii(px(theme::R1)));
    }
    let color = theme::c(if automated { theme::ACCENT } else { l.mark.unwrap_or(theme::FG) }).opacity(l.opacity);
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(x), px(y - 4.0)));
    pb.line_to(point(px(x + THUMB_W), px(y)));
    pb.line_to(point(px(x), px(y + 4.0)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
    window.paint_quad(fill(Bounds::new(point(px(x + THUMB_W), px(y - 0.5)), size(px((w - THUMB_W).max(0.0)), px(1.0))), color));
    if l.ring {
        // The keyboard's place: a 1 px accent frame around the thumb.
        let b = Bounds::new(point(px(x - 2.0), px(y - 8.0)), size(px(THUMB_W + 4.0), px(16.0)));
        window.paint_quad(gpui::outline(b, theme::c(theme::ACCENT), gpui::BorderStyle::Solid).corner_radii(px(theme::R1)));
    }
}

/// Every state the thumb draws (named here so the contract's test sees each one drawn through `look`).
pub const DRAWN: [State; 7] = [State::Rest, State::Hover, State::Pressed, State::Focus, State::Disabled, State::On, State::Mixed];
