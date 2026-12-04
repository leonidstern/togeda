//! Checkbox: a 14 px box (1 px corners, accent when ticked) and its full label; the whole row is the target.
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
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Checkbox { id: id.into(), label: label.into(), on, info: None, name: None, on_toggle: None }
    }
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        let fh = super::focus::handle(&self.id, window, cx);
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = self.on_toggle.clone()
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(!on, w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        super::focus::control(super::said(div().id(self.id), self.info.clone(), &self.label), &fh, window, cx, press)
            .role(Role::CheckBox)
            .aria_label(self.name.clone().unwrap_or_else(|| self.label.clone()))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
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
                    .size(px(14.))
                    .rounded(px(theme::R1))
                    .border_1()
                    .border_color(if on { theme::c(theme::ACCENT) } else { crate::kit::line::outline() })
                    .bg(theme::c(if on { theme::ACCENT } else { theme::PAGE }))
                    .text_size(px(theme::T_MICRO))
                    .text_color(theme::c(theme::ON_ACCENT))
                    .when(on, |d| d.child("✓")),
            )
            // A long label wraps between words instead of pushing what sits beside the box out of its row.
            .child(div().flex_1().min_w_0().child(self.label))
            .when_some(self.on_toggle, |d, f| d.on_click(move |_, w, cx| f(!on, w, cx)))
    }
}
