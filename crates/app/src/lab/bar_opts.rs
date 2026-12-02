//! Options to pick from (Leo 2026-12-02, pins on the lab's timeline parts): the toolbar's displays ("show options for
//! this" on the counter, tempo and signature) and an icon for Automation ("maye icon for automation somewhere").
//! Drawn here in the kit's tokens; D1 and A1 are today's.
use super::{Lab, say, section};
use crate::kit::{icon::{self, Icon}, theme};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, Styled, Window, canvas, div, fill, point, px, size};

fn well() -> Div { div().flex().items_center().h(px(theme::H_CTL)).px(theme::sp(3.)).gap(theme::sp(3.)).rounded(px(theme::R2)).bg(theme::ca(theme::EDGE, 0.5)) }
fn big(s: &str) -> Div { div().text_size(px(theme::T_TITLE)).text_color(theme::c(theme::FG)).child(s.to_string()) }
fn small(s: &str) -> Div { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string()) }
fn mid(s: &str) -> Div { div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG)).child(s.to_string()) }
fn sep() -> Div { div().w(px(theme::LINE_W)).h(px(theme::H_CTL_XS)).bg(theme::c(theme::FILL_3)) }
fn labeled(v: &str, l: &str) -> Div { div().flex().flex_col().items_center().child(mid(v)).child(small(l)) }

