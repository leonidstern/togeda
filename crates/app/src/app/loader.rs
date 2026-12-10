//! The project loader (web ui/ProjectLoader.tsx, loaderMotion.ts, openWait.ts): the Slab over "Opening the project",
//! then the plug-in count and a 1 px bar, drawn over the window until the project's plug-ins have loaded
//! (editor_core::loader). The Slab plays slabMotion.js's four motions back to back (Together, Playhead, the stereo meter
//! with peak marks, Speaker), drawn as antialiased paths in the web's 104 px box (viewBox -4 0 28 20).
use super::*;
use editor_core::loader as ld;
use gpui::{canvas, point, Bounds, Global, PathBuilder, Pixels};

/// The web's box: 104 px for 28 units, 20 units high.
const W: f32 = 104.0; // ds-ok: the logo's size
const UNIT: f32 = W / 28.0;
const BAR_W: f32 = 160.0; // ds-ok: the bar's width, as the web's w-40

/// For shots: the loader shown over the editor at this moment of its show with this count (`loader:<ms>` steps).
pub(crate) struct LoaderShot(pub Option<ld::Progress>, pub u64);
impl Global for LoaderShot {}

fn slab(window: &mut Window, b: Bounds<Pixels>, t_ms: u64, still: bool) {
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let at = |(x, y): (f32, f32)| point(px(ox + (x + 4.0) * UNIT), px(oy + y * UNIT));
    for s in if still { ld::still() } else { ld::frame(t_ms) } {
        if s.pts.len() < 3 || s.alpha <= 0.0 { continue; }
        let mut pb = PathBuilder::fill();
        pb.move_to(at(s.pts[0]));
        for &p in &s.pts[1..] { pb.line_to(at(p)); }
        pb.close();
        let col = match s.paint { ld::Paint::Dim => theme::FILL_2_SOLID, ld::Paint::Lit => theme::WHITE, ld::Paint::Cut => theme::PAGE };
        if let Ok(path) = pb.build() { window.paint_path(path, theme::ca(col, s.alpha)); } // ds-ok: the logo's motion fades
    }
}

/// The loader over the whole window; it takes the mouse.
/// What covers the window in the loader's first 150 ms: the page's color, no logo yet.
pub(super) fn cover() -> gpui::Div { div().absolute().inset_0().occlude().bg(theme::c(theme::PAGE)) }

/// `still`: Reduce Motion (the Mac's setting, or `TOGEDA_REDUCED_MOTION`): the logo stands still.
pub(super) fn view(p: Option<&ld::Progress>, t_ms: u64, still: bool) -> gpui::Div {
    let line = ld::text(p);
    // web: grid place-content-center justify-items-center gap-2.5; text-sm, then text-xs, both fg-3.
    div().absolute().inset_0().occlude().bg(theme::c(theme::PAGE))
        .flex().flex_col().items_center().justify_center().gap(theme::sp(2.5))
        .child(canvas(|_, _, _| (), move |b, _, window, _| slab(window, b, t_ms, still))
            .flex_none().w(px(W)).h(px(20.0 * UNIT))) // ds-ok: the logo's box
        .child(div().flex_none().whitespace_nowrap().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("Opening the project"))
        .child(div().flex_none().whitespace_nowrap().h(px(theme::T_XS * theme::LEADING)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(line))
        .child(div().flex_none().w(px(BAR_W)).h(px(theme::LINE_W)).bg(theme::c(theme::FILL_2)).when(p.is_some_and(|p| p.total > 0), |d| {
            d.child(div().h_full().w(px(BAR_W * p.map_or(0.0, ld::fraction))).bg(theme::c(theme::FG_3)))
        }).when(!p.is_some_and(|p| p.total > 0), |d| d.invisible()))
}
