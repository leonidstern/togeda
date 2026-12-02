//! Push (a text button) and Tool (a small square button with a glyph and, beside it, its full name when asked).
//! Push tones: Plain (button grey), Lit (a toggle that is on: lit grey, Leo's few-colors rule), Main (blue: the one
//! main action of a sheet), Danger (red text: Delete, Stop Sharing). Hover is a subtle brightness step only.
use super::{OnClick, theme};
use gpui::{App, ElementId, FontWeight, SharedString, Window, div, prelude::*, px};
use gpui::{Role, Toggled};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tone { #[default] Plain, Lit, Main, Danger }

#[derive(IntoElement)]
pub struct Push {
    id: ElementId,
    label: SharedString,
    tone: Tone,
    small: bool,
    disabled: bool,
    full: bool,
    text: bool,
    quiet: bool,
    info: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl Push {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Push { id: id.into(), label: label.into(), tone: Tone::Plain, small: false, disabled: false, full: false, text: false, quiet: false, info: None, on_click: None }
    }
    /// What the info bar says while the pointer is over it (else its word).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn tone(mut self, t: Tone) -> Self { self.tone = t; self }
    /// h-ctl-sm (22 px) instead of h-ctl.
    pub fn small(mut self) -> Self { self.small = true; self }
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// Just its word, no fill (the web's text buttons: All, None, Selected Tracks over a list).
    pub fn text(mut self) -> Self { self.text = true; self }
    /// No fill, its word in the secondary grey, the small button's size: a bar's lesser actions beside boxed ones
    /// (the Detail View's Zoom to Clip and Hide, as the web's plain text buttons there).
    pub fn quiet(mut self) -> Self { self.quiet = true; self.small = true; self }
    /// Takes the row's width.
    pub fn full(mut self) -> Self { self.full = true; self }
    pub fn on_click(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        // The feedback trace keeps which control was pressed (its id, never its words).
        let id = self.id.to_string();
        self.on_click = Some(Rc::new(move |e, w, cx| { editor_core::trace::log("press", id.as_str()); f(e, w, cx) })); self
    }
}

pub(crate) fn tone_colors(t: Tone) -> (theme::Col, theme::Col) {
    match t {
        Tone::Plain => (theme::FILL_3, theme::FG),
        Tone::Lit => (theme::FILL_4, theme::WHITE),
        Tone::Main => (theme::ACCENT, theme::WHITE),
        Tone::Danger => (theme::FILL_3, theme::DANGER),
    }
}

impl RenderOnce for Push {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (bg, fg) = tone_colors(self.tone);
        let h = if self.small { theme::H_CTL_SM } else { theme::H_CTL };
        let (info, word) = (self.info.clone(), self.label.clone());
        if self.text {
            let el = super::said(div().id(self.id), info, &word).role(Role::Button).aria_label(self.label.clone()).flex().flex_none().items_center().px(px(4.)).rounded(px(theme::R2))
                .text_size(px(theme::T_XS)).text_color(theme::c(if self.disabled { theme::FG_3 } else { theme::FG }))
                .child(self.label);
            if self.disabled { return el; }
            return el.hover(|s| s.bg(theme::ca(theme::WHITE, 0.06))).when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)));
        }
        let el = super::said(div().id(self.id), info, &word)
            // VoiceOver: a button by its word; a lit one (a toggle that is on) says it is pressed.
            .role(Role::Button)
            .aria_label(self.label.clone())
            .when(self.tone == Tone::Lit, |d| d.aria_toggled(Toggled::True))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(h))
            .px(px(if self.small { 8. } else { 12. }))
            .rounded(px(theme::R2))
            .when(!self.quiet, |d| d.bg(theme::c(bg)))
            .text_color(theme::c(if self.quiet { theme::FG_2 } else { fg }))
            .text_size(px(if self.small { theme::T_SM } else { theme::T_BASE }))
            .font_weight(FontWeight::NORMAL)
            .when(self.full, |d| d.w_full())
            .child(self.label);
        if self.disabled {
            return el.opacity(0.4);
        }
        if self.quiet { return el.hover(|s| s.bg(theme::ca(theme::WHITE, 0.06))).when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx))); }
        el.hover(|s| s.opacity(0.9)).when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}

/// A square tool button: one glyph (a short text symbol until the icon set is ported), lit when on.
/// `named` puts the full name to its right, so nothing depends on a tooltip.
#[derive(IntoElement)]
pub struct Tool {
    id: ElementId,
    glyph: SharedString,
    name: Option<SharedString>,
    on: bool,
    info: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl Tool {
    pub fn new(id: impl Into<ElementId>, glyph: impl Into<SharedString>) -> Self {
        Tool { id: id.into(), glyph: glyph.into(), name: None, on: false, info: None, on_click: None }
    }
    /// What the info bar says while the pointer is over it (else its name).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn named(mut self, name: impl Into<SharedString>) -> Self { self.name = Some(name.into()); self }
    pub fn on(mut self, on: bool) -> Self { self.on = on; self }
    pub fn on_click(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let id = self.id.to_string();
        self.on_click = Some(Rc::new(move |e, w, cx| { editor_core::trace::log("press", id.as_str()); f(e, w, cx) })); self
    }
}

impl RenderOnce for Tool {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let word = self.name.clone().unwrap_or_default();
        super::said(div().id(self.id), self.info.clone(), &word)
            // VoiceOver reads the tool's full name when it has one, else its glyph.
            .role(Role::Button)
            .aria_label(self.name.clone().unwrap_or_else(|| self.glyph.clone()))
            .aria_toggled(if self.on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(theme::H_CTL_SM))
            .min_w(px(theme::H_CTL_SM))
            .px(px(4.))
            .rounded(px(theme::R2))
            .when(self.on, |d| d.bg(theme::c(theme::FILL_4)))
            .text_color(theme::c(if self.on { theme::WHITE } else { theme::FG_2 }))
            .text_size(px(theme::T_SM))
            .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
            .child(div().flex().justify_center().min_w(px(12.)).child(self.glyph))
            .when_some(self.name, |d, n| d.child(n))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}
