//! A list's scroll bar: 4 px, square, at the right edge over the list, only when the list holds more than it shows
//! (Leo's rule: scrollbars 4 px, square). `.scroll_bar(key)` on any `overflow_y_scroll` list: the bar is painted after
//! the list's rows, from the list's own scroll state as it was laid out this frame, so it is right on the first frame
//! and follows every scroll (GPUI redraws the view on a scroll).
use super::theme;
use gpui::{canvas, fill, point, prelude::*, px, size, Bounds, Div, Pixels, ScrollHandle, SharedString, Stateful};
use std::cell::RefCell;
use std::collections::HashMap;

/// The bar's width.
pub const BAR_W: f32 = crate::kit::theme::P_SCROLLBAR;
/// The shortest thumb, so a very long list still has one to see.
pub const MIN_THUMB: f32 = 16.0;

thread_local! {
    /// Each list's scroll state by its key, kept across frames (lists are built fresh each render).
    static HANDLES: RefCell<HashMap<SharedString, ScrollHandle>> = RefCell::new(HashMap::new());
}

/// The scroll state kept under `key`.
pub fn handle(key: &SharedString) -> ScrollHandle {
    HANDLES.with(|h| h.borrow_mut().entry(key.clone()).or_default().clone())
}

/// The thumb inside a list `view` tall that scrolls `max` further, scrolled `scrolled` down: its top from the list's
/// top and its height. None when everything shows.
pub fn thumb(view: f32, max: f32, scrolled: f32) -> Option<(f32, f32)> {
    if max <= 0.5 || view <= 0.0 { return None; }
    let h = (view * view / (view + max)).max(MIN_THUMB).min(view);
    let at = (scrolled / max).clamp(0.0, 1.0) * (view - h);
    Some((at, h))
}

pub trait ScrollBar: Sized {
    /// This list's scroll bar, its scroll state kept under `key` (the list's id is a fine key).
    fn scroll_bar(self, key: impl Into<SharedString>) -> Self { self.scroll_bar_clear(key, 0.0) }
    /// The scroll bar with its foot `bottom` pt short of the list's bottom, clear of a control in the corner under it
    /// (the Chat box's arrow, #825).
    fn scroll_bar_clear(self, key: impl Into<SharedString>, bottom: f32) -> Self;
}

/// How wide the thumb takes a press: `hit` 16 pt, inside the list at its right edge, though it is drawn 4 px (Leo
/// 2026-12-04, hit size). A press there drags the thumb.
pub const HIT_W: f32 = theme::P_HIT;

/// The thumb's zone in a list's bounds `b` (the thumb at `at`, `th` tall): `HIT_W` wide at the right edge.
pub fn zone(b: Bounds<Pixels>, at: f32, th: f32) -> Bounds<Pixels> {
    Bounds::new(point(b.right() - px(HIT_W), b.top() + px(at)), size(px(HIT_W), px(th)))
}

thread_local! {
    /// The thumb being dragged: its list's key, the pointer's y when pressed and how far the list was scrolled then.
    static DRAG: RefCell<Option<(SharedString, f32, f32)>> = const { RefCell::new(None) };
}

impl ScrollBar for Stateful<Div> {
    fn scroll_bar_clear(self, key: impl Into<SharedString>, bottom: f32) -> Self {
        let key = key.into();
        let h = handle(&key);
        let paint_h = h.clone();
        self.track_scroll(&h).child(
            canvas(
                {
                    let h = h.clone();
                    move |_, window, _| {
                        let b = h.bounds();
                        let (view, max, scrolled) = ((f32::from(b.size.height) - bottom).max(0.0), f32::from(h.max_offset().y), -f32::from(h.offset().y));
                        thumb(view, max, scrolled).map(|(at, th)| window.insert_hitbox(zone(b, at, th), gpui::HitboxBehavior::BlockMouse))
                    }
                },
                move |_, hitbox, window, _| {
                    let b = paint_h.bounds();
                    let (view, max, scrolled) = ((f32::from(b.size.height) - bottom).max(0.0), f32::from(paint_h.max_offset().y), -f32::from(paint_h.offset().y));
                    let Some((at, th)) = thumb(view, max, scrolled) else { return };
                    let r: Bounds<Pixels> = Bounds::new(point(b.right() - px(BAR_W), b.top() + px(at)), size(px(BAR_W), px(th)));
                    window.paint_quad(fill(r, theme::c(theme::FG_3)));
                    let Some(hitbox) = hitbox else { return };
                    window.set_cursor_style(gpui::CursorStyle::Arrow, &hitbox);
                    let (k1, k2, k3) = (key.clone(), key.clone(), key.clone());
                    window.on_mouse_event(move |ev: &gpui::MouseDownEvent, phase, window, cx| {
                        if phase != gpui::DispatchPhase::Bubble || ev.button != gpui::MouseButton::Left || !hitbox.is_hovered(window) { return; }
                        DRAG.with(|d| *d.borrow_mut() = Some((k1.clone(), f32::from(ev.position.y), scrolled)));
                        cx.stop_propagation();
                    });
                    let mh = paint_h.clone();
                    window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, _, window, _| {
                        let Some((_, y0, s0)) = DRAG.with(|d| d.borrow().clone()).filter(|d| d.0 == k2) else { return };
                        // The thumb follows the pointer: its travel (the list less the thumb) is the whole scroll.
                        let travel = (view - th).max(1.0);
                        let to = (s0 + (f32::from(ev.position.y) - y0) * max / travel).clamp(0.0, max);
                        mh.set_offset(point(mh.offset().x, px(-to)));
                        window.refresh();
                    });
                    window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, _, _| {
                        DRAG.with(|d| { if d.borrow().as_ref().is_some_and(|x| x.0 == k3) { *d.borrow_mut() = None; } });
                    });
                },
            )
            .absolute()
            .size_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::thumb;
    /// The 4 px bar takes presses over `hit` 16 pt: a press 7 pt off its middle, inside the list, is on the thumb.
    #[test]
    fn the_thumb_takes_presses_sixteen_wide() {
        use gpui::{point, px, size, Bounds};
        let list = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(100.))); // ds-ok: a test's own list
        let z = super::zone(list, 0.0, 50.0);
        let mid = 200.0 - super::BAR_W / 2.0;
        assert!(z.contains(&point(px(mid - 7.0), px(10.)))); // ds-ok: 7 pt off the bar
        assert_eq!(f32::from(z.size.width), crate::kit::theme::P_HIT);
    }
    #[test]
    fn a_list_that_fits_has_no_bar() {
        assert_eq!(thumb(200.0, 0.0, 0.0), None);
    }
    #[test]
    fn the_thumb_shows_how_much_shows_and_where() {
        assert_eq!(thumb(100.0, 100.0, 0.0), Some((0.0, 50.0)), "half shows: half the bar, at the top");
        assert_eq!(thumb(100.0, 100.0, 100.0), Some((50.0, 50.0)), "scrolled to the end: at the bottom");
        assert_eq!(thumb(100.0, 100_000.0, 0.0).map(|t| t.1), Some(super::MIN_THUMB), "never thinner than 16 px");
    }
}
