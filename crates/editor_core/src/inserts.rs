//! A track's inserts in its header (web ui/Inserts.tsx, Pro Tools' Edit window): one line per plug-in or rack, in the
//! order they play, each with its on/off square and its full name, under the name line and left of the number, S and
//! the volume and pan boxes. Then "+ Add Plug-in" (or "+" under plug-ins), and the lines saying where the sound goes
//! next (Output, a feedback loop, the mix group, the VCA, Input). The header grows to fit its plug-ins
//! and those lines (web main.tsx `autoHeight`); a header made shorter shows "N more in Track View" (`fit`).
//! Geometry is relative to the header's top-left.
use project::types::{Song, Track};
use std::collections::HashMap;

/// Left edge and width of the lines (the header's body), the first line's top under the name line, a line's height
/// and the gap between lines: 18 + 2, level with the boxes on the right (Leo 2026-10-28).
pub const X: f32 = crate::header::BODY_X;
pub fn w() -> f32 { crate::header::body_r() - crate::header::BODY_X }
pub const Y0: f32 = crate::header::TOP + crate::header::ROW; // under the name line (was 24 before the 3 px inset)
pub const H: f32 = 18.0;
pub const GAP: f32 = 2.0;
pub const STEP: f32 = H + GAP;
/// Main's first line sits under its loudness line; automation's pickers under the name take a line.
pub const MAIN_EXTRA: f32 = 13.0;
pub const AUTO_EXTRA: f32 = STEP;
/// The on/off square at a line's left (in a 14 px button 2 px in), and where the name starts.
pub const SQUARE: f32 = 8.0;
pub const SQUARE_X: f32 = 5.0;
pub const NAME_X: f32 = 20.0;

/// One plug-in row's box, the same on a short header's one line and a tall header's list (Leo 2026-12-04, "plugin
/// shown different depends on track header size"): H tall, the square at SQUARE_X, the name at NAME_X, as wide as
/// its name (and tag, 6 px after it) plus 6 px, never past `room`. A tall header only adds rows.
pub fn insert_w(name_w: f32, tag_w: f32, room: f32) -> f32 {
    let tag = if tag_w > 0.0 { tag_w + 6.0 } else { 0.0 };
    (NAME_X + name_w.ceil() + tag + 6.0).min(room).max(NAME_X)
}

/// One thing in the chain: a plug-in, or a rack standing for its plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit { pub key: String, pub name: String, pub off: bool, pub rack: bool, pub count: usize }

/// The key of the "+" line under a track's inserts.
pub const PLUS: &str = "+";

/// What a line is: an insert, "N more in Track View", the "+" that adds a plug-in, or a line after them (`Tail`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Insert, More, Plus, Tail }

/// One drawn line: an insert (a rack's key starts with `rack:`), the "+" line (`plus`), "N more" or a tail line.
/// `tag` is what the app says at an insert's right end (Inserts.tsx): its latency in ms, or a rack's plug-in count, or
/// a status word (`warn`) when the plug-in isn't running. A tail line's `warn` is red (a feedback loop), `off` grey (a
/// mix group that is off); its `unit` names what it is (`to`, `loop`, `mix`, `vca`, `from`).
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub unit: String, pub name: String, pub off: bool, pub rack: bool, pub plus: bool, pub tag: Option<String>, pub warn: bool, pub kind: Kind,
    /// How many line rows it takes (1: a long name is cut with "…", Leo 2026-12-03; the layout still takes 2).
    pub rows: u8 }
impl Line {
    fn new(kind: Kind, unit: &str, name: String) -> Line { Line { unit: unit.into(), name, off: false, rack: false, plus: kind == Kind::Plus, tag: None, warn: false, kind, rows: 1 } }
}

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

/// Every insert as a line, in play order (what the app reports of each is added with `Line::report`).
pub fn lines(t: &Track) -> Vec<Line> {
    units(t).into_iter()
        .map(|u| Line { tag: u.rack.then(|| u.count.to_string()), unit: u.key, name: u.name, off: u.off, rack: u.rack, plus: false, warn: false, kind: Kind::Insert, rows: 1 })
        .collect()
}

