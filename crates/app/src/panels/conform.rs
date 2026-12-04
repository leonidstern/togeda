//! The Conform sheet (web ui/Picture.tsx ConformSheet): what changed between the earlier cut and the one playing, one
//! line per shot (moved, new, gone, shifted) with the old and new timecode in full, then Conform and Cancel.
use crate::kit::ScrollBar;
use crate::kit::{sheet, theme, Push, Tone};
use editor_core::picture_conform::{Change, Kind, Report};
use gpui::{Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, SharedString, Window, div, prelude::*, px};

#[derive(Clone, Debug, PartialEq)]
pub enum ConformEvent { Conform, Close }

pub struct ConformSheet { report: Report, error: Option<String>, focus: FocusHandle }
impl EventEmitter<ConformEvent> for ConformSheet {}

impl ConformSheet {
    pub fn new(report: Report, cx: &mut Context<Self>) -> Self { ConformSheet { report, error: None, focus: cx.focus_handle() } }
    pub fn report(&self) -> &Report { &self.report }
    pub fn focus_handle(&self, _: &gpui::App) -> FocusHandle { self.focus.clone() }
    /// A line in red under the list: why Conform couldn't run. The sheet stays open.
    pub fn fail(&mut self, line: impl Into<String>, cx: &mut Context<Self>) { self.error = Some(line.into()); cx.notify(); }
}

fn kind_word(k: Kind) -> &'static str {
    match k { Kind::Shift => "Shifted", Kind::Added => "New", Kind::Moved => "Moved", Kind::Removed => "Gone" }
}

fn row(i: usize, c: &Change) -> impl IntoElement {
    div().id(("conform-row", i)).flex().gap(theme::sp(2.5)).items_start()
        .child(div().w(px(theme::P_NUM)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(kind_word(c.kind)))
        .child(div().flex_1().text_size(px(theme::T_XS)).child(SharedString::from(c.text.clone())))
}

impl Focusable for ConformSheet { fn focus_handle(&self, _: &gpui::App) -> FocusHandle { self.focus.clone() } }

impl Render for ConformSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let r = &self.report;
        let list = div().id("conform-changes").flex().flex_col().gap(theme::sp(1.)).max_h(theme::sp(75.)).overflow_y_scroll()
            .p(theme::sp(2.5)).rounded(px(theme::R2)).bg(theme::c(theme::PAGE))
            .children(r.changes.iter().enumerate().map(|(i, c)| row(i, c))).scroll_bar("conform-changes");
        let body = div().flex().flex_col().gap(theme::sp(2.5))
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(SharedString::from(format!("What changed from {} to {}:", r.from_label, r.to_label))))
            .child(list)
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Conform moves every clip, automation point, section and comment with the picture it was on. Taken-out picture takes its sound with it, new picture gets silence, and moved shots take theirs along. One Undo puts everything back."))
            .when_some(self.error.clone(), |d, e| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(SharedString::from(e))))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("conform-cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(ConformEvent::Close))))
                .child(Push::new("conform-ok", "Conform").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(ConformEvent::Conform)))));
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(ConformEvent::Close) }))
            .child(sheet::sheet(SharedString::from(format!("Conform to {}?", r.to_label)), theme::P_SHEET, body))
    }
}
