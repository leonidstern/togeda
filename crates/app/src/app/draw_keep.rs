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
use std::sync::Arc;

thread_local! {
    static FRAME: Cell<u32> = const { Cell::new(0) };
    static WAVES: RefCell<HashMap<u64, (gpui::Path, u32)>> = RefCell::new(HashMap::new());
    static NAMES: RefCell<HashMap<u64, (Vec<String>, u32)>> = RefCell::new(HashMap::new());
    /// Waveform columns (each column's lowest and highest value) by what they are read from, not where they show:
    /// the first column's index and the values.
    static COLS: RefCell<HashMap<u64, (i64, Arc<[(f32, f32)]>, u32)>> = RefCell::new(HashMap::new());
    /// Waveform shapes made (not reused), for the shots glance (`wave_builds`).
    static MADE: Cell<u64> = const { Cell::new(0) };
    /// Column ranges read from the peaks (not reused), for the shots glance (`wave_reads`).
    static READ: Cell<u64> = const { Cell::new(0) };
    /// What each audio clip's waveform was drawn from this frame (true: the file's samples, false: its peaks), by
    /// the clip's id, for `shots run:`'s wave flips (a clip drawn from one, then the other for a frame or two, then
    /// the first again: the zoom flicker, Leo 2026-12-07).
    static SOURCES: RefCell<Vec<(u64, bool)>> = const { RefCell::new(Vec::new()) };
}

/// A new frame of the timeline: drop what the frame before didn't draw.
pub(super) fn frame() {
    let f = FRAME.with(|c| { let f = c.get().wrapping_add(1); c.set(f); f });
    let keep = |seen: u32| f.wrapping_sub(seen) <= 1;
    WAVES.with(|m| m.borrow_mut().retain(|_, v| keep(v.1)));
    NAMES.with(|m| m.borrow_mut().retain(|_, v| keep(v.1)));
    COLS.with(|m| m.borrow_mut().retain(|_, v| keep(v.2)));
    SOURCES.with(|v| v.borrow_mut().clear());
}

/// The clip `clip`'s waveform was drawn from the samples (`true`) or the peaks.
pub(super) fn drew(clip: u64, samples: bool) {
    SOURCES.with(|v| v.borrow_mut().push((clip, samples)));
}

/// What each audio clip's waveform was drawn from in the last frame (`drew`).
pub(in crate::app) fn sources() -> Vec<(u64, bool)> { SOURCES.with(|v| v.borrow().clone()) }

/// Columns `first..first+n` of the waveform kept under `k` (everything the values are read from: the audio, the zoom,
/// the clip's place in the file; never where the clip is on screen), with the index of `first` in the slice. A scroll,
/// an overview drag or a track's height moved only shifts the shape, so its columns are read once: a range that doesn't
/// hold the ones asked for is read again a screen's worth wider on each side (`make(k0, len)` reads columns
/// `k0..k0+len`), so the next steps of a scroll find theirs.
pub(super) fn columns(k: u64, first: i64, n: usize, make: impl FnOnce(i64, usize) -> Vec<(f32, f32)>) -> (Arc<[(f32, f32)]>, usize) {
    let f = FRAME.with(Cell::get);
    let kept = COLS.with(|m| m.borrow_mut().get_mut(&k).and_then(|v| {
        v.2 = f;
        (first >= v.0 && first + n as i64 <= v.0 + v.1.len() as i64).then(|| (v.1.clone(), (first - v.0) as usize))
    }));
    if let Some(got) = kept { return got; }
    let k0 = first - n as i64;
    let vals: Arc<[(f32, f32)]> = make(k0, 3 * n).into();
    READ.with(|c| c.set(c.get() + 1));
    COLS.with(|m| m.borrow_mut().insert(k, (k0, vals.clone(), f)));
    (vals, n)
}

/// Column ranges read so far (the shots glance's `wave_reads`).
pub(in crate::app) fn reads() -> u64 { READ.with(Cell::get) }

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
    fn a_scroll_inside_the_kept_range_reads_no_columns_again() {
        frame();
        let before = reads();
        let read = |k0: i64, len: usize| (0..len).map(|i| ((k0 + i as i64) as f32, 0.0)).collect::<Vec<_>>();
        let (v, at) = columns(key("d"), 100, 50, read);
        assert_eq!(v[at].0, 100.0);
        frame();
        // Scrolled 20 columns on: the same values from the kept range.
        let (v, at) = columns(key("d"), 120, 50, |_, _| panic!("read again"));
        assert_eq!((v[at].0, v[at + 49].0), (120.0, 169.0));
        assert_eq!(reads() - before, 1);
        // Past the range: read again.
        columns(key("d"), 400, 50, read);
        assert_eq!(reads() - before, 2);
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
