//! A track's inserts in its header (web ui/Inserts.tsx, Pro Tools' Edit window): one line per plug-in or rack, in the
//! order they play, each with its on/off square and name; when they don't all fit the last line says how many more.
//! Geometry is relative to the header's top-left; the header is `TRACK_H` tall and the lines sit right of the knobs.
use project::types::Track;

/// Left edge, width, first line's top, line height and the gap between lines (px).
pub const X: f32 = 160.0;
pub const W: f32 = 92.0;
pub const Y0: f32 = 27.0;
pub const H: f32 = 16.0;
pub const GAP: f32 = 2.0;
/// The on/off square at a line's left, and where the name starts.
pub const SQUARE: f32 = 8.0;
pub const NAME_X: f32 = 16.0;

/// One thing in the chain: a plug-in, or a rack standing for its plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit { pub key: String, pub name: String, pub off: bool, pub rack: bool }

/// One drawn line: an insert, or "N more".
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub unit: Option<String>, pub name: String, pub off: bool, pub rack: bool }

/// The plug-in's name without its maker in front or a format at the end ("FabFilter Pro-Q 4 (Mono)" is Pro-Q 4).
pub fn insert_name(name: &str, vendor: &str) -> String {
    let mut n = name.trim().to_string();
    if !vendor.is_empty() && n.to_lowercase().starts_with(&format!("{} ", vendor.to_lowercase())) { n = n[vendor.len() + 1..].trim_start().to_string(); }
    let low = n.to_lowercase();
    for suffix in [" (mono)", " (stereo)", " (m)", " (s)", " (m/s)", " (s/m)", " vst3", " vst", " au", " clap", " x64"] {
        if low.ends_with(suffix) { n.truncate(n.len() - suffix.len()); break; }
    }
    if n.is_empty() { name.to_string() } else { n }
}

/// The chain as units: a rack's neighbors in the chain are one unit (model `units`). A VCA has no plug-ins.
pub fn units(t: &Track) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![];
    if t.vca { return out; }
    for s in &t.fx {
        let rack = s.rack.as_ref().and_then(|id| t.racks.iter().find(|r| &r.id == id));
        match rack {
            Some(r) => {
                let key = format!("rack:{}", r.id);
                if out.last().is_none_or(|u| u.key != key) { out.push(Unit { key, name: r.name.clone(), off: r.bypass, rack: true }); }
            }
            None => out.push(Unit { key: s.key.clone(), name: insert_name(&s.name, &s.vendor), off: s.bypass, rack: false }),
        }
    }
    out
}

/// How many lines fit in a header `h` tall: the automation picker takes the bottom 20 px of the right column, so one.
pub fn room(h: f32) -> usize { usize::from(h >= Y0 + H + 20.0) }

/// The lines for `room` of them: all the inserts, or the first ones and a last line "N more".
pub fn lines(t: &Track, room: usize) -> Vec<Line> {
    let all = units(t);
    let line = |u: &Unit| Line { unit: Some(u.key.clone()), name: u.name.clone(), off: u.off, rack: u.rack };
    if all.len() <= room { return all.iter().map(line).collect(); }
    if room == 0 { return vec![]; }
    // One line only: the first insert and how many follow it.
    if room == 1 { let first = &all[0]; return vec![Line { unit: Some(first.key.clone()), name: format!("{} +{}", first.name, all.len() - 1), off: first.off, rack: first.rack }]; }
    let shown = room - 1;
    let mut v: Vec<Line> = all.iter().take(shown).map(line).collect();
    v.push(Line { unit: None, name: format!("{} more", all.len() - shown), off: false, rack: false });
    v
}

/// A line's rectangle (x, y, w, h) in a header whose top-left is (x, y).
pub fn rect(x: f32, y: f32, i: usize) -> (f32, f32, f32, f32) { (x + X, y + Y0 + i as f32 * (H + GAP), W, H) }

/// What a press at (px, py), relative to the header's top-left, lands on: the line, and whether it was the square.
pub fn hit(px: f32, py: f32, n: usize) -> Option<(usize, bool)> {
    if px < X || px >= X + W || py < Y0 { return None; }
    let i = ((py - Y0) / (H + GAP)).floor() as usize;
    if i >= n || (py - Y0) - i as f32 * (H + GAP) >= H { return None; }
    Some((i, px - X < NAME_X))
}

