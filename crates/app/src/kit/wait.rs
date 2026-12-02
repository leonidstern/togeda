//! Waits that don't blink (Vercel's guidelines: a wait shows after 150 ms and, once shown, stays at least 400 ms, so a
//! fast one never flashes for a frame), and the working mark of a pending button (UI SDK Button: the word stays, a
//! mark says it's working). Motion stops with Reduce Motion (GPUI's animations read `App::reduce_motion`).
use super::theme;
use gpui::{Animation, AnimationExt, AnyElement, ElementId, Window, div, prelude::*, px, relative};
use std::time::{Duration, Instant};

/// How long a wait goes unseen, and how long it stays once seen.
pub const SHOW_AFTER: Duration = Duration::from_millis(150);
pub const STAY_AT_LEAST: Duration = Duration::from_millis(400);

/// One wait's look over time: `busy` is whether the work still runs, called each frame (or on each change).
#[derive(Clone, Debug, Default)]
pub struct Wait { began: Option<Instant>, shown: Option<Instant> }

impl Wait {
    /// Whether the wait shows now. Pure in `now`, so tests drive the clock.
    pub fn show(&mut self, busy: bool, now: Instant) -> bool {
        if busy && self.began.is_none() { self.began = Some(now); }
        let Some(began) = self.began else { return false };
        if let Some(shown) = self.shown {
            if busy || now < shown + STAY_AT_LEAST { return true; }
            *self = Wait::default();
            return false;
        }
        if !busy { *self = Wait::default(); return false; }
        if now >= began + SHOW_AFTER { self.shown = Some(now); return true; }
        false
    }
    /// When to look again for the look to change (None: nothing waits on the clock).
    pub fn next(&self, now: Instant) -> Option<Duration> {
        match (self.began, self.shown) {
            (Some(b), None) => Some((b + SHOW_AFTER).saturating_duration_since(now)),
            (_, Some(s)) => Some((s + STAY_AT_LEAST).saturating_duration_since(now)),
            _ => None,
        }
    }
}

/// A pending button's mark: a short line running along its bottom edge (still with Reduce Motion).
pub fn bar(id: ElementId, _: &mut Window) -> AnyElement {
    div().absolute().left_0().right_0().bottom_0().h(px(theme::LINE_W)).overflow_hidden().child(
        div().id(id).absolute().top_0().h_full().w(relative(0.3)).bg(theme::ca(theme::WHITE, 0.6))
            .with_animation("kit-wait", Animation::new(Duration::from_millis(900)).repeat(), |d, t| d.left(relative(t * 0.7))),
    ).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_short_wait_never_shows() {
        let t0 = Instant::now();
        let mut w = Wait::default();
        assert!(!w.show(true, t0));
        assert!(!w.show(true, t0 + Duration::from_millis(100)));
        assert!(!w.show(false, t0 + Duration::from_millis(120)));
    }
    #[test]
    fn a_shown_wait_stays_at_least_400_ms() {
        let t0 = Instant::now();
        let mut w = Wait::default();
        assert!(!w.show(true, t0));
        assert!(w.show(true, t0 + Duration::from_millis(150)));
        assert!(w.show(false, t0 + Duration::from_millis(200)), "done after 50 ms on screen: it stays");
        assert!(w.show(false, t0 + Duration::from_millis(549)));
        assert!(!w.show(false, t0 + Duration::from_millis(550)));
    }
    #[test]
    fn it_says_when_to_look_again() {
        let t0 = Instant::now();
        let mut w = Wait::default();
        w.show(true, t0);
        assert_eq!(w.next(t0), Some(SHOW_AFTER));
        assert_eq!(Wait::default().next(t0), None);
    }
}
