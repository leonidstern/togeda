//! A sheet: a dialog over the window (the web kit's Sheet). The window behind dims; the sheet is `panel` grey with
//! 2 px corners and the sheet shadow, its title in Title size Medium. Esc and buttons are the owner's.
use super::theme;
use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*, px};

/// The dimmed layer and the sheet on it, `w` px wide (narrower windows keep 16 px each side).
pub fn sheet(title: impl Into<SharedString>, w: f32, body: impl IntoElement) -> Div {
    let title: SharedString = title.into();
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_start()
        .justify_center()
        .pt(px(64.))
        .bg(theme::ca(theme::EDGE, 0.45))
        .child(
            div()
                .id("sheet")
                .role(gpui::Role::Dialog) // VoiceOver: a dialog by its title
                .aria_label(title.clone())
                .flex()
                .flex_col()
                .gap(px(10.))
                .w(px(w))
                .max_w_full()
                .mx(px(16.))
                .px(px(16.))
                .pt(px(14.))
                .pb(px(14.))
                .rounded(px(theme::R2))
                .bg(theme::c(theme::FLOAT))
                .border_1()
                .border_color(theme::ca(theme::WHITE, 0.08))
                .shadow(theme::shadow_sheet())
                .text_color(theme::c(theme::FG))
                .text_size(px(theme::T_BASE))
                .child(crate::app::trace_hooks::region("#sheet", 0.0, 0.0)) // where it was drawn, for the feedback trace
                .child(div().text_size(px(theme::T_TITLE)).font_weight(FontWeight::MEDIUM).child(title))
                .child(body),
        )
}

/// A labeled row of a settings grid: the label in a fixed column, the control, and a line under it in grey.
pub fn field_row(label: &str, label_w: f32, control: impl IntoElement, line: Option<String>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(label_w)).flex_none().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
                .child(control),
        )
        .when_some(line, |d, l| d.child(div().pl(px(label_w + 10.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(l)))
        .into_any_element()
}