/// The lines after the inserts (Headers.tsx `tail`), in the web's order: where it plays when that isn't Main (a member
/// playing into its own group needs none, one playing past it says Main), a feedback loop, its mix group, its VCA, what it records from.
pub fn tail(song: &Song, t: &Track) -> Vec<Line> {
    let mut v = vec![];
    let name_of = |id: &str| song.tracks.iter().chain(&song.returns).find(|x| x.id == id).map(|x| x.name.clone());
    let route = song.routes.iter().find(|(id, _)| id == &t.id).map(|(_, r)| r);
    if let Some(to) = route.and_then(|r| r.to.as_deref()).filter(|to| Some(*to) != t.parent.as_deref()).and_then(name_of) {
        v.push(Line::new(Kind::Tail, "to", format!("→ {to}")));
    } else if t.parent.is_some() && route.is_some_and(|r| r.to.is_none() && r.problem.is_none()) {
        // A group member set to Output › Main plays past its group.
        v.push(Line::new(Kind::Tail, "to", "→ Main".into()));
    }
    if route.is_some_and(|r| r.problem.as_deref() == Some("loop")) {
        v.push(Line { warn: true, ..Line::new(Kind::Tail, "loop", "Loop: plays to Main".into()) });
    }
    if let Some(g) = t.mix.as_ref().and_then(|m| song.mix_groups.iter().find(|g| &g.id == m)) {
        v.push(Line { off: !g.on, ..Line::new(Kind::Tail, "mix", format!("Mix group: {}{}", g.name, if g.on { "" } else { " (off)" })) });
    }
    if let Some(vca) = t.vca_of.as_ref().and_then(|id| song.tracks.iter().find(|x| &x.id == id && x.vca)) {
        v.push(Line::new(Kind::Tail, "vca", format!("VCA: {}", vca.name)));
    }
    if let Some(from) = input_name(song, t) { v.push(Line::new(Kind::Tail, "from", format!("← {from}"))); }
    v
}
/// What a track records from, as its tail line names it: an interface pair, the microphone, or another track.
fn input_name(song: &Song, t: &Track) -> Option<String> {
    let i = t.input.as_deref()?;
    if let Some(p) = i.strip_prefix("hw:").and_then(|p| p.parse::<u32>().ok()) { return Some(crate::record::pair_name(p)); }
    if i == "mic" { return Some("Mic".into()); }
    song.tracks.iter().chain(&song.returns).find(|x| x.id == i && x.id != t.id).map(|x| x.name.clone())
}
/// The tail lines a header grows for (web `autoHeight`): Output, a loop and Input; the others show when there is room.
fn tail_grows(song: &Song, t: &Track) -> usize {
    tail(song, t).iter().filter(|l| matches!(l.unit.as_str(), "to" | "loop" | "from")).count()
}

/// How many lines fit in a header `h` px tall whose first line is `y0` down (Inserts.tsx `insertLines`).
pub fn room(h: f32, y0: f32) -> usize { ((h - y0 + GAP) / STEP).floor().max(0.0) as usize }

/// The lines a header shows in `room` lines (Inserts.tsx): the inserts, then the "+" when there is a line left for it
/// ("+ Add Plug-in" with none), then the tail. When the inserts don't all fit, the last line says how many more and
/// opens Track View. `edit`: the person can edit (no "+" otherwise); a VCA has no plug-ins and no "+".
pub fn fit(inserts: &[Line], tail: &[Line], room: usize, edit: bool, vca: bool) -> Vec<Line> {
    let ins = room.saturating_sub(tail.len());
    let all = rows(inserts);
    let fits = all <= ins;
    // The inserts that fit with a "N more" line under them (a wrapped name takes two rows).
    let shown = if fits { inserts.len() } else { (0..=inserts.len()).take_while(|k| rows(&inserts[..*k]) < ins).last().unwrap_or(0) };
    let more = inserts.len() - shown;
    let plus = edit && fits && all < ins && !vca;
    let keep = room.saturating_sub(rows(&inserts[..shown]) + usize::from(more > 0) + usize::from(plus));
    let mut v: Vec<Line> = inserts[..shown].to_vec();
    if more > 0 { v.push(Line::new(Kind::More, "more", format!("{more} more in Track View"))); }
    if plus { v.push(Line::new(Kind::Plus, PLUS, if inserts.is_empty() { "+ Add Plug-in".into() } else { "+".into() })); }
    v.extend(tail.iter().take(keep).cloned());
    v
}

