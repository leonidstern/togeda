//! The floating picture window over the timeline (web ui/Picture.tsx PictureWindow): at first at the right edge,
//! 560 wide; its title drags it, any edge or corner sizes it with the picture's shape kept (at least 200 wide), and
//! a double-click on the title fills the window and back (Full Screen Picture). Where it is and how wide are this
//! person's (`Person::win`). Dock in Detail View puts it beside the Clip View instead (the shell draws it there).
use super::Timeline;
use crate::commands;
use crate::kit::{menu::MenuItem, theme};
use crate::picture::PictureEvent;
use crate::picture_row as pr;
use gpui::{AnyElement, Context, CursorStyle, MouseButton, Point, Pixels, Window, div, prelude::*, px};

/// A press on the title or an edge, while it's held: which edge ("" moves), where it began, the box then (in the
/// room: x, y, w, h) and the box now (x, y, w).
struct Grab { edge: &'static str, x0: f32, y0: f32, start: (f32, f32, f32, f32), now: (f32, f32, f32), moved: bool }

#[derive(Default)]
pub struct WinState {
    grab: Option<Grab>,
    /// Set Offset… and the window's menu, asked by the picture: done on the next frame, which has the window.
    offset: bool,
    menu: Option<Point<Pixels>>,
    /// The window's size at the last frame: the room the picture fills when full screen.
    view: (f32, f32),
}

/// The edges and corners that size it: name, then left, top, width, height as parts of the window plus pixels.
const EDGES: [(&str, CursorStyle); 8] = [
    ("n", CursorStyle::ResizeUpDown), ("s", CursorStyle::ResizeUpDown), ("e", CursorStyle::ResizeLeftRight), ("w", CursorStyle::ResizeLeftRight),
    ("ne", CursorStyle::ResizeUpRightDownLeft), ("nw", CursorStyle::ResizeUpLeftDownRight), ("se", CursorStyle::ResizeUpLeftDownRight), ("sw", CursorStyle::ResizeUpRightDownLeft),
];
/// How far each side of the window's edge a press sizes it: `hit::REACH`, so the 1 px edge takes presses over
/// `hit::HIT` (Leo 2026-12-04, hit size), half over the picture and half outside it.
const GRIP: f32 = editor_core::hit::REACH;

impl Timeline {
    fn picture_aspect(&self, cx: &gpui::App) -> f32 {
        self.picture.as_ref().map_or(16.0 / 9.0, |p| { let i = p.read(cx).model().info(); i.width.max(1) as f32 / i.height.max(1) as f32 })
    }

    /// The room the window moves in (window px: x, y, w, h): the timeline's canvas, or the whole window when it fills it.
    fn picture_room(&self, full: bool, (vw, vh): (f32, f32)) -> (f32, f32, f32, f32) {
        if full { return (0.0, 0.0, vw, vh); }
        let (x, y, w, h) = self.area.get();
        if w > 0.0 { (x, y, w, h) } else { (0.0, 0.0, vw, vh) }
    }

    /// The window's box in its room (x, y, w, h), from the drag going on, this person's place, or the first place.
    fn picture_box(&self, full: bool, room: (f32, f32), cx: &gpui::App) -> (f32, f32, f32, f32) {
        let a = self.picture_aspect(cx);
        if full {
            let w = pr::max_in(room.0, room.1, a);
            let h = w / a + pr::bar_h(w);
            return (((room.0 - w) / 2.0).round(), ((room.1 - h) / 2.0).max(0.0).round(), w, h);
        }
        let b = match &self.pic_win.grab {
            Some(g) if g.moved => g.now,
            _ => self.picture.as_ref().and_then(|p| p.read(cx).person().win).unwrap_or((-1.0, -1.0, 560.0)),
        };
        pr::place(b, room.0, room.1, a)
    }

    /// The floating window, when the picture shows and isn't docked or in a window of its own.
    /// Whether the picture floats in the window now (the glance's `picture_window`).
    pub(crate) fn picture_window_shown(&self, cx: &gpui::App) -> bool {
        self.picture.as_ref().filter(|_| self.picture_on && self.picture_top.is_none()).is_some_and(|pv| { let v = pv.read(cx); !v.docked() || v.full() })
    }

