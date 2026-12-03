//! Options to pick from: fade looks, gain and automation line looks, the tempo track's line (Leo 2026-12-02, pins on
//! the lab's Waveforms page, "give me more fades options", "and gain/automation lines options pls", and on the Tempo
//! track part, "show automation options line"). A try drawn here in the theme's tokens over the Waveforms page's
//! made-up sounds, not the arrangement's painter: F1, G1 and T1 are what the timeline draws today.
use super::waves::{Ink, Sound, Zoom, mix_col, paint_try};
use super::{Lab, say, section};
use crate::kit::theme;
use gpui::{AnyElement, App, Bounds, Context, Hsla, IntoElement, ParentElement, Pixels, Point, Styled, Window, canvas, div, fill, point, px, size};
use project::Shape;

fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }
fn track(k: usize) -> u32 { theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize] }
fn head() -> f32 { editor_core::edit::NAME_H }

fn stroke(window: &mut Window, pts: &[Point<Pixels>], w: f32, c: Hsla) {
    let mut pb = gpui::PathBuilder::stroke(px(w));
    for (i, p) in pts.iter().enumerate() { if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) } }
    if let Ok(p) = pb.build() { window.paint_path(p, c); }
}
fn area(window: &mut Window, pts: &[Point<Pixels>], bottom: f32, c: Hsla) {
    let (Some(a), Some(b)) = (pts.first(), pts.last()) else { return };
    let mut pb = gpui::PathBuilder::fill();
    pb.move_to(point(a.x, px(bottom)));
    for p in pts { pb.line_to(*p); }
    pb.line_to(point(b.x, px(bottom)));
    pb.close();
    if let Ok(p) = pb.build() { window.paint_path(p, c); }
}
fn dashed(window: &mut Window, pts: &[Point<Pixels>], c: Hsla) {
    for w in pts.windows(2) {
        let (x1, y1, x2, y2) = (f32::from(w[0].x), f32::from(w[0].y), f32::from(w[1].x), f32::from(w[1].y));
        let len = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt().max(0.01);
        let mut d = 0.0;
        while d < len {
            let (a, b) = (d / len, ((d + 4.0) / len).min(1.0));
            stroke(window, &[point(px(x1 + (x2 - x1) * a), px(y1 + (y2 - y1) * a)), point(px(x1 + (x2 - x1) * b), px(y1 + (y2 - y1) * b))], theme::LINE_W, c);
            d += 7.0;
        }
    }
}
fn dot(window: &mut Window, x: f32, y: f32, rad: f32, c: Hsla) {
    window.paint_quad(gpui::quad(r(x - rad, y - rad, rad * 2.0, rad * 2.0), gpui::Corners::all(theme::round(rad * 2.0)), c, gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::default()));
}
fn square(window: &mut Window, x: f32, y: f32, s: f32, c: Hsla) { window.paint_quad(fill(r(x - s / 2.0, y - s / 2.0, s, s), c)); }

// ---------- F: fades ----------

#[derive(Clone, Copy, PartialEq)]
enum Fade { Now, Curve, Shade, Tinted, Corners, Length }

/// One fade's curve from `a` to `b` over the clip's body (`top`..`bottom`).
fn fade_pts(a: f32, b: f32, top: f32, bottom: f32, rising: bool, shape: Shape) -> Vec<Point<Pixels>> {
    (0..=24).map(|i| {
        let u = i as f64 / 24.0;
        let g = shape.gain(if rising { u } else { 1.0 - u }) as f32;
        point(px(a + (b - a) * u as f32), px(bottom - g * (bottom - top)))
    }).collect()
}

