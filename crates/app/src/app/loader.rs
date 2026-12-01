//! The project loader (web ui/ProjectLoader.tsx, openWait.ts): the Slab over "Opening the project", then the plug-in
//! count and a 1 px bar, drawn over the window until the project's plug-ins have loaded (editor_core::loader).
//! The Slab is drawn column by column (one device pixel wide quads), lit by the four motions taking turns.
use super::*;
use editor_core::loader as ld;
use gpui::{canvas, fill, point, size, Bounds, Pixels};

/// Pixels per unit of the Slab's box (the web's 104 px wide for 28 units).
const UNIT: f32 = 104.0 / 28.0; // ds-ok: the logo's size
const BAR_W: f32 = 160.0; // ds-ok: the bar's width, as the web's w-40

/// The Slab at `t_ms` into the show, `still` for reduced motion.
fn slab(window: &mut Window, b: Bounds<Pixels>, t_ms: u64, still: bool) {
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let cols = (20.0 * UNIT).round() as i32;
    for i in 0..cols {
        let x = (i as f32 + 0.5) / UNIT;
        let (top, bot) = (ld::TOP, ld::bottom(x));
        let lit = if still { ld::still(x) } else { ld::lit_from(t_ms, x) }.map(|y| y.clamp(top, bot));
        let col = |y0: f32, y1: f32, color: theme::Col| {
            let (a, c) = ((oy + (y0 - 4.0) * UNIT).round(), (oy + (y1 - 4.0) * UNIT).round());
            // ds-ok-next: one device pixel column
            (c > a).then(|| fill(Bounds { origin: point(px(ox + i as f32), px(a)), size: size(px(1.0), px(c - a)) }, theme::c(color)))
        };
        let (dim, white) = match lit { Some(y) => (col(top, y, theme::FILL_2_SOLID), col(y, bot, theme::WHITE)), None => (col(top, bot, theme::FILL_2_SOLID), None) };
        for q in [dim, white].into_iter().flatten() { window.paint_quad(q); }
    }
}

/// The loader over the whole window; it takes the mouse.
pub(super) fn view(p: Option<&ld::Progress>, t_ms: u64) -> gpui::Div {
    let still = std::env::var_os("TOGEDA_REDUCED_MOTION").is_some();
    let line = ld::text(p);
    div().absolute().inset_0().occlude().bg(theme::c(theme::PAGE))
        .flex().flex_col().items_center().justify_center().gap(theme::sp(2.5))
        .child(canvas(|_, _, _| (), move |b, _, window, _| slab(window, b, t_ms, still))
            .w(px(20.0 * UNIT)).h(px(12.0 * UNIT))) // ds-ok: the logo's box
        .child(div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG_3)).child("Opening the project"))
        .child(div().h(px(theme::T_SM * theme::LEADING)).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_3)).child(line))
        .child(div().w(px(BAR_W)).h(px(theme::LINE_W)).bg(theme::c(theme::FILL_2)).when(p.is_some_and(|p| p.total > 0), |d| {
            d.child(div().h_full().w(px(BAR_W * p.map_or(0.0, ld::fraction))).bg(theme::c(theme::FG_3)))
        }))
}
