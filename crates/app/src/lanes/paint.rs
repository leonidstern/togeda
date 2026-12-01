//! Painting the lanes: the line over a track's clips (a dark halo under it so it reads on any track color), the points
//! as small squares (picked ones in the accent, the one under the pointer larger), and the picker chip in the header.
//! `Frame` is what the timeline hands the painter each frame: only the rows in view.
use super::geo::{own_buttons, picker_rect, polyline, Geo, OwnBtn, MAIN};
use super::values::to_frac;
use crate::kit::theme;
use crate::kit::toggle::{boxed, text, text_w};
use gpui::{App, Bounds, PathBuilder, Pixels, TextAlign, Window, point, px, size};
use project::types::AutoPt;
use std::collections::BTreeSet;

/// Point squares are skipped when more than this many are in view (a recorded ride): the line is enough.
const MAX_MARKERS: usize = 400;
const MARK: f32 = 4.0; // half a point's side
const MARK_HOT: f32 = 5.5;

#[derive(Clone, Debug, Default)]
pub struct RowFrame {
    /// The track's row in the timeline (`geo::MAIN`: Main's).
    pub ti: usize,
    /// The lane's own row under the track (None: the lane over the track's clips).
    pub own: Option<usize>,
    pub target: String,
    pub label: String,
    pub read: bool,
    /// The lane's points, with a held drag already applied.
    pub pts: Vec<AutoPt>,
    /// What the lane shows with no points.
    pub static_v: f64,
    pub sel: BTreeSet<String>,
    pub hover: Option<String>,
    /// The lane's time selection (ticks), drawn as a light band.
    pub range: Option<(f64, f64)>,
}
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub show: bool,
    pub rows: Vec<RowFrame>,
    /// Main's row: its top under the arrangement's top, and its height (its own rows follow, `auto_h` each).
    pub main: Option<(f32, f32)>,
    pub auto_h: f32,
}
impl Frame {
    pub fn row(&self, ti: usize) -> Option<&RowFrame> { self.rows.iter().find(|r| r.ti == ti && r.own.is_none()) }
}

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }

fn stroke(window: &mut Window, pts: &[(f32, f32)], w: f32, color: gpui::Hsla) {
    let mut it = pts.iter();
    let Some(&(x, y)) = it.next() else { return };
    let mut pb = PathBuilder::stroke(px(w));
    pb.move_to(point(px(x), px(y)));
    for &(x, y) in it { pb.line_to(point(px(x), px(y))); }
    if let Ok(p) = pb.build() { window.paint_path(p, color); }
}

/// The lanes of the tracks' rows (`main` false) or of Main's block (true) in `f`, inside the arrangement (`area`: its x,
/// y, width and height in the window). The caller has set the content mask to the area they sit in.
pub fn paint(window: &mut Window, f: &Frame, geo: &Geo, area: (f32, f32, f32, f32), main: bool) {
    let (ax, ay, aw, _) = area;
    for r in f.rows.iter().filter(|r| (r.ti == MAIN) == main) {
        let og;
        let geo = match (r.ti == MAIN, r.own, f.main) {
            (true, None, Some((top, h))) => { og = geo.main_row(top, h); &og }
            (true, Some(k), Some((top, h))) => { og = geo.main_row(top + h + k as f32 * f.auto_h, f.auto_h); &og }
            (false, Some(k), _) => { og = geo.own(r.ti, k); &og }
            _ => geo,
        };
        if let Some((s, e)) = r.range {
            let (top, bottom) = geo.range(r.ti);
            let (x0, x1) = ((ax + geo.x_of(s)).max(ax), (ax + geo.x_of(e)).min(ax + aw));
            if x1 > x0 { boxed(window, bounds(x0, ay + top, x1 - x0, bottom - top), theme::ca(theme::SEL_TIME, 0.22), Some(theme::ca(theme::SEL_TIME, 0.5))); }
        }
        let (line, halo) = if r.read { (theme::c(theme::FG), theme::ca(theme::EDGE, 0.5)) } else { (theme::c(theme::FG_3), theme::ca(theme::EDGE, 0.3)) };
        let at = |l: Vec<(f32, f32)>| -> Vec<(f32, f32)> { l.into_iter().map(|(x, y)| (ax + x, ay + y)).collect() };
        let l = at(polyline(geo, r.ti, &r.pts, &r.target, r.static_v, 0.0, aw));
        stroke(window, &l, 3.5, halo);
        stroke(window, &l, theme::RING_W, line);
        let in_view: Vec<&AutoPt> = r.pts.iter().filter(|p| { let x = geo.x_of(p.tick); x >= -MARK_HOT && x <= aw + MARK_HOT }).collect();
        if in_view.len() > MAX_MARKERS { continue; }
        for p in in_view {
            let (x, y) = (ax + geo.x_of(p.tick), ay + geo.y_of(r.ti, to_frac(&r.target, p.v)));
            let s = if r.hover.as_deref() == Some(p.id.as_str()) { MARK_HOT } else { MARK };
            let fill = if r.sel.contains(&p.id) { theme::ACCENT } else if r.read { theme::FG } else { theme::FG_3 };
            boxed(window, bounds(x - s, y - s, s * 2.0, s * 2.0), theme::c(fill), Some(theme::ca(theme::EDGE, 0.6)));
        }
    }
}

