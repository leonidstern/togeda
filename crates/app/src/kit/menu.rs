//! Our own menus (no native or browser menu): a pop-up list at least as wide as its button, same font size, rows
//! 24 px, check marks for picks, a key shown in grey, dividers. The owner keeps `open` and draws `Menu` inside a
//! `deferred(anchored())` next to the button; a click outside closes it. A submenu (`MenuItem::sub`) opens to the
//! right of its row when the pointer is over it, as the Mac's do.
use super::theme;
use gpui::{App, Bounds, ElementId, Pixels, SharedString, Window, canvas, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;

pub enum MenuItem {
    Item { label: SharedString, key: Option<SharedString>, checked: bool, disabled: bool, act: Rc<dyn Fn(&mut Window, &mut App)> },
    Divider,
    Heading(SharedString),
    Sub { label: SharedString, items: Vec<MenuItem> },
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuItem::Item { label: label.into(), key: None, checked: false, disabled: false, act: Rc::new(act) }
    }
    /// A row that opens `items` beside it.
    pub fn sub(label: impl Into<SharedString>, items: Vec<MenuItem>) -> Self { MenuItem::Sub { label: label.into(), items } }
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
    /// A submenu: its parent closes it on a click outside both.
    nested: bool,
}

/// The open submenu (by row) and where it was drawn, so a click in it isn't a click outside its parent.
struct SubState { open: Option<usize>, area: Rc<Cell<Option<Bounds<Pixels>>>> }

impl Menu {
    pub fn new(id: impl Into<ElementId>, items: Vec<MenuItem>) -> Self {
        Menu { id: id.into(), items, min_w: 160., on_close: None, nested: false }
    }
    /// At least as wide as the button that opened it.
    pub fn min_w(mut self, w: f32) -> Self { self.min_w = w; self }
    /// Called after an item runs and on a click outside.
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self { self.on_close = Some(Rc::new(f)); self }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let close = self.on_close.clone();
        // Which submenu is open: the one whose row the pointer last went over.
        let open = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "open".into()), cx, |_, _| SubState { open: None, area: Rc::new(Cell::new(None)) });
        let (shown, area) = { let s = open.read(cx); (s.open, s.area.clone()) };
        if shown.is_none() { area.set(None); }
        let id = self.id.clone();
        let min_w = self.min_w;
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
            .when_some(close.clone().filter(|_| !self.nested), |d, f| {
                let area = area.clone();
                d.on_mouse_down_out(move |ev, w, cx| if !area.get().is_some_and(|b| b.contains(&ev.position)) { f(w, cx) })
            })
            .children(self.items.into_iter().enumerate().map(move |(i, it)| match it {
                MenuItem::Divider => div().my(px(4.)).h(px(1.)).bg(theme::c(theme::FILL_2)).into_any_element(),
                MenuItem::Heading(t) => div()
                    .px(px(8.)).pt(px(4.)).pb(px(2.))
                    .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3))
                    .child(t).into_any_element(),
                MenuItem::Sub { label, items } => {
                    let o = open.clone();
                    let mut sub = Menu::new(ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("sub-{i}").into()), items).min_w(min_w);
                    sub.on_close = close.clone();
                    sub.nested = true;
                    let area = area.clone();
                    div()
                        .id(i)
                        .role(gpui::Role::MenuItem)
                        .aria_label(label.clone())
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(super::seg::SEG_ITEM))
                        .px(px(8.))
                        .rounded(px(theme::R1))
                        .when(shown == Some(i), |d| d.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::WHITE)))
                        .on_hover(move |over, _, cx| if *over { o.update(cx, |s, cx| { if s.open != Some(i) { s.open = Some(i); cx.notify(); } }) })
                        .child(div().w(px(12.)))
                        .child(div().flex_1().child(label))
                        .child(div().child("›"))
                        .when(shown == Some(i), |d| d.child(
                            div().absolute().left_full().top(px(-4.)).pl(px(2.))
                                .child(canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
                                .child(sub),
                        ))
                        .into_any_element()
                }
                MenuItem::Item { label, key, checked, disabled, act } => {
                    let close = close.clone();
                    let o = open.clone();
                    div()
                        .id(i)
                        .on_hover(move |over, _, cx| if *over { o.update(cx, |s, cx| { if s.open.is_some() { s.open = None; cx.notify(); } }) })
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
