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
    on_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Checkbox { id: id.into(), label: label.into(), on, on_toggle: None }
    }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        let id = self.id.to_string();
        self.on_toggle = Some(Rc::new(move |on, w, cx| { editor_core::trace::log("press", format!("{id} {}", if on { "on" } else { "off" })); f(on, w, cx) })); self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on = self.on;
        div()
            .id(self.id)
            .role(Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(theme::H_CTL_SM))
            .text_size(px(theme::T_BASE))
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
                    .border_color(theme::c(if on { theme::ACCENT } else { theme::FILL_4 }))
                    .bg(theme::c(if on { theme::ACCENT } else { theme::PAGE }))
                    .text_size(px(theme::T_MICRO))
                    .text_color(theme::c(theme::WHITE))
                    .when(on, |d| d.child("✓")),
            )
            .child(self.label)
            .when_some(self.on_toggle, |d, f| d.on_click(move |_, w, cx| f(!on, w, cx)))
    }
}
