//! A sheet: a dialog over the window (the web kit's Sheet). The window behind dims; the sheet is `panel` grey with
//! 2 px corners and the sheet shadow, its title in Title size Medium. Esc and buttons are the owner's. Every sheet sits
//! in the middle of the window (Leo 2026-12-03, "confirmation modals … should be in central screen"), never at the top
//! or where the click was: a confirmation is this sheet, not a strip or a panel of its own.
use super::theme;
use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*, px};

/// The dimmed layer and the sheet on it, `w` px wide (narrower windows keep 16 px each side).
pub fn sheet(title: impl Into<SharedString>, w: f32, body: impl IntoElement) -> Div {
    let title: SharedString = title.into();
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .py(px(theme::SPACE_SECTION))
        .bg(theme::c(theme::SCRIM))
        .child(
            div()
                .id("sheet")
                .role(gpui::Role::Dialog) // VoiceOver: a dialog by its title
                .aria_label(title.clone())
                .flex()
                .flex_col()
                .gap(px(theme::SPACE_PAD_PANEL))
                .w(px(w))
                .max_w_full()
                // A window shorter than the sheet keeps its title on screen and scrolls the rest.
                .max_h_full()
                .mx(px(16.))
                // The title's words carry about 6 px of line height above them, so the top pad is that much smaller: the words
                // then sit as far from the top edge as the buttons from the bottom and both sides (Leo 2026-12-04, even margins).
                .px(px(theme::SPACE_SECTION))
                .pt(px(theme::SPACE_PAD_PANEL))
                .pb(px(theme::SPACE_SECTION))
                .rounded(px(theme::R2))
                .bg(theme::c(theme::FLOAT))
                .border_1()
                .border_color(crate::kit::line::outline())
                .shadow(theme::shadow_sheet())
                .text_color(theme::c(theme::FG))
                .text_size(px(theme::T_BASE))
                .child(crate::app::trace_hooks::region("#sheet", 0.0, 0.0)) // where it was drawn, for the feedback trace
                .child(div().text_size(px(theme::T_BASE)).font_weight(FontWeight::MEDIUM).child(title))
                .child(div().id("sheet-body").flex().flex_col().min_h_0().overflow_y_scroll().child(body)),
        )
}

/// A labeled row of a settings grid: the label in a fixed column, the control, and a line under it in grey.
pub fn field_row(label: &str, label_w: f32, control: impl IntoElement, line: Option<String>) -> AnyElement {
    row(label_div(label, label_w), label_w, control, line)
}
/// A field's row whose label is its own: a click on the label puts the caret in the field (a form's `<label for>`),
/// and VoiceOver reads the field by the label's words.
pub fn field_row_to(label: &str, label_w: f32, field: &gpui::Entity<super::TextField>, control: impl IntoElement, line: Option<String>, cx: &mut gpui::App) -> AnyElement {
    field.update(cx, |f, _| f.placeholder_or(label));
    let h = gpui::Focusable::focus_handle(field.read(cx), cx);
    let words = label_div(label, label_w).id(SharedString::from(format!("label-{label}"))).cursor_default()
        .on_click(move |_, window, cx| window.focus(&h, cx));
    row(words, label_w, control, line)
}
fn label_div(label: &str, label_w: f32) -> Div {
    div().w(px(label_w)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string())
}
fn row(label: impl IntoElement, label_w: f32, control: impl IntoElement, line: Option<String>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SPACE_INLINE))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_PAD_PANEL))
                .child(label)
                .child(control),
        )
        .when_some(line, |d, l| d.child(div().pl(px(label_w + 10.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(l)))
        .into_any_element()
}
