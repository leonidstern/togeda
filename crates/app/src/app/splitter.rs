//! Live's splitters between side-by-side regions (Leo 2026-12-07, "drag the divider between browser and headers, and
//! between headers and the timeline, like Ableton Live"): the browser's right edge sizes the browser, the track headers'
//! right edge sizes the header column. Each is a thin edge with the left-right cursor that takes presses over `hit`
//! 16 pt; while it is held a layer over the window keeps that cursor and the pointer from everything under it, and the
//! width follows the pointer held to its range. A width the person let go of is kept in this Mac's prefs (one setting
//! for every window, as Live's); a press that never moved keeps nothing.

use crate::kit::theme;
use gpui::{div, prelude::*, px, Div, Stateful};

/// The browser's width: at least the source icons, the filter column beside a plug-in's name, at most about twice its
/// width (the timeline keeps its room).
pub const BROWSER_MIN: f32 = theme::P_PANEL_SM;
pub const BROWSER_MAX: f32 = 560.0;
pub const BROWSER_KEY: &str = "browserW";
/// The header column's kept width (its range: `editor_core::header::MIN_W`..`MAX_W`).
pub const HEADER_KEY: &str = "headerW";

/// A width held to `min..=max` on whole points; anything not a number reads as `dflt`.
pub fn clamp(w: f32, min: f32, max: f32, dflt: f32) -> f32 { if w.is_finite() { w.round().clamp(min, max) } else { dflt } }
pub fn clamp_browser(w: f32) -> f32 { clamp(w, BROWSER_MIN, BROWSER_MAX, theme::W_BROWSER) }

/// The Chat and History panel's width (Leo 2026-12-10, "do them" on issue #828): its left edge drags it from today's
/// width up to half the window, and nothing keeps it: each project opens with it at today's width.
pub const SIDE_MIN: f32 = theme::W_SIDE;
/// The side panel's width held to `SIDE_MIN..=` half the window `window_w` (never less than `SIDE_MIN`).
pub fn clamp_side(w: f32, window_w: f32) -> f32 { clamp(w, SIDE_MIN, (window_w / 2.0).floor().max(SIDE_MIN), SIDE_MIN) }

/// The browser's kept width.
pub fn kept_browser() -> f32 { crate::prefs::get_f64(BROWSER_KEY).map_or(theme::W_BROWSER, |w| clamp_browser(w as f32)) }
/// The header column's kept width, set for this thread's painting (`editor_core::header::set_w`).
pub fn load_header() -> f32 { crate::header::set_w(crate::prefs::get_f64(HEADER_KEY).map_or(crate::header::DEFAULT_W, |w| w as f32)) }

/// A held edge: the pointer's x at the press and the width then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grab { pub x0: f32, pub w0: f32 }

impl Grab {
    /// The width with the pointer at `x`, held to the range by `clamp`.
    pub fn width(&self, x: f32, clamp: impl Fn(f32) -> f32) -> f32 { clamp(self.w0 + x - self.x0) }
    /// The width of a panel on the right whose left edge is held, with the pointer at `x`: wider as it goes left.
    pub fn width_left(&self, x: f32, clamp: impl Fn(f32) -> f32) -> f32 { clamp(self.w0 - (x - self.x0)) }
    /// Whether letting go at `x` keeps the width: the pointer moved at least a point.
    pub fn moved(&self, x: f32) -> bool { (x - self.x0).abs() >= 1.0 }
}

/// The edge between two regions side by side, drawn over both (the parent is `relative`): a strip `hit` wide from top
/// to bottom whose left is at `left`, named for the shots scripts. Its hover is the caller's, which says `words` in the
/// info bar through `crate::info::hover`.
pub fn edge(id: &'static str, name: &str, words: &str, left: f32) -> Stateful<Div> {
    crate::targets::mark(crate::targets::mark(div().id(id), name, "edge"), words, "words").absolute().top_0().bottom_0().left(px(left)).w(px(theme::P_HIT))
        .cursor(gpui::CursorStyle::ResizeLeftRight)
}

/// The layer over the window while an edge is held: the left-right cursor everywhere, nothing under it hovered.
pub fn layer(id: &'static str) -> Stateful<Div> {
    div().id(id).absolute().top_0().left_0().size_full().occlude().cursor(gpui::CursorStyle::ResizeLeftRight)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_follows_the_pointer_held_to_its_range() {
        let g = Grab { x0: 100.0, w0: 280.0 };
        assert_eq!(g.width(140.0, clamp_browser), 320.0);
        assert_eq!(g.width(-400.0, clamp_browser), BROWSER_MIN, "never narrower than the least");
        assert_eq!(g.width(2000.0, clamp_browser), BROWSER_MAX, "never wider than the most");
        assert_eq!(g.width(100.4, clamp_browser), 280.0, "on whole points");
        assert_eq!(clamp_browser(f32::NAN), theme::W_BROWSER);
        assert!(!g.moved(100.5) && g.moved(101.0), "a press that never moved keeps nothing");
    }

    #[test]
    fn the_side_panel_grows_to_the_left_up_to_half_the_window() {
        let g = Grab { x0: 1000.0, w0: SIDE_MIN };
        let c = |w| clamp_side(w, 1440.0);
        assert_eq!(g.width_left(900.0, c), SIDE_MIN + 100.0, "dragging left makes it wider");
        assert_eq!(g.width_left(1200.0, c), SIDE_MIN, "never narrower than today's width");
        assert_eq!(g.width_left(-500.0, c), 720.0, "never wider than half the window");
        assert_eq!(clamp_side(500.0, 400.0), SIDE_MIN, "a window too narrow for half keeps today's width");
        assert_eq!(clamp_side(f32::NAN, 1440.0), SIDE_MIN);
    }

    #[test]
    fn the_header_width_is_kept_and_read_back_held_to_its_range() {
        let _g = crate::commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        crate::prefs::set(HEADER_KEY, 330.0.into());
        assert_eq!(load_header(), 330.0);
        assert_eq!(crate::header::w(), 330.0);
        crate::prefs::set(HEADER_KEY, 5000.0.into());
        assert_eq!(load_header(), crate::header::MAX_W);
        crate::prefs::remove(HEADER_KEY);
        assert_eq!(load_header(), crate::header::DEFAULT_W);
        crate::prefs::set(BROWSER_KEY, 10.0.into());
        assert_eq!(kept_browser(), BROWSER_MIN);
        crate::prefs::remove(BROWSER_KEY);
        assert_eq!(kept_browser(), theme::W_BROWSER);
    }
}
