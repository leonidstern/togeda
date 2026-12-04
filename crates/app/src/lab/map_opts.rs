//! The MIDI menu's Map tab packed tighter (Leo 2026-12-02, "pack it more smart ux"). MP1 is today's, MP6 Live's MIDI Map Mode.
use super::{Lab, say, section};
use crate::kit::theme;
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, Styled, Window, div, px};

fn panel() -> Div { div().flex().flex_col().gap(theme::sp(1.5)).w(px(theme::W_SIDE + 40.0)).p(theme::sp(3.)).rounded(px(theme::R2)).bg(theme::c(theme::FLOAT)).border_1().border_color(theme::c(theme::EDGE)) }
fn t(s: &str) -> Div { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(s.to_string()) }
fn q(s: &str) -> Div { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string()) }
fn chip(s: &str) -> Div { div().px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center().rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(s.to_string()) }
fn tabs(sel: usize) -> Div {
    let tab = |s: &str, on: bool| div().px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center().rounded(px(theme::R1)).when(on, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(s.to_string());
    div().flex().gap(theme::sp(0.5)).p(theme::sp(0.5)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2)).child(tab("Controllers", sel == 0)).child(tab("Map", sel == 1))
}
/// A row: target name left, what it's mapped to right (or "Learn").
fn row(name: &str, to: Option<&str>) -> Div {
    div().flex().items_center().justify_between().h(px(theme::H_CTL_SM)).px(theme::sp(1.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(t(name))
        .child(match to { Some(m) => div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(m.to_string()), None => div().text_size(px(theme::T_XS)).text_color(theme::c(theme::ACCENT)).child("Learn") })
}
use gpui::prelude::FluentBuilder;

fn opt(lab: &mut Lab, label: &str, body: Div) -> AnyElement {
    say(lab, format!("MIDI Map options · {label}"));
    div().flex().items_start().gap(theme::sp(4.)).py(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2))
        .child(div().w(px(theme::H_TRACK * 3.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(body).into_any_element()
}

pub fn map_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let now = panel().child(tabs(1))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Click a control, then move a knob, fader or button on your controller. Esc or closing this menu ends Map mode."))
        .child(q("Controllers: Launchkey Mini MK3, X-Touch One"))
        .child(t("Transport and Main")).child(div().flex().flex_wrap().gap(theme::sp(1.)).child(chip("Play")).child(chip("Stop")).child(chip("Loop")).child(chip("Main Volume")).child(chip("Stop All Clips")).child(chip("Previous Track")).child(chip("Next Track")))
        .child(t("Selected Track")).child(div().flex().gap(theme::sp(1.)).child(chip("Volume")).child(chip("Pan")).child(chip("Mute")).child(chip("Solo")))
        .child(t("One Track")).child(chip("Drums ▾")).child(div().flex().gap(theme::sp(1.)).child(chip("Volume")).child(chip("Pan")).child(chip("Mute")).child(chip("Solo")))
        .child(q("Also: click a fader, pan, Mute or Solo in Session View, or a knob on a plug-in card."))
        .child(t("Mappings")).child(q("None yet."));
    let list = panel().child(tabs(1)).child(q("Pick a row, then move a control."))
        .child(q("TRANSPORT")).child(row("Play", Some("Launchkey · Note 36"))).child(row("Stop", None)).child(row("Loop", None)).child(row("Main Volume", Some("X-Touch · Fader"))).child(row("Stop All Clips", None))
        .child(q("SELECTED TRACK")).child(row("Volume", None)).child(row("Pan", None)).child(row("Mute", None)).child(row("Solo", None));
    let mapped_first = panel().child(tabs(1)).child(q("Mapped"))
        .child(row("Play", Some("Launchkey · Note 36"))).child(row("Main Volume", Some("X-Touch · Fader")))
        .child(q("Add a mapping")).child(div().flex().flex_wrap().gap(theme::sp(1.)).child(chip("Transport ▾")).child(chip("Selected Track ▾")).child(chip("A Track ▾")))
        .child(q("or click any fader, pan, Mute, Solo or plug-in knob."));
    let table = panel().child(tabs(1))
        .child(div().flex().justify_between().child(q("Control")).child(q("Moves")))
        .child(row("X-Touch · Fader", Some("Main Volume"))).child(row("Launchkey · Note 36", Some("Play"))).child(row("Launchkey · Knob 1", Some("Selected · Pan")))
        .child(div().flex().items_center().gap(theme::sp(1.)).child(chip("+ Learn")).child(q("move a control, then click what it should move")));
    let search = panel().child(tabs(1)).child(div().h(px(theme::H_CTL_SM)).px(theme::sp(2.)).flex().items_center().rounded(px(theme::R2)).bg(theme::c(theme::PAGE)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("Search: play, volume, Drums…"))
        .child(row("Play", Some("Launchkey · Note 36"))).child(row("Main Volume", Some("X-Touch · Fader"))).child(row("Drums · Volume", None)).child(row("Selected · Pan", None));
    // Live's MIDI Map Mode: Cmd+M tints every control that can be mapped, a click picks one, a moved knob maps it
    // and its mapping is written on it; the browser's place shows the Mapping Browser, one row per mapping.
    let mapped = |name: &str, to: Option<&str>, picked: bool| div().flex().flex_col().items_center().gap(theme::sp(0.5)).p(theme::sp(1.)).rounded(px(theme::R1))
        .bg(theme::ca(theme::ACCENT, if picked { 0.55 } else { 0.25 })).when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
        .child(t(name)).child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(to.unwrap_or(" ").to_string()));
    let cols = |cells: [&str; 6], head: bool| { let mut d = div().flex().h(px(theme::H_CTL_SM)).items_center().border_b_1().border_color(theme::c(theme::FILL_2));
        for (i, c) in cells.iter().enumerate() { d = d.child(div().w(px(match i { 0 | 1 => theme::H_TRACK * 1.0, 3 => theme::H_TRACK * 0.9, _ => theme::H_TRACK * 0.5 })).flex_none().text_size(px(if head { theme::T_XS } else { theme::T_XS })).text_color(theme::c(if head { theme::FG_3 } else { theme::FG })).child(c.to_string())); }
        d };
    let live = div().flex().gap(theme::sp(3.)).items_start()
        .child(panel().child(q("MAPPING BROWSER (where the browser was)"))
            .child(cols(["Path", "Name", "Ch", "Control", "Min", "Max"], true))
            .child(cols(["Transport", "Play", "1", "Note 36", "", ""], false))
            .child(cols(["Main", "Volume", "1", "CC 7", "−inf", "+6"], false))
            .child(cols(["Drums", "Pan", "1", "CC 21", "50L", "50R"], false))
            .child(q("Select a row: Delete removes it, Min and Max are typed.")))
        .child(div().flex().flex_col().gap(theme::sp(1.5))
            .child(q("THE WINDOW IN MAP MODE (Cmd+M, again or Esc to leave)"))
            .child(div().flex().gap(theme::sp(1.)).child(mapped("Play", Some("1/N 36"), false)).child(mapped("Stop", None, false)).child(mapped("Loop", None, false)))
            .child(div().flex().gap(theme::sp(1.)).child(mapped("Drums Vol", None, false)).child(mapped("Drums Pan", Some("1/CC 21"), true)).child(mapped("M", None, false)).child(mapped("S", None, false)))
            .child(q("Every control that can be mapped is tinted; the picked one is outlined. Move a knob: it's mapped and the tint says to what.")));
    let col = div().flex().flex_col()
        .child(opt(lab, "MP1 · now: an explanation, groups of buttons, mappings at the end", now))
        .child(opt(lab, "MP2 · a list: each target a row, its mapping or Learn on the right", list))
        .child(opt(lab, "MP3 · mapped first, then three menus to add one (rec)", mapped_first))
        .child(opt(lab, "MP4 · by control: what each control moves, + Learn", table))
        .child(opt(lab, "MP5 · a search and a short list", search))
        .child(opt(lab, "MP6 · Live's way: Map mode tints the controls on screen, the Mapping Browser lists what's mapped", live));
    div().flex().flex_col().child(section("The MIDI menu's Map tab", col)).into_any_element()
}
