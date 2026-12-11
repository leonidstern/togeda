//! Push (a text button) and Tool (a small square button with a glyph and, beside it, its full name when asked).
//! Push tones: Plain (button grey), Lit (a toggle that is on: lit grey, Leo's few-colors rule), Main (blue: the one
//! main action of a sheet), Danger (red text: Delete, Stop Sharing). Hover is a subtle brightness step only.
use super::{OnClick, theme};
use super::states::{self, Control, State};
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
    pending: bool,
    full: bool,
    text: bool,
    quiet: bool,
    shrink: bool,
    floating: bool,
    info: Option<SharedString>,
    on_click: Option<OnClick>,
    shown: Option<State>,
}

impl Push {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Push { id: id.into(), label: label.into(), tone: Tone::Plain, small: false, disabled: false, pending: false, full: false, text: false, quiet: false, shrink: false, floating: false, info: None, on_click: None, shown: None }
    }
    /// What the info bar says while the pointer is over it (else its word).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn tone(mut self, t: Tone) -> Self { self.tone = t; self }
    /// h-ctl-sm (22 px) instead of h-ctl.
    pub fn small(mut self) -> Self { self.small = true; self }
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// Its action is still running (UI SDK Button's pending): the word stays, a press does nothing more, it shows
    /// it's working, and VoiceOver hears "working" once it has run a second.
    pub fn pending(mut self, p: bool) -> Self { self.pending = p; self }
    /// Just its word, no fill (the web's text buttons: All, None, Selected Tracks over a list).
    pub fn text(mut self) -> Self { self.text = true; self }
    /// No fill, its word in the secondary grey, the small button's size: a bar's lesser actions beside boxed ones
    /// (the Detail View's Zoom to Clip and Hide, as the web's plain text buttons there).
    pub fn quiet(mut self) -> Self { self.quiet = true; self.small = true; self }
    /// Takes the row's width.
    pub fn full(mut self) -> Self { self.full = true; self }
    /// Gives way when the row is short: its word on one line, cut at the end with "…" (a word with a name in it, such
    /// as Ask Claude about <track>; Leo 2026-12-03). The info bar and VoiceOver still have the whole word.
    pub fn shrink(mut self) -> Self { self.shrink = true; self }
    /// Floats over a scrolled list (the Chat's Jump to Latest, #830): its fill solid, the button's own solid twin
    /// (design-system rule 3: a part drawn over other content), with the pop shadow under it, so the words under it
    /// never show through and its own words stay readable. It takes the presses over it.
    pub fn floating(mut self) -> Self { self.floating = true; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page).
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
    pub fn on_click(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        // The feedback trace keeps which control was pressed (its id, never its words).
        let id = self.id.to_string();
        self.on_click = Some(Rc::new(move |e, w, cx| { editor_core::trace::press(id.as_str()); f(e, w, cx) })); self
    }
}

pub(crate) fn tone_colors(t: Tone) -> (theme::Col, theme::Col) {
    match t {
        Tone::Plain => (theme::FILL_3, theme::FG),
        Tone::Lit => (states::look(Control::Push, State::On).layer.unwrap_or(theme::FILL_4), theme::WHITE),
        Tone::Main => (theme::ACCENT, theme::ON_ACCENT),
        Tone::Danger => (theme::FILL_3, theme::DANGER),
    }
}

/// The solid color that looks like the soft fill `c` over the page: what a floating control is filled with.
pub(crate) fn solid_twin(c: theme::Col) -> theme::Col {
    if c == theme::FILL_3 { theme::FILL_3_SOLID } else if c == theme::FILL_2 { theme::FILL_2_SOLID } else if c == theme::FILL_4 { theme::FILL_4_SOLID } else { c }
}

