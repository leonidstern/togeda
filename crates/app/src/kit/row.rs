//! List rows for the panels' lists (browser sections, Projects, versions, plug-ins): ListRow is one item, 28 px, or
//! 40 px with a second line; GroupRow is a header with a disclosure chevron and a count. Long names wrap to a
//! second line (no "…" with a tooltip: Leo's no-hover rule).
use super::{OnClick, theme};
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
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        ListRow { id: id.into(), title: title.into(), sub: None, right: None, color: None, glyph: None, indent: 0,
            selected: false, dim: false, leading: vec![], trailing: vec![], on_click: None, on_double: None, pos: None }
    }
    /// Its place in the list, `i` from 0 of `n` (VoiceOver says "3 of 12", UI SDK's aria-posinset).
    pub fn pos(mut self, i: usize, n: usize) -> Self { self.pos = Some((i, n)); self }
    pub fn sub(mut self, s: impl Into<SharedString>) -> Self { self.sub = Some(s.into()); self }
    /// Short text on the right: a length, a time, a count.
    pub fn right(mut self, s: impl Into<SharedString>) -> Self { self.right = Some(s.into()); self }
    /// A color square on the left (a track's or a person's color).
    pub fn color(mut self, c: u32) -> Self { self.color = Some(c); self }
    pub fn glyph(mut self, g: impl Into<SharedString>) -> Self { self.glyph = Some(g.into()); self }
    pub fn indent(mut self, n: u8) -> Self { self.indent = n; self }
    pub fn selected(mut self, s: bool) -> Self { self.selected = s; self }
    pub fn dim(mut self, d: bool) -> Self { self.dim = d; self }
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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
            .gap(px(8.))
            .min_h(px(if self.sub.is_some() { theme::H_BAR } else { theme::H_ROW }))
            .py(px(2.))
            .pl(px(8. + 14. * self.indent as f32))
            .pr(px(8.))
            .rounded(px(theme::R2))
            .when(self.selected, |d| d.bg(theme::c(theme::FILL_2)))
            .when(!self.selected, |d| d.hover(|s| s.bg(theme::ca(theme::WHITE, 0.04))))
            .children(self.leading)
            .when(self.dim, |d| d.opacity(0.5))
            .when_some(self.color, |d, c| d.child(div().flex_none().size(px(10.)).rounded(px(theme::R1)).bg(theme::c(c))))
            .when_some(self.glyph, |d, g| {
                d.child(div().flex_none().min_w(px(14.)).text_color(theme::c(theme::FG_2)).text_size(px(theme::T_SM)).child(g))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG)).child(self.title))
                    .when_some(self.sub, |d, s| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s))),
            )
            .when_some(self.right, |d, r| {
                d.child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(r))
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
    on_toggle: Option<OnClick>,
}

impl GroupRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Self {
        GroupRow { id: id.into(), title: title.into(), count: None, open, on_toggle: None }
    }
    pub fn count(mut self, s: impl Into<SharedString>) -> Self { self.count = Some(s.into()); self }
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
            .h(px(theme::H_ROW))
            .px(px(8.))
            .text_size(px(theme::T_SM))
            .text_color(theme::c(theme::FG_2))
            .child(div().w(px(10.)).child(if self.open { "▾" } else { "▸" }))
            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(self.title))
            .when_some(self.count, |d, c| d.child(c))
            .when_some(self.on_toggle, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}