/// The inserts among the lines (without the "+").
pub fn inserts_in(lines: &[Line]) -> &[Line] { &lines[..lines.iter().take_while(|l| l.kind == Kind::Insert).count()] }

/// Where a dragged insert would go: before the insert whose middle is below `rel_y` (relative to the header's top),
/// or after the last one. `n` counts the inserts shown, not the "+" line; `y0` is where the first line is.
pub fn place_at(rel_y: f32, y0: f32, lines: &[Line]) -> usize {
    (0..lines.len()).filter(|i| y0 + top(lines, *i) + line_h(&lines[*i]) / 2.0 < rel_y).count()
}

/// `place_at` over a header's whole line list, where `total` counts every unit: on or below the "N more" line (the
/// plug-ins a header hides) it is after them all, at the end of the chain.
pub fn place_at_all(rel_y: f32, y0: f32, lines: &[Line], total: usize) -> usize {
    let ins = inserts_in(lines);
    let p = place_at(rel_y, y0, ins);
    let more = lines.get(ins.len()).is_some_and(|l| l.kind == Kind::More);
    if p == ins.len() && more && rel_y >= y0 + top(lines, ins.len()) { total } else { p }
}

/// The line index whose gap shows a drop at `place` among every unit: past the shown inserts it is under the "N more"
/// line when there is one (after the hidden plug-ins), else under the last insert.
pub fn marker_index(lines: &[Line], place: usize) -> usize {
    let n = inserts_in(lines).len();
    if place <= n { place } else if lines.get(n).is_some_and(|l| l.kind == Kind::More) { n + 1 } else { n }
}

/// The y (relative to the header) of the 1 px line that shows `place`: in the gap above that insert, or under the last.
pub fn place_line_y(y0: f32, lines: &[Line], place: usize) -> f32 { y0 + top(lines, place) - GAP / 2.0 }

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
    refused_instrument(&inst.name, to)
}

/// Why the instrument named `name` can't go onto `to`: only on a MIDI track, and one at most.
pub fn refused_instrument(name: &str, to: &Track) -> Option<String> {
    if !to.midi { return Some(format!("{name} is an instrument: put it on a MIDI track.")); }
    if to.fx.iter().any(|s| s.inst) { return Some(format!("{} has an instrument already: swap it, or add another MIDI track.", to.name)); }
    None
}

/// A header's height for `n` lines (inserts, the "+" and the tail lines it grows for): the default `base`, or what
/// the name line and the lines need when that is more (web `autoHeight`; Main has its loudness line too).
pub fn height(base: f32, n: usize, main: bool) -> f32 {
    base.max(Y0 - GAP + crate::header::TOP + if main { MAIN_EXTRA } else { 0.0 } + n as f32 * STEP) // the last line TOP off the bottom, as the first row off the top
}

/// Main's header height, the same whatever its chain holds (Leo 2026-12-03, "do same as live do"): as in Live, Main's
/// plug-ins live in Track View, not as lines in its header, so a long Main chain never takes the tracks' room. One
/// line's room under the loudness line keeps space for the automation pickers.
pub fn main_height(base: f32) -> f32 { height(base, 1, true) }

/// The key Main's number of inserts goes under in `counts` (the mixer's `MAIN_ID`).
pub const MAIN_KEY: &str = "master";

/// Each track's number of lines for its height (its inserts, the "+" and the tail lines it grows for) by id, Main's
/// under `MAIN_KEY`.
pub fn counts(song: &Song) -> HashMap<String, usize> {
    // A name that will wrap (about 6 px a letter at 11 px) counts its second row, so the "+" keeps its line.
    // One row a plug-in, however long its name (cut with "…" when drawn).
    let rows = |t: &Track| units(t).len();
    let n = |t: &Track| rows(t) + 1 + tail_grows(song, t);
    let main = song.main.iter().map(|t| (MAIN_KEY.to_string(), rows(t) + 1));
    song.tracks.iter().map(|t| (t.id.clone(), n(t))).chain(main).collect()
}