/// The fade's look: the shaded part, the curve, the handles (on a selected clip) and their words.
fn paint_fade(f: Fade, color: u32, (a, b): (f32, f32), rising: bool, shape: Shape, (top, bottom): (f32, f32), selected: bool, window: &mut Window, cx: &mut App) {
    if b - a < 1.0 { return; }
    let pts = fade_pts(a, b, top, bottom, rising, shape);
    let mut shade = pts.clone();
    shade.push(point(px(if rising { a } else { b }), px(top)));
    let shade_c = match f {
        Fade::Curve => None,
        Fade::Tinted => Some(Hsla { a: 0.7, ..mix_col(color, theme::EDGE.rgb, 0.55) }),
        _ => Some(Hsla { a: 0.45, ..theme::c(theme::PAGE) }),
    };
    if let Some(c) = shade_c {
        let mut pb = gpui::PathBuilder::fill();
        for (i, p) in shade.iter().enumerate() { if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) } }
        pb.close();
        if let Ok(p) = pb.build() { window.paint_path(p, c); }
    }
    if f != Fade::Shade { stroke(window, &pts, theme::LINE_W, Hsla { a: 0.85, ..theme::c(theme::WHITE) }); }
    if !selected { return; }
    let hx = if rising { b } else { a };
    // The handle: today on the name bar in the clip's color; F5 a green square at the body's top corner, as Live.
    match f {
        Fade::Corners => { square(window, hx, top + 3.0, 7.0, theme::c(theme::EDGE)); square(window, hx, top + 3.0, 5.0, theme::c(theme::LEVEL)); }
        _ => {
            let hy = top - head() / 2.0;
            square(window, hx, hy, 6.0, theme::c(theme::EDGE));
            square(window, hx, hy, 4.0, theme::c(color));
        }
    }
    if f == Fade::Length {
        let words = if (b - a) > 80.0 { "1 bar" } else { "1/2 bar" };
        let tx = if rising { a + 4.0 } else { b - 40.0 };
        window.paint_quad(fill(r(tx - 2.0, bottom - 15.0, 42.0, 13.0), Hsla { a: 0.8, ..theme::c(theme::PAGE) }));
        crate::app::lab_text(window, cx, words, tx, bottom - 15.0, theme::T_MICRO, theme::c(theme::FG));
    }
}

/// A selected clip with a straight fade in and an equal-power fade out.
fn paint_fades_clip(f: Fade, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let color = track(0);
    paint_try(Sound::Drums, color, Zoom::Linear(1.0), Ink::Dark(0.55), b, window);
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let body = (y0 + head(), y0 + h - 1.0);
    paint_fade(f, color, (x0, x0 + 56.0), true, Shape::Lin, body, true, window, cx);
    paint_fade(f, color, (x0 + w - 100.0, x0 + w), false, Shape::Eqp, body, true, window, cx);
    crate::app::lab_text(window, cx, "Drums", x0 + 4.0, y0 + 1.0, theme::T_XS, theme::c(theme::PAGE));
}

/// Two clips across an edit with a crossfade: the first fades out under the second's fade in.
fn paint_xfade(f: Fade, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let color = track(1);
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let mid = (x0 + w / 2.0).round();
    let xf = 36.0;
    paint_try(Sound::Bass, color, Zoom::Linear(1.0), Ink::Dark(0.55), r(x0, y0, mid + xf / 2.0 - x0, h), window);
    paint_try(Sound::Bass, color, Zoom::Linear(1.0), Ink::Dark(0.55), r(mid - xf / 2.0, y0, x0 + w - (mid - xf / 2.0), h), window);
    window.paint_quad(fill(r(mid - xf / 2.0, y0, 1.0, h), theme::ca(theme::EDGE, 0.6)));
    let body = (y0 + head(), y0 + h - 1.0);
    paint_fade(f, color, (mid - xf / 2.0, mid + xf / 2.0), false, Shape::Eqp, body, false, window, cx);
    paint_fade(f, color, (mid - xf / 2.0, mid + xf / 2.0), true, Shape::Eqp, body, true, window, cx);
    crate::app::lab_text(window, cx, "Bass", x0 + 5.0, y0 + 1.0, theme::T_XS, theme::c(theme::PAGE));
    crate::app::lab_text(window, cx, "Bass", mid - xf / 2.0 + 5.0, y0 + 1.0, theme::T_XS, theme::c(theme::PAGE));
}

// ---------- G: clip gain and automation lines ----------

#[derive(Clone, Copy, PartialEq)]
enum Line { Now, Solid, Filled, ClipColor, Circles, SelectedOnly, Halo }

