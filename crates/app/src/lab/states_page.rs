//! The States page (Leo 2026-12-04, "do recs" 6 of the gaps list): every kit control in every state of the state
//! contract (`kit::states`), one row a control, one column a state. Each cell is the control itself, drawn with
//! `shown(state)`, so what the page shows is what the app draws.
use super::{Grid, Lab};
use crate::kit::{self, Checkbox, Push, Radio, Seg, Select, Tool, states::{Control, State, STATES, CONTROLS}, theme};
use gpui::{AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window, canvas, div, prelude::*, px};

/// The page's text fields, one per state (fields keep state, so the lab holds them).
pub fn fields(cx: &mut Context<Lab>) -> Vec<Entity<kit::TextField>> {
    STATES.iter().map(|&s| cx.new(move |cx| {
        let mut t = kit::TextField::new("Name", cx);
        if !matches!(s, State::Mixed) { t.set_text("Vocal take", cx); }
        t.shown = Some(s);
        t
    })).collect()
}

fn cell(lab: &Lab, c: Control, s: State, i: usize) -> AnyElement {
    let id = |k: &str| gpui::ElementId::from(gpui::SharedString::from(format!("st-{k}-{i}")));
    match c {
        Control::Push => Push::new(id("push"), "Export").shown(s).on_click(|_, _, _| {}).into_any_element(),
        Control::Tool => Tool::new(id("tool"), "+").shown(s).on_click(|_, _, _| {}).into_any_element(),
        Control::Seg => Seg::new(id("seg"), "1/8").small().item("1/4", "1/4").item("1/8", "1/8").item("1/16", "1/16").shown(s).on_change(|_, _, _| {}).into_any_element(),
        Control::Tab => Seg::new(id("tab"), "chat").tabs().small().item("chat", "Chat").item("notes", "Notes").shown(s).on_change(|_, _, _| {}).into_any_element(),
        Control::Select => Select::new(id("select"), "bar").width(96.).small().option("bar", "Bar").option("beat", "Beat").shown(s).on_change(|_, _, _| {}).into_any_element(),
        Control::Checkbox => Checkbox::new(id("check"), "Loop", false).shown(s).on_toggle(|_, _, _| {}).into_any_element(),
        Control::Radio => Radio::new(id("radio"), "WAV", false).shown(s).on_pick(|_, _| {}).into_any_element(),
        Control::TextField => div().w(px(104.)).child(lab.state_fields[i].clone()).into_any_element(), // ds-ok: the lab's sample sizes
        Control::Knob => canvas(|_, _, _| (), move |b, _, window, _| kit::knob::paint_in(window, b, 0.62, 0.0, s, theme::c(theme::ACCENT))).size(px(theme::P_KNOB)).into_any_element(),
        Control::Fader => canvas(|_, _, _| (), move |b, _, window, _| {
            let (x, y, h) = (f32::from(b.origin.x) + 4.0, f32::from(b.origin.y), f32::from(b.size.height));
            window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(px(x + 3.0), px(y + 2.0)), gpui::size(px(2.0), px(h - 4.0))), theme::c(theme::FILL_3_SOLID))); // ds-ok: the lab's sample sizes
            kit::fader::thumb(window, x, y + h * 0.4, 24.0, s);
        }).w(px(40.)).h(px(theme::H_BAR)).into_any_element(), // ds-ok: the lab's sample sizes
        Control::ListRow => div().w(px(104.)).child(kit::ListRow::new(id("row"), "Drums").shown(s).on_click(|_, _, _| {})).into_any_element(), // ds-ok: the lab's sample sizes
        Control::MenuRow => div().w(px(104.)).bg(theme::c(theme::FLOAT)).rounded(px(theme::R2)).p(px(theme::SPACE_INLINE)) // ds-ok: the lab's sample sizes
            .child(kit::menu::sample_row("Snap", None, false, s)).into_any_element(),
    }
}

pub fn states(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let cols: Vec<&'static str> = STATES.iter().map(|s| s.name()).collect();
    let rows: Vec<(Control, Vec<AnyElement>)> = CONTROLS.iter().map(|&c| {
        (c, STATES.iter().enumerate().map(|(i, &s)| {
            if c.look(s).is_none() { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("—").into_any_element() }
            else { cell(lab, c, s, i) }
        }).collect())
    }).collect();
    let mut g = Grid::new(lab, "States", &cols).cell_w(120.);
    for (c, cells) in rows { g = g.row(c.name(), cells); }
    g.done()
}
