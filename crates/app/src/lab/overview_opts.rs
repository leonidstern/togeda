//! Colors for the overview's view box (Leo 2026-12-02, a pin on the overview strip: "i dont like this blue here
//! propose different color for zoom", then "show options"). Each option is the whole strip at its real size, the same
//! tracks, sections, loop, box and playhead as app/timeline_overview.rs draws them; only the box changes. O1 is today's.
use super::{Lab, say, section};
use crate::kit::theme;
use crate::overview;
use gpui::{AnyElement, Bounds, Context, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, fill, point, px, size};

#[derive(Clone, Copy)]
enum Look { Blue, White, Grey, Lighter, Shade, Half }

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds { origin: point(px(x), px(y)), size: size(px(w.max(0.0)), px(h.max(0.0))) } }
fn frame(window: &mut Window, b: Bounds<Pixels>, c: Hsla) { window.paint_quad(gpui::outline(b, c, gpui::BorderStyle::default())); }

/// The strip's length in beats, the view (box) and the playhead: bars 9 to 21 of a 34-bar project.
const TOTAL: f64 = 136.0; // ds-ok: 34 bars of 4/4
const VIEW: (f64, f64) = (32.0, 80.0); // ds-ok: bars 9 to 21
const PLAYHEAD: f64 = 44.0; // ds-ok: bar 12
/// Sections: Intro, Verse, Chorus, Verse 2, Outro (as in the Tempo track picture).
const SECTIONS: [(f64, f64); 5] = [(0.0, 16.0), (16.0, 48.0), (48.0, 80.0), (80.0, 112.0), (112.0, 128.0)]; // ds-ok: section bounds in beats
const LOOP: (f64, f64) = (0.0, 16.0); // ds-ok: the loop over the Intro, off

/// Each track's palette slot (project::KEPT index) and its clips in beats.
fn tracks() -> Vec<(u32, Vec<(f64, f64)>)> {
    let t = |k: usize| theme::TRACK[project::KEPT[k] as usize];
    vec![
        (t(0), vec![(0.0, 128.0)]), // ds-ok: Drums, the whole project
        (t(1), vec![(16.0, 116.0)]), // ds-ok: Bass from the Verse
        (t(2), vec![(0.0, 48.0), (52.0, 128.0)]), // ds-ok: Keys, a gap in the Chorus
        (t(4), vec![(48.0, 112.0)]), // ds-ok: Lead in Chorus and Verse 2
        (t(5), vec![(16.0, 40.0), (80.0, 104.0)]), // ds-ok: Vocal in the verses
        (t(6), vec![(112.0, 128.0)]), // ds-ok: Pad in the Outro
    ]
}