impl RenderOnce for Push {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // A state shown for the lab: dimmed and lit are the control's own flags; hover, pressed and focus are drawn still.
        if self.shown == Some(State::Disabled) { self.disabled = true; }
        if self.shown == Some(State::On) { self.tone = Tone::Lit; }
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed | State::Focus)).map(|s| states::look(Control::Push, s));
        let (bg, fg) = tone_colors(self.tone);
        let bg = if self.floating { solid_twin(bg) } else { bg };
        let fh = super::focus::handle(&self.id, window, cx);
        let wait_id = gpui::ElementId::Name(format!("{}-wait", self.id).into());
        // A pending button counts as pressed already: nothing more happens until it is done.
        let live = !self.disabled && !self.pending;
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = self.on_click.clone().filter(|_| live)
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(&gpui::ClickEvent::default(), w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        // The Main button of a sheet: Return presses it (dimmed or working: nothing).
        if self.tone == Tone::Main && super::focus::in_sheet(window) { super::focus::set_default(window, press.clone()); }
        let on_click = self.on_click.clone().filter(|_| live);
        let h = if self.small { theme::H_CTL_SM } else { theme::H_CTL };
        let (info, word) = (self.info.clone(), self.label.clone());
        if self.text {
            let el = super::said(div().id(self.id), info, &word).role(Role::Button).aria_label(self.label.clone())
                .when(self.disabled, |d| d.aria_description("dimmed")).flex().flex_none().items_center().px(px(theme::SPACE_TIGHT)).rounded(px(theme::R2))
                .text_size(px(theme::T_XS)).text_color(theme::c(if self.disabled { theme::FG_3 } else { theme::FG }))
                .child(self.label);
            if self.disabled { return el.opacity(states::look(Control::Push, State::Disabled).opacity); }
            return super::focus::control(el, &fh, window, cx, press)
                .hover(|s| s.bg(states::layer(Control::Push, State::Hover))).active(|s| s.bg(states::layer(Control::Push, State::Pressed)))
                .when_some(still, |d, l| d.when_some(l.layer, |d, c| d.bg(theme::c(c))).when(l.ring, |d| d.shadow(super::focus::ring())))
                .when_some(on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)));
        }
        let el = super::said(div().id(self.id), info, &word)
            // VoiceOver: a button by its word; a lit one (a toggle that is on) says it is pressed.
            .role(Role::Button)
            .aria_label(self.label.clone())
            .when(self.tone == Tone::Lit, |d| d.aria_toggled(Toggled::True))
            // GPUI has no disabled or busy flag for VoiceOver yet: the words say it.
            .when(self.disabled, |d| d.aria_description("dimmed"))
            .when(self.pending, |d| d.aria_description("working"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(h))
            .px(px(if self.small { 6. } else { 8. }))
            .rounded(px(theme::R2))
            .when(!self.quiet, |d| d.bg(theme::c(bg)))
            .when(self.floating, |d| d.shadow(theme::shadow_pop()).occlude())
            .text_color(theme::c(if self.quiet { theme::FG_2 } else { fg }))
            .text_size(px(if self.small { theme::T_MICRO } else { theme::T_XS }))
            .font_weight(FontWeight::NORMAL)
            .when(self.full, |d| d.w_full())
            .when(self.shrink, |d| d.flex_shrink(1.).min_w_0().overflow_hidden())
            .child({ let l: SharedString = self.label.clone();
                if self.shrink { div().min_w_0().truncate().child(l).into_any_element() } else { l.into_any_element() } });
        if self.disabled {
            return el.opacity(states::look(Control::Push, State::Disabled).opacity);
        }
        if self.pending {
            // Working: a dot runs along the bottom edge; the word and the fill stay (UI SDK keeps the label).
            return el.relative().child(super::wait::bar(wait_id, window));
        }
        let el = super::focus::control(el, &fh, window, cx, press);
        // Hover lightens and a press lightens more (Vercel: interactions raise contrast, nothing fades).
        let el = el.when(still.is_some_and(|l| l.ring), |d| d.shadow(super::focus::ring()));
        if self.quiet {
            return el.hover(|s| s.bg(states::layer(Control::Push, State::Hover))).active(|s| s.bg(states::layer(Control::Push, State::Pressed)))
                .when_some(still.and_then(|l| l.layer), |d, c| d.bg(theme::c(c)))
                .when_some(on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)));
        }
        // A white veil over the fill, whatever its tone: lighter on hover, lighter still while pressed.
        el.relative().group("kit-push")
            .child(div().id("veil").absolute().inset_0().rounded(px(theme::R2))
                .when_some(still.and_then(|l| l.layer), |d, c| d.bg(theme::c(c)))
                .group_hover("kit-push", |s| s.bg(states::layer(Control::Push, State::Hover)))
                .group_active("kit-push", |s| s.bg(states::layer(Control::Push, State::Pressed))))
            .when_some(on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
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
    disabled: bool,
    info: Option<SharedString>,
    on_click: Option<OnClick>,
    shown: Option<State>,
}

impl Tool {
    pub fn new(id: impl Into<ElementId>, glyph: impl Into<SharedString>) -> Self {
        Tool { id: id.into(), glyph: glyph.into(), name: None, on: false, disabled: false, info: None, on_click: None, shown: None }
    }
    /// What the info bar says while the pointer is over it (else its name).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn named(mut self, name: impl Into<SharedString>) -> Self { self.name = Some(name.into()); self }
    pub fn on(mut self, on: bool) -> Self { self.on = on; self }
    /// Can't be pressed now: dimmed (the state contract's disabled).
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page).
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
    pub fn on_click(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let id = self.id.to_string();
        self.on_click = Some(Rc::new(move |e, w, cx| { editor_core::trace::press(id.as_str()); f(e, w, cx) })); self
    }
}

impl RenderOnce for Tool {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.shown == Some(State::Disabled) { self.disabled = true; }
        if self.shown == Some(State::On) { self.on = true; }
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed | State::Focus)).map(|s| states::look(Control::Tool, s));
        if self.disabled { self.on_click = None; }
        let word = self.name.clone().unwrap_or_default();
        let fh = super::focus::handle(&self.id, window, cx);
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = self.on_click.clone()
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(&gpui::ClickEvent::default(), w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        let el = super::said(div().id(self.id), self.info.clone(), &word);
        super::focus::control(el, &fh, window, cx, press)
            // VoiceOver reads the tool's full name when it has one, else its glyph.
            .role(Role::Button)
            .aria_label(self.name.clone().unwrap_or_else(|| self.glyph.clone()))
            .aria_toggled(if self.on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::SPACE_TIGHT))
            .h(px(theme::H_CTL_SM))
            .min_w(px(theme::H_CTL_SM))
            .px(px(theme::SPACE_TIGHT))
            .rounded(px(theme::R2))
            .when(self.on, |d| d.bg(states::layer(Control::Tool, State::On)))
            .text_color(theme::c(if self.on { theme::WHITE } else { theme::FG_2 }))
            .text_size(px(theme::T_XS))
            .when(!self.disabled, |d| d.hover(|s| s.bg(states::layer(Control::Tool, State::Hover))).active(|s| s.bg(states::layer(Control::Tool, State::Pressed))))
            .when_some(still, |d, l| d.when_some(l.layer, |d, c| d.bg(theme::c(c))).when(l.ring, |d| d.shadow(super::focus::ring())))
            .when(self.disabled, |d| d.opacity(states::look(Control::Tool, State::Disabled).opacity))
            .child(div().flex().justify_center().min_w(px(12.)).child(self.glyph))
            .when_some(self.name, |d, n| d.child(n))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}
