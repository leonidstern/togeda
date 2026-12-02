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
pub struct Unit { pub key: String, pub name: String, pub off: bool, pub rack: bool, pub count: usize }

/// The key of the "+" line under a track's inserts.
pub const PLUS: &str = "+";

/// One drawn line: an insert (a rack's key starts with `rack:`), or the "+" line (`plus`) that adds a plug-in.
/// `tag` is what the app says at the line's right end (Inserts.tsx): its latency in ms, or a rack's plug-in count, or
/// a status word (`warn`) when the plug-in isn't running.
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub unit: String, pub name: String, pub off: bool, pub rack: bool, pub plus: bool, pub tag: Option<String>, pub warn: bool }

/// A plug-in's latency as the line says it: `samples` at the engine's 48 kHz (latency.ts fmtLatency).
pub fn fmt_latency(samples: f64) -> String { format!("{:.1} ms", samples / 48000.0 * 1000.0) }

/// The word for a plug-in the app can't run (Inserts.tsx STATUS); None while it loads or runs.
pub fn status_word(status: &str) -> Option<&'static str> {
    match status {
        "ok" | "loading" | "" => None,
        "missing" => Some("Missing"),
        "failed" => Some("Failed"),
        "limit" => Some("Too many"),
        "crashed" => Some("Crashed"),
        _ => Some("Not running"),
    }
}

impl Line {
    /// Says what the app reports of this plug-in: a status word in warning color, else its latency while it is on.
    /// `status` is the app's word and the plug-in's latency in samples.
    pub fn report(&mut self, status: Option<(&str, f64)>) {
        let Some((st, latency)) = status else { return };
        if let Some(w) = status_word(st) { self.tag = Some(w.to_string()); self.warn = true; }
        else if st == "ok" && !self.off && latency > 0.0 { self.tag = Some(fmt_latency(latency)); }
    }
}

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
                match out.last_mut() {
                    Some(u) if u.key == key => u.count += 1,
                    _ => out.push(Unit { key, name: r.name.clone(), off: r.bypass, rack: true, count: 1 }),
                }
            }
            None => out.push(Unit { key: s.key.clone(), name: insert_name(&s.name, &s.vendor), off: s.bypass, rack: false, count: 1 }),
        }
    }
    out
}

/// Every insert as a line, in play order, then the "+" line that adds a plug-in (a track with none shows no lines at
/// all, so its header keeps its height; a VCA has no plug-ins).
pub fn lines(t: &Track) -> Vec<Line> {
    let mut v: Vec<Line> = units(t).into_iter()
        .map(|u| Line { tag: u.rack.then(|| u.count.to_string()), unit: u.key, name: u.name, off: u.off, rack: u.rack, plus: false, warn: false })
        .collect();
    if !v.is_empty() { v.push(Line { unit: PLUS.into(), name: "+".into(), off: false, rack: false, plus: true, tag: None, warn: false }); }
    v
}

/// The inserts among the lines (without the "+").
pub fn inserts_in(lines: &[Line]) -> &[Line] { &lines[..lines.iter().take_while(|l| !l.plus).count()] }

/// Where a dragged insert would go: before the insert whose middle is below `rel_y` (relative to the header's top),
/// or after the last one. `n` counts the inserts, not the "+" line.
pub fn place_at(rel_y: f32, n: usize) -> usize {
    (0..n).filter(|i| Y0 + *i as f32 * (H + GAP) + H / 2.0 < rel_y).count()
}

/// The y (relative to the header) of the 1 px line that shows `place`: in the gap above that insert, or under the last.
pub fn place_line_y(place: usize) -> f32 { Y0 + place as f32 * (H + GAP) - GAP / 2.0 }

/// The chain index a drop at `place` (among `track`'s units) goes to: where that unit's first plug-in is, else the end.
pub fn chain_index(t: &Track, place: usize) -> usize {
    match units(t).get(place) {
        Some(u) => t.fx.iter().position(|s| match u.key.strip_prefix("rack:") { Some(r) => s.rack.as_deref() == Some(r), None => s.key == u.key }).unwrap_or(t.fx.len()),
        None => t.fx.len(),
    }
}

