//! Every line the editor draws (Leo 2026-12-04, the line system: "do recs and everything 1pt"): seven roles, each a
//! theme token, all 1 pt. `edge` between regions (line-edge, solid); debossed dividers inside a panel and between rows
//! (`h`: the dark half point over the light one, line-dark and line-light; `v`: the dark point alone, so crossings are
//! one color); `grid_v` beat and bar lines (line-grid, line-grid-bar); `outline` for the rare control that needs an
//! edge; focus (accent, 1.5 pt, kit::focus) and marks (playhead, insert, drop marks: their own tokens). Screens draw
//! lines only through here (ds-check). A GPUI div keeps its 1 pt border (so nothing moves), colors it `clear()`, and
//! takes `edge(side)` as its last child, which paints the line in that border's slot.
use super::theme;
use gpui::{canvas, div, fill, prelude::*, transparent_black, Hsla, Window};

/// Which border of the element the line takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Top, Bottom, Left, Right }

/// A debossed line across, in the 1 pt slot from `y`: its dark half point, then its light one.
pub fn h(window: &mut Window, x: f32, y: f32, w: f32) {
    let half = theme::LINE_W / 2.0;
    window.paint_quad(fill(super::bounds(x, y, w, half), theme::c(theme::LINE_DARK)));
    window.paint_quad(fill(super::bounds(x, y + half, w, half), theme::c(theme::LINE_LIGHT)));
}
/// A line down, in the 1 pt slot from `x`: the dark pixel only. Light halves are only on lines across (Leo 2026-12-03,
/// pick 3 of the crossing options, "check other places where it would be beneficial add as a rule"), so where a line
/// down meets one across, drawn after it, the crossing is one color.
pub fn v(window: &mut Window, x: f32, y: f32, h: f32) {
    window.paint_quad(fill(super::bounds(x, y, theme::LINE_W, h), theme::c(theme::LINE_DARK)));
}

/// The solid line between regions, across, in the 1 pt slot from `y`.
pub fn edge_h(window: &mut Window, x: f32, y: f32, w: f32) {
    window.paint_quad(fill(super::bounds(x, y, w, theme::LINE_W), theme::c(theme::LINE_EDGE)));
}

