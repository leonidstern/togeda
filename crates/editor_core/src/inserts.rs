//! A track's inserts in its header (web ui/Inserts.tsx, Pro Tools' Edit window): one line per plug-in or rack, in the
//! order they play, each with its on/off square and its full name. They sit under the knobs and the automation picker,
//! across the header, and the header grows to fit them all (web main.tsx `autoHeight`): no "+N", no summary.
//! Geometry is relative to the header's top-left.
use project::types::{Song, Track};
use std::collections::HashMap;

/// Left edge and width of the lines, first line's top, line height and the gap between lines (px). The first line sits
/// under the picker (it ends at 62 px).
pub const X: f32 = 10.0;
pub const W: f32 = 240.0;
pub const Y0: f32 = 64.0;
pub const H: f32 = 16.0;
pub const GAP: f32 = 2.0;
/// Room under the last line.
pub const PAD: f32 = 2.0;
/// The on/off square at a line's left, and where the name starts.
pub const SQUARE: f32 = 8.0;
pub const NAME_X: f32 = 16.0;

/// One thing in the chain: a plug-in, or a rack standing for its plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit { pub key: String, pub name: String, pub off: bool, pub rack: bool }

/// One drawn line: an insert (a rack's key starts with `rack:`).
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub unit: String, pub name: String, pub off: bool, pub rack: bool }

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

/// Every insert as a line, in play order.
pub fn lines(t: &Track) -> Vec<Line> {
    units(t).into_iter().map(|u| Line { unit: u.key, name: u.name, off: u.off, rack: u.rack }).collect()
}

/// A header's height for `n` inserts: the default `base`, or what the lines need when that is more.
pub fn height(base: f32, n: usize) -> f32 {
    if n == 0 { base } else { base.max(Y0 + n as f32 * (H + GAP) + PAD) }
}

/// The key Main's number of inserts goes under in `counts` (the mixer's `MAIN_ID`).
pub const MAIN_KEY: &str = "master";

/// Each track's number of inserts by id, Main's under `MAIN_KEY`, for the rows' heights (tracks with none are left out).
pub fn counts(song: &Song) -> HashMap<String, usize> { counts_of(&song.tracks, song.main.as_ref()) }
fn counts_of(tracks: &[Track], main: Option<&Track>) -> HashMap<String, usize> {
    let main = main.into_iter().map(|t| (MAIN_KEY.to_string(), units(t).len()));
    tracks.iter().map(|t| (t.id.clone(), units(t).len())).chain(main).filter(|(_, n)| *n > 0).collect()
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

/// The buttons above the headers (Headers.tsx `topButton`): "+ Audio", "+ MIDI" and "+ Video" in the corner left of the ruler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Add { Audio, Midi, Video }
pub const ADD_X: f32 = 10.0;
pub const ADD_Y: f32 = 10.0;
pub const ADD_W: f32 = 56.0;
pub const ADD_H: f32 = 22.0;
pub const ADD_GAP: f32 = 4.0;
pub const ADD: [(Add, &str); 3] = [(Add::Audio, "+ Audio"), (Add::Midi, "+ MIDI"), (Add::Video, "+ Video")];

/// A button's rectangle (x, y, w, h) in a corner whose top-left is (x, y).
pub fn add_rect(x: f32, y: f32, i: usize) -> (f32, f32, f32, f32) { (x + ADD_X + i as f32 * (ADD_W + ADD_GAP), y + ADD_Y, ADD_W, ADD_H) }

/// The info bar's words for a button (web data-info).
pub fn add_words(a: Add) -> &'static str {
    match a {
        Add::Audio => "New Audio Track: for recordings and audio files",
        Add::Midi => "New MIDI Track: for notes, the piano roll and an instrument plug-in (Cmd+Option+Shift+T)",
        Add::Video => "Add Video: the cut to score to (.mp4, .mov, .m4v), played in the picture window",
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
        assert_eq!(add_at(ADD_X + 2.0 * (ADD_W + ADD_GAP) + 3.0, ADD_Y + 3.0), Some(Add::Video));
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
    fn every_insert_is_a_line_and_the_header_grows() {
        let t = track(vec![slot("a", "A", "", None), slot("b", "B", "", None), slot("c", "C", "", None)]);
        let l = lines(&t);
        assert_eq!(l.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert_eq!(height(64.0, 0), 64.0);
        assert_eq!(height(64.0, 1), 84.0, "one insert already needs more than the default");
        assert_eq!(height(64.0, 3), Y0 + 3.0 * (H + GAP) + PAD);
        assert!(height(64.0, 3) > height(64.0, 2));
        // the last line ends inside the header
        let r = rect(0.0, 0.0, 2);
        assert!(r.1 + r.3 <= height(64.0, 3));
    }
    #[test]
    fn counts_include_main_and_skip_empty_chains() {
        let mut tracks = vec![Track { id: "t1".into(), fx: vec![slot("a", "A", "", None), slot("b", "B", "", Some("r"))], ..Default::default() }, Track { id: "t2".into(), ..Default::default() }];
        tracks[0].racks.push(FxRack { id: "r".into(), name: "Bus".into(), bypass: false, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() });
        let main = Track { id: "m".into(), fx: vec![slot("x", "X", "", None)], ..Default::default() };
        let c = counts_of(&tracks, Some(&main));
        assert_eq!((c.get("t1"), c.get("t2"), c.get(MAIN_KEY)), (Some(&2), None, Some(&1)));
    }
    #[test]
    fn hits_find_the_line_and_the_square() {
        assert_eq!(hit(X + 3.0, Y0 + 2.0, 2), Some((0, true)));
        assert_eq!(hit(X + 40.0, Y0 + H + GAP + 2.0, 2), Some((1, false)));
        assert_eq!(hit(X + 40.0, Y0 + H + 1.0, 2), None); // the gap
        assert_eq!(hit(X + 40.0, Y0 + 2.0 * (H + GAP) + 1.0, 2), None);
        assert_eq!(hit(X - 1.0, Y0 + 2.0, 2), None);
    }
}
