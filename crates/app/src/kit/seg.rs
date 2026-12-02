//! A segmented control (web kit's Seg): h-ctl outside, 24 px items inside its 2 px padding, the chosen one in `sel`
//! grey with the seg shadow, text Base (Small: 18 px items, Sm text). Also the panels' tab bars (Chat · Notes, Versions
//! · Undo). `fill()` spreads the items over the column, as the Export sheet's rows.
use super::theme;
use gpui::{App, ElementId, SharedString, Window, div, prelude::*, px};
use gpui::{Role, Toggled};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Seg {
    id: ElementId,
    items: Vec<(SharedString, SharedString, bool, Option<SharedString>)>, // (value, label, off, words)
    value: SharedString,
    small: bool,
    fill: bool,
    info: Option<SharedString>,
    on_change: Option<Rc<dyn Fn(&SharedString, &mut Window, &mut App)>>,
}

impl Seg {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Seg { id: id.into(), items: vec![], value: value.into(), small: false, fill: false, info: None, on_change: None }
    }
    /// What the info bar says while the pointer is over any of its items (else each item's label).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn item(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.items.push((value.into(), label.into(), false, None)); self
    }
    /// An item with its own words for the info bar (the web's per-button data-info).
    pub fn item_said(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>, words: impl Into<SharedString>) -> Self {
        self.items.push((value.into(), label.into(), false, Some(words.into()))); self
    }
    /// An item that can't be picked now: grey, as the web's disabled segment (Export's Loop with no loop).
    pub fn item_off(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>, off: bool) -> Self {
        self.items.push((value.into(), label.into(), off, None)); self
    }
    pub fn small(mut self) -> Self { self.small = true; self }
    /// As wide as its column, the items sharing it equally (the web's Seg with `flex-1` items, as in Export).
    pub fn fill(mut self) -> Self { self.fill = true; self }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f)); self
    }
}

/// An item sits 2 px inside the control: 24 px in a 28 px Seg.
pub const SEG_ITEM: f32 = theme::H_CTL - 4.0;

impl RenderOnce for Seg {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let item_h = if self.small { theme::H_CTL_XS } else { SEG_ITEM };
        div()
            .id(self.id)
            .role(Role::RadioGroup) // one of N: VoiceOver reads each item as a radio button, the chosen one on
            .flex()
            .when(self.fill, |d| d.w_full())
            .when(!self.fill, |d| d.flex_none())
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FILL_2))
            .children(self.items.into_iter().enumerate().map(|(i, (v, label, off, words))| {
                let on = v == self.value;
                let cb = self.on_change.clone().filter(|_| !off);
                super::said(div().id(i), words.or_else(|| self.info.clone()), &label)
                    .role(Role::RadioButton)
                    .aria_label(label.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(item_h))
                    .when(self.fill, |d| d.flex_1())
                    .px(px(if self.small { 8. } else { 12. })) // segItemSm px-2, segItem px-3
                    .rounded(px(theme::R1))
                    .text_size(px(if self.small { theme::T_SM } else { theme::T_BASE }))
                    .text_color(theme::c(if off { theme::FG_3 } else if on { theme::FG } else { theme::FG_2 }))
                    .when(on, |d| d.bg(theme::c(theme::FILL_4)))
                    .when(!on && !off, |d| d.hover(|s| s.bg(theme::ca(theme::WHITE, 0.05))))
                    .child(label)
                    .when_some(cb, |d, f| d.on_click(move |_, w, cx| f(&v, w, cx)))
            }))
    }
}
