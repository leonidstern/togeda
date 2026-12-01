//! A pop-up button (the web kit's Select, no native <select>): the picked option's full name and a chevron; a click
//! opens our Menu under it, at least as wide as the button, with a check on the picked one.
use super::{menu::{Menu, MenuItem}, theme};
use gpui::{App, Anchor, ElementId, SharedString, Window, anchored, deferred, div, prelude::*, px};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<(SharedString, SharedString)>,
    value: SharedString,
    width: f32,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(&SharedString, &mut Window, &mut App)>>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Select { id: id.into(), options: vec![], value: value.into(), width: 160., disabled: false, on_change: None }
    }
    pub fn option(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.options.push((value.into(), label.into())); self
    }
    pub fn width(mut self, w: f32) -> Self { self.width = w; self }
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f)); self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let is_open = *open.read(cx);
        let label = self.options.iter().find(|(v, _)| *v == self.value).map(|(_, l)| l.clone()).unwrap_or_else(|| self.value.clone());
        let (o1, o2) = (open.clone(), open.clone());
        let items: Vec<MenuItem> = self
            .options
            .iter()
            .map(|(v, l)| {
                let on = *v == self.value;
                let (v, cb) = (v.clone(), self.on_change.clone());
                MenuItem::new(l.clone(), move |w, cx| if let Some(f) = &cb { f(&v, w, cx) }).checked(on)
            })
            .collect();
        div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(self.width))
            .h(px(theme::H_CTL))
            .px(px(8.))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FILL_3))
            .text_size(px(theme::T_BASE))
            .text_color(theme::c(theme::FG))
            .when(self.disabled, |d| d.opacity(0.4))
            .child(div().flex_1().child(label))
            .child(div().text_color(theme::c(theme::FG_2)).child("⌄"))
            .when(!self.disabled, |d| d.on_click(move |_, _, cx| o1.update(cx, |o, cx| { *o = !*o; cx.notify(); })))
            .when(is_open, |d| {
                d.child(deferred(
                    anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(
                        div().mt(px(theme::H_CTL + 2.)).child(
                            Menu::new("select-menu", items)
                                .min_w(self.width)
                                .on_close(move |_, cx| o2.update(cx, |o, cx| { *o = false; cx.notify(); })),
                        ),
                    ),
                ).priority(1))
            })
    }
}
