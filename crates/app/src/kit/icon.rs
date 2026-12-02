//! The icon set for toolbars (web `svg.icon.stroke`: 1 px line drawings): transport, loop and the right-hand strip.
//! Each icon is a few polylines in a unit square, stroked at 1 px in the control's text color; `button` wraps one in
//! the kit's square tool button (lit grey when on, red while recording) with a VoiceOver name. A name for the info bar
//! goes on with `info::tip`; nothing depends on it.
use super::theme;
use gpui::{Bounds, Div, PathBuilder, Pixels, Role, Stateful, Toggled, Window, canvas, div, point, prelude::*, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon { Play, Stop, Record, Loop, Comment, History, Share, Export, Import, Bug }

type Line = (&'static [(f32, f32)], bool);

/// Polylines in 0..1 (the bool closes the line).
fn lines(i: Icon) -> &'static [Line] {
    match i {
        Icon::Play => &[(&[(0.32, 0.2), (0.8, 0.5), (0.32, 0.8)], true)],
        Icon::Stop => &[(&[(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)], true)],
        Icon::Record => &[],
        Icon::Loop => &[
            (&[(0.18, 0.4), (0.18, 0.3), (0.82, 0.3)], false), (&[(0.72, 0.2), (0.82, 0.3), (0.72, 0.4)], false),
            (&[(0.82, 0.6), (0.82, 0.7), (0.18, 0.7)], false), (&[(0.28, 0.6), (0.18, 0.7), (0.28, 0.8)], false),
        ],
        Icon::Comment => &[(&[(0.15, 0.2), (0.85, 0.2), (0.85, 0.65), (0.5, 0.65), (0.3, 0.85), (0.3, 0.65), (0.15, 0.65)], true)],
        Icon::History => &[(&[(0.5, 0.28), (0.5, 0.5), (0.66, 0.6)], false)],
        Icon::Share => &[
            (&[(0.32, 0.4), (0.2, 0.4), (0.2, 0.85), (0.8, 0.85), (0.8, 0.4), (0.68, 0.4)], false),
            (&[(0.5, 0.62), (0.5, 0.14)], false), (&[(0.34, 0.3), (0.5, 0.14), (0.66, 0.3)], false),
        ],
        Icon::Export => &[
            (&[(0.5, 0.2), (0.2, 0.2), (0.2, 0.8), (0.8, 0.8), (0.8, 0.5)], false),
            (&[(0.45, 0.55), (0.85, 0.15)], false), (&[(0.6, 0.15), (0.85, 0.15), (0.85, 0.4)], false),
        ],
        // The bug's legs and feelers; its body and head are circles (paint).
        Icon::Bug => &[
            (&[(0.3, 0.5), (0.14, 0.42)], false), (&[(0.7, 0.5), (0.86, 0.42)], false),
            (&[(0.29, 0.62), (0.12, 0.62)], false), (&[(0.71, 0.62), (0.88, 0.62)], false),
            (&[(0.32, 0.76), (0.16, 0.86)], false), (&[(0.68, 0.76), (0.84, 0.86)], false),
            (&[(0.44, 0.2), (0.36, 0.1)], false), (&[(0.56, 0.2), (0.64, 0.1)], false),
        ],
        Icon::Import => &[
            (&[(0.2, 0.55), (0.2, 0.8), (0.8, 0.8), (0.8, 0.55)], false),
            (&[(0.5, 0.15), (0.5, 0.62)], false), (&[(0.33, 0.45), (0.5, 0.62), (0.67, 0.45)], false),
        ],
    }
}

/// A circle (centre, radius in 0..1) as a closed polyline.
fn circle(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    (0..24).map(|k| { let a = k as f32 / 24.0 * std::f32::consts::TAU; (cx + r * a.cos(), cy + r * a.sin()) }).collect()
}

/// Paints `i` in the square `b` with a 1 px line (a filled disc for Record when `solid`).
pub fn paint(window: &mut Window, b: Bounds<Pixels>, i: Icon, color: gpui::Hsla, solid: bool) {
    let size = f32::from(b.size.width).min(f32::from(b.size.height));
    let (ox, oy) = (f32::from(b.origin.x) + (f32::from(b.size.width) - size) / 2.0, f32::from(b.origin.y) + (f32::from(b.size.height) - size) / 2.0);
    let at = |(x, y): (f32, f32)| point(px(ox + x * size), px(oy + y * size));
    let mut stroke = |pts: &[(f32, f32)], close: bool, fill: bool| {
        let mut pb = if fill { PathBuilder::fill() } else { PathBuilder::stroke(px(1.0)) };
        let Some(first) = pts.first() else { return };
        pb.move_to(at(*first));
        for p in &pts[1..] { pb.line_to(at(*p)); }
        if close { pb.close(); }
        if let Ok(p) = pb.build() { window.paint_path(p, color); }
    };
    match i {
        Icon::Record => { let c = circle(0.5, 0.5, 0.3); stroke(&c, true, solid); }
        Icon::History => { let c = circle(0.5, 0.5, 0.36); stroke(&c, true, false); for (pts, close) in lines(i) { stroke(pts, *close, false); } }
        Icon::Bug => {
            let (body, head) = (circle(0.5, 0.58, 0.24), circle(0.5, 0.3, 0.1));
            stroke(&body, true, false); stroke(&head, true, false);
            for (pts, close) in lines(i) { stroke(pts, *close, false); }
        }
        _ => for (pts, close) in lines(i) { stroke(pts, *close, false); },
    }
}

/// A square tool button with an icon. `on` lights it grey (a toggle that is on); `danger` makes it red (Record while
/// a take records). `name` is what VoiceOver reads.
pub fn button(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: bool, danger: bool) -> Stateful<Div> {
    let color = if danger || on { theme::c(theme::WHITE) } else { theme::c(theme::FG_2) };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .aria_toggled(if on || danger { Toggled::True } else { Toggled::False })
        .flex().flex_none().items_center().justify_center()
        .w(px(theme::H_CTL_SM + 6.0)).h(px(theme::H_CTL_SM))
        .rounded(px(theme::R2))
        .when(on, |d| d.bg(theme::c(theme::FILL_4)))
        .when(danger, |d| d.bg(theme::c(theme::DANGER)))
        .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
        .cursor_pointer()
        .child(canvas(|_, _, _| (), move |b, _, window, _| paint(window, b, icon, color, danger)).size(px(14.0)))
}
