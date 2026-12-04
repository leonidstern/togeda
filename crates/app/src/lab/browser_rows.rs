//! Browser row options (Leo 2026-12-02, on the Projects list: "i think it can be in buttons style or something like midi
//! step pills style separated"; then "the same for Sections" and "no need text" for the paragraphs under the heads).
//! Each option draws the browser at its real width (`W_BROWSER`, 280 pt) twice: Projects (five projects, Wedding Edit
//! selected, Ambient Sketch under the pointer, a short Plug-ins list under them) and Sections (five sections, Chorus
//! selected, Verse 2 under the pointer). The top is PR 612's: the source icons, the five collection colors, Search.
//! R1 was the plain rows. R5 picked and built (Leo 2026-12-03, "r5"): the browser panel's lists draw `kit::ListRow::pill()`.
use super::{Lab, say, section};
use crate::kit::{self, icon::{self, Icon}, theme};
use gpui::{AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, prelude::*, px};

#[derive(Clone, Copy, PartialEq)]
enum O { R1, R2, R3, R4, R5, R6 }

#[derive(Clone, Copy, PartialEq)]
enum St { Rest, Selected, Hover }

/// A project: its name and its color slot (the track palette).
const PROJECTS: [(&str, usize); 5] = [("Demo Song", 0), ("Wedding Edit", 6), ("Bass Ideas", 1), ("Ambient Sketch", 5), ("Late Show Cue 3", 7)];
const SECTIONS: [(&str, &str, usize); 5] = [("Intro", "Bar 1", 6), ("Verse", "Bar 5", 0), ("Chorus", "Bar 13", 2), ("Verse 2", "Bar 21", 0), ("Outro", "Bar 29", 7)];
const PLUGINS: [(&str, &str); 3] = [("Pro-Q 4", "FabFilter"), ("Decapitator", "Soundtoys"), ("ValhallaRoom", "Valhalla DSP")];
/// The five collection colors of the icon row (red, brown, olive, green, blue in PR 612).
const COLLECTIONS: [usize; 5] = [1, 10, 2, 4, 6];

const OPT_W: f32 = theme::W_BROWSER * 2.0 + 16.0; // ds-ok: two panels and the 16 pt between them

fn tc(k: usize) -> u32 { theme::TRACK[k] }

/// A subtle brightness step over a row's fill, for the pointer.
fn lift(base: theme::Col, by: f32) -> Hsla { theme::ca(theme::WHITE, base.a + by) }

/// A row's fill in each option and state; None draws no fill.
fn fill_of(o: O, st: St) -> Option<Hsla> {
    match (o, st) {
        (O::R1, St::Rest) => None,
        (O::R1, St::Selected) => Some(theme::c(theme::FILL_2)),
        (O::R1, St::Hover) => Some(theme::ca(theme::WHITE, 0.04)), // ds-ok: the kit ListRow's hover
        (O::R2, St::Rest) => Some(theme::c(theme::FILL_3)),
        (O::R2, St::Hover) => Some(lift(theme::FILL_3, 0.04)), // ds-ok: one subtle step
        (O::R3, St::Rest) | (O::R4, St::Rest) => Some(theme::c(theme::FILL_2)),
        (O::R3, St::Selected) => Some(theme::c(theme::FILL_4)),
        (O::R3, St::Hover) | (O::R4, St::Hover) => Some(lift(theme::FILL_2, 0.03)), // ds-ok: one subtle step
        (O::R4, St::Selected) => Some(theme::c(theme::FILL_3)),
        (O::R5, St::Rest) => Some(theme::c(theme::FILL_2)),
        (O::R5, St::Selected) => Some(theme::c(theme::FILL_3)),
        (O::R5, St::Hover) => Some(lift(theme::FILL_2, 0.03)), // ds-ok: one subtle step
        (O::R6, St::Rest) => Some(theme::c(theme::FILL_2)),
        (O::R6, St::Hover) => Some(lift(theme::FILL_2, 0.03)), // ds-ok: one subtle step
        (O::R2, St::Selected) | (O::R6, St::Selected) => Some(theme::c(theme::ACCENT)),
    }
}

/// The gap between rows.
fn gap(o: O) -> f32 { match o { O::R1 | O::R4 => 0.0, O::R2 | O::R3 | O::R6 => 0.5, O::R5 => 1.0 } }

