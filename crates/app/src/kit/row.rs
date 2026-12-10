//! List rows for the panels' lists (browser sections, Projects, versions, plug-ins): ListRow is one item, 28 px, or
//! 40 px with a second line; GroupRow is a header with a disclosure chevron and a count. Long names wrap to a
//! second line (no "…" with a tooltip: Leo's no-hover rule). `pill()` is the browser's look (R5, Leo 2026-12-03, "r5" on
//! the lab's browser row options): each row its own fill-2 block (selected fill-3, the pointer a subtle lift), a thin
//! bar in its color down the left edge (blue when selected), the list spacing them a step apart. `compact()` is the
//! browser's since Leo 2026-12-03 ("do 2, but list should be much smaller"): Live's dense lines, 18 px (28 with a
//! second line), 12 px words, no fill at rest, fill-3 when selected, the color bar kept; rows touch.
use super::{OnClick, theme};
use super::states::{self, Control, State};
use gpui::{AnyElement, App, ElementId, FontWeight, SharedString, Window, div, prelude::*, px};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    title: SharedString,
    sub: Option<SharedString>,
    right: Option<SharedString>,
    color: Option<u32>,
    glyph: Option<SharedString>,
    indent: u8,
    selected: bool,
    dim: bool,
    leading: Vec<AnyElement>,
    trailing: Vec<AnyElement>,
    on_click: Option<OnClick>,
    on_double: Option<OnClick>,
    pos: Option<(usize, usize)>,
    pill: bool,
    compact: bool,
    tall: bool,
    disabled: bool,
    shown: Option<State>,
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        ListRow { id: id.into(), title: title.into(), sub: None, right: None, color: None, glyph: None, indent: 0,
            selected: false, dim: false, leading: vec![], trailing: vec![], on_click: None, on_double: None, pos: None,
            pill: false, compact: false, tall: false, disabled: false, shown: None }
    }
    /// Its place in the list, `i` from 0 of `n` (VoiceOver says "3 of 12", UI SDK's aria-posinset).
    pub fn pos(mut self, i: usize, n: usize) -> Self { self.pos = Some((i, n)); self }
    /// The browser's separated pill look (R5): fill-2 block, color bar on the left, selected fill-3 and a blue bar.
    pub fn pill(mut self) -> Self { self.pill = true; self }
    /// The browser's dense lines (Live's browser): 18 px, 12 px words, a fill only when selected.
    pub fn compact(mut self) -> Self { self.compact = true; self }
    /// Keep a two-line row's height with one line (a list that draws every row at one height).
    pub fn tall(mut self, t: bool) -> Self { self.tall = t; self }
    pub fn sub(mut self, s: impl Into<SharedString>) -> Self { self.sub = Some(s.into()); self }
    /// Short text on the right: a length, a time, a count.
    pub fn right(mut self, s: impl Into<SharedString>) -> Self { self.right = Some(s.into()); self }
    /// A color square on the left (a track's or a person's color).
    pub fn color(mut self, c: u32) -> Self { self.color = Some(c); self }
    pub fn glyph(mut self, g: impl Into<SharedString>) -> Self { self.glyph = Some(g.into()); self }
    pub fn indent(mut self, n: u8) -> Self { self.indent = n; self }
    pub fn selected(mut self, s: bool) -> Self { self.selected = s; self }
    pub fn dim(mut self, d: bool) -> Self { self.dim = d; self }
    /// Can't be picked now: dimmed further, a press does nothing (the state contract's disabled).
    pub fn disabled(mut self, d: bool) -> Self { self.disabled = d; self }
    /// Drawn as in state `s` whatever the pointer does (the lab's States page).
    pub fn shown(mut self, s: State) -> Self { self.shown = Some(s); self }
    pub fn trailing(mut self, e: impl IntoElement) -> Self { self.trailing.push(e.into_any_element()); self }
    /// Before the color square: a tickbox (the Tracks list's shown or hidden).
    pub fn leading(mut self, e: impl IntoElement) -> Self { self.leading.push(e.into_any_element()); self }
    pub fn on_click(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f)); self
    }
    /// Double-click (or Return on the selected row): add or open.
    pub fn on_double(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_double = Some(Rc::new(f)); self
    }
}

