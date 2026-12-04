//! A value readout (roll pick 2, the card system's C2/C3/C5): a dim label and the value in white tabular digits in a
//! near-black box, never blue. Read-only: where a value can be typed or dragged, the control around it does that.
use super::theme;
use gpui::{div, prelude::*, px, Div, SharedString};

/// "Velocity" over nothing, "96" in its box: one line, the label in FG_3, the value in FG on WELL.
pub fn value_row(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
        .child(div().text_color(theme::c(theme::FG_3)).child(label.into()))
        .child(value_box(value))
}

/// The value's box alone: WELL, 1 px corners, white words, as tall as the small controls.
pub fn value_box(value: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.)).rounded(px(theme::R1))
        .bg(theme::c(theme::WELL)).text_color(theme::c(theme::FG)).text_size(px(theme::T_XS)).child(value.into())
}
