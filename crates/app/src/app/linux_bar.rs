//! Linux's window chrome. Linux has no Mac menu bar and no Mac window buttons, so the window draws its own: one bar
//! across the top with the menus (File, Edit, Clip … Help, the same rows the Mac's bar has, `native_menus::refresh`),
//! the bar's empty space as the title bar (drag to move, double-click to maximize), and Minimize, Maximize and Close at
//! its right end. The window is undecorated (client-side decorations, `run.rs`), so its edges resize it here too.
//! The menus are the kit's (`kit::menu::Menu`), like every other menu in the app; their keys are in Linux's words
//! ("Ctrl+S": Ctrl is the command key on Linux, app/zoom.rs `os_keys`).
//! Built on every system so a Mac build checks it; only Linux shows it (`ON`).
use super::shell::{title_bar, title_bar_control, TitleBarPress};
use crate::kit::{icon, menu, theme};
use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, px, App, Bounds, Context, CursorStyle, Decorations, MouseButton, OwnedMenuItem,
    Pixels, ResizeEdge, Window,
};
use std::cell::Cell;
use std::rc::Rc;

/// Linux draws the menu bar and the window buttons in the window.
pub const ON: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

/// The bar's height: a control and a tight space above and below it.
pub const HEIGHT: f32 = theme::H_CTL + 2.0 * theme::SPACE_TIGHT;

/// How far in from the window's edge a press resizes it (undecorated windows only).
const EDGE: f32 = theme::SPACE_TIGHT;

pub struct MenuBar {
    /// The open menu: its place in the bar.
    open: Option<usize>,
    /// Each title's box, for placing its menu under it.
    titles: Vec<Rc<Cell<Bounds<Pixels>>>>,
    press: Rc<TitleBarPress>,
}

impl MenuBar {
    pub fn new() -> Self { MenuBar { open: None, titles: vec![], press: Rc::default() } }

    fn open(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        if self.open != i {
            // The rows as they are now (Undo's step, what can run): the bar is made again from the editor's state.
            #[cfg(feature = "native")]
            if i.is_some() { super::native_menus::refresh(cx); }
            self.open = i;
            cx.notify();
        }
    }
}

impl Default for MenuBar { fn default() -> Self { Self::new() } }

/// A key binding as the menus write it ("Ctrl+Shift+S" on Linux): its keystrokes in the command table's spelling, then
/// `commands::label`.
fn key_of(action: &dyn gpui::Action, window: &Window) -> Option<String> {
    let b = window.highest_precedence_binding_for_action(action)?;
    let words: Vec<String> = b.keystrokes().iter().map(|k| {
        let m = k.modifiers();
        let mut s = String::new();
        for (on, w) in [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-")] { if on { s.push_str(w) } }
        s.push_str(k.key());
        crate::commands::label(&s)
    }).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// GPUI's menu rows as the kit's: a row runs its action where the keyboard is, as a Mac menu row does.
fn rows(items: &[OwnedMenuItem], window: &Window) -> Vec<menu::MenuItem> {
    items.iter().filter_map(|it| match it {
        OwnedMenuItem::Separator => Some(menu::MenuItem::Divider),
        OwnedMenuItem::Submenu(m) => Some(menu::MenuItem::sub(m.name.clone(), rows(&m.items, window))),
        OwnedMenuItem::SystemMenu(_) => None,
        OwnedMenuItem::Action { name, action, checked, disabled, .. } => {
            // The command table's key for the row (as the Mac's bar shows it, wherever the keyboard is), else the
            // binding that would run it now. Undo and Redo carry their step's name after the command's.
            let command = ["Undo", "Redo"].into_iter().find(|c| name.starts_with(c)).unwrap_or(name);
            let key = crate::commands::key_label(command).or_else(|| key_of(action.as_ref(), window));
            let run = action.boxed_clone();
            let row = menu::MenuItem::new(name.clone(), move |window, cx| window.dispatch_action(run.boxed_clone(), cx))
                .checked(*checked)
                .disabled(*disabled);
            Some(match key { Some(k) => row.key(k), None => row })
        }
    }).collect()
}

impl Render for MenuBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menus = cx.get_menus().unwrap_or_default();
        self.titles.resize_with(menus.len(), || Rc::new(Cell::new(Bounds::default())));
        if self.open.is_some_and(|i| i >= menus.len()) { self.open = None; }
        let mut bar = div().id("linux-menu-bar").flex().items_center().w_full().h(px(HEIGHT)).px(px(theme::SPACE_TIGHT))
            .bg(theme::c(theme::FILL_2_SOLID)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG));
        for (i, m) in menus.iter().enumerate() {
            let at = self.titles[i].clone();
            let lit = self.open == Some(i);
            bar = bar.child(title_bar_control(
                div().id(("menu-title", i)).flex_none().h(px(theme::H_CTL)).px(px(theme::SPACE_GAP)).flex().items_center()
                    .rounded(px(theme::R2)).when(lit, |d| d.bg(theme::c(theme::FILL_4))).hover(|d| d.bg(theme::c(theme::FILL_3)))
                    .child(m.name.clone())
                    .child(canvas(move |b, _, _| at.set(b), |_, _, _, _| {}).absolute().size_full())
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        let to = if this.open == Some(i) { None } else { Some(i) };
                        this.open(to, cx);
                    }))
                    // While a menu is open the pointer opens the one it moves onto, as menu bars do.
                    .on_mouse_move(cx.listener(move |this, _, _, cx| if this.open.is_some() { this.open(Some(i), cx) })),
            ));
        }
        // The empty middle is the title bar: drag moves the window, a double-click maximizes it.
        bar = bar.child(div().flex_1().h_full());
        let button = |id: &'static str, ic: icon::Icon, said: &'static str, f: fn(&mut Window)| {
            title_bar_control(icon::seg_button_said(id, ic, said, None, theme::FG, said).on_click(move |_, window, _| f(window)))
        };
        // Only while the app draws the window's frame: where the window manager draws its own title bar (Openbox, Xfce
        // and other X11 desktops), its buttons are the window's and a second set here would repeat them.
        let own_frame = matches!(window.window_decorations(), Decorations::Client { .. });
        bar = bar.when(own_frame, |bar| bar.child(div().flex_none().flex().items_center().gap(px(theme::SPACE_INLINE))
            .child(button("win-minimize", icon::Icon::Minimize, "Minimize", |w| w.minimize_window()))
            .child(button("win-maximize", icon::Icon::Maximize, "Maximize", |w| w.zoom_window()))
            .child(button("win-close", icon::Icon::Close, "Close", |w| w.remove_window()))));
        let bar = title_bar(bar, &self.press);

        let open = self.open.and_then(|i| {
            let m = menus.get(i)?;
            let b = self.titles[i].get();
            let me = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| t.open(None, cx)).ok(); };
            Some(deferred(anchored().position(point(b.origin.x, b.origin.y + b.size.height)).child(
                div().occlude().child(menu::Menu::new(("menu-bar", i), rows(&m.items, window)).text_size(theme::T_XS).min_w(200.).on_close(close)),
            )).with_priority(theme::Z_POP))
        });
        div().flex_none().w_full().child(bar).children(open)
    }
}

