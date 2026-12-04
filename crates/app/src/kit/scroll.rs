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
    fn scroll_bar(self, key: impl Into<SharedString>) -> Self;
}

impl ScrollBar for Stateful<Div> {
    fn scroll_bar(self, key: impl Into<SharedString>) -> Self {
        let h = handle(&key.into());
        let paint_h = h.clone();
        self.track_scroll(&h).child(
            canvas(|_, _, _| {}, move |_, _, window, _| {
                let b = paint_h.bounds();
                let (view, max, scrolled) = (f32::from(b.size.height), f32::from(paint_h.max_offset().y), -f32::from(paint_h.offset().y));
                if let Some((at, th)) = thumb(view, max, scrolled) {
                    let r: Bounds<Pixels> = Bounds::new(point(b.right() - px(BAR_W), b.top() + px(at)), size(px(BAR_W), px(th)));
                    window.paint_quad(fill(r, theme::c(theme::FG_3)));
                }
            })
            .absolute()
            .size_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::thumb;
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
