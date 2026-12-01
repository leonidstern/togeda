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

/// The beats a Zoom to Clip shows for a clip from `start` to `end`: the clip with a little air each side.
pub fn zoom_range(start: f64, end: f64) -> (f64, f64) {
    let len = (end - start).max(1.0);
    let pad = len * 0.02;
    ((start - pad).max(0.0), end.max(start + 1.0) + pad)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(c: Option<&str>, t: Option<&str>) -> Picks { Picks { clip: c.map(Into::into), track: t.map(Into::into) } }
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
}
