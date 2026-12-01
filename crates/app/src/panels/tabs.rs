//! The project tab row above the toolbar (web/src/tabBar.ts, Figma's file tabs): one tab per open project, the Mac's
//! window buttons at its left, full names that wrap to two lines (a tab is never narrower than its name in two lines),
//! × always shown, + opens a new project. A tab that sleeps (plug-ins unloaded) says "Asleep". The root view keeps
//! the open projects and answers the events; keys (Cmd+W, Cmd+Shift+T, Control+Tab, Cmd+1-8) are the root's too.
use crate::kit::theme;
use gpui::{Context, EventEmitter, FontWeight, Window, div, prelude::*, px};

pub const HEIGHT: f32 = 40.0;
/// Room for the Mac's red, yellow and green buttons.
pub const TRAFFIC_LIGHTS: f32 = 78.0;
const MIN_W: f32 = 96.0;
const MAX_W: f32 = 240.0;

#[derive(Clone, Debug, PartialEq)]
pub struct TabInfo {
    pub name: String,
    pub asleep: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TabEvent { Select(usize), Close(usize), New }

pub struct TabRow {
    pub tabs: Vec<TabInfo>,
    pub front: usize,
    /// A press on the row's empty space, which moves the window like a title bar.
    pressed: std::rc::Rc<std::cell::Cell<bool>>,
}

impl EventEmitter<TabEvent> for TabRow {}

impl TabRow {
    pub fn new(tabs: Vec<TabInfo>) -> Self { TabRow { tabs, front: 0, pressed: Default::default() } }
    /// Names, sleep and the front tab; redraws only when one changed (the root view calls it every frame).
    pub fn set(&mut self, tabs: Vec<TabInfo>, front: usize, cx: &mut Context<Self>) {
        let front = front.min(tabs.len().saturating_sub(1));
        if self.tabs == tabs && self.front == front { return; }
        self.tabs = tabs;
        self.front = front;
        cx.notify();
    }
}

/// Width for a name in two lines of 12 px text: about half its length in characters at ~7.4 px each, plus room for ×.
pub fn tab_width(name: &str) -> f32 {
    let longest_word = name.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0) as f32;
    let half = (name.chars().count() as f32 / 2.0).ceil();
    (half.max(longest_word) * 7.4 + 48.0).clamp(MIN_W, MAX_W)
}

/// A sleeping tab keeps its name on one line, with "Asleep" under it.
pub fn tab_width_one_line(name: &str) -> f32 {
    (name.chars().count() as f32 * 7.4 + 48.0).clamp(MIN_W, MAX_W)
}

impl Render for TabRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let front = self.front;
        let (down, up, moved) = (self.pressed.clone(), self.pressed.clone(), self.pressed.clone());
        div()
            .id("tab-row")
            .flex()
            .items_end()
            .h(px(HEIGHT))
            .w_full()
            .pl(px(TRAFFIC_LIGHTS))
            .gap(theme::sp(0.25))
            .bg(theme::c(theme::SUNK))
            .border_b_1()
            .border_color(theme::c(theme::EDGE))
            .text_size(px(theme::T_SM))
            .children(self.tabs.iter().enumerate().map(|(i, t)| {
                let on = i == front;
                div()
                    .id(i)
                    .flex()
                    .items_center()
                    .gap(theme::sp(1.5))
                    .w(px(if t.asleep { tab_width_one_line(&t.name) } else { tab_width(&t.name) }))
                    .h(px(HEIGHT - 4.))
                    .px(theme::sp(2.))
                    .rounded_t(px(theme::R2))
                    .bg(theme::c(if on { theme::FILL_2 } else { theme::FILL_1 }))
                    .text_color(theme::c(if on { theme::FG } else { theme::FG_2 }))
                    .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                    .when(!on, |d| d.hover(|s| s.bg(theme::c(theme::FILL_1))))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(TabEvent::Select(i))))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .line_height(theme::sp(3.5))
                            .child(t.name.clone())
                            .when(t.asleep, |d| d.child(div().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_3)).child("Asleep"))),
                    )
                    .child(
                        div()
                            .id(("close", i))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(theme::sp(4.))
                            .rounded(px(theme::R1))
                            .text_color(theme::c(theme::FG_2))
                            .hover(|s| s.bg(theme::ca(theme::WHITE, 0.1)))
                            .child("×")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(TabEvent::Close(i))
                            })),
                    )
            }))
            .child(
                div()
                    .id("new-tab")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(theme::sp(6.5))
                    .mb(theme::sp(0.5))
                    .ml(theme::sp(1.))
                    .rounded(px(theme::R2))
                    .text_color(theme::c(theme::FG_2))
                    .hover(|s| s.bg(theme::ca(theme::WHITE, 0.08)))
                    .child("+")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TabEvent::New))),
            )
            // The row's empty space is the title bar: it moves the window, and a double-click zooms it.
            .child(
                div()
                    .id("tab-drag")
                    .flex_1()
                    .h_full()
                    .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| down.set(true))
                    .on_mouse_up(gpui::MouseButton::Left, move |_, _, _| up.set(false))
                    .on_mouse_move(move |_, window, _| if moved.replace(false) { window.start_window_move() })
                    .on_click(|ev, window, _| if ev.click_count() == 2 { window.titlebar_double_click() }),
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn widths() {
        assert_eq!(super::tab_width("A"), super::MIN_W);
        assert!(super::tab_width("07 Heart Coherence (Claude cut)") > super::tab_width("Song"));
        assert!(super::tab_width(&"x".repeat(200)) <= super::MAX_W);
    }
}
