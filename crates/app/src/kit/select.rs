//! A pop-up button (the web kit's Select, no native <select>): the picked option's full name and a chevron; a click
//! opens a menu under it, at least as wide as the button, with a check on the picked one: our own Menu in every build (Leo 2026-12-04, option 1 on drop-downs; was the Mac's NSMenu), 11 pt, taking the keyboard: arrows,
//! Return, Esc and typed letters (`Menu` keys). `small()` is the web's
//! `Select small` (18 px, 10 px text, a caption inside before the value: the toolbar's Snap and Nudge); `fit()` sizes
//! the button to its words instead of a fixed width.
use super::{menu::{Menu, MenuItem}, theme};
use super::states::{self, Control, State};
use gpui::{App, Anchor, Bounds, ElementId, Pixels, FocusHandle, SharedString, Window, anchored, deferred, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;

/// Between a drop-down's button and its menu, and the least room kept to the window's edge.
const DROP_GAP: f32 = 4.;
const DROP_MARGIN: f32 = 8.;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<(SharedString, SharedString)>,
    value: SharedString,
    width: f32,
    fit: bool,
    small: bool,
    lcd: bool,
    prefix: Option<SharedString>,
    disabled: bool,
    mixed: bool,
    shown: Option<State>,
    info: Option<SharedString>,
    on_change: Option<Rc<dyn Fn(&SharedString, &mut Window, &mut App)>>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Select { id: id.into(), options: vec![], value: value.into(), width: 160., fit: false, small: false, lcd: false, prefix: None, disabled: false, mixed: false, shown: None, info: None, on_change: None }
    }
    /// What the info bar says while the pointer is over it (else its caption and the chosen option).
    pub fn info(mut self, w: impl Into<SharedString>) -> Self { self.info = Some(w.into()); self }
    pub fn option(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.options.push((value.into(), label.into())); self
    }
    pub fn width(mut self, w: f32) -> Self { self.width = w; self }
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// The picked things differ: it reads as an en dash in the mixed grey, no option checked.
    pub fn mixed(mut self, m: bool) -> Self { self.mixed = m; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page).
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
    /// As wide as its words (the web's Select in a flex row); `width` is then only the menu's least width.
    pub fn fit(mut self) -> Self { self.fit = true; self }
    pub fn small(mut self) -> Self { self.small = true; self }
    /// The toolbar's display style, as the BPM box beside it (Leo 2026-12-04, "this same style as bpm"): 16 pt, fill-2,
    /// the caption quiet, the value regular like the loop fields, both 11 pt.
    pub fn lcd(mut self) -> Self { self.small = true; self.lcd = true; self }
    /// A caption in the button before the value, in the secondary color ("Snap", "Nudge").
    pub fn prefix(mut self, p: impl Into<SharedString>) -> Self { self.prefix = Some(p.into()); self }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f)); self
    }
}

