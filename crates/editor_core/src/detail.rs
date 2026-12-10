//! The Detail View's bar (web ui/Bottom.tsx): which side it shows, Clip or Track, and the zoom a clip asks for.
//! Clip View and Track View are one switch per person; picking a clip shows the Clip side, picking a track (with
//! no clip) the Track side, and the person's own click on the switch wins until the picks change again.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View { Clip, #[default] Track }

impl View {
    pub fn code(self) -> &'static str { match self { View::Clip => "clip", View::Track => "track" } }
    pub fn from_code(s: &str) -> View { if s == "clip" { View::Clip } else { View::Track } }
}

/// What the person has picked: the open clip (first selected) and the selected track.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Picks { pub clip: Option<String>, pub track: Option<String> }

/// The side to show after the picks went from `was` to `now`, `cur` being what shows now.
pub fn follow(was: &Picks, now: &Picks, cur: View) -> View {
    if was.clip != now.clip { return if now.clip.is_some() { View::Clip } else { View::Track }; }
    if was.track != now.track && now.clip.is_none() { return View::Track; }
    cur
}

/// The Detail View's height to start with (Leo 2026-10-28), and the least it shrinks to: its bar and a few rows.
pub const HEIGHT: f32 = 304.0;
pub const HEIGHT_MIN: f32 = 140.0;
/// What a drag on its top edge leaves above it: the toolbar, the ruler, a track and the info bar.
pub const ROOM_ABOVE: f32 = 280.0;

/// The Detail View's height in a window `window_h` tall when the person wants `want` (Live's splitter): between the
/// least and what leaves the timeline its ruler and a track; in a short window the least wins.
pub fn clamp_height(want: f32, window_h: f32) -> f32 {
    let want = if want.is_finite() { want } else { HEIGHT };
    want.min(window_h - ROOM_ABOVE).max(HEIGHT_MIN).round()
}

/// A double-click on the edge: all the room there is, or back to the height it starts with.
pub fn toggle_height(now: f32, window_h: f32) -> f32 {
    let full = clamp_height(window_h, window_h);
    if now + 1.0 < full { full } else { clamp_height(HEIGHT, window_h) }
}

/// The beats a Zoom to Clip shows for a clip from `start` to `end`: the clip with a little air each side.
pub fn zoom_range(start: f64, end: f64) -> (f64, f64) {
    let len = (end - start).max(1.0);
    let pad = len * 0.02;
    ((start - pad).max(0.0), end.max(start + 1.0) + pad)
}

/// The Detail View's height as this window holds it, per project key: what was read or kept, and while a drag shows a
/// height not kept yet, the one from before it, so letting go without keeping goes back to exactly that (never a
/// shared fallback another project changed meanwhile).
#[derive(Clone, Debug, Default)]
pub struct HeightCache { now: Option<(String, f32)>, before: Option<Option<(String, f32)>> }

impl HeightCache {
    /// The height held for `key`, if any (else the caller reads the saved one and `fill`s it).
    pub fn get(&self, key: &str) -> Option<f32> { self.now.as_ref().filter(|(k, _)| k == key).map(|(_, h)| *h) }
    /// A height read from the saved settings.
    pub fn fill(&mut self, key: &str, h: f32) { self.now = Some((key.to_string(), h)); }
    /// A drag shows `h`; the first one remembers what was there.
    pub fn show(&mut self, key: &str, h: f32) {
        if self.before.is_none() { self.before = Some(self.now.clone()); }
        self.now = Some((key.to_string(), h));
    }
    /// A drag let go and kept.
    pub fn keep(&mut self, key: &str, h: f32) { self.before = None; self.now = Some((key.to_string(), h)); }
    /// A drag let go without keeping: back to the height from before it.
    pub fn forget(&mut self) { if let Some(was) = self.before.take() { self.now = was; } }
}

/// The Clip View's name field: about as wide as `chars` letters of its 14 px text, between 160 and 480 px, so a
/// real file name shows whole where the bar has room (a longer one scrolls while typed in).
pub fn name_field_w(chars: usize) -> f32 { (chars as f32 * 6.6 + 32.0).clamp(160.0, 480.0) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_drag_not_kept_goes_back_to_the_height_from_before_it() {
        let mut c = HeightCache::default();
        c.fill("p", 304.0); // read from the shared fallback, which another project may change later
        c.show("p", 380.0);
        c.show("p", 420.0);
        assert_eq!(c.get("p"), Some(420.0));
        c.forget();
        assert_eq!(c.get("p"), Some(304.0), "held, not read again from a fallback that moved");
        c.show("p", 500.0);
        c.keep("p", 500.0);
        c.forget();
        assert_eq!(c.get("p"), Some(500.0), "a kept drag stays");
    }
    fn p(c: Option<&str>, t: Option<&str>) -> Picks { Picks { clip: c.map(Into::into), track: t.map(Into::into) } }
    #[test]
    fn a_drag_keeps_the_detail_view_between_its_least_and_the_timelines_room() {
        assert_eq!(clamp_height(500.0, 1000.0), 500.0);
        assert_eq!(clamp_height(900.0, 1000.0), 720.0, "the ruler and a track stay above it");
        assert_eq!(clamp_height(20.0, 1000.0), HEIGHT_MIN);
        assert_eq!(clamp_height(500.0, 300.0), HEIGHT_MIN, "a short window still shows the bar and a few rows");
        assert_eq!(clamp_height(f32::NAN, 1000.0), HEIGHT);
    }
    #[test]
    fn a_double_click_on_the_edge_fills_the_room_and_goes_back() {
        assert_eq!(toggle_height(HEIGHT, 1000.0), 720.0);
        assert_eq!(toggle_height(720.0, 1000.0), HEIGHT);
        assert_eq!(toggle_height(500.0, 1000.0), 720.0);
    }
    #[test]
    fn a_picked_clip_shows_clip_view() {
        assert_eq!(follow(&p(None, Some("t")), &p(Some("c"), Some("t")), View::Track), View::Clip);
    }
    #[test]
    fn a_picked_track_shows_track_view() {
        assert_eq!(follow(&p(None, Some("a")), &p(None, Some("b")), View::Clip), View::Track);
        assert_eq!(follow(&p(Some("c"), Some("a")), &p(None, Some("a")), View::Clip), View::Track);
    }
    #[test]
    fn nothing_new_keeps_the_persons_switch() {
        assert_eq!(follow(&p(Some("c"), Some("a")), &p(Some("c"), Some("a")), View::Track), View::Track);
        assert_eq!(follow(&p(Some("c"), Some("a")), &p(Some("c"), Some("b")), View::Track), View::Track);
    }
    #[test]
    fn zoom_has_air() {
        let (s, e) = zoom_range(16.0, 32.0);
        assert!(s < 16.0 && e > 32.0);
        assert_eq!(zoom_range(0.0, 8.0).0, 0.0);
    }
    #[test]
    fn the_clip_name_field_grows_with_the_name_within_its_bounds() {
        assert_eq!(super::name_field_w(4), 160.0);
        assert!(super::name_field_w(30) > 200.0);
        assert_eq!(super::name_field_w(200), 480.0);
    }
}
