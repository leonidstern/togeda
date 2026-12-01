//! A pop-up button (the web kit's Select, no native <select>): the picked option's full name and a chevron; a click
//! opens our Menu under it, at least as wide as the button, with a check on the picked one.
use super::{menu::{Menu, MenuItem}, theme};
use gpui::{App, Anchor, ElementId, FocusHandle, KeyDownEvent, SharedString, Window, anchored, deferred, div, prelude::*, px};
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
        // While open the menu holds the keys (Esc closes it); the focus goes back where it was after.
        let focus = window.use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle());
        let was = window.use_keyed_state((self.id.clone(), "was"), cx, |_, _| None::<FocusHandle>);
        let fh = focus.read(cx).clone();
        if is_open && !fh.is_focused(window) { window.focus(&fh, cx); }
        let label = self.options.iter().find(|(v, _)| *v == self.value).map(|(_, l)| l.clone()).unwrap_or_else(|| self.value.clone());
        let (o1, o2) = (open.clone(), open.clone());
        let (w1, w2) = (was.clone(), was.clone());
        let close = Rc::new(move |w: &mut Window, cx: &mut App| {
            o2.update(cx, |o, cx| { *o = false; cx.notify(); });
            if let Some(f) = w2.update(cx, |p, _| p.take()) { w.focus(&f, cx); }
        });
        let (c1, c2) = (close.clone(), close.clone());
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
            // VoiceOver: a pop-up button that says the chosen option and whether its list is open.
            .role(gpui::Role::ComboBox)
            .aria_value(label.clone())
            .aria_expanded(is_open)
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
            .when(!self.disabled, |d| d.on_click(move |_, w, cx| {
                let opening = !*o1.read(cx);
                if opening { let f = w.focused(cx); w1.update(cx, |p, _| *p = f); }
                o1.update(cx, |o, cx| { *o = opening; cx.notify(); });
            }))
            .when(is_open, |d| {
                d.child(deferred(
                    anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(
                        // occlude: a click on the menu never reaches what lies under it (the side panel's tabs).
                        div().mt(px(theme::H_CTL + 2.)).occlude().track_focus(&fh)
                            .on_key_down(move |ev: &KeyDownEvent, w, cx| if ev.keystroke.key == "escape" { c1(w, cx); cx.stop_propagation(); })
                            .child(
                                Menu::new("select-menu", items)
                                    .min_w(self.width)
                                    .on_close(move |w, cx| c2(w, cx)),
                            ),
                    ),
                ).priority(1))
            })
    }
}