/// A debossed line across, as draw.rs `hgroove`: a dark half point (black at half) over a light one (white at 6 %).
fn groove() -> Div {
    div().flex().flex_col().flex_none()
        .child(div().h(px(theme::LINE_W * 0.5)).bg(theme::ca(theme::EDGE, 0.5))) // ds-ok: draw.rs's debossed line
        .child(div().h(px(theme::LINE_W * 0.5)).bg(theme::ca(theme::WHITE, 0.06))) // ds-ok: draw.rs's debossed line
}

/// One row: `title`, its second line `sub` (below it, or on the right in R6), `right` words, its color.
fn row(o: O, title: &str, sub: Option<&str>, right: Option<&str>, color: u32, st: St) -> Div {
    let sel = st == St::Selected;
    let on_blue = sel && matches!(o, O::R2 | O::R6);
    let grey = if on_blue { theme::FG } else { theme::FG_2 };
    // R6 puts the second line on the right, one line per row like a step.
    let (sub_below, right) = if o == O::R6 { (None, right.or(sub)) } else { (sub, right) };
    let tall = sub_below.is_some();
    let mut r = div().flex().flex_none().items_center().gap(theme::sp(2.))
        .min_h(px(if tall { theme::H_BAR } else { theme::H_ROW }))
        .when(o != O::R4, |d| d.rounded(px(theme::R2)))
        .when_some(fill_of(o, st), |d, f| d.bg(f));
    r = match o {
        O::R5 => r.pr(theme::sp(2.)).child(div().w(theme::sp(0.5)).flex_none().self_stretch()
            .bg(theme::c(if sel { theme::ACCENT.rgb } else { color }))).pl(theme::sp(0.)),
        _ => r.px(theme::sp(2.)),
    };
    if o == O::R6 { r = r.child(div().flex_none().size(theme::sp(2.5)).rounded(px(theme::R1)).bg(theme::c(color))); }
    r.child(div().flex().flex_col().flex_1().min_w_0().when(o == O::R5, |d| d.pl(theme::sp(1.5)))
            .child(div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG))
                .when(sel && o != O::R1, |d| d.font_weight(FontWeight::MEDIUM)).child(title.to_string()))
            .when_some(sub_below, |d, s| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(grey)).child(s.to_string()))))
        .when_some(right, |d, s| d.child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(grey)).child(s.to_string())))
}

/// Rows stacked as the option spaces them (R4: touching, a debossed line between).
fn list(o: O, rows: Vec<Div>) -> Div {
    let n = rows.len();
    let mut col = div().flex().flex_col().gap(theme::sp(gap(o)));
    for (i, r) in rows.into_iter().enumerate() {
        col = col.child(r);
        if o == O::R4 && i + 1 < n { col = col.child(groove()); }
    }
    col
}

/// The panel's top: the source icons (`on` lit), the collection colors, Search, the line under them.
fn top(on: usize) -> Div {
    let icons = [Icon::Projects, Icon::Section, Icon::Library, Icon::Plug];
    let mut bar = div().flex().items_center().gap(theme::sp(1.)).px(theme::sp(2.)).pt(theme::sp(2.));
    for (i, ic) in icons.into_iter().enumerate() {
        bar = bar.child(div().size(px(theme::H_CTL)).flex().items_center().justify_center().rounded(px(theme::R2))
            .when(i == on, |d| d.bg(theme::c(theme::FILL_4)))
            .child(icon::glyph(ic, 16).text_color(theme::c(if i == on { theme::FG } else { theme::FG_2 }))));
    }
    bar = bar.child(div().flex_1());
    let mut sq = div().flex().items_center().gap(theme::sp(3.5)).pr(theme::sp(1.));
    for k in COLLECTIONS { sq = sq.child(div().size(theme::sp(2.5)).rounded(px(theme::R1)).bg(theme::c(tc(k)))); }
    let search = div().mx(theme::sp(2.)).my(theme::sp(2.)).h(px(theme::H_CTL)).flex().items_center().gap(theme::sp(2.)).px(theme::sp(2.))
        .rounded(px(theme::R2)).bg(theme::c(theme::PAGE)).border_1().border_color(theme::c(theme::EDGE))
        .child(icon::glyph(Icon::Search, 16).text_color(theme::c(theme::FG_3)))
        .child(div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG_3)).child("Search"));
    div().flex().flex_col().child(bar.child(sq)).child(search).child(div().h(px(theme::LINE_W)).bg(theme::c(theme::EDGE)))
}