fn row(lab: &mut Lab, group: &str, label: &str, el: impl IntoElement) -> AnyElement {
    say(lab, format!("Toolbar options · {group} · {label}"));
    div().flex().items_center().gap(theme::sp(3.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(2.)).min_h(px(theme::H_TOOLBAR))
        .child(div().w(px(theme::H_TRACK * 3.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(el)
        .into_any_element()
}

/// The automation glyph: a line through three points, 1 px, as the icon set draws.
fn auto_glyph() -> AnyElement {
    canvas(|_, _, _| (), |b, _, window, _| {
        let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let ink = theme::c(theme::FG_2);
        let pts = [(2.0f32, 12.0f32), (6.0, 6.0), (10.0, 9.0), (14.0, 3.0)];
        let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
        for (i, (px_, py)) in pts.iter().enumerate() { let p = point(px(x + px_), px(y + py)); if i == 0 { pb.move_to(p) } else { pb.line_to(p) } }
        if let Ok(p) = pb.build() { window.paint_path(p, ink); }
        for (px_, py) in &pts[1..3] { window.paint_quad(fill(gpui::Bounds::new(point(px(x + px_ - 1.0), px(y + py - 1.0)), size(theme::sp(0.5), theme::sp(0.5))), ink)); }
    }).size(theme::sp(4.)).flex_none().into_any_element()
}

fn chip(s: &str) -> Div { div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child(s.to_string()) }

pub fn toolbar_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let mut d = div().flex().flex_col();
    d = d.child(row(lab, "Displays", "D1 · now: one well, the counter, tempo, signature", well().child(big("1.1.1")).child(sep()).child(mid("120")).child(small("BPM")).child(sep()).child(mid("4 / 4"))));
    d = d.child(row(lab, "Displays", "D2 · Logic: each value with its name under it", well().h(px(theme::H_BAR)).child(labeled("1.1.1", "Bar")).child(sep()).child(labeled("120", "Tempo")).child(sep()).child(labeled("4 / 4", "Time")).child(sep()).child(labeled("C min", "Key"))));
    d = d.child(row(lab, "Displays", "D3 · Pro Tools: Main and Sub counters, bars over timecode", well().h(px(theme::H_BAR)).child(div().flex().flex_col().child(big("1.1.1")).child(small("01:00:00:00"))).child(sep()).child(mid("120")).child(small("BPM")).child(sep()).child(mid("4 / 4"))));
    d = d.child(row(lab, "Displays", "D4 · Live: no well, small fields side by side", div().flex().items_center().gap(theme::sp(2.)).child(chip("120.00")).child(chip("4 / 4")).child(div().w(theme::sp(4.))).child(chip("1. 1. 1"))));
    d = d.child(row(lab, "Displays", "D5 · picture projects: bars, timecode and frame rate in one well", well().child(big("1.1.1")).child(sep()).child(div().text_size(px(theme::T_TITLE)).text_color(theme::c(theme::WARNING)).child("01:00:00:00")).child(small("23.976")).child(sep()).child(mid("120")).child(small("BPM")).child(sep()).child(mid("4 / 4"))));
    d = d.child(row(lab, "Displays", "D6 · quiet: the counter alone large, tempo and signature small after it", well().child(big("1.1.1")).child(small("120 BPM · 4/4"))));

    let header_row = |auto: AnyElement| div().flex().items_center().gap(theme::sp(1.)).child(chip("+ Audio")).child(chip("+ MIDI")).child(auto).child(small("5 tracks"));
    let mut a = div().flex().flex_col();
    a = a.child(row(lab, "Automation", "A1 · now: the word, above the headers", header_row(chip("Automation").into_any_element())));
    a = a.child(row(lab, "Automation", "A2 · the icon alone (the info bar names it)", header_row(div().flex().items_center().justify_center().w(px(theme::H_CTL_SM + 6.0)).h(px(theme::H_CTL_SM)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).child(auto_glyph()).into_any_element())));
    a = a.child(row(lab, "Automation", "A3 · icon and word", header_row(div().flex().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).child(auto_glyph()).child(div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child("Automation")).into_any_element())));
    a = a.child(row(lab, "Automation", "A4 · lit while lanes show (on)", header_row(div().flex().items_center().justify_center().w(px(theme::H_CTL_SM + 6.0)).h(px(theme::H_CTL_SM)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_4)).child(auto_glyph()).into_any_element())));
    a = a.child(row(lab, "Automation", "A5 · in the info bar's icon row, beside Audio and MIDI", div().flex().items_center().gap(theme::sp(2.)).h(px(theme::H_CTL_SM)).px(theme::sp(2.)).bg(theme::c(theme::FILL_1_SOLID))
        .child(small("Saved")).child(icon::glyph(Icon::Gauge, 16).text_color(theme::c(theme::FG_2))).child(icon::glyph(Icon::Midi, 16).text_color(theme::c(theme::FG_2))).child(auto_glyph()).child(icon::glyph(Icon::Keyboard, 16).text_color(theme::c(theme::FG_2)))));
    // The toolbar's middle lined up (Leo 2026-12-02, "now feels a bit off alltogether, propose options how to align
    // it better"): the same parts, heights and groups changed.
    let seg = |_id: &str| div().flex().flex_none().items_center().p(theme::sp(0.5)).gap(theme::sp(0.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2));
    let item = |s: &str, w: f32| div().flex().items_center().justify_center().w(px(w)).h(theme::sp(6.)).rounded(px(theme::R1)).text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG)).child(s.to_string());
    let field = |s: &str, h: f32| div().flex().items_center().h(px(h)).px(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child(s.to_string());
    let transport = || seg("tr").child(item("▶", 36.0)).child(item("■", 36.0)).child(div().text_color(theme::c(theme::DANGER)).child(item("●", 36.0)));
    let looping = || seg("lp").child(item("1.1.1", 56.0)).child(item("⟳", 36.0)).child(item("4.0.0", 56.0));
    let gap = |n: f32| div().w(theme::sp(n)).flex_none();
    let mut m = div().flex().flex_col();
    m = m.child(row(lab, "Toolbar middle", "M1 · now: 22 px fields beside 28 px groups, gaps uneven",
        div().flex().items_center().gap(theme::sp(2.)).child(field("Snap 1/16", 22.0)).child(field("Nudge Grid", 22.0)).child(transport()).child(looping())
            .child(field("120 BPM", 22.0)).child(field("4 / 4", 22.0)).child(gap(2.)).child(field("1.1.1", 22.0))));
    m = m.child(row(lab, "Toolbar middle", "M2 · one height: every field 28 px, as the groups",
        div().flex().items_center().gap(theme::sp(2.)).child(field("Snap 1/16", 28.0)).child(field("Nudge Grid", 28.0)).child(transport()).child(looping())
            .child(field("120 BPM", 28.0)).child(field("4 / 4", 28.0)).child(field("1.1.1", 28.0))));
    m = m.child(row(lab, "Toolbar middle", "M3 · the displays in one group, like the transport",
        div().flex().items_center().gap(theme::sp(2.)).child(field("Snap 1/16", 28.0)).child(field("Nudge Grid", 28.0)).child(transport()).child(looping())
            .child(seg("ds").child(item("120 BPM", 72.0)).child(item("4 / 4", 44.0)).child(item("1.1.1", 56.0)))));
    m = m.child(row(lab, "Toolbar middle", "M4 · M3, and Snap with Nudge as one group too",
        div().flex().items_center().gap(theme::sp(2.)).child(seg("sn").child(item("Snap 1/16", 80.0)).child(item("Nudge Grid", 84.0))).child(transport()).child(looping())
            .child(seg("ds").child(item("120 BPM", 72.0)).child(item("4 / 4", 44.0)).child(item("1.1.1", 56.0)))));
    m = m.child(row(lab, "Toolbar middle", "M5 · M4 with wider, equal gaps between the groups",
        div().flex().items_center().gap(theme::sp(4.)).child(seg("sn").child(item("Snap 1/16", 80.0)).child(item("Nudge Grid", 84.0))).child(transport()).child(looping())
            .child(seg("ds").child(item("120 BPM", 72.0)).child(item("4 / 4", 44.0)).child(item("1.1.1", 56.0)))));
    // The transport in color (Leo, "maybe add color to these"): Play, Stop and Record's glyphs.
    let colored = |play: theme::Col, stop: theme::Col, rec: theme::Col| seg("tc")
        .child(div().text_color(theme::c(play)).child(item("▶", 36.0)))
        .child(div().text_color(theme::c(stop)).child(item("■", 36.0)))
        .child(div().text_color(theme::c(rec)).child(item("●", 36.0)));
    let mut t = div().flex().flex_col();
    t = t.child(row(lab, "Transport", "C1 · now: white, Record red", div().flex().items_center().gap(theme::sp(2.)).child(colored(theme::FG, theme::FG, theme::DANGER))));
    t = t.child(row(lab, "Transport", "C2 · Play green, Stop white, Record red (Logic, Pro Tools)", div().flex().items_center().gap(theme::sp(2.)).child(colored(theme::LEVEL, theme::FG, theme::DANGER))));
    t = t.child(row(lab, "Transport", "C3 · Play green, Stop grey, Record red", div().flex().items_center().gap(theme::sp(2.)).child(colored(theme::LEVEL, theme::FG_2, theme::DANGER))));
    t = t.child(row(lab, "Transport", "C4 · all grey until on: Play lit green while playing, Record red while recording (Live)", div().flex().items_center().gap(theme::sp(2.))
        .child(colored(theme::FG_2, theme::FG_2, theme::FG_2)).child(small("stopped")).child(colored(theme::LEVEL, theme::FG_2, theme::FG_2)).child(small("playing"))));
    div().flex().flex_col()
        .child(section("The toolbar's middle, lined up", m))
        .child(section("The transport's colors", t))
        .child(section("The displays (counter, tempo, signature)", d))
        .child(section("Automation: the button above the track headers", a))
        .into_any_element()
}