/// The strip as timeline_overview.rs paints it, with the box drawn as `look`.
fn paint(look: Look, b: Bounds<Pixels>, window: &mut Window) {
    let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let dpr = window.scale_factor().max(1.0);
    let x = |t: f64| ((ox + (t / TOTAL) as f32 * w) * dpr).round() / dpr;
    window.paint_quad(fill(b, theme::c(theme::FILL_1_SOLID)));
    for (i, (s, e)) in SECTIONS.iter().enumerate() {
        if i % 2 == 0 { window.paint_quad(fill(r(x(*s), oy, x(*e) - x(*s), h), theme::c(theme::FILL_2))); }
    }
    let (top, room) = (6.0, h - 11.0); // ds-ok: the strip's line area, as timeline_overview.rs
    let list = tracks();
    for ((color, clips), (y, lh)) in list.iter().zip(overview::rows(list.len(), room, window.scale_factor())) {
        for &(s, e) in clips { window.paint_quad(fill(r(x(s), oy + top + y, (x(e) - x(s)).max(1.0), lh), theme::c(*color))); }
    }
    window.paint_quad(fill(r(x(LOOP.0), oy + 2.0, x(LOOP.1) - x(LOOP.0), 2.0), theme::c(theme::FILL_4_SOLID))); // ds-ok: the loop line, 2 px from the top
    let (a, e) = (x(VIEW.0), x(VIEW.1));
    let bw = (e - a).max(2.0); // ds-ok: the box's least width, as today
    let whole = r(a, oy, bw, h);
    let inner = r(a + 1.0, oy + 1.0, (bw - 2.0).max(2.0), h - 2.0); // ds-ok: today's second ring, 1 px in
    match look {
        Look::Blue => {
            window.paint_quad(fill(whole, theme::c(theme::FILL_2)));
            frame(window, inner, theme::c(theme::ACCENT));
            frame(window, whole, theme::c(theme::ACCENT));
        }
        Look::White => {
            window.paint_quad(fill(whole, theme::c(theme::FILL_2)));
            frame(window, whole, theme::c(theme::WHITE));
        }
        Look::Grey => {
            window.paint_quad(fill(whole, theme::c(theme::FILL_2)));
            frame(window, whole, theme::c(theme::FG_2));
        }
        Look::Lighter => window.paint_quad(fill(whole, theme::ca(theme::WHITE, 0.14))), // ds-ok: a step lighter than FILL_2's 8 %
        Look::Shade => {
            let dim = theme::ca(theme::EDGE, 0.5); // ds-ok: Logic's darkened outside, half black
            window.paint_quad(fill(r(ox, oy, a - ox, h), dim));
            window.paint_quad(fill(r(a + bw, oy, ox + w - a - bw, h), dim));
        }
        Look::Half => {
            window.paint_quad(fill(whole, theme::ca(theme::WHITE, 0.06))); // ds-ok: a faint fill
            frame(window, whole, theme::ca(theme::WHITE, 0.5)); // ds-ok: the frame at half strength
        }
    }
    // The playhead and its cap, as today.
    let ph = x(PLAYHEAD).clamp(ox + 1.0, ox + w - 2.0); // ds-ok: kept a pixel inside the strip
    window.paint_quad(fill(r(ph, oy, 1.0, h), theme::c(theme::FG)));
    let mut cap = gpui::PathBuilder::fill();
    cap.move_to(point(px(ph - 3.5), px(oy))); // ds-ok: the cap, 8 x 5 as today
    cap.line_to(point(px(ph + 4.5), px(oy))); // ds-ok: the cap, 8 x 5 as today
    cap.line_to(point(px(ph + 0.5), px(oy + 5.0))); // ds-ok: the cap, 8 x 5 as today
    cap.close();
    if let Ok(path) = cap.build() { window.paint_path(path, theme::c(theme::FG)); }
}

fn opt(lab: &mut Lab, label: &str, look: Look) -> AnyElement {
    say(lab, format!("Overview box options · {label}"));
    let strip_w = theme::W_HEADER * 3.6; // ds-ok: the lanes' width in a 1480 px window
    div().flex().flex_col().gap(theme::sp(1.)).py(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(div().flex().flex_none().h(px(overview::H)).border_b_1().border_t_1().border_color(theme::c(theme::EDGE))
            .child(div().w(px(theme::W_HEADER)).h_full().flex_none().bg(theme::c(theme::FILL_2_SOLID)).border_r_1().border_color(theme::c(theme::EDGE)))
            .child(canvas(|_, _, _| (), move |b, _, window, _| paint(look, b, window)).w(px(strip_w)).h_full().flex_none()))
        .into_any_element()
}

pub fn overview_box_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let col = div().flex().flex_col()
        .child(opt(lab, "O1 · now: a 2 px blue frame over a light fill", Look::Blue))
        .child(opt(lab, "O2 · a white 1 px frame over the light fill (rec)", Look::White))
        .child(opt(lab, "O3 · a grey 1 px frame (FG_2) over the light fill", Look::Grey))
        .child(opt(lab, "O4 · no frame, the box a step lighter", Look::Lighter))
        .child(opt(lab, "O5 · no frame, the outside darkened (Logic)", Look::Shade))
        .child(opt(lab, "O6 · a white frame at half strength and a faint fill", Look::Half));
    div().flex().flex_col().child(section("The overview's view box, bars 9 to 21 of 34, playhead at bar 12", col)).into_any_element()
}