/// Which grid line: a beat's (or a row's), a bar's, or a beat's inside a dark well (the Clip View's waveform).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid { Beat, Bar, Well }
impl Grid {
    /// Its token, as GPUI wants it.
    pub fn color(self) -> Hsla { theme::c(match self { Grid::Beat => theme::LINE_GRID, Grid::Bar => theme::LINE_GRID_BAR, Grid::Well => theme::LINE_GRID_WELL }) }
}
/// A grid line is a hairline: one device pixel (Leo 2026-12-04, "lines can be hairline maybe even 0.5px").
pub fn hair(window: &Window) -> f32 { 1.0 / window.scale_factor().max(1.0) }
/// A grid line down, the hairline before `x` (the side before the place it marks, so what starts there starts clean).
pub fn grid_v(window: &mut Window, x: f32, y: f32, h: f32, g: Grid) {
    let w = hair(window);
    window.paint_quad(fill(super::bounds(x - w, y, w, h), g.color()));
}
/// A grid line across (a row's), the hairline above `y`.
pub fn grid_h(window: &mut Window, x: f32, y: f32, w: f32, g: Grid) {
    let t = hair(window);
    window.paint_quad(fill(super::bounds(x, y - t, w, t), g.color()));
}
/// A ruler's tick down in the grid's slot (the hairline before `x`), so a bar number's line continues the grid line
/// under it exactly (Leo 2026-12-04, "align it perfectly pls with timeline").
pub fn tick_v(window: &mut Window, x: f32, y: f32, h: f32, color: Hsla) {
    let w = hair(window);
    window.paint_quad(fill(super::bounds(x - w, y, w, h), color));
}
/// The playhead's color (a mark): white in every theme (Leo 2026-12-04, "trackhead white pls"). The WHITE token is
/// the near-black ink in the light themes (Paper), where ON_ACCENT is the white.
pub fn playhead_color() -> Hsla { theme::c(if theme::theme().light { theme::ON_ACCENT } else { theme::WHITE }) }
/// The playhead at window x `x` (snapped to a device pixel): its triangle (7 x 5, T2 on the lab) from `top` and one
/// 1 pt line down to `bottom`. The timeline, the Clip View and the piano roll draw the same one.
pub fn playhead(window: &mut Window, x: f32, top: f32, bottom: f32) {
    let d = window.scale_factor().max(1.0);
    let x = (x * d).round() / d;
    let mark = playhead_color();
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(gpui::point(gpui::px(x - 3.0), gpui::px(top)));
    pb.line_to(gpui::point(gpui::px(x + 4.0), gpui::px(top)));
    pb.line_to(gpui::point(gpui::px(x + 0.5), gpui::px(top + 5.0)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, mark); }
    window.paint_quad(fill(super::bounds(x, top, theme::LINE_W, (bottom - top).max(0.0)), mark));
}
/// The playhead over a busy, bright picture (the piano roll's grid and notes, #853): the same mark with a dark 1 pt
/// edge either side of its line, so the white line reads on light keys and notes as well as on dark rows.
pub fn playhead_haloed(window: &mut Window, x: f32, top: f32, bottom: f32) {
    let d = window.scale_factor().max(1.0);
    let xs = (x * d).round() / d;
    let h = (bottom - top - 5.0).max(0.0);
    let edge = theme::ca(theme::EDGE, 0.7);
    window.paint_quad(fill(super::bounds(xs - theme::LINE_W, top + 5.0, theme::LINE_W, h), edge));
    window.paint_quad(fill(super::bounds(xs + theme::LINE_W, top + 5.0, theme::LINE_W, h), edge));
    playhead(window, x, top, bottom);
}
/// The edge of the rare control that needs one (a field on a well): its border color.
pub fn outline() -> Hsla { theme::c(theme::LINE_OUTLINE) }
/// The solid edge as a border color (a div that sits between regions).
pub fn edge_color() -> Hsla { theme::c(theme::LINE_EDGE) }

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
        // The solid side is one device pixel, a hairline, against the box (Leo 2026-12-04, pin 118: "maybe hairline here").
        if let Some(s) = solid {
            let t = hair(window);
            let r = match s {
                Side::Top => super::bounds(x, y - t, w, t),
                Side::Bottom => super::bounds(x, y + hh, w, t),
                Side::Left => super::bounds(x - t, y, t, hh),
                Side::Right => super::bounds(x + w, y, t, hh),
            };
            window.paint_quad(fill(r, theme::c(theme::LINE_EDGE)));
        }
    }).size_full())
}

/// A debossed line inside the element's `side`, over its own fill (no border slot): the dark half point at the edge's
/// inner side, the light one outside it, across or down. The browser's right edge takes it (Leo 2026-12-04, board pin
/// 133, "do groove"): a line down with its light half, where nothing crosses it.
pub fn groove(side: Side) -> gpui::Div {
    div().absolute().top_0().left_0().right_0().bottom_0().child(canvas(|_, _, _| (), move |b, _, window, _| {
        let (x, y, w, hh) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        let (l, half) = (theme::LINE_W, theme::LINE_W / 2.0);
        let (dark, light) = (theme::c(theme::LINE_DARK), theme::c(theme::LINE_LIGHT));
        match side {
            Side::Top => h(window, x, y, w),
            Side::Bottom => h(window, x, y + hh - l, w),
            Side::Left | Side::Right => {
                let x0 = if side == Side::Left { x } else { x + w - l };
                window.paint_quad(fill(super::bounds(x0, y, half, hh), dark));
                window.paint_quad(fill(super::bounds(x0 + half, y, half, hh), light));
            }
        }
    }).size_full())
}

/// The split where two clips (or notes) touch: their own color 30% darker, not a grey line, so it reads as part of them
/// (Leo 2026-12-04, clip-splits option 2, "i like this"; Session View, Arrangement and piano roll).
pub fn seam(c: Hsla) -> Hsla { Hsla { l: c.l * 0.7, ..c } }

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
