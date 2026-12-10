//! The line system (Leo 2026-12-04, "do recs and everything 1pt" on the line audit): every line in the editor is
//! 1 pt, in one of the line tokens, drawn through kit::line. Each role here at its real size on the page and on a
//! fill, then six times as big, so the debossed line's two halves show on any screen.
use super::{Lab, section};
use crate::kit::{line, theme};
use gpui::{AnyElement, Bounds, Hsla, IntoElement, ParentElement, Styled, Window, canvas, div, fill, point, px, size};

const W: f32 = theme::H_TRACK * 4.0; // ds-ok: a 256 pt strip for each role
const H: f32 = theme::H_TRACK * 0.75; // ds-ok: 48 pt
const ZOOM: f32 = 6.0; // ds-ok: the magnifier's zoom
const LOUPE: f32 = H;

#[derive(Clone, Copy)]
enum Role { Edge, Groove, GrooveDown, Bar, Beat, Well, Outline, Focus, Mark }

/// Paints `role` at (`x`, `y`) at size `k` (1 = real), a strip `w` by `h`.
fn paint(window: &mut Window, role: Role, x: f32, y: f32, w: f32, h: f32, k: f32) {
    let r = |x0: f32, y0: f32, ww: f32, hh: f32| Bounds::new(point(px(x0), px(y0)), size(px(ww), px(hh)));
    let q = |window: &mut Window, b, c: Hsla| window.paint_quad(fill(b, c));
    q(window, r(x, y, w, h), theme::c(theme::PAGE));
    q(window, r(x + w / 2.0, y, w / 2.0, h), theme::c(theme::FILL_2_SOLID));
    let lw = theme::LINE_W * k;
    let (cx, cy) = (x + w / 2.0 - lw / 2.0, y + h / 2.0 - lw / 2.0);
    match role {
        Role::Edge => q(window, r(x, cy, w, lw), theme::c(theme::LINE_EDGE)),
        Role::Groove => {
            q(window, r(x, cy, w, lw / 2.0), theme::c(theme::LINE_DARK));
            q(window, r(x, cy + lw / 2.0, w, lw / 2.0), theme::c(theme::LINE_LIGHT));
        }
        Role::GrooveDown => q(window, r(cx, y, lw, h), theme::c(theme::LINE_DARK)),
        Role::Bar => q(window, r(cx, y, lw, h), line::Grid::Bar.color()),
        Role::Beat => q(window, r(cx, y, lw, h), line::Grid::Beat.color()),
        Role::Well => {
            q(window, r(x, y, w, h), theme::c(theme::WELL));
            q(window, r(cx, y, lw, h), line::Grid::Well.color());
        }
        Role::Outline | Role::Focus => {
            let c = if matches!(role, Role::Focus) { theme::c(theme::ACCENT) } else { line::outline() };
            let (bx, by, bw, bh) = (x + w * 0.2, y + h * 0.25, w * 0.6, h * 0.5);
            for b in [r(bx, by, bw, lw), r(bx, by + bh - lw, bw, lw), r(bx, by, lw, bh), r(bx + bw - lw, by, lw, bh)] { q(window, b, c); }
        }
        Role::Mark => q(window, r(cx, y, lw, h), theme::c(theme::WHITE)),
    }
}

fn row(name: &str, token: &str, role: Role) -> AnyElement {
    let words = div().w(theme::sp(60.)).flex_none().flex().flex_col()
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(name.to_string()))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(token.to_string()));
    let real = canvas(|_, _, _| (), move |b, _, window, _| paint(window, role, f32::from(b.origin.x), f32::from(b.origin.y), W, H, 1.0)).w(px(W)).h(px(H));
    let big = canvas(|_, _, _| (), move |b, _, window, _| {
        window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
            let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
            paint(window, role, x - (W * ZOOM - LOUPE) / 2.0, y - (H * ZOOM - LOUPE) / 2.0, W * ZOOM, H * ZOOM, ZOOM);
        })
    }).w(px(LOUPE)).h(px(LOUPE));
    div().flex().items_center().gap(theme::sp(2.)).py(theme::sp(1.)).child(words).child(real).child(big).into_any_element()
}

pub fn lines(_: &mut Lab, _: &mut Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let rows = div().flex().flex_col()
        .child(row("Edge", "line-edge · line::edge_h/v, edge_color(): between regions (toolbar, browser, Detail View top)", Role::Edge))
        .child(row("Groove across", "line-dark over line-light · line::h, edge(): dividers and the line between tracks", Role::Groove))
        .child(row("Groove down", "line-dark · line::v: dividers down, one dark line", Role::GrooveDown))
        .child(row("Bar line", "line-grid-bar · line::grid_v(Grid::Bar)", Role::Bar))
        .child(row("Beat and row line", "line-grid · line::grid_v/h(Grid::Beat)", Role::Beat))
        .child(row("Beat line in a well", "line-grid-well · line::Grid::Well: the Clip View's waveform", Role::Well))
        .child(row("Outline", "line-outline · line::outline(): a field in a well; controls have none", Role::Outline))
        .child(row("Focus", "accent · the keyboard ring", Role::Focus))
        .child(row("Mark", "white · the playhead (insert line and drop marks the accent)", Role::Mark));
    section("Every line is 1 pt, in a line token, drawn through kit::line: on the page, on a fill, and × 6", rows)
}