/// The line over a clip's body: `pts` are (share of the width, share of the height from the bottom). `gain`: a clip
/// gain line (today dashed with squares), else an automation lane over the clip (today solid with dots).
fn paint_line(l: Line, gain: bool, selected: bool, color: u32, pts: &[(f32, f32)], (x0, top, w, bottom): (f32, f32, f32, f32), window: &mut Window) {
    let at: Vec<Point<Pixels>> = std::iter::once((0.0, pts[0].1)).chain(pts.iter().copied()).chain(std::iter::once((1.0, pts[pts.len() - 1].1)))
        .map(|(u, v)| point(px(x0 + u * w), px((bottom - v * (bottom - top)).round() + 0.5))).collect();
    let marks: Vec<(f32, f32)> = pts.iter().map(|(u, v)| (x0 + u * w, (bottom - v * (bottom - top)).round() + 0.5)).collect();
    let white = theme::c(theme::WHITE);
    let fg = theme::c(theme::FG);
    match l {
        Line::Now => {
            if gain {
                dashed(window, &at, Hsla { a: 0.8, ..white });
                for (x, y) in marks { square(window, x, y, 5.0, Hsla { a: 0.8, ..white }); }
            } else {
                stroke(window, &at, 3.5, theme::ca(theme::EDGE, 0.5));
                stroke(window, &at, theme::RING_W, fg);
                for (x, y) in marks { dot(window, x, y, 3.5, fg); }
            }
        }
        Line::Solid => {
            stroke(window, &at, theme::LINE_W, white);
            for (x, y) in marks { square(window, x, y, 5.0, white); }
        }
        Line::Filled => {
            area(window, &at, bottom, theme::ca(theme::WHITE, 0.08));
            stroke(window, &at, theme::LINE_W, white);
            for (x, y) in marks { square(window, x, y, 5.0, white); }
        }
        Line::ClipColor => {
            let c = mix_col(color, theme::WHITE.rgb, 0.65);
            stroke(window, &at, 3.0, theme::ca(theme::EDGE, 0.45));
            stroke(window, &at, theme::RING_W, c);
            for (x, y) in marks { dot(window, x, y, 3.0, c); }
        }
        Line::Circles => {
            stroke(window, &at, theme::LINE_W, white);
            for (x, y) in marks { dot(window, x, y, 3.5, theme::c(theme::EDGE)); dot(window, x, y, 2.5, white); }
        }
        Line::SelectedOnly => {
            stroke(window, &at, 3.5, theme::ca(theme::EDGE, 0.5));
            stroke(window, &at, theme::RING_W, fg);
            if selected { for (x, y) in marks { square(window, x, y, 6.0, theme::c(theme::EDGE)); square(window, x, y, 4.0, white); } }
        }
        Line::Halo => {
            stroke(window, &at, 3.5, theme::ca(theme::EDGE, 0.5));
            stroke(window, &at, theme::RING_W, fg);
            for (x, y) in marks { square(window, x, y, 7.0, theme::c(theme::EDGE)); square(window, x, y, 5.0, fg); }
        }
    }
}

const GAIN: [(f32, f32); 4] = [(0.15, 0.72), (0.35, 0.45), (0.6, 0.45), (0.82, 0.8)];
const AUTO: [(f32, f32); 6] = [(0.05, 0.3), (0.22, 0.65), (0.4, 0.65), (0.48, 0.2), (0.7, 0.2), (0.9, 0.85)];

fn paint_lines(l: Line, gain: bool, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (color, sound, name, selected) = if gain { (track(0), Sound::Drums, "Drums · clip gain", false) } else { (track(2), Sound::Keys, "Keys · Volume over its clip (A)", true) };
    paint_try(sound, color, Zoom::Linear(1.0), Ink::Dark(0.55), b, window);
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    paint_line(l, gain, selected, color, if gain { &GAIN } else { &AUTO }, (x0, y0 + head() + 3.0, w, y0 + h - 4.0), window);
    crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + 1.0, theme::T_XS, theme::c(theme::PAGE));
}

// ---------- T: the tempo track ----------

#[derive(Clone, Copy, PartialEq)]
enum Tempo { Now, White, Steps, LineOnly, Auto, Bars }

const T_BARS: f32 = 18.0;

/// The tempo map of tempo_setup (app/guide_shots.rs): 120 from the start, a ramp up to 132 at bar 9, a step down to
/// 100 at bar 17; 4/4, two bars of 7/8 from bar 13, 4/4 again at bar 15.
fn bpm_at(bar: f32) -> f32 { if bar < 9.0 { 120.0 + 12.0 * (bar - 1.0) / 8.0 } else if bar < 17.0 { 132.0 } else { 100.0 } }