    pub(super) fn picture_window(&mut self, view: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let pv = self.picture.clone().filter(|_| self.picture_on && self.picture_top.is_none())?;
        let (docked, full) = { let v = pv.read(cx); (v.docked(), v.full()) };
        if docked && !full { return None; }
        self.pic_win.view = view;
        let room = self.picture_room(full, view);
        let (x, y, w, h) = self.picture_box(full, (room.2, room.3), cx);
        let me = cx.entity().downgrade();
        // While a press is held, the pointer anywhere moves or sizes it; letting go keeps where it is.
        let dragging = self.pic_win.grab.is_some();
        let (m1, aspect) = (me.clone(), self.picture_aspect(cx));
        let max_w = pr::max_in(room.2, room.3, aspect);
        let follow = gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            if !dragging { return; }
            let m = m1.clone();
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, _, _, cx| {
                m.update(cx, |t, cx| if let Some(g) = t.pic_win.grab.as_mut() {
                    let (dx, dy) = (f32::from(ev.position.x) - g.x0, f32::from(ev.position.y) - g.y0);
                    if !g.moved && dx.abs() + dy.abs() < 3.0 { return; } // a click (or a double-click's first) moves nothing
                    let first = !g.moved;
                    g.moved = true;
                    g.now = if g.edge.is_empty() { (g.start.0 + dx, g.start.1 + dy, g.start.2) } else { pr::resize(g.edge, g.start, dx, dy, max_w, aspect) };
                    // The first real move leaves full screen, so the box follows the pointer from then on.
                    if first { if let Some(pv) = t.picture.clone() { pv.update(cx, |v, cx| v.set_full(false, cx)); } }
                    cx.notify();
                }).ok();
            });
            let m = m1.clone();
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, _, cx| {
                m.update(cx, |t, cx| if let Some(g) = t.pic_win.grab.take() {
                    if g.moved {
                        // Moved or sized by hand: it no longer fills the screen, and stays where it was put.
                        let (gx, gy, gw, gh) = pr::place(g.now, room.2, room.3, aspect);
                        let _ = gh;
                        if let Some(pv) = t.picture.clone() { pv.update(cx, |v, cx| v.set_full(false, cx)); }
                        t.change_person(|p| p.win = Some((gx, gy, gw)), cx);
                    }
                    cx.notify();
                }).ok();
            });
        }).absolute().size_0();
        let inner = div()
            .id("picture-window")
            .occlude()
            // Over everything (it floats, drawn last): the Chat or History under it too (monkey 2026-12-04, a real
            // project: History's Undo read as overlapping the picture's Set Offset…, Pin and Dock).
            .child(crate::targets::cover_all())
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(theme::R2))
            .overflow_hidden()
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(crate::kit::line::outline())
            .shadow(theme::shadow_pop())
            .child(follow)
            .child(pv)
            // A 1 px mark in the corner says it sizes; every edge and corner does.
            .child(div().absolute().right(theme::sp(1.)).bottom(theme::sp(1.)).size(theme::sp(2.)).border_r_1().border_b_1().border_color(theme::ca(theme::WHITE, 0.5))); // ds-ok: the size grip drawn over the picture
        // The edges' zones straddle the window's edge, so they sit on a frame round it that doesn't clip.
        let mut win = div().relative().w(px(w)).h(px(h)).child(inner);
        for (edge, cursor) in EDGES {
            let m = me.clone();
            let (l, t, gw, gh) = match edge {
                "n" => (GRIP, -GRIP, w - 2.0 * GRIP, 2.0 * GRIP),
                "s" => (GRIP, h - GRIP, w - 2.0 * GRIP, 2.0 * GRIP),
                "e" => (w - GRIP, GRIP, 2.0 * GRIP, h - 2.0 * GRIP),
                "w" => (-GRIP, GRIP, 2.0 * GRIP, h - 2.0 * GRIP),
                "ne" => (w - GRIP, -GRIP, 2.0 * GRIP, 2.0 * GRIP),
                "nw" => (-GRIP, -GRIP, 2.0 * GRIP, 2.0 * GRIP),
                "se" => (w - GRIP * 2.0, h - GRIP * 2.0, GRIP * 3.0, GRIP * 3.0),
                _ => (-GRIP, h - GRIP, 2.0 * GRIP, 2.0 * GRIP),
            };
            win = win.child(div().id(edge).absolute().left(px(l)).top(px(t)).w(px(gw)).h(px(gh)).occlude().cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |t, cx| { t.pic_win.grab = Some(Grab { edge, x0: f32::from(ev.position.x), y0: f32::from(ev.position.y), start: (x, y, w, h), now: (x, y, w), moved: false }); cx.notify(); }).ok();
                }));
        }
        let win = win.child(crate::targets::cover_end());
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(room.0 + x), px(room.1 + y))).child(win)).with_priority(crate::kit::theme::Z_FLOAT).into_any_element())
    }

    /// What the picture's window asks: move (its title held), fill the screen and back (a double-click), hide, dock or
    /// float, Set Offset…, and its menu.
    pub(super) fn picture_window_event(&mut self, ev: &PictureEvent, cx: &mut Context<Self>) -> bool {
        match ev {
            PictureEvent::Grab { at, clicks } => {
                let full = self.picture.as_ref().is_some_and(|p| p.read(cx).full());
                if *clicks >= 2 {
                    self.pic_win.grab = None;
                    if let Some(pv) = self.picture.clone() { pv.update(cx, |v, cx| v.set_full(!full, cx)); }
                } else if self.picture.as_ref().is_some_and(|p| !p.read(cx).docked()) || full {
                    let room = self.picture_room(full, self.pic_win.view);
                    let (x, y, w, h) = self.picture_box(full, (room.2, room.3), cx);
                    // Filling the screen, a move lands it in the timeline again where the pointer is.
                    let start = if full { (x - self.area.get().0, y - self.area.get().1, w, h) } else { (x, y, w, h) };
                    self.pic_win.grab = Some(Grab { edge: "", x0: f32::from(at.x), y0: f32::from(at.y), start, now: (start.0, start.1, start.2), moved: false });
                }
            }
            PictureEvent::Hide => { if self.picture_on { self.toggle_picture(cx); } }
            PictureEvent::Dock(on) => self.dock_picture(*on, cx),
            PictureEvent::Offset => self.pic_win.offset = true,
            PictureEvent::Menu(at) => self.pic_win.menu = Some(*at),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Each frame: what the picture asked that needs the window (Set Offset…, its menu).
    pub(super) fn picture_window_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pic_win.offset) { window.dispatch_action(Box::new(commands::PictureOffset), cx); }
        if let Some(at) = self.pic_win.menu.take() {
            if crate::kit::menu::native(cx) {
                let items = self.picture_window_menu(cx);
                crate::kit::menu::pop(items, at, window, cx, |_, _| {});
            } else {
                self.ctx_menu = Some(super::timeline_menu::CtxMenu { at, what: super::timeline_menu::Ctx::PictureWindow, drop: None });
            }
        }
    }

    /// The picture window's menu (pictureEdit.ts windowItems): its sizes, Full Screen, Pin a Spot, the timecode
    /// overlay, Keep on Top, Dock or Float, Hide.
    pub(super) fn picture_window_menu(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let me = cx.entity().downgrade();
        let v = self.picture.as_ref().map(|p| p.read(cx));
        let (scale, full, docked, overlay, pinning) = v.map_or((None, false, false, false, false), |v| (v.person().scale, v.full(), v.docked(), v.person().overlay.on, v.pinning()));
        let dispatch = |a: fn() -> Box<dyn gpui::Action>| move |w: &mut Window, cx: &mut gpui::App| w.dispatch_action(a(), cx);
        let size = |name: &'static str, k: f64, a: fn() -> Box<dyn gpui::Action>| MenuItem::new(name, dispatch(a)).checked(!full && !docked && scale == Some(k));
        let (m1, m2, m3) = (me.clone(), me.clone(), me);
        vec![
            size("Quarter Size", 0.25, || Box::new(commands::PictureQuarter)),
            size("Half Size", 0.5, || Box::new(commands::PictureHalf)),
            size("Actual Size", 1.0, || Box::new(commands::PictureActual)),
            size("Double Size", 2.0, || Box::new(commands::PictureDouble)),
            MenuItem::new(if full { "Exit Full Screen" } else { "Enter Full Screen" }, dispatch(|| Box::new(commands::PictureFullScreen))),
            MenuItem::Divider,
            MenuItem::new("Pin a Spot", move |_, cx| { m1.update(cx, |t, cx| if let Some(p) = t.picture.clone() { p.update(cx, |v, cx| v.toggle_pin(cx)); }).ok(); }).checked(pinning),
            MenuItem::new("Timecode Overlay", dispatch(|| Box::new(commands::PictureOverlay))).checked(overlay),
            MenuItem::new("Keep Picture on Top", dispatch(|| Box::new(commands::PictureOnTop))).checked(self.picture_top.is_some()),
            MenuItem::Divider,
            MenuItem::new(if docked { "Float Picture Window" } else { "Dock in Detail View" }, move |_, cx| { m2.update(cx, |t, cx| t.dock_picture(!docked, cx)).ok(); }),
            MenuItem::new("Hide Picture Window", move |_, cx| { m3.update(cx, |t, cx| if t.picture_on { t.toggle_picture(cx) }).ok(); }).command_key("Show Picture Window"),
        ]
    }

    /// The docked picture for the shell's Detail View (None when it floats or is hidden).
    pub(crate) fn docked_picture(&self, cx: &gpui::App) -> Option<gpui::Entity<crate::picture::PictureView>> {
        self.picture.clone().filter(|p| self.picture_on && self.picture_top.is_none() && { let v = p.read(cx); v.docked() && !v.full() })
    }
}