impl RenderOnce for ListRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.shown == Some(State::Disabled) { self.disabled = true; }
        if self.shown == Some(State::On) { self.selected = true; }
        if self.disabled { self.on_click = None; self.on_double = None; }
        let still = self.shown.filter(|s| matches!(s, State::Hover | State::Pressed)).and_then(|s| states::look(Control::ListRow, s).layer);
        let ring = self.shown == Some(State::Focus);
        let picked = states::look(Control::ListRow, State::On);
        let (picked_fill, picked_bar) = (picked.layer.unwrap_or(theme::FILL_3), picked.mark.unwrap_or(theme::ACCENT));
        let hover = states::layer(Control::ListRow, State::Hover);
        let pressed = states::layer(Control::ListRow, State::Pressed);
        let live = !self.selected && !self.disabled;
        let (one, two) = (self.on_click, self.on_double);
        let fh = super::focus::handle(&self.id, window, cx);
        // From the keyboard, Space or Return does what a double-click does (open or add), else what a click does.
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = two.clone().or(one.clone())
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(&gpui::ClickEvent::default(), w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        let el = div().id(self.id);
        super::focus::control(el, &fh, window, cx, press)
            // VoiceOver: a list row by its title (its second line as the description), selected or not.
            .role(gpui::Role::ListItem)
            .aria_label(self.title.clone())
            .when_some(self.sub.clone(), |d, s| d.aria_description(s))
            .aria_selected(self.selected)
            .when_some(self.pos, |d, (i, n)| d.aria_position_in_set(i + 1).aria_size_of_set(n))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::SPACE_GAP))
            .when(!self.compact, |d| d.min_h(px(if self.sub.is_some() || self.tall { theme::H_BAR } else { theme::H_ROW })).rounded(px(theme::R2)))
            // Compact: Live's lines. The color bar stays at the left edge; a fill only when selected.
            .when(self.compact, |d| {
                d.min_h(px(if self.sub.is_some() || self.tall { theme::H_CTL } else { theme::H_CTL_XS }))
                    .rounded(px(theme::R1))
                    .gap(px(6.))
                    .ml(px(6. * self.indent as f32))
                    .pr(px(6.))
                    .pl(px(if self.color.is_some() { 0. } else { 8. }))
                    .when(self.selected, |d| d.bg(theme::c(picked_fill)))
                    .when_some(self.color, |d, c| d.child(div().w(px(2.)).flex_none().self_stretch()
                        .bg(if self.selected { theme::c(picked_bar) } else { theme::c(c) })))
            })
            .when(!self.pill && !self.compact, |d| {
                d.py(px(theme::SPACE_ROW_Y))
                    .pl(px(8. + 14. * self.indent as f32))
                    .pr(px(8.))
                    .when(self.selected, |d| d.bg(theme::c(picked_fill)))
            })
            // R5: the block, its fill by state, its color as a thin bar (blue when selected); text where a bar's row puts it.
            .when(self.pill, |d| {
                d.ml(px(14. * self.indent as f32))
                    .pr(px(8.))
                    .pl(px(if self.color.is_some() { 0. } else { 10. }))
                    .bg(theme::c(if self.selected { picked_fill } else { theme::FILL_2 }))
                    .when_some(self.color, |d, c| d.child(div().w(px(2.)).flex_none().self_stretch()
                        .bg(if self.selected { theme::c(picked_bar) } else { theme::c(c) })))
            })
            // Hover and pressed: a veil over the row's own fill (row-hover over fill-2 is the pill's old lift).
            .relative()
            .group("kit-row")
            .child(div().id("veil").absolute().inset_0().map(|d| if self.compact { d.rounded(px(theme::R1)) } else { d.rounded(px(theme::R2)) })
                .when_some(still, |d, c| d.bg(theme::c(c)))
                .when(live, |d| d.group_hover("kit-row", move |s| s.bg(hover)).group_active("kit-row", move |s| s.bg(pressed))))
            .when(ring, |d| d.shadow(super::focus::ring()))
            .children(self.leading)
            .when(self.dim && !self.disabled, |d| d.opacity(theme::O_DIM))
            .when(self.disabled, |d| d.opacity(states::look(Control::ListRow, State::Disabled).opacity))
            .when_some(self.color.filter(|_| !self.pill && !self.compact), |d, c| d.child(div().flex_none().size(px(10.)).rounded(px(theme::R1)).bg(theme::c(c))))
            .when_some(self.glyph, |d, g| {
                d.child(div().flex_none().min_w(px(14.)).text_color(theme::c(theme::FG_2)).text_size(px(theme::T_XS)).child(g))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .when(self.pill, |d| d.pl(px(6.)))
                    .when(self.compact && self.color.is_some(), |d| d.pl(px(6.)))
                    .child(div().text_size(px(if self.compact { theme::T_XS } else { theme::T_BASE })) /* compact = the browser: its heading's size (Leo 2026-12-04, pin 87) (back from 8: Leo 2026-12-04, "way to small"; 11 since Leo 2026-12-08, "1pt bigger") */.text_color(theme::c(theme::FG))
                        .when((self.pill || self.compact) && self.selected, |d| d.font_weight(FontWeight::NORMAL)).child(self.title))
                    .when_some(self.sub, |d, s| d.child(div().text_size(px(if self.compact { theme::T_XS } else { theme::T_XS })).text_color(theme::c(theme::FG_2)).child(s))),
            )
            .when_some(self.right, |d, r| {
                d.child(div().flex_none().text_size(px(if self.compact { theme::T_XS } else { theme::T_XS })).text_color(theme::c(theme::FG_2)).child(r))
            })
            .children(self.trailing)
            .on_click(move |e, w, cx| {
                if e.click_count() >= 2 {
                    if let Some(f) = &two { return f(e, w, cx); }
                }
                if let Some(f) = &one { f(e, w, cx) }
            })
    }
}

