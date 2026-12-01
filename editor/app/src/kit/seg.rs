//! A segmented control (web kit's Seg): h-ctl outside, 24 px items inside its 2 px padding, the chosen one in `sel`
//! grey. Also the panels' tab bars (Chat · Notes, Versions · Undo).
use super::theme;
use gpui::{App, ElementId, SharedString, Window, div, prelude::*, px};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Seg {
    id: ElementId,
    items: Vec<(SharedString, SharedString)>, // (value, label)
    value: SharedString,
    small: bool,
    on_change: Option<Rc<dyn Fn(&SharedString, &mut Window, &mut App)>>,
}

impl Seg {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Seg { id: id.into(), items: vec![], value: value.into(), small: false, on_change: None }
    }
    pub fn item(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.items.push((value.into(), label.into())); self
    }
    pub fn small(mut self) -> Self { self.small = true; self }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f)); self
    }
}

impl RenderOnce for Seg {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let item_h = if self.small { theme::H_CTL_XS } else { theme::H_SEG };
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::SEG))
            .children(self.items.into_iter().enumerate().map(|(i, (v, label))| {
                let on = v == self.value;
                let cb = self.on_change.clone();
                div()
                    .id(i)
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(item_h))
                    .px(px(10.))
                    .rounded(px(theme::R1))
                    .text_size(px(if self.small { theme::T_XS } else { theme::T_SM }))
                    .text_color(theme::c(if on { theme::WHITE } else { theme::TEXT2 }))
                    .when(on, |d| d.bg(theme::c(theme::SEL)))
                    .when(!on, |d| d.hover(|s| s.bg(theme::ca(theme::WHITE, 0.05))))
                    .child(label)
                    .when_some(cb, |d, f| d.on_click(move |_, w, cx| f(&v, w, cx)))
            }))
    }
}