/// What one drop of `unit` from `from` onto `to` does: it moves within a chain, moves across, or (Option) copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop { Within, Move, Copy }
pub fn drop_kind(from: &str, to: &str, alt: bool) -> Drop {
    if alt { Drop::Copy } else if from == to { Drop::Within } else { Drop::Move }
}

/// The chain index to give `Editor::place_unit` for a drop within one chain: the slots of the moving unit that sit
/// before the drop no longer count (they have left the chain it counts in).
pub fn within_index(t: &Track, unit: &str, chain_at: usize) -> usize {
    let moving = |s: &project::types::FxSlot| match unit.strip_prefix("rack:") { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit };
    chain_at - t.fx[..chain_at.min(t.fx.len())].iter().filter(|s| moving(s)).count()
}

/// Why `unit` of `from`'s chain can't go onto `to` across tracks or as a copy (the rules of adding an instrument): an
/// instrument goes only on a MIDI track, and one at most. None when it may go (effects always may).
pub fn refused(from: &Track, unit: &str, to: &Track) -> Option<String> {
    let moving = |s: &project::types::FxSlot| match unit.strip_prefix("rack:") { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit };
    let inst = from.fx.iter().find(|s| s.inst && moving(s))?;
    if !to.midi { return Some(format!("{} is an instrument: put it on a MIDI track.", inst.name)); }
    if to.fx.iter().any(|s| s.inst) { return Some(format!("{} has an instrument already: swap it, or add another MIDI track.", to.name)); }
    None
}

/// A header's height for `n` inserts: the default `base`, or what the lines need when that is more.
pub fn height(base: f32, n: usize) -> f32 {
    if n == 0 { base } else { base.max(Y0 + n as f32 * (H + GAP) + PAD) }
}

/// The key Main's number of inserts goes under in `counts` (the mixer's `MAIN_ID`).
pub const MAIN_KEY: &str = "master";

