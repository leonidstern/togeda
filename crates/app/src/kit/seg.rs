//! A segmented control (web kit's Seg): h-ctl outside, 24 px items inside its 2 px padding, the chosen one in `sel`
//! grey with the seg shadow, text Base (Small: 18 px items, Sm text). Also the panels' tab bars (Chat · Notes, Versions
//! · Undo). `fill()` spreads the items over the column, as the Export sheet's rows.
use super::states::{self, Control, State};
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
    disabled: bool,
    mixed: bool,
    tabs: bool,
    shown: Option<State>,
}

impl Seg {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Seg { id: id.into(), items: vec![], value: value.into(), small: false, fill: false, info: None, on_change: None,
            disabled: false, mixed: false, tabs: false, shown: None }
    }
    /// None of it can be picked now: dimmed.
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// The picked things differ: no item is chosen and the items read in the mixed grey.
    pub fn mixed(mut self, m: bool) -> Self { self.mixed = m; self }
    /// A panel's tab bar (Chat · Notes): the same look, the contract's Tab (no mixed).
    pub fn tabs(mut self) -> Self { self.tabs = true; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page): hover and pressed on the first item
    /// that isn't chosen, focus as the ring.
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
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

/// The item an arrow key picks from `at` (a step of -1 or 1), skipping items that can't be picked; None at an end.
pub fn step(off: &[bool], at: usize, by: i32) -> Option<usize> {
    let mut i = at as i32 + by;
    while i >= 0 && (i as usize) < off.len() {
        if !off[i as usize] { return Some(i as usize); }
        i += by;
    }
    None
}

impl RenderOnce for Seg {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let me = if self.tabs { Control::Tab } else { Control::Seg };
        if self.shown == Some(State::Disabled) { self.disabled = true; }
        if self.shown == Some(State::Mixed) && me.has_mixed() { self.mixed = true; }
        if self.disabled { self.on_change = None; }
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed)).map(|s| states::look(me, s));
        let ring = self.shown == Some(State::Focus);
        let first_off = self.items.iter().position(|it| it.0 != self.value && !it.2);
        let mixed_word = states::look(me, State::Mixed).word;
        let item_h = if self.small { theme::H_CTL_XS } else { SEG_ITEM };
        // One Tab stop for the whole control; ← and → pick the neighbor, Home and End the ends (UI SDK roving focus,
        // the Mac's segmented control).
        let fh = super::focus::handle(&self.id, window, cx);
        let values: Vec<SharedString> = self.items.iter().map(|it| it.0.clone()).collect();
        let off: Vec<bool> = self.items.iter().map(|it| it.2).collect();
        let at = values.iter().position(|v| *v == self.value).unwrap_or(0);
        let keys_cb = self.on_change.clone();
        let n = values.len();
        let el = div().id(self.id);
        super::focus::control(el, &fh, window, cx, None)
            .on_key_down(move |ev: &gpui::KeyDownEvent, w, cx| {
                let m = ev.keystroke.modifiers;
                if m.platform || m.control || m.alt { return; }
                let to = match ev.keystroke.key.as_str() {
                    "left" | "up" => step(&off, at, -1),
                    "right" | "down" => step(&off, at, 1),
                    "home" => (0..off.len()).find(|&i| !off[i]),
                    "end" => (0..off.len()).rev().find(|&i| !off[i]),
                    _ => return,
                };
                cx.stop_propagation();
                if let (Some(i), Some(f)) = (to, &keys_cb) { if i != at { f(&values[i], w, cx); } }
            })
            .role(Role::RadioGroup) // one of N: VoiceOver reads each item as a radio button, the chosen one on
            .flex()
            .when(self.fill, |d| d.w_full())
            .when(!self.fill, |d| d.flex_none())
            .p(px(theme::SPACE_INLINE))
            .gap(px(theme::SPACE_INLINE))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FILL_2))
            .when(ring, |d| d.shadow(super::focus::ring()))
            .when(self.disabled, |d| d.opacity(states::look(me, State::Disabled).opacity))
            .children(self.items.into_iter().enumerate().map(|(i, (v, label, off, words))| {
                let on = v == self.value && !self.mixed;
                let forced = still.filter(|_| Some(i) == first_off).and_then(|l| l.layer);
                let cb = self.on_change.clone().filter(|_| !off);
                super::said(div().id(i), words.or_else(|| self.info.clone()), &label)
                    .role(Role::RadioButton)
                    .aria_label(label.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .aria_position_in_set(i + 1).aria_size_of_set(n)
                    .when(off, |d| d.aria_description("dimmed"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(item_h))
                    // Filled: equal shares of the column (the share is the room, so little padding), never wider
                    // than it; else hugging the label (segItemSm px-2, segItem px-3).
                    .when(self.fill, |d| d.flex_1().flex_basis(px(0.)).px(px(theme::SPACE_TIGHT)).whitespace_nowrap())
                    .when(!self.fill, |d| d.px(px(if self.small { 6. } else { 8. })))
                    .rounded(px(theme::R1))
                    .text_size(px(if self.small { theme::T_MICRO } else { theme::T_XS }))
                    .text_color(theme::c(if off { theme::FG_3 } else if on { theme::FG } else if self.mixed { mixed_word.unwrap_or(theme::FG_2) } else { theme::FG_2 }))
                    .when(on, |d| d.bg(states::layer(me, State::On)))
                    .when(!on && !off && !self.disabled, |d| d.hover(|s| s.bg(states::layer(me, State::Hover))).active(|s| s.bg(states::layer(me, State::Pressed))))
                    .when_some(forced, |d, c| d.bg(theme::c(c)))
                    .child(label)
                    .when_some(cb, |d, f| d.on_click(move |_, w, cx| f(&v, w, cx)))
            }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn arrows_skip_items_that_cant_be_picked() {
        let off = [false, true, false];
        assert_eq!(super::step(&off, 0, 1), Some(2));
        assert_eq!(super::step(&off, 2, -1), Some(0));
        assert_eq!(super::step(&off, 2, 1), None);
    }
}
