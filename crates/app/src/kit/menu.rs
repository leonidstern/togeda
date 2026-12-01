//! Our own menus (no native or browser menu): a pop-up list at least as wide as its button, same font size, rows
//! 24 px, check marks for picks, a key shown in grey, dividers. The owner keeps `open` and draws `Menu` inside a
//! `deferred(anchored())` next to the button; a click outside closes it.
use super::theme;
use gpui::{App, ElementId, SharedString, Window, div, prelude::*, px};
use std::rc::Rc;

pub enum MenuItem {
    Item { label: SharedString, key: Option<SharedString>, checked: bool, disabled: bool, act: Rc<dyn Fn(&mut Window, &mut App)> },
    Divider,
    Heading(SharedString),
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuItem::Item { label: label.into(), key: None, checked: false, disabled: false, act: Rc::new(act) }
    }
    pub fn key(mut self, k: impl Into<SharedString>) -> Self {
        if let MenuItem::Item { key, .. } = &mut self { *key = Some(k.into()) }
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        if let MenuItem::Item { checked, .. } = &mut self { *checked = on }
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if let MenuItem::Item { disabled, .. } = &mut self { *disabled = d }
        self
    }
}

#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    items: Vec<MenuItem>,
    min_w: f32,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, items: Vec<MenuItem>) -> Self {
        Menu { id: id.into(), items, min_w: 160., on_close: None }
    }
    /// At least as wide as the button that opened it.
    pub fn min_w(mut self, w: f32) -> Self { self.min_w = w; self }
    /// Called after an item runs and on a click outside.
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_close = Some(Rc::new(f)); self }
}

impl RenderOnce for Menu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let close = self.on_close.clone();
        div()
            .id(self.id)
            .role(gpui::Role::Menu)
            .flex()
            .flex_col()
            .min_w(px(self.min_w))
            .p(px(4.))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(theme::ca(theme::WHITE, 0.1))
            .shadow(theme::shadow_pop())
            .text_size(px(theme::T_BASE))
            .text_color(theme::c(theme::FG))
            .when_some(close.clone(), |d, f| d.on_mouse_down_out(move |_, w, cx| f(w, cx)))
            .children(self.items.into_iter().enumerate().map(move |(i, it)| match it {
                MenuItem::Divider => div().my(px(4.)).h(px(1.)).bg(theme::c(theme::FILL_2)).into_any_element(),
                MenuItem::Heading(t) => div()
                    .px(px(8.)).pt(px(4.)).pb(px(2.))
                    .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3))
                    .child(t).into_any_element(),
                MenuItem::Item { label, key, checked, disabled, act } => {
                    let close = close.clone();
                    div()
                        .id(i)
                        .role(if checked { gpui::Role::MenuItemCheckBox } else { gpui::Role::MenuItem })
                        .aria_label(label.clone())
                        .when(checked, |d| d.aria_toggled(gpui::Toggled::True))
                        .when_some(key.clone(), |d, k| d.aria_keyshortcuts(k))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(super::seg::SEG_ITEM))
                        .px(px(8.))
                        .rounded(px(theme::R1))
                        .when(disabled, |d| d.opacity(0.4))
                        .when(!disabled, |d| {
                            d.hover(|s| s.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::WHITE)))
                                .on_click(move |_, w, cx| {
                                    act(w, cx);
                                    if let Some(f) = &close { f(w, cx) }
                                })
                        })
                        .child(div().w(px(12.)).child(if checked { "✓" } else { "" }))
                        .child(div().flex_1().child(label))
                        .when_some(key, |d, k| d.child(div().text_color(theme::c(theme::FG_3)).child(k)))
                        .into_any_element()
                }
            }))
    }
}