fn head(title: &str) -> Div {
    div().flex().items_center().min_h(px(theme::H_CTL)).px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(title.to_string())
}

fn panel(on: usize, body: Div) -> Div {
    div().w(px(theme::W_BROWSER)).flex_none().flex().flex_col().bg(theme::c(theme::FILL_2)).border_r_1().border_color(theme::c(theme::EDGE))
        .child(top(on)).child(body.px(theme::sp(2.)).pt(theme::sp(2.)).pb(theme::sp(4.)))
}

fn projects(o: O, n: usize) -> Div {
    let st = |i: usize| match i { 1 => St::Selected, 3 => St::Hover, _ => St::Rest };
    let rows = PROJECTS.iter().enumerate().map(|(i, (name, k))| row(o, name, Some("Edited now"), None, tc(*k), st(i))).collect();
    let plugs = PLUGINS.iter().enumerate().map(|(i, (name, by))| row(o, name, None, Some(by), tc(COLLECTIONS[i]), St::Rest)).collect();
    let group = div().flex().items_center().gap(theme::sp(1.)).min_h(px(theme::H_CTL)).px(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
        .child(icon::glyph(Icon::Chevron, 16).text_color(theme::c(theme::FG_3))).child("My Projects").child(div().text_color(theme::c(theme::FG_3)).child("5"));
    let pj = div().flex().items_center().justify_between().child(head("Projects")).child(kit::Push::new(("new-project", n), "New Project").small());
    panel(0, div().flex().flex_col().gap(theme::sp(1.)).child(pj).child(group).child(list(o, rows))
        .child(div().pt(theme::sp(3.)).child(head("Plug-ins"))).child(list(o, plugs)))
}

fn sections(o: O) -> Div {
    let st = |i: usize| match i { 2 => St::Selected, 3 => St::Hover, _ => St::Rest };
    let rows = SECTIONS.iter().enumerate().map(|(i, (name, bar, k))| row(o, name, None, Some(bar), tc(*k), st(i))).collect();
    panel(1, div().flex().flex_col().gap(theme::sp(1.)).child(head("Sections")).child(list(o, rows)))
}

fn opt(lab: &mut Lab, label: &str, o: O, n: usize) -> AnyElement {
    say(lab, format!("Browser row options · {label}"));
    div().w(px(OPT_W)).flex_none().flex().flex_col().gap(theme::sp(2.))
        .child(div().min_h(px(theme::H_BAR)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(div().flex().items_start().gap(theme::sp(4.)).child(projects(o, n)).child(sections(o)))
        .into_any_element()
}

pub fn browser_row_options(lab: &mut Lab, _: &mut gpui::Window, _: &mut gpui::Context<Lab>) -> AnyElement {
    let opts = [
        ("R1 · today: plain words on the panel grey, the second line grey; selected fill-2, the pointer a 4 % step", O::R1),
        ("R2 · buttons: each row a fill-3 button, R2 corners, 2 pt apart; selected blue, the pointer a step lighter", O::R2),
        ("R3 · step pills: separated fill-1 rows, 2 pt apart, like the piano roll's pills; selected lighter (fill-4)", O::R3),
        ("R4 · H6-like: fill-1 rows touching, a debossed line between them; selected fill-3", O::R4),
        ("R5 · cards: two lines in a fill-2 box with a thin bar in the project's or section's color; selected fill-3 and a blue bar", O::R5),
        ("R6 · one-line steps: fill-2 rows 28 pt tall, 2 pt apart, the color as a small square, \"Edited now\" or the bar on the right; selected blue (rec)", O::R6),
    ];
    let mut grid = div().flex().flex_col().gap(theme::sp(8.));
    let mut i = 0;
    while i < opts.len() {
        let mut pair = div().flex().items_start().gap(theme::sp(8.));
        for (label, o) in opts[i..(i + 2).min(opts.len())].iter() { pair = pair.child(opt(lab, label, *o, i)); i += 1; }
        grid = grid.child(pair);
    }
    div().flex().flex_col().child(section("Browser rows: Projects (Wedding Edit selected, Ambient Sketch under the pointer) and Sections (Chorus selected, Verse 2 under the pointer)", grid)).into_any_element()
}