fn paint_tempo(t: Tempo, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    use crate::tempo_track::{BOTTOM, SIG_H};
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    window.paint_quad(fill(r(x0, y0, w, h), theme::c(theme::SUNK_SOLID)));
    let bw = w / T_BARS;
    let x_of = |bar: f32| x0 + (bar - 1.0) * bw;
    for (bar, sig) in [(1.0, "4/4"), (13.0, "7/8"), (15.0, "4/4")] {
        let x = x_of(bar);
        window.paint_quad(gpui::quad(r(x + 1.0, y0 + 3.0, 26.0, 14.0), gpui::Corners::all(px(theme::R1)), theme::c(theme::FILL_2_TWICE_SOLID), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::default()));
        crate::app::lab_text(window, cx, sig, x + 5.0, y0 + 4.0, theme::T_XS, theme::c(theme::FG));
        if bar > 1.0 { window.paint_quad(fill(r(x.round(), y0 + 3.0, 1.0, h - 6.0), theme::ca(theme::FG_2, 0.5))); }
    }
    let (top, bottom) = (y0 + SIG_H, y0 + h - BOTTOM);
    let yb = |bpm: f32| bottom - (bpm - 96.0) / (136.0 - 96.0) * (bottom - top);
    // The line: a ramp from bar 1 to 9, flat to 17, a step down, flat to the end. Steps (T3): a value a bar.
    let line: Vec<Point<Pixels>> = if t == Tempo::Steps {
        let mut v = vec![];
        for k in 1..=T_BARS as i32 { let bpm = bpm_at(k as f32).round(); v.push(point(px(x_of(k as f32)), px(yb(bpm)))); v.push(point(px(x_of(k as f32 + 1.0)), px(yb(bpm)))); }
        v
    } else {
        vec![point(px(x_of(1.0)), px(yb(120.0))), point(px(x_of(9.0)), px(yb(132.0))), point(px(x_of(17.0)), px(yb(132.0))), point(px(x_of(17.0)), px(yb(100.0))), point(px(x_of(T_BARS + 1.0)), px(yb(100.0)))]
    };
    let changes = [(1.0f32, 120.0f32), (9.0, 132.0), (17.0, 100.0)];
    let accent = theme::c(theme::ACCENT);
    let fg = theme::c(theme::FG);
    let label = |window: &mut Window, cx: &mut App, bpm: f32, x: f32, c: Hsla| {
        let ty = (yb(bpm) - 15.0).clamp(y0 + SIG_H - 2.0, bottom - 13.0);
        crate::app::lab_text(window, cx, &format!("{}", bpm.round()), x, ty, theme::T_XS, c);
    };
    match t {
        Tempo::Now | Tempo::White | Tempo::LineOnly | Tempo::Bars => {
            let (lc, ac) = if t == Tempo::White { (fg, theme::ca(theme::WHITE, 0.08)) } else { (accent, theme::ca(theme::ACCENT, 0.12)) };
            if t != Tempo::LineOnly { area(window, &line, bottom, ac); }
            stroke(window, &line, theme::RING_W, lc);
            for (bar, bpm) in changes { square(window, x_of(bar).round(), yb(bpm).round(), 5.0, lc); }
            if t == Tempo::Bars {
                for k in 1..=T_BARS as i32 {
                    let bpm = bpm_at(k as f32);
                    crate::app::lab_text(window, cx, &format!("{}", bpm.round()), x_of(k as f32) + 3.0, y0 + SIG_H - 2.0, theme::T_MICRO, theme::c(theme::FG_3));
                }
            } else {
                for (bar, bpm) in changes { label(window, cx, bpm, x_of(bar) + 5.0, theme::c(theme::FG)); }
            }
        }
        Tempo::Steps => {
            area(window, &line, bottom, theme::ca(theme::ACCENT, 0.12));
            stroke(window, &line, theme::RING_W, accent);
            let mut last = 0.0;
            for k in 1..=T_BARS as i32 {
                let bpm = bpm_at(k as f32).round();
                if bpm != last { label(window, cx, bpm, x_of(k as f32) + 3.0, theme::c(theme::FG)); last = bpm; }
            }
        }
        Tempo::Auto => {
            stroke(window, &line, 3.5, theme::ca(theme::EDGE, 0.5));
            stroke(window, &line, theme::RING_W, fg);
            for (bar, bpm) in changes { dot(window, x_of(bar), yb(bpm), 3.5, fg); label(window, cx, bpm, x_of(bar) + 8.0, theme::c(theme::FG_2)); }
        }
    }
    window.paint_quad(fill(r(x0, y0 + h - 1.0, w, 1.0), theme::c(theme::EDGE)));
}

