//! Options to pick from (Leo 2026-12-02, pins on the lab's timeline parts): how the ruler marks its bar numbers ("propose
//! different options how to outline numbers here") and how the picture's cut marks are drawn ("dont like this yellow
//! lines feels weird"). A try drawn here in the ruler's own tokens, not the arrangement's painter: N1 and K1 are today's.
use super::{Lab, say, section};
use crate::kit::theme;
use gpui::{AnyElement, Bounds, Context, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, size};

const W: f32 = 900.0;
const BAR: f32 = 48.0;
const NUM: f32 = 20.0; // the bar numbers' strip
const PLAY: f32 = 16.0; // the play strip under it

#[derive(Clone, Copy)]
enum Num { Now, Line, Bare, Foot, Small, Phrase }
#[derive(Clone, Copy)]
enum Cut { Now, Thin, Grey, Gap, Ticks, Dim }

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }

fn paint_ruler(n: Num, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width));
    window.paint_quad(fill(r(x0, y0, w, NUM), theme::c(theme::FILL_3_SOLID)));
    window.paint_quad(fill(r(x0, y0 + NUM, w, PLAY), theme::c(theme::FILL_2_TWICE_SOLID)));
    window.paint_quad(fill(r(x0, y0 + NUM + PLAY - 1.0, w, 1.0), theme::c(theme::EDGE)));
    let tick = theme::c(theme::RULER_TICK);
    let ink = theme::c(theme::RULER_TEXT);
    let mut bar = 1;
    let mut x = x0 + 4.0;
    while x < x0 + w - 20.0 {
        window.paint_quad(fill(r(x.round(), y0 + NUM, 1.0, PLAY - 1.0), theme::c(theme::FILL_2_SOLID)));
        let label = bar.to_string();
        let foot = y0 + NUM;
        match n {
            Num::Now => {
                window.paint_quad(fill(r(x, foot - 8.0, 1.0, 8.0), tick));
                window.paint_quad(fill(r(x, foot - 8.0, 3.0, 1.0), tick));
                crate::app::lab_text(window, cx, &label, x + 5.0, foot - 15.0, theme::T_SM, ink);
            }
            Num::Line => {
                window.paint_quad(fill(r(x, y0, 1.0, NUM), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 16.0, theme::T_SM, ink);
            }
            Num::Bare => crate::app::lab_text(window, cx, &label, x + 3.0, foot - 16.0, theme::T_SM, ink),
            Num::Foot => {
                window.paint_quad(fill(r(x, foot - 4.0, 1.0, 4.0), tick));
                crate::app::lab_text(window, cx, &label, x + 3.0, foot - 17.0, theme::T_SM, ink);
            }
            Num::Small => {
                window.paint_quad(fill(r(x, foot - 6.0, 1.0, 6.0), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 14.0, theme::T_XS, theme::c(theme::FG_2));
            }
            Num::Phrase => {
                let strong = bar % 4 == 1;
                window.paint_quad(fill(r(x, if strong { y0 } else { foot - 5.0 }, 1.0, if strong { NUM } else { 5.0 }), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 16.0, theme::T_SM, if strong { ink } else { theme::c(theme::FG_3) });
            }
        }
        bar += 1;
        x += BAR;
    }
}

/// The ruler and the picture's row under it, with cut marks after bars 2.6, 5, 7.2 and 11.
fn paint_cuts(k: Cut, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    paint_ruler(Num::Now, Bounds::new(b.origin, size(b.size.width, px(NUM + PLAY))), window, cx);
    let (py, ph) = (y0 + NUM + PLAY, h - NUM - PLAY);
    window.paint_quad(fill(r(x0, py, w, ph), theme::c(theme::FILL_1_SOLID)));
    let cuts: Vec<f32> = [1.6f32, 4.0, 6.2, 10.0].iter().map(|b| x0 + 4.0 + b * BAR).collect();
    // The filmstrip: a shot's frames in one shade, the next a little lighter (the made-up picture's own colors are
    // the frames' and stand in as the page's grey steps).
    let mut edges = vec![x0 + 4.0];
    edges.extend(cuts.iter().copied());
    edges.push(x0 + 4.0 + 13.0 * BAR);
    let shades = [theme::FILL_2_SOLID, theme::FILL_3_SOLID, theme::FILL_2_TWICE_SOLID, theme::FILL_3_SOLID, theme::FILL_2_SOLID];
    for (i, win) in edges.windows(2).enumerate() {
        let gap = if matches!(k, Cut::Gap) { 2.0 } else { 0.0 };
        window.paint_quad(fill(r(win[0] + if i > 0 { gap } else { 0.0 }, py + 3.0, win[1] - win[0] - if i > 0 { gap } else { 0.0 }, ph - 6.0), theme::c(shades[i % shades.len()])));
        crate::app::lab_text(window, cx, &format!("Shot {}", i + 1), win[0] + 6.0, py + ph / 2.0 - 8.0, theme::T_XS, theme::c(theme::FG_2));
    }
    let yel = theme::c(theme::WARNING);
    for &c in &cuts {
        let c = c.round();
        match k {
            Cut::Now => {
                window.paint_quad(fill(r(c - 1.0, y0, 2.0, NUM + PLAY - 1.0), yel));
                window.paint_quad(fill(r(c - 1.0, py + 3.0, 2.0, ph - 6.0), yel));
            }
            Cut::Thin => {
                window.paint_quad(fill(r(c, py + 3.0, 1.0, ph - 6.0), yel));
                let mut pb = gpui::PathBuilder::fill();
                let fy = y0 + NUM + PLAY - 1.0;
                pb.move_to(point(px(c - 3.5), px(fy)));
                pb.line_to(point(px(c + 4.5), px(fy)));
                pb.line_to(point(px(c + 0.5), px(fy - 5.0)));
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, yel); }
            }
            Cut::Grey => window.paint_quad(fill(r(c, py + 3.0, 1.0, ph - 6.0), theme::ca(theme::WHITE, 0.5))),
            Cut::Gap => {}
            Cut::Ticks => {
                window.paint_quad(fill(r(c - 0.5, py, 2.0, 6.0), yel));
                window.paint_quad(fill(r(c - 0.5, py + ph - 6.0, 2.0, 6.0), yel));
            }
            Cut::Dim => {
                window.paint_quad(fill(r(c, y0, 1.0, NUM + PLAY - 1.0), theme::c(theme::FG_3)));
                window.paint_quad(fill(r(c, py + 3.0, 1.0, ph - 6.0), theme::c(theme::FG_3)));
            }
        }
    }
}

