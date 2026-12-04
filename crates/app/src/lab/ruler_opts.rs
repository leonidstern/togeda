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
                crate::app::lab_text(window, cx, &label, x + 5.0, foot - 15.0, theme::T_XS, ink);
            }
            Num::Line => {
                window.paint_quad(fill(r(x, y0, 1.0, NUM), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 16.0, theme::T_XS, ink);
            }
            Num::Bare => crate::app::lab_text(window, cx, &label, x + 3.0, foot - 16.0, theme::T_XS, ink),
            Num::Foot => {
                window.paint_quad(fill(r(x, foot - 4.0, 1.0, 4.0), tick));
                crate::app::lab_text(window, cx, &label, x + 3.0, foot - 17.0, theme::T_XS, ink);
            }
            Num::Small => {
                window.paint_quad(fill(r(x, foot - 6.0, 1.0, 6.0), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 14.0, theme::T_XS, theme::c(theme::FG_2));
            }
            Num::Phrase => {
                let strong = bar % 4 == 1;
                window.paint_quad(fill(r(x, if strong { y0 } else { foot - 5.0 }, 1.0, if strong { NUM } else { 5.0 }), tick));
                crate::app::lab_text(window, cx, &label, x + 4.0, foot - 16.0, theme::T_XS, if strong { ink } else { theme::c(theme::FG_3) });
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
    window.paint_quad(fill(r(x0, py, w, ph), theme::c(theme::FILL_2_SOLID)));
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

/// Whole rulers (Leo, on N5: "maybe this but also show ruler variants"): the sections, the numbers (N5's) and the
/// play strip, laid out in other ways.
#[derive(Clone, Copy)]
enum Whole { Now, OneStrip, Flat, Bands, Beats, Timecode }

const SECTIONS: [(f32, f32, &str); 3] = [(0.0, 4.0, "1 Intro"), (4.0, 12.0, "2 Verse"), (12.0, 18.0, "3 Chorus")];

fn small_num(window: &mut Window, cx: &mut gpui::App, x: f32, foot: f32, bar: i32, ink: gpui::Hsla) {
    window.paint_quad(fill(r(x, foot - 6.0, 1.0, 6.0), theme::c(theme::RULER_TICK)));
    crate::app::lab_text(window, cx, &bar.to_string(), x + 4.0, foot - 14.0, theme::T_XS, ink);
}

fn paint_whole(v: Whole, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let bx = |bar: f32| x0 + 4.0 + bar * BAR;
    let quiet = theme::c(theme::FG_2);
    let pill = |window: &mut Window, cx: &mut gpui::App, x: f32, y: f32, name: &str| {
        let tw = name.len() as f32 * 6.5 + 10.0;
        window.paint_quad(fill(r(x + 2.0, y + 2.0, tw, 14.0), theme::c(theme::FILL_3_SOLID)));
        crate::app::lab_text(window, cx, name, x + 6.0, y + 1.0, theme::T_XS, theme::c(theme::FG));
    };
    let bars = || (0..18).map(|k| k as f32);
    match v {
        Whole::Now | Whole::Beats | Whole::Timecode => {
            let (mk, nm) = (18.0f32, NUM);
            window.paint_quad(fill(r(x0, y0, w, h), theme::c(theme::FILL_2_SOLID)));
            for (a, _, n) in SECTIONS { pill(window, cx, bx(a), y0, n); }
            window.paint_quad(fill(r(x0, y0 + mk, w, nm), theme::c(theme::FILL_3_SOLID)));
            let ps = y0 + mk + nm;
            window.paint_quad(fill(r(x0, ps, w, h - mk - nm), theme::c(theme::FILL_2_TWICE_SOLID)));
            for k in bars() {
                let x = bx(k).round();
                window.paint_quad(fill(r(x, ps, 1.0, h - mk - nm - 1.0), theme::c(theme::FILL_2_SOLID)));
                small_num(window, cx, x, ps, k as i32 + 1, theme::c(theme::RULER_TEXT));
                if matches!(v, Whole::Beats) { for q in 1..4 { window.paint_quad(fill(r(x + q as f32 * BAR / 4.0, ps - 3.0, 1.0, 3.0), theme::c(theme::FILL_2_SOLID))); } }
                if matches!(v, Whole::Timecode) && (k as i32) % 2 == 0 {
                    crate::app::lab_text(window, cx, &format!("01:00:{:02}:00", k as i32 * 2), x + 3.0, ps + 1.0, theme::T_XS, quiet);
                }
            }
        }
        Whole::OneStrip => {
            window.paint_quad(fill(r(x0, y0, w, h), theme::c(theme::FILL_2_SOLID)));
            for (a, _, n) in SECTIONS { pill(window, cx, bx(a), y0, n); }
            let ps = y0 + 18.0;
            window.paint_quad(fill(r(x0, ps, w, h - 18.0), theme::c(theme::FILL_2_TWICE_SOLID)));
            for k in bars() {
                let x = bx(k).round();
                window.paint_quad(fill(r(x, ps, 1.0, h - 19.0), theme::c(theme::FILL_2_SOLID)));
                crate::app::lab_text(window, cx, &(k as i32 + 1).to_string(), x + 4.0, ps + 2.0, theme::T_XS, theme::c(theme::RULER_TEXT));
            }
        }
        Whole::Flat => {
            window.paint_quad(fill(r(x0, y0, w, h), theme::c(theme::PAGE)));
            for (a, _, n) in SECTIONS { crate::app::lab_text(window, cx, n, bx(a) + 4.0, y0 + 1.0, theme::T_XS, theme::c(theme::FG)); }
            for k in bars() {
                let x = bx(k).round();
                window.paint_quad(fill(r(x, y0 + 18.0, 1.0, h - 19.0), theme::c(theme::FILL_2_SOLID)));
                crate::app::lab_text(window, cx, &(k as i32 + 1).to_string(), x + 4.0, y0 + 20.0, theme::T_XS, quiet);
            }
        }
        Whole::Bands => {
            window.paint_quad(fill(r(x0, y0, w, h), theme::c(theme::FILL_2_TWICE_SOLID)));
            let shades = [theme::FILL_3_SOLID, theme::FILL_2_SOLID, theme::FILL_3_SOLID];
            for (i, (a, e, n)) in SECTIONS.iter().enumerate() {
                window.paint_quad(fill(r(bx(*a), y0, bx(*e) - bx(*a) - 1.0, 18.0), theme::c(shades[i])));
                crate::app::lab_text(window, cx, n, bx(*a) + 4.0, y0 + 1.0, theme::T_XS, theme::c(theme::FG));
            }
            for k in bars() {
                let x = bx(k).round();
                window.paint_quad(fill(r(x, y0 + 18.0, 1.0, h - 19.0), theme::c(theme::FILL_2_SOLID)));
                small_num(window, cx, x, y0 + h - 2.0, k as i32 + 1, theme::c(theme::RULER_TEXT));
            }
        }
    }
    window.paint_quad(fill(r(x0, y0 + h - 1.0, w, 1.0), theme::c(theme::EDGE)));
}

/// R2 with Live's numbers (Leo, on R2: "show numbers for timelines like in live"): bars, then beats as 1.2, 1.3, 1.4
/// and sixteenths as 1.1.2 once the zoom leaves room (40 pt a label), every other bar when it doesn't; `time` adds
/// Live's time ruler under it (minutes:seconds at 120 BPM).
fn paint_live(bar_w: f32, time: bool, b: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let strip = if time { h - 16.0 } else { h };
    window.paint_quad(fill(r(x0, y0, w, strip), theme::c(theme::FILL_2_TWICE_SOLID)));
    let ink = theme::c(theme::RULER_TEXT);
    let quiet = theme::c(theme::FG_2);
    let room = 40.0;
    let every_bar = if bar_w >= room { 1 } else if bar_w * 2.0 >= room { 2 } else { 4 };
    let sub = if bar_w / 16.0 >= room { 16 } else if bar_w / 4.0 >= room { 4 } else { 1 };
    let steps = (w / bar_w * 16.0) as i32 + 1;
    for k in 0..steps {
        let x = (x0 + 4.0 + k as f32 * bar_w / 16.0).round();
        if x > x0 + w - 4.0 { break; }
        let (bar, beat, six) = (k / 16 + 1, (k % 16) / 4 + 1, k % 4 + 1);
        let on_bar = k % 16 == 0;
        let on_beat = k % 4 == 0;
        let labeled = on_bar && (bar - 1) % every_bar == 0;
        let tick_h = if labeled { strip - 1.0 } else if on_bar { 6.0 } else if on_beat { 4.0 } else { 3.0 };
        if on_bar || (on_beat && bar_w >= 24.0) || (bar_w / 16.0 >= 6.0) {
            window.paint_quad(fill(r(x, y0 + strip - 1.0 - tick_h, 1.0, tick_h), theme::c(if on_bar { theme::RULER_TICK } else { theme::FILL_3_SOLID })));
        }
        let label = if labeled { Some((bar.to_string(), ink)) }
            else if !on_bar && on_beat && sub >= 4 { Some((format!("{bar}.{beat}"), quiet)) }
            else if !on_beat && sub >= 16 { Some((format!("{bar}.{beat}.{six}"), quiet)) }
            else { None };
        if let Some((t, c)) = label { crate::app::lab_text(window, cx, &t, x + 3.0, y0 + 2.0, theme::T_XS, c); }
    }
    window.paint_quad(fill(r(x0, y0 + strip - 1.0, w, 1.0), theme::c(theme::EDGE)));
    if time {
        let ty = y0 + strip;
        window.paint_quad(fill(r(x0, ty, w, 16.0), theme::c(theme::FILL_2_SOLID)));
        // 120 BPM: a bar is 2 s. A label every 1, 2, 5 or 10 s, as the room allows.
        let px_s = bar_w / 2.0;
        let every = [1.0f32, 2.0, 5.0, 10.0, 30.0].into_iter().find(|e| e * px_s >= 48.0).unwrap_or(60.0);
        let mut t = 0.0f32;
        while x0 + 4.0 + t * px_s < x0 + w - 30.0 {
            let x = (x0 + 4.0 + t * px_s).round();
            window.paint_quad(fill(r(x, ty, 1.0, 4.0), theme::c(theme::RULER_TICK)));
            crate::app::lab_text(window, cx, &format!("{}:{:02}", (t / 60.0) as i32, (t % 60.0) as i32), x + 3.0, ty + 1.0, theme::T_XS, quiet);
            t += every;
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
    let wholes = [
        (Whole::Now, 56.0f32, "R1 · today's ruler with N5's numbers"),
        (Whole::OneStrip, 38.0, "R2 · numbers inside the play strip: one strip less"),
        (Whole::Flat, 38.0, "R3 · flat on the page's grey, only lines and words (Logic)"),
        (Whole::Bands, 38.0, "R4 · sections as bands across the top, numbers under them"),
        (Whole::Beats, 56.0, "R5 · R1 with beat ticks between the bars"),
        (Whole::Timecode, 56.0, "R6 · R1 with timecode in the play strip (picture projects)"),
    ];
    let mut wr = div().flex().flex_col();
    for (v, h, label) in wholes {
        wr = wr.child(row(lab, "Whole ruler", label, h, canvas(|_, _, _| (), move |b, _, window, cx| paint_whole(v, b, window, cx)).size_full().into_any_element()));
    }
    let lives = [
        (12.0f32, false, "R7 · R2 with Live's numbers, the whole project: every 4th bar"),
        (48.0, false, "R7 · default zoom: every bar"),
        (240.0, false, "R7 · zoomed in: beats 1.2, 1.3, 1.4"),
        (900.0, false, "R7 · close up: sixteenths 1.1.2…"),
        (48.0, true, "R8 · R7 and Live's time ruler under it"),
    ];
    let mut lr = div().flex().flex_col();
    for (bw, time, label) in lives {
        lr = lr.child(row(lab, "Live numbers", label, if time { 38.0 } else { 22.0 }, canvas(|_, _, _| (), move |b, _, window, cx| paint_live(bw, time, b, window, cx)).size_full().into_any_element()));
    }
    div().flex().flex_col()
        .child(section("Bar numbers on the ruler", a))
        .child(section("Numbers like Live's, on R2's one strip, at the timeline's zooms", lr))
        .child(section("Whole rulers, with N5's numbers", wr))
        .child(section("The picture's cut marks (ruler and picture row)", c))
        .into_any_element()
}