/// The picker chip in a header whose top-left is (x, y): the lane's name and a small arrow.
pub fn picker(window: &mut Window, cx: &mut App, r: &RowFrame, x: f32, y: f32) {
    let (cx0, cy0, w, h) = picker_rect(x, y);
    boxed(window, bounds(cx0, cy0, w, h), theme::c(theme::FILL_3_SOLID), None);
    let color = theme::c(if r.read { theme::FG } else { theme::FG_3 });
    let room = w - 22.0;
    let mut label = r.label.clone();
    while label.chars().count() > 1 && text_w(window, &label, theme::T_XS, false) > room { label.pop(); }
    text(window, cx, &label, cx0 + 6.0, cy0 + (h - theme::T_XS - 4.0) / 2.0, theme::T_XS, color, TextAlign::Left, false);
    let (tx, ty) = (cx0 + w - 12.0, cy0 + h / 2.0 - 1.5);
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(tx), px(ty)));
    pb.line_to(point(px(tx + 6.0), px(ty)));
    pb.line_to(point(px(tx + 3.0), px(ty + 4.0)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::FG_2)); }
}

/// The header of a lane in its own row (top-left (x, y), `h` tall): its color strip, name, and Read, Off and Hide.
pub fn own_header(window: &mut Window, cx: &mut App, r: &RowFrame, x: f32, y: f32, w: f32, h: f32, color: gpui::Hsla) {
    boxed(window, bounds(x, y, w, h), theme::c(theme::FILL_1_SOLID), None);
    boxed(window, bounds(x, y, 3.0, h), color, None);
    // The full name, wrapped to two lines between words (no hover-only text).
    let lines = crate::session_view::paint::wrap(window, &r.label, theme::T_XS, false, 86.0, 2);
    let lh = theme::T_XS + 3.0;
    let ty = y + (h - lh * lines.len() as f32) / 2.0;
    for (i, l) in lines.iter().enumerate() {
        text(window, cx, l, x + 22.0, ty + i as f32 * lh, theme::T_XS, theme::c(if r.read { theme::FG } else { theme::FG_3 }), TextAlign::Left, false);
    }
    for (b, (bx, by, bw, bh)) in own_buttons(x, y) {
        let lit = match b { OwnBtn::Read => r.read, OwnBtn::Off => !r.read, OwnBtn::Hide => false };
        boxed(window, bounds(bx, by, bw, bh), theme::c(if lit { theme::FILL_4_SOLID } else { theme::FILL_3_SOLID }), None);
        let word = match b { OwnBtn::Read => "Read", OwnBtn::Off => "Off", OwnBtn::Hide => "Hide" };
        text(window, cx, word, bx + bw / 2.0, by + (bh - theme::T_XS - 4.0) / 2.0, theme::T_XS, theme::c(theme::FG), TextAlign::Center, false);
    }
}