fn row(lab: &mut Lab, group: &str, label: &str, h: f32, el: AnyElement) -> AnyElement {
    say(lab, format!("Ruler options · {group} · {label}"));
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(div().w(px(W)).h(px(h)).flex_none().child(el))
        .into_any_element()
}

pub fn ruler_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let nums = [
        (Num::Now, "N1 · now: a hooked tick, the number after it"),
        (Num::Line, "N2 · a line the strip's height, the number beside it (Pro Tools)"),
        (Num::Bare, "N3 · the number only; the play strip's lines mark the bar (Live)"),
        (Num::Foot, "N4 · a short tick at the foot, the number above it"),
        (Num::Small, "N5 · smaller, quieter numbers"),
        (Num::Phrase, "N6 · every 4th bar a full line and bright, the rest quiet"),
    ];
    let mut a = div().flex().flex_col();
    for (n, label) in nums {
        a = a.child(row(lab, "Numbers", label, NUM + PLAY, canvas(|_, _, _| (), move |b, _, window, cx| paint_ruler(n, b, window, cx)).size_full().into_any_element()));
    }
    let cuts = [
        (Cut::Now, "K1 · now: 2 px yellow down the ruler and the picture"),
        (Cut::Thin, "K2 · 1 px yellow in the picture, a small mark on the ruler's foot"),
        (Cut::Grey, "K3 · 1 px white at half, in the picture only"),
        (Cut::Gap, "K4 · no line: a gap between shots, as between clips"),
        (Cut::Ticks, "K5 · short yellow ticks at the picture's top and bottom"),
        (Cut::Dim, "K6 · 1 px grey down the ruler and the picture"),
    ];
    let mut c = div().flex().flex_col();
    for (k, label) in cuts {
        c = c.child(row(lab, "Cut marks", label, NUM + PLAY + 44.0, canvas(|_, _, _| (), move |b, _, window, cx| paint_cuts(k, b, window, cx)).size_full().into_any_element()));
    }
    div().flex().flex_col()
        .child(section("Bar numbers on the ruler", a))
        .child(section("The picture's cut marks (ruler and picture row)", c))
        .into_any_element()
}