/// Each track's number of lines (its inserts and the "+") by id, Main's under `MAIN_KEY`, for the rows' heights (tracks with none are left out).
pub fn counts(song: &Song) -> HashMap<String, usize> { counts_of(&song.tracks, song.main.as_ref()) }
fn counts_of(tracks: &[Track], main: Option<&Track>) -> HashMap<String, usize> {
    let lines = |t: &Track| lines(t).len();
    let main = main.into_iter().map(|t| (MAIN_KEY.to_string(), lines(t)));
    tracks.iter().map(|t| (t.id.clone(), lines(t))).chain(main).filter(|(_, n)| *n > 0).collect()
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
    fn an_instrument_moves_only_to_a_midi_track_without_one() {
        let inst = |k: &str| FxSlot { inst: true, ..slot(k, "Omnisphere", "", None) };
        let keys = Track { id: "k".into(), name: "Keys".into(), midi: true, fx: vec![inst("o"), slot("e", "EQ", "", None)], ..Default::default() };
        let bass = Track { id: "b".into(), name: "Bass".into(), midi: true, fx: vec![inst("p")], ..Default::default() };
        let empty = Track { id: "m".into(), name: "Pad".into(), midi: true, ..Default::default() };
        let audio = Track { id: "a".into(), name: "Vox".into(), ..Default::default() };
        assert_eq!(refused(&keys, "o", &audio).as_deref(), Some("Omnisphere is an instrument: put it on a MIDI track."));
        assert_eq!(refused(&keys, "o", &bass).as_deref(), Some("Bass has an instrument already: swap it, or add another MIDI track."));
        assert_eq!(refused(&keys, "o", &keys).as_deref(), Some("Keys has an instrument already: swap it, or add another MIDI track."), "a copy in its own chain");
        assert_eq!(refused(&keys, "o", &empty), None);
        assert_eq!(refused(&keys, "e", &audio), None, "effects go anywhere");
        let mut racked = keys.clone();
        racked.fx[0].rack = Some("r".into());
        assert!(refused(&racked, "rack:r", &audio).is_some(), "a rack holding the instrument");
    }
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
        assert_eq!(l.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "+"]);
        assert!(l[3].plus && !l[2].plus);
        assert_eq!(inserts_in(&l).len(), 3);
        assert!(lines(&track(vec![])).is_empty(), "no plug-ins, no lines: the header keeps its height");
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
        assert_eq!((c.get("t1"), c.get("t2"), c.get(MAIN_KEY)), (Some(&3), None, Some(&2)), "the \"+\" line counts");
    }
    #[test]
    fn hits_find_the_line_and_the_square() {
        assert_eq!(hit(X + 3.0, Y0 + 2.0, 2), Some((0, true)));
        assert_eq!(hit(X + 40.0, Y0 + H + GAP + 2.0, 2), Some((1, false)));
        assert_eq!(hit(X + 40.0, Y0 + H + 1.0, 2), None); // the gap
        assert_eq!(hit(X + 40.0, Y0 + 2.0 * (H + GAP) + 1.0, 2), None);
        assert_eq!(hit(X - 1.0, Y0 + 2.0, 2), None);
    }

    #[test]
    fn a_line_says_its_latency_or_why_it_is_not_running() {
        let mut t = track(vec![slot("a", "A", "", None), slot("b", "B", "", None), slot("c", "C", "", Some("r"))]);
        t.racks.push(FxRack { id: "r".into(), name: "Bus".into(), bypass: false, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() });
        let mut l = lines(&t);
        assert_eq!(l[2].tag.as_deref(), Some("1"), "a rack says how many plug-ins it holds");
        l[0].report(Some(("ok", 480.0)));
        assert_eq!((l[0].tag.as_deref(), l[0].warn), (Some("10.0 ms"), false));
        l[1].report(Some(("ok", 0.0)));
        assert_eq!(l[1].tag, None, "no latency, nothing said");
        l[1].report(Some(("missing", 0.0)));
        assert_eq!((l[1].tag.as_deref(), l[1].warn), (Some("Missing"), true));
        let mut off = l[0].clone();
        off.tag = None; off.off = true;
        off.report(Some(("ok", 480.0)));
        assert_eq!(off.tag, None, "an insert that is off adds no delay");
        assert_eq!(status_word("loading"), None);
        assert_eq!(status_word("stopped"), Some("Not running"));
    }
    #[test]
    fn a_drop_goes_before_the_line_whose_middle_is_below() {
        assert_eq!(place_at(Y0 + 1.0, 3), 0);
        assert_eq!(place_at(Y0 + H / 2.0 + 1.0, 3), 1);
        assert_eq!(place_at(Y0 + 2.0 * (H + GAP) + H, 3), 3);
        assert_eq!(place_at(0.0, 3), 0);
        assert!(place_line_y(1) < place_line_y(2));
    }
    #[test]
    fn the_chain_index_follows_racks_and_the_end() {
        let mut t = track(vec![slot("a", "A", "", None), slot("b", "B", "", Some("r")), slot("c", "C", "", Some("r")), slot("d", "D", "", None)]);
        t.racks.push(FxRack { id: "r".into(), name: "Bus".into(), bypass: false, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() });
        assert_eq!((chain_index(&t, 0), chain_index(&t, 1), chain_index(&t, 2), chain_index(&t, 3)), (0, 1, 3, 4));
        // Dropping A after the rack (before D): A has left the chain, so one slot less counts before it.
        assert_eq!(within_index(&t, "a", chain_index(&t, 2)), 2);
        assert_eq!(within_index(&t, "rack:r", chain_index(&t, 2)), 1);
        assert_eq!(drop_kind("t1", "t1", false), Drop::Within);
        assert_eq!(drop_kind("t1", "t2", false), Drop::Move);
        assert_eq!(drop_kind("t1", "t1", true), Drop::Copy);
    }
}