impl RenderOnce for Select {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let is_open = *open.read(cx);
        if self.shown == Some(State::Disabled) { self.disabled = true; }
        if self.shown == Some(State::Mixed) { self.mixed = true; }
        // Open (its menu showing) is the Select's on: lit, as a pressed pop-up button stays on the Mac.
        let lit = is_open || self.shown == Some(State::On);
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed | State::Focus)).map(|s| states::look(Control::Select, s));
        let mixed_word = states::look(Control::Select, State::Mixed).word;
        // While open the menu holds the keys (its own, `Menu` keys); the focus goes back where it was after.
        let was = window.use_keyed_state((self.id.clone(), "was"), cx, |_, _| None::<FocusHandle>);
        // Where the button is, for the Mac's menu under it.
        let area = window.use_keyed_state((self.id.clone(), "area"), cx, |_, _| Rc::new(Cell::new(None::<Bounds<Pixels>>))).read(cx).clone();
        let btn = area.get();
        let button_w = btn.map_or(0., |b| f32::from(b.size.width));
        let label: SharedString = if self.mixed { states::MIXED_WORD.into() } else {
            self.options.iter().find(|(v, _)| *v == self.value).map(|(_, l)| l.clone()).unwrap_or_else(|| self.value.clone())
        };
        let (o1, o2) = (open.clone(), open.clone());
        let (w1, w2) = (was.clone(), was.clone());
        let close = Rc::new(move |w: &mut Window, cx: &mut App| {
            o2.update(cx, |o, cx| { *o = false; cx.notify(); });
            if let Some(f) = w2.update(cx, |p, _| p.take()) { w.focus(&f, cx); }
        });
        let c2 = close.clone();
        let make = {
            let (options, value, cb, mixed) = (self.options.clone(), self.value.clone(), self.on_change.clone(), self.mixed);
            move || -> Vec<MenuItem> {
                options.iter().map(|(v, l)| {
                    let on = *v == value && !mixed;
                    let (v, cb) = (v.clone(), cb.clone());
                    MenuItem::new(l.clone(), move |w, cx| if let Some(f) = &cb { f(&v, w, cx) }).checked(on)
                }).collect()
            }
        };
        let items = if is_open { make() } else { vec![] };
                // Opening it, by a click or by Space or Return while the keyboard is on it.
        let opener: Rc<dyn Fn(&mut Window, &mut App)> = {
            let (o1, w1) = (o1, w1);
            Rc::new(move |w: &mut Window, cx: &mut App| {
                let opening = !*o1.read(cx);
                if opening { let f = w.focused(cx); w1.update(cx, |p, _| *p = f); }
                o1.update(cx, |o, cx| { *o = opening; cx.notify(); });
            })
        };
        let opener2 = opener.clone();
        let word: SharedString = match &self.prefix { Some(p) => format!("{p}: {label}").into(), None => label.clone() };
        if crate::targets::recording() {
            let names: Vec<String> = self.options.iter().map(|(_, l)| match &self.prefix { Some(p) => format!("{p}: {l}"), None => l.to_string() }).collect();
            crate::targets::one_control(&format!("{:?}", self.id), &names);
        }
        let fh_btn = super::focus::handle(&self.id, window, cx);
        let el = super::said(div().id(self.id.clone()), self.info.clone(), &word);
        let el = if self.disabled { el } else { super::focus::control(el, &fh_btn, window, cx, None) };
        el
            // VoiceOver: a pop-up button that says the chosen option and whether its list is open.
            .role(gpui::Role::ComboBox)
            .aria_value(label.clone())
            .aria_expanded(is_open)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .when(!self.fit, |d| d.w(px(self.width)))
            .map(|d| if self.lcd {
                d.h(px(theme::H_CTL_SM)).gap(theme::sp(1.)).pl(theme::sp(2.)).pr(px(theme::SPACE_INLINE)).rounded(px(theme::R2)).text_size(px(theme::T_XS)) // "smaller font maybe" (Leo 2026-12-04)
            } else if self.small {
                // web: h-ctl-xs rounded-1 gap-1 pl-1 pr-0.5 text-micro
                d.h(px(theme::H_CTL_XS)).gap(px(theme::SPACE_TIGHT)).pl(px(4.)).pr(px(2.)).rounded(px(theme::R2)).text_size(px(theme::T_MICRO)) // R2 like every control beside it (Leo 2026-12-04, "corners here feels weird")
            } else {
                // web: h-ctl rounded-2 gap-1.5 pl-2 pr-1, the value Medium
                d.h(px(theme::H_CTL)).gap(px(theme::SPACE_TIGHT)).pl(px(6.)).pr(px(2.)).rounded(px(theme::R2)).text_size(px(theme::T_XS))
            })
            .bg(theme::c(if self.lcd { theme::FILL_2 } else { theme::FILL_3 }))
            .text_color(theme::c(theme::FG))
            .whitespace_nowrap()
            .when(lit, |d| d.bg(states::layer(Control::Select, State::On)))
            .group("kit-select")
            // Hover and pressed: a veil over its grey (as Push's), so the grey under it shows through.
            .child(div().id("veil").absolute().inset_0().map(|d| if self.small { d.rounded(px(theme::R1)) } else { d.rounded(px(theme::R2)) })
                .when_some(still.and_then(|l| l.layer), |d, c| d.bg(theme::c(c)))
                .when(!self.disabled && !lit, |d| d.group_hover("kit-select", |s| s.bg(states::layer(Control::Select, State::Hover)))
                    .group_active("kit-select", |s| s.bg(states::layer(Control::Select, State::Pressed)))))
            .when(still.is_some_and(|l| l.ring), |d| d.shadow(super::focus::ring()))
            .when(self.disabled, |d| d.opacity(states::look(Control::Select, State::Disabled).opacity))
            .when_some(self.prefix.clone(), |d, p| d.child(div().flex_none().text_color(theme::c(theme::FG_2)).when(self.lcd, |d| d.text_size(px(theme::T_XS))).child(p)))
            .child(div().flex_1().when(!self.small && !self.lcd, |d| d.font_weight(gpui::FontWeight::NORMAL))
                .when_some(mixed_word.filter(|_| self.mixed), |d, c| d.text_color(theme::c(c))).child(label))
            .child(super::icon::glyph(super::icon::Icon::UpDown, crate::kit::theme::ICON).size(px(if self.small { 12. } else { 16. })).text_color(theme::c(theme::FG_2)))
            .child(gpui::canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .when(!self.disabled, |d| d.on_action(move |_: &super::focus::Press, w, cx| opener(w, cx)))
            .when(!self.disabled, |d| d.on_click(move |_, w, cx| opener2(w, cx)))
            .when(is_open, |d| {
                // Under the button, never over it (Leo 2026-12-07, Snap's menu covered its button): it keeps to the
                // room below and scrolls past it; only when below is short and above has more does it open above.
                let rows = (self.options.len() as f32) * super::seg::SEG_ITEM + 2. * theme::SPACE_TIGHT + 2.;
                let menu = Menu::new("select-menu", items)
                    .min_w(self.width.max(button_w))
                    .text_size(theme::T_XS)
                    .on_close(move |w, cx| c2(w, cx));
                let placed = match btn {
                    Some(b) => {
                        let vh = f32::from(window.viewport_size().height);
                        let (top, bottom) = (f32::from(b.origin.y), f32::from(b.origin.y + b.size.height));
                        let below = vh - bottom - DROP_GAP - DROP_MARGIN;
                        let above = top - DROP_GAP - DROP_MARGIN;
                        let up = rows > below && above > below;
                        let (anchor, y, room) = if up { (Anchor::BottomLeft, top - DROP_GAP, above) } else { (Anchor::TopLeft, bottom + DROP_GAP, below) };
                        anchored().anchor(anchor).position(gpui::point(b.origin.x, px(y))).snap_to_window_with_margin(px(DROP_MARGIN))
                            // occlude: a click on the menu never reaches what lies under it (the side panel's tabs).
                            .child(div().occlude().child(menu.max_h(room.max(super::seg::SEG_ITEM * 3.))))
                    }
                    // Not measured yet (the first frame): just under where the button lays out.
                    None => anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(DROP_MARGIN))
                        .child(div().mt(px(if self.small { theme::H_CTL_XS } else { theme::H_CTL } + DROP_GAP)).occlude().child(menu)),
                };
                d.child(deferred(placed).priority(1))
            })
    }
}