/// The buttons above the headers (Headers.tsx `topButton`): "+ Audio" and "+ MIDI" in the corner left of the ruler.
/// The web's "+ Video" has no native picture flow yet, so the track count stands where it would.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Add { Audio, Midi }
pub const ADD_X: f32 = 10.0;
pub const ADD_Y: f32 = 10.0;
pub const ADD_W: f32 = 56.0;
pub const ADD_H: f32 = 22.0;
pub const ADD_GAP: f32 = 4.0;
pub const ADD: [(Add, &str); 2] = [(Add::Audio, "+ Audio"), (Add::Midi, "+ MIDI")];

/// A button's rectangle (x, y, w, h) in a corner whose top-left is (x, y).
pub fn add_rect(x: f32, y: f32, i: usize) -> (f32, f32, f32, f32) { (x + ADD_X + i as f32 * (ADD_W + ADD_GAP), y + ADD_Y, ADD_W, ADD_H) }

/// The info bar's words for a button (web data-info).
pub fn add_words(a: Add) -> &'static str {
    match a {
        Add::Audio => "New Audio Track: for recordings and audio files",
        Add::Midi => "New MIDI Track: for notes, the piano roll and an instrument plug-in (Cmd+Option+Shift+T)",
    }
}

/// The button under (px, py), relative to the corner's top-left.
pub fn add_at(px: f32, py: f32) -> Option<Add> {
    ADD.iter().enumerate().find(|(i, _)| { let r = add_rect(0.0, 0.0, *i); px >= r.0 && px < r.0 + r.2 && py >= r.1 && py < r.1 + r.3 }).map(|(_, (a, _))| *a)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_corner_buttons_are_found() {
        use super::*;
        assert_eq!(add_at(ADD_X + 3.0, ADD_Y + 3.0), Some(Add::Audio));
        assert_eq!(add_at(ADD_X + ADD_W + ADD_GAP + 3.0, ADD_Y + 3.0), Some(Add::Midi));
        assert_eq!(add_at(ADD_X + ADD_W + 1.0, ADD_Y + 3.0), None); // the gap
        assert_eq!(add_at(ADD_X + 3.0, 2.0), None);
    }
    use super::*;
    use project::types::{FxRack, FxSlot};

    fn slot(key: &str, name: &str, vendor: &str, rack: Option<&str>) -> FxSlot {
        FxSlot { key: key.into(), name: name.into(), vendor: vendor.into(), rack: rack.map(String::from), ..Default::default() }
    }
    fn track(fx: Vec<FxSlot>) -> Track { Track { fx, ..Default::default() } }

    #[test]
    fn names_lose_the_maker_and_format() {
        assert_eq!(insert_name("FabFilter Pro-Q 4 (Mono)", "FabFilter"), "Pro-Q 4");
        assert_eq!(insert_name("Omnisphere", ""), "Omnisphere");
        assert_eq!(insert_name("Valhalla", "Valhalla"), "Valhalla");
    }
    #[test]
    fn a_rack_is_one_unit() {
        let mut t = track(vec![slot("a", "EQ", "", None), slot("b", "Comp", "", Some("r")), slot("c", "Sat", "", Some("r")), slot("d", "Lim", "", None)]);
        t.racks.push(FxRack { id: "r".into(), name: "Bus".into(), bypass: true, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() });
        let u = units(&t);
        assert_eq!(u.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(), ["EQ", "Bus", "Lim"]);
        assert!(u[1].off && u[1].rack);
    }
    #[test]
    fn what_does_not_fit_becomes_n_more() {
        let t = track(vec![slot("a", "A", "", None), slot("b", "B", "", None), slot("c", "C", "", None)]);
        assert_eq!(lines(&t, 3).len(), 3);
        let l = lines(&t, 2);
        assert_eq!((l[0].name.as_str(), l[1].name.as_str(), l[1].unit.clone()), ("A", "2 more", None));
        assert_eq!(lines(&t, 1)[0].name, "A +2");
        assert!(lines(&t, 0).is_empty());
    }
    #[test]
    fn a_64_px_header_has_one_line() { assert_eq!(room(64.0), 1); assert_eq!(room(40.0), 0); }
    #[test]
    fn hits_find_the_line_and_the_square() {
        assert_eq!(hit(X + 3.0, Y0 + 2.0, 2), Some((0, true)));
        assert_eq!(hit(X + 40.0, Y0 + H + GAP + 2.0, 2), Some((1, false)));
        assert_eq!(hit(X + 40.0, Y0 + H + 1.0, 2), None); // the gap
        assert_eq!(hit(X + 40.0, Y0 + 2.0 * (H + GAP) + 1.0, 2), None);
        assert_eq!(hit(X - 1.0, Y0 + 2.0, 2), None);
    }
}
