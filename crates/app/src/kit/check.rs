//! Checkbox: a 14 px box (1 px corners, accent when ticked) and its full label; the whole row is the target.
use super::states::{self, Control, State};
use super::theme;
use gpui::{App, ElementId, SharedString, Window, div, prelude::*, px};
use gpui::{Role, Toggled};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: SharedString,
    on: bool,
    info: Option<SharedString>,
    name: Option<SharedString>,
    on_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    disabled: bool,
    mixed: bool,
    round: bool,
    shown: Option<State>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Checkbox { id: id.into(), label: label.into(), on, info: None, name: None, on_toggle: None, disabled: false, mixed: false, round: false, shown: None }
    }
    /// Can't be changed now: dimmed, a press does nothing.
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// On for some of the picked things and off for others: the accent box with a dash; a press turns all on.
    pub fn mixed(mut self, m: bool) -> Self { self.mixed = m; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page).
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
    /// What the info bar says while the pointer is over it (else its label).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    /// What VoiceOver calls a box shown without a label (a row's tickbox, the row names it).
    pub fn name(mut self, n: impl Into<SharedString>) -> Self { self.name = Some(n.into()); self }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        let id = self.id.to_string();
        self.on_toggle = Some(Rc::new(move |on, w, cx| { editor_core::trace::press(&format!("{id} {}", if on { "on" } else { "off" })); f(on, w, cx) })); self
    }
}

impl RenderOnce for Checkbox {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let me = if self.round { Control::Radio } else { Control::Checkbox };
        match self.shown {
            Some(State::Disabled) => self.disabled = true,
            Some(State::On) => self.on = true,
            Some(State::Mixed) => self.mixed = true,
            _ => {}
        }
        if self.disabled { self.on_toggle = None; }
        // Mixed turns all on with a press (the Mac's mixed checkbox).
        let on = self.on && !self.mixed;
        let lit = if self.mixed { states::look(me, State::Mixed) } else if on { states::look(me, State::On) } else { states::Look::REST };
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed | State::Focus)).map(|s| states::look(me, s));
        let fh = super::focus::handle(&self.id, window, cx);
        let size = 14.;
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = self.on_toggle.clone()
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(!on, w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        super::focus::control(super::said(div().id(self.id), self.info.clone(), &self.label), &fh, window, cx, press)
            .role(if self.round { Role::RadioButton } else { Role::CheckBox })
            .aria_label(self.name.clone().unwrap_or_else(|| self.label.clone()))
            .aria_toggled(if self.mixed { Toggled::Mixed } else if on { Toggled::True } else { Toggled::False })
            .group("kit-check")
            .when(self.disabled, |d| d.opacity(states::look(me, State::Disabled).opacity))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_GAP))
            .min_h(px(theme::H_CTL_SM))
            .text_size(px(theme::T_XS))
            .text_color(theme::c(theme::FG))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .relative()
                    .size(px(size))
                    .map(|d| if self.round { d.rounded(theme::round(size)) } else { d.rounded(px(theme::R1)) })
                    .border_1()
                    .border_color(lit.mark.map(theme::c).unwrap_or_else(crate::kit::line::outline))
                    .bg(theme::c(lit.mark.unwrap_or(theme::PAGE)))
                    .text_size(px(theme::T_MICRO))
                    .text_color(theme::c(lit.word.unwrap_or(theme::ON_ACCENT)))
                    .when(still.is_some_and(|l| l.ring), |d| d.shadow(super::focus::ring()))
                    // Hover and pressed: a veil on the box (the row is the target, the box shows it).
                    .child(div().id("veil").absolute().inset_0().map(|d| if self.round { d.rounded(theme::round(size)) } else { d.rounded(px(theme::R1)) })
                        .when_some(still.and_then(|l| l.layer), |d, c| d.bg(theme::c(c)))
                        .when(!self.disabled, |d| d.group_hover("kit-check", |s| s.bg(states::layer(me, State::Hover)))
                            .group_active("kit-check", |s| s.bg(states::layer(me, State::Pressed)))))
                    .when(self.mixed, |d| d.child(states::MIXED_WORD))
                    .when(on && !self.round, |d| d.child("✓"))
                    .when(on && self.round, |d| d.child(div().size(px(6.)).rounded(theme::round(6.)).bg(theme::c(lit.word.unwrap_or(theme::ON_ACCENT))))),
            )
            // A long label wraps between words instead of pushing what sits beside the box out of its row.
            .child(div().flex_1().min_w_0().child(self.label))
            .when_some(self.on_toggle, |d, f| d.on_click(move |_, w, cx| f(!on, w, cx)))
    }
}

/// A radio button: one of a few choices shown all at once (a round box with a dot when picked); the Checkbox's
/// states, round. `on_pick` runs when it's pressed while not picked.
pub struct Radio;
impl Radio {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, picked: bool) -> Checkbox {
        let mut c = Checkbox::new(id, label, picked);
        c.round = true;
        c
    }
}
impl Checkbox {
    /// A radio button's press: picks it (never un-picks).
    pub fn on_pick(self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_toggle(move |_, w, cx| f(w, cx)) }
}
