//! Hover and pressed for painted boxes (Leo 2026-12-05, "do recs" on the states audit, 1a, 2a, 5a): the track headers'
//! and the mixer strips' boxes, knobs and faders are painted, not elements, so they had no hover and showed nothing while
//! held. Their painter asks `state` for a box: Pressed while the left button went down inside it (and stays Pressed while
//! that drag goes on, wherever the pointer is: a held value), Hover while the pointer is over it, else Rest. The owner
//! tells `down` and `up` from its mouse handlers and repaints when `moved` says the box under the pointer changed.
use super::states::State;
use super::theme;
use gpui::{Bounds, Corners, Edges, Pixels, Point, Window, px, quad, transparent_black};
use std::cell::{Cell, RefCell};

thread_local! {
    /// Where the left button went down, while it is down.
    static PRESS: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    /// The owner painting now (`frame`).
    static OWNER: Cell<&'static str> = const { Cell::new("") };
    /// Each owner's painted boxes this frame, and the one the pointer was last over.
    static BOXES: RefCell<Vec<(&'static str, Vec<(f32, f32, f32, f32)>, Option<usize>)>> = const { RefCell::new(Vec::new()) };
}

fn inside(r: (f32, f32, f32, f32), p: (f32, f32)) -> bool { p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3 }
fn xy(p: Point<Pixels>) -> (f32, f32) { (f32::from(p.x), f32::from(p.y)) }

/// The left button went down at `p` (window points).
pub fn down(p: Point<Pixels>) { PRESS.with(|c| c.set(Some(xy(p)))); }
/// The left button came up.
pub fn up() { PRESS.with(|c| c.set(None)); }

/// A painted box's state: Pressed while a press that began in it is held, Hover with the pointer over it and no press
/// held elsewhere, else Rest. The box joins the boxes `moved` watches for the owner painting now (`frame`).
pub fn state(window: &Window, r: (f32, f32, f32, f32)) -> State {
    note(OWNER.with(|o| o.get()), r);
    state_at(r, xy(window.mouse_position()), PRESS.with(|c| c.get()))
}
/// `state` for a pointer at `at` and a press at `press` (the tests).
pub fn state_at(r: (f32, f32, f32, f32), at: (f32, f32), press: Option<(f32, f32)>) -> State {
    match press {
        Some(p) if inside(r, p) => State::Pressed,
        Some(_) => State::Rest,
        None if inside(r, at) => State::Hover,
        None => State::Rest,
    }
}

/// The layer a box takes in its state (the state tokens: HOVER, PRESSED), painted over its rest fill.
pub fn layer(window: &mut Window, r: (f32, f32, f32, f32), s: State) {
    let c = match s { State::Hover => theme::HOVER, State::Pressed => theme::PRESSED, _ => return };
    window.paint_quad(quad(Bounds::new(gpui::point(px(r.0), px(r.1)), gpui::size(px(r.2), px(r.3))), Corners::all(px(theme::R1)), theme::c(c), Edges::default(), transparent_black(), gpui::BorderStyle::default()));
}
/// `state` then `layer`: a painted box's hover or pressed layer, if it has one now.
pub fn paint(window: &mut Window, r: (f32, f32, f32, f32)) {
    let s = state(window, r);
    layer(window, r, s);
}

/// An owner starts painting a frame: its boxes from the last one go, and the boxes painted next are its own.
pub fn frame(owner: &'static str) {
    OWNER.with(|o| o.set(owner));
    BOXES.with(|b| {
        let mut b = b.borrow_mut();
        match b.iter_mut().find(|e| e.0 == owner) { Some(e) => e.1.clear(), None => b.push((owner, Vec::new(), None)) }
    });
}
fn note(owner: &'static str, r: (f32, f32, f32, f32)) {
    if owner.is_empty() { return; }
    BOXES.with(|b| {
        let mut b = b.borrow_mut();
        match b.iter_mut().find(|e| e.0 == owner) { Some(e) => e.1.push(r), None => b.push((owner, vec![r], None)) }
    });
}
/// The pointer moved to `p`: whether it is over another of `owner`'s boxes than before (the owner repaints then).
pub fn moved(owner: &'static str, p: Point<Pixels>) -> bool {
    let p = xy(p);
    BOXES.with(|b| {
        let mut b = b.borrow_mut();
        let Some(e) = b.iter_mut().find(|e| e.0 == owner) else { return false };
        let now = e.1.iter().position(|r| inside(*r, p));
        let changed = now != e.2;
        e.2 = now;
        changed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1a, 2a: a box is Hover under the pointer, Pressed while a press that began in it is held (even with the pointer
    /// gone, a value being dragged), and Rest while a press elsewhere is held.
    #[test]
    fn a_painted_box_hovers_and_stays_pressed_while_held() {
        let r = (10.0, 10.0, 30.0, 18.0);
        assert_eq!(state_at(r, (0.0, 0.0), None), State::Rest);
        assert_eq!(state_at(r, (20.0, 15.0), None), State::Hover);
        assert_eq!(state_at(r, (200.0, -50.0), Some((20.0, 15.0))), State::Pressed, "held while the drag goes on");
        assert_eq!(state_at(r, (20.0, 15.0), Some((300.0, 15.0))), State::Rest, "another box is held");
    }

    #[test]
    fn moving_onto_another_box_asks_for_a_repaint() {
        frame("t");
        note("t", (0.0, 0.0, 10.0, 10.0));
        note("t", (20.0, 0.0, 10.0, 10.0));
        let at = |x: f32| gpui::point(px(x), px(5.0));
        assert!(moved("t", at(5.0)), "onto the first");
        assert!(!moved("t", at(6.0)), "still on it");
        assert!(moved("t", at(25.0)), "onto the second");
        assert!(moved("t", at(15.0)), "off both");
        assert!(!moved("t", at(16.0)));
    }
}