/// A line's rectangle (x, y, w, h) in a header whose top-left is (x, y) and whose first line is `y0` down.
/// `indent` is a group member's (12 px a group it sits in): its lines move right and narrow, as the web's body does.
pub fn rect(x: f32, y: f32, y0: f32, lines: &[Line], i: usize, indent: f32) -> (f32, f32, f32, f32) {
    (x + X + indent, y + y0 + top(lines, i), w() - indent, lines.get(i).map_or(H, line_h))
}
/// Rows the lines take (a wrapped name two).
pub fn rows(lines: &[Line]) -> usize { lines.iter().map(|l| l.rows.max(1) as usize).sum() }
/// How far line `i` is below the first (the rows above it).
fn top(lines: &[Line], i: usize) -> f32 { rows(&lines[..i.min(lines.len())]) as f32 * STEP + i.saturating_sub(lines.len()) as f32 * STEP }
fn line_h(l: &Line) -> f32 { l.rows.max(1) as f32 * STEP - GAP }
/// What a press at (px, py) lands on when a short track's plug-ins share one line at `y0`, each line at `xs`' (x,
/// width): the line, and whether it was its on/off square.
pub fn hit_across(px: f32, py: f32, y0: f32, xs: &[(f32, f32)]) -> Option<(usize, bool)> {
    if py < y0 || py >= y0 + H { return None; }
    let i = xs.iter().position(|(x, w)| px >= *x && px < x + w)?;
    Some((i, px < xs[i].0 + SQUARE_X + SQUARE + 2.0))
}
/// Where a dragged insert dropped at `px` goes on that one line: before the first box whose middle is right of it.
pub fn place_across(px: f32, xs: &[(f32, f32)]) -> usize { xs.iter().position(|(x, w)| px < x + w / 2.0).unwrap_or(xs.len()) }

/// The place among all `total` units a drop at `px` goes to on a one-line header showing the first `shown` of them:
/// on or past the "+N" box (the hidden ones) it is after them all, at the end of the chain.
pub fn place_across_all(px: f32, xs: &[(f32, f32)], shown: usize, total: usize) -> usize {
    let shown = shown.min(xs.len());
    let p = place_across(px, &xs[..shown]);
    match xs.get(shown) { Some((x, _)) if p == shown && px >= *x => total, _ => p }
}

/// What a press at (px, py), relative to the header's top-left, lands on: the line, and whether it was the square.
pub fn hit(px: f32, py: f32, y0: f32, lines: &[Line], indent: f32) -> Option<(usize, bool)> {
    let px = px - indent;
    if px < X || px >= X + w() - indent || py < y0 { return None; }
    let i = (0..lines.len()).find(|i| { let t = top(lines, *i); py - y0 >= t && py - y0 < t + line_h(&lines[*i]) })?;
    Some((i, px - X < NAME_X - 2.0))
}

/// The buttons above the headers (Headers.tsx `topButton`): "+ Audio", "+ MIDI", Automation (lit while automation is
/// shown, A) and "+ Video" (the track count instead once the project has a picture), sized to their words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Add { Audio, Midi, Automation, Video }
pub const ADD_X: f32 = 10.0;
/// 16 pt, as the small pills in the track headers (Leo 2026-12-04, "smaller like in header").
pub const ADD_H: f32 = 16.0;
pub const ADD_GAP: f32 = 4.0;
/// The Automation button is an icon (Leo 2026-12-02, A4: a line through points, lit grey while lanes show); the
/// info bar names it; it sits after + Video (Leo 2026-12-02, "maybe after video").
pub const ADD: [(Add, &str, f32); 4] = [(Add::Audio, "+ Audio", 46.0), (Add::Midi, "+ MIDI", 40.0), (Add::Video, "+ Video", 47.0), (Add::Automation, "", 22.0)];
/// The buttons' top in a corner `h` tall: on the browser's search row beside it, centered on the search field (Leo
/// 2026-12-04, pin 110 "align … audio midi etc with search"), `ADD_LIFT` above the corner's middle.
pub fn add_y(h: f32) -> f32 { ((h - ADD_H) / 2.0 - ADD_LIFT).floor() }
/// How far the corner's middle sits below the browser search field's middle.
pub const ADD_LIFT: f32 = 11.0;

/// A button's rectangle (x, y, w, h) in a corner whose top-left is (x, y) and which is `h` tall.
pub fn add_rect(x: f32, y: f32, h: f32, i: usize) -> (f32, f32, f32, f32) {
    let left: f32 = ADD[..i].iter().map(|b| b.2 + ADD_GAP).sum();
    (x + ADD_X + left, y + add_y(h), ADD[i].2, ADD_H)
}

