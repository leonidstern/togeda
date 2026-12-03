//! Debossed lines (Leo 2026-12-02, D1-D8 on the lab; the lighter panels 2026-12-03): where a panel keeps a line, it is
//! pressed in instead of drawn black: a device pixel of black at half, then one of white at 6 % below it (`h`); a line
//! down (`v`) is the black pixel alone, so crossings are one color. Both at the far side of a 1 pt slot. The timeline's canvas paints them with `h` and `v`; a GPUI div
//! keeps its 1 pt border (so nothing moves), colors it `clear()`, and takes `edge(side)` as its last child, which paints
//! the line in that border's slot.
use super::theme;
use gpui::{canvas, div, fill, prelude::*, transparent_black, Hsla, Window};

/// Which border of the element the line takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Top, Bottom, Left, Right }

/// A debossed line across, in the 1 pt slot from `y`.
pub fn h(window: &mut Window, x: f32, y: f32, w: f32) {
    let hair = 1.0 / window.scale_factor();
    window.paint_quad(fill(super::bounds(x, y + theme::LINE_W - 2.0 * hair, w, hair), theme::ca(theme::EDGE, 0.5)));
    window.paint_quad(fill(super::bounds(x, y + theme::LINE_W - hair, w, hair), theme::ca(theme::WHITE, 0.06)));
}
/// A line down, in the 1 pt slot from `x`: the dark pixel only. Light halves are only on lines across (Leo 2026-12-03,
/// pick 3 of the crossing options, "check other places where it would be beneficial add as a rule"), so where a line
/// down meets one across, drawn after it, the crossing is one color.
pub fn v(window: &mut Window, x: f32, y: f32, h: f32) {
    let hair = 1.0 / window.scale_factor();
    window.paint_quad(fill(super::bounds(x + theme::LINE_W - 2.0 * hair, y, hair, h), theme::ca(theme::EDGE, 0.5)));
}

/// The border color of a side `edge` paints: none, so the element's own background shows under the groove.
pub fn clear() -> Hsla { transparent_black() }

/// The debossed line in the element's 1 pt border on `side`. An absolute child fills the element inside its border
/// (taffy's padding box), so the slot is just outside what this child covers. No hit area: it takes no clicks.
pub fn edge(side: Side) -> gpui::Div { edges(&[side], None) }

/// `edge` on several sides; `solid` paints a side as the plain black line instead (the Detail View's top stays solid).
pub fn edges(sides: &[Side], solid: Option<Side>) -> gpui::Div {
    let sides = sides.to_vec();
    div().absolute().top_0().left_0().right_0().bottom_0().child(canvas(|_, _, _| (), move |b, _, window, _| {
        let (x, y, w, hh) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        let l = theme::LINE_W;
        for s in &sides {
            match s {
                Side::Top => h(window, x, y - l, w),
                Side::Bottom => h(window, x, y + hh, w),
                Side::Left => v(window, x - l, y, hh),
                Side::Right => v(window, x + w, y, hh),
            }
        }
        if let Some(s) = solid {
            let r = match s {
                Side::Top => super::bounds(x, y - l, w, l),
                Side::Bottom => super::bounds(x, y + hh, w, l),
                Side::Left => super::bounds(x - l, y, l, hh),
                Side::Right => super::bounds(x + w, y, l, hh),
            };
            window.paint_quad(fill(r, theme::c(theme::EDGE)));
        }
    }).size_full())
}

/// A debossed line across as its own 1 pt row (in place of a 1 pt black div).
pub fn across() -> impl IntoElement {
    canvas(|_, _, _| (), |b, _, window, _| h(window, f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width)))
        .w_full().h(gpui::px(theme::LINE_W)).flex_none()
}
/// A debossed line down as its own 1 pt column, as tall as its row lets it.
pub fn down() -> impl IntoElement {
    canvas(|_, _, _| (), |b, _, window, _| v(window, f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.height)))
        .w(gpui::px(theme::LINE_W)).flex_none()
}