/// A section header in a list: chevron, name (Medium), count on the right; a click opens or closes it.
#[derive(IntoElement)]
pub struct GroupRow {
    id: ElementId,
    title: SharedString,
    count: Option<SharedString>,
    open: bool,
    compact: bool,
    on_toggle: Option<OnClick>,
}

impl GroupRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Self {
        GroupRow { id: id.into(), title: title.into(), count: None, open, compact: false, on_toggle: None }
    }
    pub fn count(mut self, s: impl Into<SharedString>) -> Self { self.count = Some(s.into()); self }
    /// The browser's dense header: 18 px, 11 px words (ListRow::compact's lines).
    pub fn compact(mut self) -> Self { self.compact = true; self }
    pub fn on_toggle(mut self, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f)); self
    }
}

impl RenderOnce for GroupRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fh = super::focus::handle(&self.id, window, cx);
        let press: Option<Rc<dyn Fn(&mut Window, &mut App)>> = self.on_toggle.clone()
            .map(|f| Rc::new(move |w: &mut Window, cx: &mut App| f(&gpui::ClickEvent::default(), w, cx)) as Rc<dyn Fn(&mut Window, &mut App)>);
        super::focus::control(div().id(self.id), &fh, window, cx, press)
            .role(gpui::Role::Button) // a section header: opens and closes its rows
            .aria_label(self.title.clone())
            .aria_expanded(self.open)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(if self.compact { theme::H_CTL_XS } else { theme::H_ROW }))
            .px(px(if self.compact { 4. } else { 8. }))
            .text_size(px(if self.compact { theme::T_XS } else { theme::T_XS }))
            .text_color(theme::c(theme::FG_2))
            .child(div().w(px(10.)).child(if self.open { "▾" } else { "▸" }))
            .child(div().flex_1().font_weight(FontWeight::NORMAL).child(self.title))
            .when_some(self.count, |d, c| d.child(c))
            .when_some(self.on_toggle, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}
