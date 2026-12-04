//! What the timeline's clips drew last frame, kept for the next (Leo 2026-12-04, "do recs" on the 120 fps page, 1):
//! a click, a selection, a drag elsewhere or a right-click redraws every clip, and each clip's waveform shape and
//! wrapped name came out the same as the frame before. They are kept by everything they are made of (the clip, its
//! audio, the zoom, its place on screen), so anything that changes them, a zoom or a scroll included, makes them
//! again exactly as before: only an unchanged clip skips the work.
//!
//! Entries not drawn in the last frame are dropped at the next frame's start (`frame`), so the keep never holds more
//! than one frame of clips.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

thread_local! {
    static FRAME: Cell<u32> = const { Cell::new(0) };
    static WAVES: RefCell<HashMap<u64, (gpui::Path, u32)>> = RefCell::new(HashMap::new());
    static NAMES: RefCell<HashMap<u64, (Vec<String>, u32)>> = RefCell::new(HashMap::new());
    /// Waveform shapes made (not reused), for the shots glance (`wave_builds`).
    static MADE: Cell<u64> = const { Cell::new(0) };
}

/// A new frame of the timeline: drop what the frame before didn't draw.
pub(super) fn frame() {
    let f = FRAME.with(|c| { let f = c.get().wrapping_add(1); c.set(f); f });
    let keep = |seen: u32| f.wrapping_sub(seen) <= 1;
    WAVES.with(|m| m.borrow_mut().retain(|_, v| keep(v.1)));
    NAMES.with(|m| m.borrow_mut().retain(|_, v| keep(v.1)));
}

/// A key from everything a kept thing is made of.
pub(super) fn key(parts: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// The waveform shape kept under `k`, else `make`'s (kept for the next frame). `None` from `make` keeps nothing.
pub(super) fn wave(k: u64, make: impl FnOnce() -> Option<gpui::Path>) -> Option<gpui::Path> {
    let f = FRAME.with(Cell::get);
    if let Some(p) = WAVES.with(|m| m.borrow_mut().get_mut(&k).map(|v| { v.1 = f; v.0.clone() })) {
        return Some(p);
    }
    let p = make()?;
    MADE.with(|c| c.set(c.get() + 1));
    WAVES.with(|m| m.borrow_mut().insert(k, (p.clone(), f)));
    Some(p)
}

/// The wrapped name lines kept under `k`, else `make`'s.
pub(super) fn names(k: u64, make: impl FnOnce() -> Vec<String>) -> Vec<String> {
    let f = FRAME.with(Cell::get);
    if let Some(v) = NAMES.with(|m| m.borrow_mut().get_mut(&k).map(|v| { v.1 = f; v.0.clone() })) {
        return v;
    }
    let v = make();
    NAMES.with(|m| m.borrow_mut().insert(k, (v.clone(), f)));
    v
}

/// Waveform shapes made so far (the shots glance's `wave_builds`).
pub(in crate::app) fn made() -> u64 { MADE.with(Cell::get) }

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(x: f32) -> Option<gpui::Path> {
        let mut pb = gpui::PathBuilder::fill();
        pb.move_to(gpui::point(gpui::px(x), gpui::px(0.0)));
        pb.line_to(gpui::point(gpui::px(x + 4.0), gpui::px(0.0)));
        pb.line_to(gpui::point(gpui::px(x), gpui::px(4.0)));
        pb.close();
        pb.build().ok()
    }

    #[test]
    fn an_unchanged_clip_reuses_its_shape_in_the_next_frame() {
        frame();
        let before = made();
        wave(key(("a", 1.0f32.to_bits())), || shape(1.0));
        frame();
        wave(key(("a", 1.0f32.to_bits())), || shape(1.0));
        assert_eq!(made() - before, 1);
    }

    #[test]
    fn a_changed_key_makes_the_shape_again() {
        frame();
        let before = made();
        wave(key(("b", 1.0f32.to_bits())), || shape(1.0));
        frame();
        wave(key(("b", 2.0f32.to_bits())), || shape(2.0));
        assert_eq!(made() - before, 2);
    }

    #[test]
    fn a_shape_not_drawn_for_a_frame_is_dropped() {
        frame();
        let before = made();
        wave(key("c"), || shape(1.0));
        frame();
        frame();
        wave(key("c"), || shape(1.0));
        assert_eq!(made() - before, 2);
    }
}