// ---------- The page ----------

fn row(lab: &mut Lab, group: &str, label: &str, h: f32, cells: Vec<(f32, AnyElement)>) -> AnyElement {
    say(lab, format!("Line options · {group} · {label}"));
    let mut d = div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(1.))
        .child(div().w(px(theme::H_TRACK * 3.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()));
    for (w, el) in cells { d = d.child(div().w(px(w)).h(px(h)).flex_none().child(el)); }
    d.into_any_element()
}

pub fn line_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let th = theme::H_TRACK - 2.0;
    let cw = theme::H_TRACK * 5.5;
    let fades = [
        (Fade::Now, "F1 · now: shaded, white curve, handles on the name bar"),
        (Fade::Curve, "F2 · the curve only, no shading"),
        (Fade::Shade, "F3 · the shading only, no curve"),
        (Fade::Tinted, "F4 · shaded in the waveform's own dark color (rec)"),
        (Fade::Corners, "F5 · handles at the body's top corners, green, as Live (rec)"),
        (Fade::Length, "F6 · F1 with the fade's length while selected"),
    ];
    let mut f = div().flex().flex_col();
    for (k, label) in fades {
        f = f.child(row(lab, "Fades", label, th, vec![
            (cw, canvas(|_, _, _| (), move |b, _, window, cx| paint_fades_clip(k, b, window, cx)).size_full().into_any_element()),
            (cw, canvas(|_, _, _| (), move |b, _, window, cx| paint_xfade(k, b, window, cx)).size_full().into_any_element()),
        ]));
    }
    let lines = [
        (Line::Now, "G1 · now: gain dashed with squares, automation solid with dots"),
        (Line::Solid, "G2 · both solid 1 px white, squares"),
        (Line::Filled, "G3 · solid, white 8 % under the line"),
        (Line::ClipColor, "G4 · the line in the clip's color, lightened"),
        (Line::Circles, "G5 · 1 px white, round points"),
        (Line::SelectedOnly, "G6 · points only on a selected clip (right one)"),
        (Line::Halo, "G7 · both as today's automation: 1.5 px with a dark edge, squares (rec)"),
    ];
    let mut g = div().flex().flex_col();
    for (k, label) in lines {
        g = g.child(row(lab, "Lines", label, th, vec![
            (cw, canvas(|_, _, _| (), move |b, _, window, cx| paint_lines(k, true, b, window, cx)).size_full().into_any_element()),
            (cw, canvas(|_, _, _| (), move |b, _, window, cx| paint_lines(k, false, b, window, cx)).size_full().into_any_element()),
        ]));
    }
    let tempos = [
        (Tempo::Now, "T1 · now: blue line, blue fill, a square and BPM at each change"),
        (Tempo::White, "T2 · white line and fill"),
        (Tempo::Steps, "T3 · a value a bar: the ramp as steps, BPM where it changes"),
        (Tempo::LineOnly, "T4 · the line only, no fill"),
        (Tempo::Auto, "T5 · as an automation line: 1.5 px with a dark edge, dots (rec)"),
        (Tempo::Bars, "T6 · T1 with the BPM under every bar"),
    ];
    let mut t = div().flex().flex_col();
    for (k, label) in tempos {
        t = t.child(row(lab, "Tempo", label, crate::tempo_track::H, vec![
            (cw * 2.0 + theme::H_TRACK * 0.2, canvas(|_, _, _| (), move |b, _, window, cx| paint_tempo(k, b, window, cx)).size_full().into_any_element()),
        ]));
    }
    div().flex().flex_col()
        .child(section("Fades: a selected clip (straight in, equal power out) and a crossfade across an edit", f))
        .child(section("Clip gain (left) and an automation line over a clip (right)", g))
        .child(section("The tempo track: a ramp into bar 9, a step down at 17, two bars of 7/8", t))
        .into_any_element()
}