/// The edge or corner of an undecorated window under `p`, if any: there a press resizes the window.
pub fn edge_at(p: gpui::Point<Pixels>, size: gpui::Size<Pixels>) -> Option<ResizeEdge> {
    let (x, y, w, h, e) = (f32::from(p.x), f32::from(p.y), f32::from(size.width), f32::from(size.height), EDGE);
    let (l, r, t, b) = (x < e, x > w - e, y < e, y > h - e);
    Some(match (l, r, t, b) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Left,
        (_, true, ..) => ResizeEdge::Right,
        (_, _, true, _) => ResizeEdge::Top,
        (_, _, _, true) => ResizeEdge::Bottom,
        _ => return None,
    })
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The window's root with Linux's chrome: the menu bar on top, and its edges resize it while it is undecorated and not
/// maximized or tiled. Anywhere else, the root as it is.
pub fn wrap(root: gpui::AnyElement, bar: &gpui::Entity<MenuBar>, window: &mut Window) -> gpui::AnyElement {
    if !ON { return root; }
    let resizable = matches!(window.window_decorations(), Decorations::Client { tiling } if !tiling.is_tiled()) && !window.is_maximized();
    let size = window.viewport_size();
    // The resize pointer over the edges (a hitbox the size of the window; the cursor only where a press resizes).
    let edges = canvas(
        move |b, window, _| resizable.then(|| window.insert_hitbox(b, gpui::HitboxBehavior::Normal)),
        move |_, hit, window, _| {
            if let (Some(hit), Some(e)) = (hit, edge_at(window.mouse_position(), size)) { window.set_cursor_style(cursor(e), &hit); }
        },
    ).absolute().size_full();
    let keys = bar.clone();
    div().size_full().flex().flex_col()
        // The menus from the keyboard, as on GNOME and KDE: F10 opens the first (then ↑/↓, Return, Esc in it), ←/→
        // step to the menu beside while one is open, F10 again closes it. Alt+letter isn't used: the key sets bind
        // Alt+F and others to commands. Captured, so it works wherever the keyboard is.
        .capture_key_down(move |ev, _, cx| {
            let k = &ev.keystroke;
            let m = &k.modifiers;
            if m.platform || m.control || m.alt || m.shift { return; }
            let n = cx.get_menus().map_or(0, |v| v.len());
            let open = keys.read(cx).open;
            let to = match (k.key.as_str(), open) {
                ("f10", None) if n > 0 => Some(Some(0)),
                ("f10", Some(_)) => Some(None),
                ("left", Some(i)) if n > 0 => Some(Some((i + n - 1) % n)),
                ("right", Some(i)) if n > 0 => Some(Some((i + 1) % n)),
                _ => None,
            };
            if let Some(to) = to { keys.update(cx, |b, cx| b.open(to, cx)); cx.stop_propagation(); }
        })
        .child(bar.clone())
        .child(div().flex_1().min_h_0().child(root))
        .child(edges)
        .on_mouse_down(MouseButton::Left, move |ev, window, _| {
            if !resizable { return; }
            if let Some(e) = edge_at(ev.position, size) { window.start_window_resize(e); window.prevent_default(); }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn a_press_near_an_edge_or_corner_resizes_and_the_middle_does_not() {
        let s = size(px(800.), px(600.)); // ds-ok: a test window
        assert!(matches!(edge_at(point(px(1.), px(1.)), s), Some(ResizeEdge::TopLeft))); // ds-ok: a test window
        assert!(matches!(edge_at(point(px(799.), px(300.)), s), Some(ResizeEdge::Right))); // ds-ok: a test window
        assert!(matches!(edge_at(point(px(400.), px(599.)), s), Some(ResizeEdge::Bottom))); // ds-ok: a test window
        assert!(matches!(edge_at(point(px(799.), px(599.)), s), Some(ResizeEdge::BottomRight))); // ds-ok: a test window
        assert!(edge_at(point(px(400.), px(300.)), s).is_none()); // ds-ok: a test window
    }
}