/// The info bar's words for a button (web data-info).
pub fn add_words(a: Add) -> &'static str {
    match a {
        Add::Audio => "New Audio Track: for recordings and audio files",
        Add::Midi => "New MIDI Track: for notes, the piano roll and an instrument plug-in (Cmd+Option+Shift+T)",
        Add::Automation => "Automation: show it on the tracks; no track changes height (A)",
        Add::Video => "Add Video: the cut to score to (.mp4, .mov, .m4v), played in the picture window",
    }
}

/// The button under (px, py), relative to the corner's top-left, in a corner `h` tall. `video`: the project has a
/// picture, so the last place is the track count.
pub fn add_at(px: f32, py: f32, h: f32, video: bool) -> Option<Add> {
    ADD.iter().enumerate().filter(|(_, b)| !(video && b.0 == Add::Video))
        .find(|(i, _)| { let r = add_rect(0.0, 0.0, h, *i); px >= r.0 && px < r.0 + r.2 && py >= r.1 && py < r.1 + r.3 }).map(|(_, b)| b.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_line_plug_ins_hit_by_x() {
        let xs = [(16.0, 50.0), (69.0, 40.0)];
        assert_eq!(super::hit_across(20.0, 50.0, 44.0, &xs), Some((0, true)), "the first box's square");
        assert_eq!(super::hit_across(95.0, 50.0, 44.0, &xs), Some((1, false)));
        assert_eq!(super::hit_across(80.0, 30.0, 44.0, &xs), None, "above the line");
        assert_eq!((super::place_across(10.0, &xs), super::place_across(70.0, &xs), super::place_across(140.0, &xs)), (0, 1, 2));
    }

    #[test]
    fn a_drop_on_a_tall_headers_more_line_goes_after_the_hidden_plug_ins() {
        use super::*;
        let ins = |n: &str| Line { unit: n.into(), name: n.into(), off: false, rack: false, plus: false, tag: None, warn: false, kind: Kind::Insert, rows: 1 };
        let more = Line { unit: String::new(), name: "2 more".into(), off: false, rack: false, plus: false, tag: None, warn: false, kind: Kind::More, rows: 1 };
        let lines = vec![ins("a"), ins("b"), more];
        let y0 = 40.0;
        assert_eq!(place_at_all(y0 + 1.0, y0, &lines, 4), 0, "on the first insert's top half");
        assert_eq!(place_at_all(y0 + STEP + STEP * 0.75, y0, &lines, 4), 2, "on the second insert's lower half");
        assert_eq!(place_at_all(y0 + 2.0 * STEP + 2.0, y0, &lines, 4), 4, "on the N more line");
        assert_eq!(place_at_all(y0 + 6.0 * STEP, y0, &lines, 4), 4, "below it");
        assert_eq!((marker_index(&lines, 1), marker_index(&lines, 2), marker_index(&lines, 4)), (1, 2, 3), "after the hidden ones the mark is under N more");
        assert_eq!(marker_index(&lines[..2], 4), 2, "no N more line: under the last insert");
    }

    #[test]
    fn a_drop_on_or_past_the_more_box_goes_after_the_hidden_plug_ins() {
        // One insert shown, then "+3" for the three hidden ones: four units in all.
        let xs = [(16.0, 60.0), (79.0, 20.0)];
        assert_eq!(super::place_across_all(20.0, &xs, 1, 4), 0, "before the shown insert");
        assert_eq!(super::place_across_all(60.0, &xs, 1, 4), 1, "between the shown insert and +3");
        assert_eq!(super::place_across_all(85.0, &xs, 1, 4), 4, "on +3");
        assert_eq!(super::place_across_all(140.0, &xs, 1, 4), 4, "past +3");
        assert_eq!(super::place_across_all(140.0, &xs[..1], 1, 1), 1, "no hidden ones: after the last");
    }

    #[test]
    fn the_corner_buttons_are_found() {
        use super::*;
        let (h, y) = (56.0, add_y(56.0) + 3.0);
        assert_eq!(add_at(ADD_X + 3.0, y, h, false), Some(Add::Audio));
        assert_eq!(add_at(ADD_X + ADD[0].2 + ADD_GAP + 3.0, y, h, false), Some(Add::Midi));
        let v = add_rect(0.0, 0.0, h, 2);
        let a = add_rect(0.0, 0.0, h, 3);
        assert_eq!(add_at(a.0 + 3.0, y, h, false), Some(Add::Automation), "Automation after + Video");
        assert_eq!(add_at(v.0 + 3.0, y, h, false), Some(Add::Video));
        assert_eq!(add_at(v.0 + 3.0, y, h, true), None, "the track count, once there is a picture");
        assert_eq!(add_at(ADD_X + ADD[0].2 + 1.0, y, h, false), None); // the gap
        assert_eq!(add_at(ADD_X + 3.0, 2.0, h, false), None);
        assert!(a.0 + a.2 <= crate::header::w(), "all four fit in the corner");
    }
    #[test]
    fn mains_row_is_as_tall_as_a_track_with_one_line() {
        use super::*;
        assert_eq!(main_height(64.0), height(64.0, 1, true), "the same height with any number of plug-ins");
        assert!(main_height(64.0) >= Y0 + MAIN_EXTRA + AUTO_EXTRA, "room for the name, the loudness line and the pickers");
    }
    #[test]
    fn a_header_fits_its_lines_as_the_web() {
        use super::*;
        let ins = |n: usize| (0..n).map(|i| Line::new(Kind::Insert, &format!("p{i}"), format!("P{i}"))).collect::<Vec<_>>();
        let kinds = |v: Vec<Line>| v.into_iter().map(|l| (l.kind, l.name)).collect::<Vec<_>>();
        assert_eq!(room(64.0, Y0), 2, "a 64 px track has two lines");
        assert_eq!(kinds(fit(&[], &[], 2, true, false)), [(Kind::Plus, "+ Add Plug-in".to_string())]);
        assert_eq!(kinds(fit(&ins(1), &[], 2, true, false)), [(Kind::Insert, "P0".into()), (Kind::Plus, "+".into())]);
        assert_eq!(kinds(fit(&ins(2), &[], 2, true, false)), [(Kind::Insert, "P0".into()), (Kind::Insert, "P1".into())], "no room for the +");
        assert_eq!(kinds(fit(&ins(4), &[], 2, true, false)), [(Kind::Insert, "P0".into()), (Kind::More, "3 more in Track View".into())]);
        assert!(fit(&[], &[], 2, false, false).is_empty(), "no + for someone who can't edit");
        assert!(fit(&[], &[], 2, true, true).is_empty(), "a VCA has no plug-ins");
        let to = vec![Line::new(Kind::Tail, "to", "→ Drums".into())];
        assert_eq!(kinds(fit(&[], &to, 2, true, false)), [(Kind::Plus, "+ Add Plug-in".into()), (Kind::Tail, "→ Drums".into())]);
        assert_eq!(height(64.0, 1, false), 64.0);
        assert_eq!(height(64.0, 3, false), 84.0, "two plug-ins and the +: as the guide's Drums, the last 3 px off the bottom");
        assert_eq!(height(64.0, 3, true), 97.0);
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
        assert_eq!(l.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert_eq!(inserts_in(&fit(&l, &[], 4, true, false)).len(), 3);
        assert_eq!(height(64.0, 1, false), 64.0, "an empty track keeps the default: its \"+ Add Plug-in\" fits");
        assert_eq!(height(64.0, 4, false), Y0 - GAP + crate::header::TOP + 4.0 * STEP);
        // the last line ends inside the header
        let r = rect(0.0, 0.0, Y0, &l, 3, 0.0);
        assert!(r.1 + r.3 <= height(64.0, 4, false));
        assert_eq!(room(height(64.0, 4, false), Y0), 4);
    }
    #[test]
    fn counts_include_main_the_plus_and_where_it_plays() {
        let mut song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        song.routes.clear();
        song.mix_groups.clear();
        song.tracks = vec![Track { id: "t1".into(), fx: vec![slot("a", "A", "", None), slot("b", "B", "", Some("r"))], ..Default::default() }, Track { id: "t2".into(), name: "Bus".into(), ..Default::default() }];
        song.tracks[0].racks.push(FxRack { id: "r".into(), name: "Bus".into(), bypass: false, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() });
        song.routes.push(("t1".into(), project::types::Route { to: Some("t2".into()), wanted: None, problem: None }));
        song.main = Some(Track { id: "m".into(), fx: vec![slot("x", "X", "", None)], ..Default::default() });
        let c = counts(&song);
        assert_eq!((c.get("t1"), c.get("t2"), c.get(MAIN_KEY)), (Some(&4), Some(&1), Some(&2)), "the \"+\" and → Bus count");
        assert_eq!(tail(&song, &song.tracks[0])[0].name, "→ Bus");
    }
    #[test]
    fn hits_find_the_line_and_the_square() {
        let two = vec![Line::new(Kind::Insert, "a", "A".into()), Line::new(Kind::Insert, "b", "B".into())];
        assert_eq!(hit(X + 3.0, Y0 + 2.0, Y0, &two, 0.0), Some((0, true)));
        assert_eq!(hit(X + 40.0, Y0 + STEP + 2.0, Y0, &two, 0.0), Some((1, false)));
        assert_eq!(hit(X + 40.0, Y0 + H + 1.0, Y0, &two, 0.0), None); // the gap
        assert_eq!(hit(X + 40.0, Y0 + 2.0 * STEP + 1.0, Y0, &two, 0.0), None);
        assert_eq!(hit(X - 1.0, Y0 + 2.0, Y0, &two, 0.0), None);
        assert_eq!(hit(X + 3.0, Y0 + 2.0, Y0, &two, 12.0), None, "a member's lines start 12 px further in");
        assert_eq!(hit(X + 15.0, Y0 + 2.0, Y0, &two, 12.0), Some((0, true)));
        assert_eq!(rect(0.0, 0.0, Y0, &two, 0, 12.0).2, w() - 12.0);
    }
    #[test]
    fn a_two_row_line_takes_both_rows() {
        let mut l = vec![Line::new(Kind::Insert, "a", "Ozone 11 Maximizer".into()), Line::new(Kind::Insert, "b", "B".into())];
        l[0].rows = 2;
        assert_eq!(rect(0.0, 0.0, Y0, &l, 0, 0.0).3, 2.0 * STEP - GAP, "two rows tall, the gap between them filled");
        assert_eq!(rect(0.0, 0.0, Y0, &l, 1, 0.0).1, Y0 + 2.0 * STEP);
        assert_eq!(hit(X + 40.0, Y0 + H + 1.0, Y0, &l, 0.0), Some((0, false)), "the second row is the same line");
        assert_eq!(hit(X + 40.0, Y0 + 2.0 * STEP + 1.0, Y0, &l, 0.0), Some((1, false)));
        assert_eq!(place_at(Y0 + STEP + 1.0, Y0, &l), 1);
        assert_eq!(rows(&fit(&l, &[], 3, true, false)), 3, "both fit; no room for the +");
        assert_eq!(fit(&l, &[], 2, true, false).iter().map(|x| x.kind).collect::<Vec<_>>(), [Kind::More], "a two-row line needs two rows besides the More line");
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
        let three = vec![Line::new(Kind::Insert, "a", "A".into()); 3];
        assert_eq!(place_at(Y0 + 1.0, Y0, &three), 0);
        assert_eq!(place_at(Y0 + H / 2.0 + 1.0, Y0, &three), 1);
        assert_eq!(place_at(Y0 + 2.0 * STEP + H, Y0, &three), 3);
        assert_eq!(place_at(0.0, Y0, &three), 0);
        assert!(place_line_y(Y0, &three, 1) < place_line_y(Y0, &three, 2));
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

#[cfg(test)]
mod insert_box_tests {
    use super::*;

    /// The row's box and the name's place are one rule at every header height.
    #[test]
    fn a_plug_in_row_is_the_same_box_short_or_tall() {
        let name_w = 62.0; // "Omnisphere" at 10 pt, about
        let short = insert_w(name_w, 0.0, w());
        let tall = insert_w(name_w, 0.0, w());
        assert_eq!(short, tall);
        assert!(short < w(), "a short name doesn't fill the header");
        assert_eq!(insert_w(500.0, 0.0, w()), w(), "a long one stops at the edge");
        assert!(insert_w(name_w, 20.0, w()) > short, "a tag widens it");
    }
}
