//! The project tab row above the toolbar (web/src/tabBar.ts (deleted with the web editor), Figma's file tabs): one tab per open project, the Mac's
//! window buttons at its left, full names that wrap to two lines (a tab is never narrower than its name in two lines),
//! × always shown, + opens a new project. A tab that sleeps (plug-ins unloaded) says "Asleep", the playing one has a
//! green ▶. A right-click opens the tab's menu, a middle click closes it. Drawn as the old app's #tabbar: 32 px, square tabs between black lines, the front one in the toolbar's grey. The root view keeps
//! the open projects and answers the events; keys (Cmd+W, Cmd+Shift+T, Control+Tab, Cmd+1-8) are the root's too.
use crate::kit::theme;
use gpui::{Context, EventEmitter, Window, div, prelude::*, px};

pub const HEIGHT: f32 = 32.0; // web #tabbar: a 32 px row
/// Room for the Mac's red, yellow and green buttons: they end at about 78 px, and the first tab starts a clear 18 px after
/// them as Safari's and Figma's do (Leo 2026-12-02, "too nearby to traffic lights": at 78 px the first tab touched the green one).
pub const TRAFFIC_LIGHTS: f32 = 96.0; // ds-ok: AppKit window buttons
/// Full screen has no window buttons: the row starts a small gap from the edge (web `html.full-screen #tabbar`).
const FULL_SCREEN_L: f32 = 8.0;
const MIN_W: f32 = 120.0;
const MAX_W: f32 = 220.0;

#[derive(Clone, Debug, PartialEq)]
pub struct TabInfo {
    pub name: String,
    pub asleep: bool,
    /// Playing: a green ▶ before the name (web `.tab-play`).
    pub playing: bool,
    /// A collaborator changed it since it was last in front: a dot after the name (web `.tab-dot`).
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TabEvent {
    Select(usize),
    Close(usize),
    New,
    /// A right-click on tab `i` at this window point: its menu (Close Tab, Close Other Tabs, Show in Finder, Copy Link
    /// for Agent…).
    Menu(usize, gpui::Point<gpui::Pixels>),
}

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

impl Render for TabRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let front = self.front;
        // Linux has no window buttons here: they are on the menu bar above (app/linux_bar.rs).
        let left = if window.is_fullscreen() || crate::app::linux_bar::ON { FULL_SCREEN_L } else { TRAFFIC_LIGHTS };
        let (down, up, moved) = (self.pressed.clone(), self.pressed.clone(), self.pressed.clone());
        div()
            .id("tab-row")
            .flex()
            .items_stretch()
            .h(px(HEIGHT))
            .w_full()
            .pl(px(left))
            .bg(theme::c(theme::FILL_2_TWICE_SOLID)) // a step below the front tab (#913: on SUNK the two greys were nearly one)
            .border_b_1()
            .border_color(crate::kit::line::edge_color())
            .text_size(px(theme::T_XS))
            .text_color(theme::c(theme::FG_3))
            // More tabs than fit scroll sideways; + and the empty title bar stay in view.
            .child(div().id("tab-list").flex().items_stretch().min_w_0().flex_shrink(1.).overflow_x_scroll().child(crate::targets::scroll_area()).children(self.tabs.iter().enumerate().map(|(i, t)| {
                let on = i == front;
                div()
                    .id(i)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(theme::sp(1.5))
                    // As wide as its name on one line, 120 to 220 px; a longer name wraps to two lines (web `.tab`).
                    .min_w(px(MIN_W))
                    .max_w(px(MAX_W))
                    // The front tab is raised to the toolbar's grey and covers the row's bottom line (web `.tab.front::after`).
                    .mb(px(if on { -1. } else { 0. }))
                    .pl(theme::sp(2.5))
                    .pr(theme::sp(1.))
                    .border_r_1()
                    .when(i == 0, |d| d.border_l_1())
                    .border_color(crate::kit::line::edge_color())
                    .when(on, |d| d.bg(theme::c(theme::FILL_2_SOLID)).text_color(theme::c(theme::FG)))
                    .when(!on, |d| d.hover(|s| s.bg(theme::c(theme::FILL_2))))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(TabEvent::Select(i))))
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |_, ev: &gpui::MouseDownEvent, _, cx| cx.emit(TabEvent::Menu(i, ev.position))))
                    // A middle click closes the tab, as in Safari and Figma.
                    .on_mouse_down(gpui::MouseButton::Middle, cx.listener(move |_, _, _, cx| cx.emit(TabEvent::Close(i))))
                    .when(t.playing, |d| d.child(crate::kit::icon::glyph(crate::kit::icon::Icon::Play, crate::kit::theme::ICON).size(theme::sp(2.5)).text_color(theme::c(theme::LEVEL))))
                    .child(div().flex_auto().min_w_0().line_height(px(theme::TS_LABEL.lead)).max_h(px(theme::TS_LABEL.lead * 2.0)).overflow_hidden().child(t.name.clone())) // ds-ok: two 13 px lines (web .tab-name)
                    .when(t.asleep, |d| d.child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child("Asleep")))
                    .when(t.changed, |d| d.child(div().flex_none().size(theme::sp(1.5)).rounded_full().bg(theme::c(theme::ACCENT))))
                    .child(
                        div()
                            .id(("close", i))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(theme::H_CTL_XS))
                            .rounded(px(theme::R1))
                            .text_color(theme::c(if on { theme::FG_2 } else { theme::FG_3 }))
                            .hover(|s| s.bg(theme::c(theme::FILL_2)).text_color(theme::c(theme::FG)))
                            .child("×")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(TabEvent::Close(i))
                            })),
                    )
            })))
            .child(
                div()
                    .id("new-tab")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(HEIGHT))
                    .text_size(px(theme::T_BASE))
                    .text_color(theme::c(theme::FG_2))
                    .hover(|s| s.bg(theme::c(theme::FILL_2)).text_color(theme::c(theme::FG)))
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
