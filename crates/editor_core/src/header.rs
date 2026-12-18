//! A track header's tags and buttons (web Headers.tsx): the chips after the name (Inactive, Time), the
//! Record Enable button and where the name can be double-clicked, as geometry and words with no drawing. Header
//! coordinates: x from the header's left edge, `dy` down from the track row's top.

/// The header column's width: Live's splitter between the track headers and the lanes is dragged to size it (Leo
/// 2026-12-07), kept in this Mac's prefs (`headerW`). It is one setting for every window, read on the UI thread, so it
/// lives here rather than being passed to every part below: `set_w` at start and while the splitter is dragged.
/// Widening it gives the body (name, Output, plug-ins) the room; Live's grid on the right keeps its size and moves
/// with the right edge. Each test thread starts at `DEFAULT_W`.
pub const DEFAULT_W: f32 = 260.0;
/// The narrowest keeps a five-letter name beside the chat button and Live's grid; the widest about twice that.
pub const MIN_W: f32 = 220.0;
pub const MAX_W: f32 = 480.0;
thread_local! { static WIDTH: std::cell::Cell<f32> = const { std::cell::Cell::new(DEFAULT_W) }; }
/// The header column's width now.
pub fn w() -> f32 { WIDTH.with(std::cell::Cell::get) }
/// A width held to the range, on whole points (so the split never lands between pixels).
pub fn clamp_w(v: f32) -> f32 { if v.is_finite() { v.round().clamp(MIN_W, MAX_W) } else { DEFAULT_W } }
/// Sets the width (held to the range) and gives back what was set.
pub fn set_w(v: f32) -> f32 { let v = clamp_w(v); WIDTH.with(|c| c.set(v)); v }
/// How far Live's grid on the right has moved from where it sits at `DEFAULT_W`.
fn dx() -> f32 { w() - DEFAULT_W }
type R = (f32, f32, f32, f32);
/// The header's parts, laid out as Live's (Leo 2026-12-03, option 1 "Live grid" of the compact header page): the color
/// strip at the left (4 px wide, 4 px in, 6 px from the top and bottom), the body from `BODY_X` to `body_r()` (the name
/// line with its chips and chat button, then Output, then Input on a tall track, then the plug-ins), and on the right
/// Live's grid of 18 px rows: the number, S and Record Enable over the volume and pan boxes; then the meter. Each is
/// (x, dy, width, height).
pub const STRIP: (f32, f32, f32) = (4.0, 6.0, 4.0);
/// The body's and the right grid's inset at the top, and the room under their last row: a 64 px header's three rows
/// (name, Output, plug-ins; 18 px on the 20 px step) stand 3 px from its top and 3 px from its bottom, so nothing
/// touches the line under the track (sasa's bold themes review, comments 3 and 4: "doesn't keep the equal vertical
/// paddings ... or just overflows from the fixed height block").
pub const TOP: f32 = 3.0;
pub const BODY_X: f32 = 16.0;
pub fn body_r() -> f32 { 150.0 + dx() }
/// The track's chat button (Leo 2026-12-02, rec 3 of the agent chat page): the chat glyph at the name line's right end,
/// always drawn (the same place on every header, so names never jump).
pub fn chat() -> R { (body_r() - 22.0, TOP, 22.0, 18.0) }
/// The activator (the track's number), S and Record Enable: Live's top row.
pub fn mute() -> R { (156.0 + dx(), TOP, 30.0, 18.0) }
pub fn solo() -> R { (188.0 + dx(), TOP, 28.0, 18.0) }
pub fn arm() -> R { (218.0 + dx(), TOP, 28.0, 18.0) }
/// Main's row has Mono and Bypass in the top row, two cells wide each.
pub fn mono() -> R { (156.0 + dx(), TOP, 44.0, 18.0) }
pub fn bypass() -> R { (202.0 + dx(), TOP, 44.0, 18.0) }
/// Main's Solo/Cue switch under Bypass (Leo 2026-12-04, G1 of the cue options; Live's, on its Main track).
pub fn cue_switch() -> R { (202.0 + dx(), TOP + ROW, 44.0, 18.0) }
/// The volume and pan boxes ("0.0", "C") under them, shown on a header 48 px tall or more.
pub fn vol() -> R { (156.0 + dx(), TOP + ROW, 44.0, 18.0) }
pub fn pan() -> R { (202.0 + dx(), TOP + ROW, 44.0, 18.0) }
pub const BOXES_MIN_H: f32 = 48.0;
/// A row of the body: 18 px on a 20 px step, level with the grid on the right.
pub const ROW: f32 = 20.0;
/// From this height a track shows Live's tall rows: Input, then every plug-in one per line (below it, the plug-ins
/// share one line). The header never grows by itself: the track's own height decides (Leo 2026-12-03).
pub const TALL_H: f32 = 84.0;
pub fn tall(h: f32) -> bool { h >= TALL_H }
/// An Output or Input drop-down in the body: its row's top `dy`, a group member's `indent`.
pub fn io_rect(indent: f32, dy: f32) -> R { (BODY_X + indent, dy, body_r() - BODY_X - indent, 18.0) }
/// The level meter: x, dy, width; it runs to 6 px above the header's bottom.
pub fn meter() -> (f32, f32, f32) { (w() - 11.0, 6.0, 5.0) }
/// Where the name starts: after the fold arrows of a group and of a track with takes (16 px each, 4 apart), and the
/// indent of each group it is in (12 px each).
pub fn name_x(depth: u32, folds: u32) -> f32 { BODY_X + depth as f32 * 12.0 + folds as f32 * 20.0 }
/// Whether (x, dy) is inside a part.
pub fn on(r: (f32, f32, f32, f32), x: f32, dy: f32) -> bool { x >= r.0 && x < r.0 + r.2 && dy >= r.1 && dy < r.1 + r.3 }
/// The info bar's words for Main's checks (web MainChecks.tsx `data-info`).
pub fn mono_words(on: bool) -> &'static str {
    if on { "Mono is on: you hear Main in mono, to check the mix. Only you hear it." } else { "Mono: hear Main in mono, to check the mix. Only you hear it." }
}
pub fn bypass_words(on: bool) -> &'static str {
    if on { "Every plug-in is bypassed: you hear the project dry. Only you hear it." } else { "Bypass all plug-ins: hear the project dry for a before and after. Only you hear it." }
}
/// The name's line (dy, height): where a double-click renames. The name is 12 px Medium on 14 px lines, two at most;
/// the chips follow it on its last line, or wrap under it.
pub const NAME_DY: (f32, f32) = (TOP, 18.0);
pub const NAME_LEAD: f32 = 14.0;
/// The least room a name keeps beside its chips on one line (about five letters); with less, the chips go under it.
pub const NAME_MIN_W: f32 = 40.0;
/// A chip's height, and its top within an 18 px line.
pub const CHIP_H: f32 = 15.0;
pub const CHIP_DY: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag { Members, Inactive, Midi, Time }

/// What a header shows beyond its name (read from the track).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub time: bool, pub off: bool, pub armed: bool, pub can_arm: bool,
    /// A take is recording on it now (motion rec 28): its arm dot breathes.
    pub taking: bool,
    /// The agent at work on it now (motion rec 27): the wait line runs along its bottom in that agent's color.
    pub at_work: Option<String>,
    /// A MIDI track; its takes (the take chooser's count); a group's or VCA's members ("3 tracks", "VCA · 2 tracks").
    pub midi: bool, pub takes: usize, pub members: Option<(bool, usize)>,
    /// What the take chooser says (`take_word`: "2 of 3", "Comp of 3"); None: the track has no takes, so no chooser.
    pub take: Option<String>,
    /// A VCA (no pan box, no plug-ins); the colors of the groups it sits in, outermost first (Logic's stacks: each an
    /// indent with a line in that group's color).
    pub vca: bool, pub groups: Vec<u32>,
    /// Solo Safe (a lock beside the S).
    pub safe: bool,
    /// How the key set in use toggles Solo Safe from S ("Cmd-click S"; "" when only the track's menu does, Live's
    /// set; #919), for S's words. None: not asked for (the words then name no gesture).
    pub safe_how: Option<&'static str>,
    /// Live's track activator: the track's number, lit (yellow) while the track plays, grey while it is muted.
    pub label: String, pub mute: bool,
    /// Soloed, for me only.
    pub solo: bool,
    /// With the Solo/Cue switch on Cue: whether it is cued (S shows a headphone); None in Solo mode.
    pub cue: Option<bool>,
    /// Selected, for me only: the header and its lane a step lighter (Leo 2026-12-03, "selecting track should be more
    /// visible").
    pub sel: bool,
    /// The status slot (roll pick 12): a line that takes the plug-in line's place while something needs saying
    /// ("Muted while Claude works"); None shows the plug-ins.
    pub status: Option<String>,
    /// What its Output and Input drop-downs say ("Main", "Drums Bus", "In 1-2", "None"); None: the track has no such
    /// drop-down (a VCA has neither; MIDI tracks, groups and returns have no Input).
    pub output: Option<String>, pub input: Option<String>,
}

/// Whether a track's header and menu offer Record Enable: any track that takes clips, MIDI tracks too (pick 1: an
/// armed MIDI track records and plays what a controller plays); not groups, VCAs or returns.
pub fn can_arm(t: &project::types::Track) -> bool { project::edit::holds_clips(Some(t)) }
/// The track menu's Role ▸ (web TRACK_ROLES): (menu word, role kept in the track; None takes it away).
pub const ROLES: [(&str, Option<&str>); 6] = [("None", None), ("Drums", Some("drums")), ("Bass", Some("bass")), ("Chords", Some("chords")), ("Lead", Some("lead")), ("Pad", Some("pad"))];

impl Head {
    /// The chips after the name in the web's order, each with its label.
    pub fn tags(&self) -> Vec<(Tag, String)> {
        let mut v = vec![];
        let s = |n: usize| if n == 1 { "" } else { "s" };
        if let Some((vca, n)) = self.members { v.push((Tag::Members, format!("{}{n} track{}", if vca { "VCA · " } else { "" }, s(n)))); }
        if self.off { v.push((Tag::Inactive, "Inactive".to_string())); }
        if self.midi { v.push((Tag::Midi, "MIDI".to_string())); }
        if self.time { v.push((Tag::Time, "Time".to_string())); }
        v
    }
}

/// The take lanes whose audio plays on a track (its comp), in lane order (`comp_pieces`).
pub fn playing_takes(song: &project::types::Song, t: &project::types::Track) -> Vec<String> {
    let pieces = project::edit::Editor::comp_pieces(song, t, None);
    t.lanes.iter().filter(|l| pieces.iter().any(|(c, ..)| c.lane.as_deref() == Some(l.id.as_str()))).map(|l| l.id.clone()).collect()
}
/// A take's word in the chooser: "Take 2" is "2", another name stays whole.
pub fn take_label(name: &str) -> String {
    match name.strip_prefix("Take ") { Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => n.to_string(), _ => name.to_string() }
}
/// What the take chooser says (Leo 2026-12-04, "put takes same as out, with selector"): the take that plays and how
/// many there are ("2 of 3"), "Comp of 3" when parts of several play, "None of 3" when none does. None without takes.
pub fn take_word(song: &project::types::Song, t: &project::types::Track) -> Option<String> {
    if t.lanes.is_empty() { return None; }
    let n = t.lanes.len();
    let playing = playing_takes(song, t);
    Some(match playing.as_slice() {
        [one] => format!("{} of {n}", take_label(&t.lanes.iter().find(|l| &l.id == one).map_or("", |l| l.name.as_str()))),
        [] => format!("None of {n}"),
        _ => format!("Comp of {n}"),
    })
}
/// Where picking a take makes it play throughout: from the first take clip's start to the last one's end (ticks).
pub fn takes_span(song: &project::types::Song, track: &str) -> Option<(f64, f64)> {
    let mine: Vec<_> = song.clips.iter().filter(|c| c.span.t == track && c.lane.as_deref().is_some_and(|l| !l.is_empty())).collect();
    if mine.is_empty() { return None; }
    Some((mine.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), mine.iter().map(|c| c.end_tick).fold(0.0, f64::max)))
}

/// The status slot's words for a track (pick 12): what holds it back, else its plug-ins still loading (rec 4: the
/// project shows before they are all up), else nothing (the plug-ins show).
pub fn status(held_by: Option<&str>, loading: bool) -> Option<String> {
    held_by.map(|a| format!("Muted while {a} works")).or_else(|| loading.then(|| "Loading…".to_string()))
}

/// A chip's width for a label (10 px text, 6 px padding each side).
pub fn chip_w(label: &str) -> f32 { (label.chars().count() as f32 * 5.6).round() + 12.0 }

/// Where the chips go: after the name's last line when they fit before Record Enable, else wrapped onto lines under
/// it, as the web's flex-wrap. `x0` is where the name's last line ends, `line_dy` that line's top; each chip is
/// (tag, x, dy, width), x from the header's left.
pub fn chips(tags: &[(Tag, String)], x0: f32, line_dy: f32, name_x: f32) -> Vec<(Tag, f32, f32, f32)> { chips_by(tags, x0, line_dy, name_x, &chip_w) }
/// `chips` with each chip's width measured by the painter (its text's width + 12).
pub fn chips_by(tags: &[(Tag, String)], x0: f32, line_dy: f32, name_x: f32, width: &dyn Fn(&str) -> f32) -> Vec<(Tag, f32, f32, f32)> {
    let right = chat().0 - 4.0;
    let (mut x, mut dy) = (x0 + 4.0, line_dy);
    tags.iter().map(|(t, l)| {
        let w = width(l);
        if x + w > right && x > name_x { x = name_x; dy += NAME_DY.1 + 2.0; }
        let r = (*t, x, dy + CHIP_DY, w);
        x += w + 4.0;
        r
    }).collect()
}

/// The name block's height: its lines and the chips' lines, at least the 18 px line (what the inserts start under).
pub fn name_h(chips: &[(Tag, f32, f32, f32)], name_lines: usize) -> f32 {
    let name = if name_lines > 1 { NAME_LEAD * name_lines as f32 } else { NAME_DY.1 };
    chips.iter().map(|c| c.2 - CHIP_DY - NAME_DY.0 + NAME_DY.1).fold(name, f32::max)
}

/// Where a header's body rows are (tops, from the header's top): Output's, the take chooser's and a tall track's Input
/// drop-downs (None when the track has none or the header is too short), and the plug-ins' first line under them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Io { pub out: Option<f32>, pub inp: Option<f32>, pub y0: f32, pub take: Option<f32> }

/// The body's rows of a header `h` tall: under the name block (`name_h`: one line, or two with the chips under it) and
/// the automation pickers when they show (`auto`), Output, then the take chooser on a track with takes, then Input on
/// a tall track, then the plug-ins. Each row is the same 18 px box on the 20 px step.
pub fn io(head: &Head, name_h: f32, h: f32, auto: bool) -> Io {
    let mut dy = NAME_DY.0 + name_h + 2.0 + if auto { ROW } else { 0.0 };
    let fits = |dy: f32| dy + 18.0 <= h - TOP;
    let out = head.output.as_ref().filter(|_| fits(dy)).map(|_| { let d = dy; dy += ROW; d });
    let take = head.take.as_ref().filter(|_| fits(dy)).map(|_| { let d = dy; dy += ROW; d });
    let inp = head.input.as_ref().filter(|_| tall(h) && fits(dy)).map(|_| { let d = dy; dy += ROW; d });
    Io { out, inp, y0: dy, take }
}

/// A header as last painted, for the hit tests: the name's box (x, width, height), the chips, where the first line
/// under the name is (`y0`, from the header's top) and the lines drawn there (inserts, "+", "N more", the tail).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Painted {
    /// How far a group member's body is indented (12 px a group).
    pub indent: f32, pub name: (f32, f32, f32), pub chips: Vec<(Tag, f32, f32, f32)>, pub y0: f32, pub lines: Vec<crate::inserts::Line>,
    /// The body's rows (Output, the take chooser, Input).
    pub io: Io,
    /// On a short track the plug-ins share one line: each shown line's x and width there (empty: one per line).
    pub across: Vec<(f32, f32)> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit { Name, Chat, Arm, Mute, Solo, Vol, Pan, Output, Input, Take, Tag(Tag) }

/// What is at (x, dy) of a header; `name` is the name's box (x, width, height) and `chips` the chips as last painted.
/// `h` is the header's height (the boxes show from `BOXES_MIN_H`).
pub fn hit(head: &Head, x: f32, dy: f32, h: f32, name: (f32, f32, f32), chips: &[(Tag, f32, f32, f32)], io: Io) -> Option<Hit> {
    // The buttons take the gaps around them (half each way: 1 px across, 1 px between the rows, 2 px above and
    // below), so a click a hair off a small button still lands on it (Vercel's hit areas, Fitts).
    let top = |r: (f32, f32, f32, f32)| (r.0 - 1.0, r.1 - 2.0, r.2 + 2.0, r.3 + 3.0);
    let low = |r: (f32, f32, f32, f32)| (r.0 - 1.0, r.1 - 1.0, r.2 + 2.0, r.3 + 3.0);
    if on(top(mute()), x, dy) { return Some(Hit::Mute); }
    if on(top(solo()), x, dy) { return Some(Hit::Solo); }
    if h >= BOXES_MIN_H && on(low(vol()), x, dy) { return Some(Hit::Vol); }
    if h >= BOXES_MIN_H && !head.vca && on(low(pan()), x, dy) { return Some(Hit::Pan); }
    if head.can_arm && on(top(arm()), x, dy) { return Some(Hit::Arm); }
    if on(top(chat()), x, dy) { return Some(Hit::Chat); }
    let indent = head.groups.len() as f32 * 12.0;
    if io.out.is_some_and(|d| on(low(io_rect(indent, d)), x, dy)) { return Some(Hit::Output); }
    if io.take.is_some_and(|d| on(low(io_rect(indent, d)), x, dy)) { return Some(Hit::Take); }
    if io.inp.is_some_and(|d| on(low(io_rect(indent, d)), x, dy)) { return Some(Hit::Input); }
    if let Some((t, ..)) = chips.iter().find(|(_, cx, cy, w)| x >= *cx && x < cx + w && dy >= *cy && dy < cy + CHIP_H) { return Some(Hit::Tag(*t)); }
    (x >= name.0 && x < name.0 + name.1.max(24.0) && dy >= NAME_DY.0 && dy < NAME_DY.0 + name.2).then_some(Hit::Name)
}

/// Main's Solo/Cue switch's words.
pub fn cue_switch_words(cue: bool) -> &'static str {
    if cue { "Cue: each track's S cues it on Cue Out (Audio menu), before its fader · click solo to solo again" }
    else { "Solo: each track's S solos it, for you only · click cue to cue tracks on Cue Out instead (Audio menu)" }
}

/// The info bar's words for a hit (web Headers.tsx `data-info`).
pub fn words(h: Hit, head: &Head, name: &str) -> String {
    match h {
        Hit::Name => format!("{name} · double-click to rename"),
        Hit::Chat => format!("Chat on {name}: its comments, pins and asks, and the box asks about {name} · the number counts them, blue when one is new"),
        Hit::Arm => if head.armed { format!("{name} is armed: Record records on it · click to disarm") } else { format!("Arm {name} for recording: Record records on it (one track at a time)") },
        Hit::Mute => if head.mute { format!("{name} is off (muted) · click to turn it on · Option-click: every track") } else { format!("{name} is on · click to mute it · Option-click: every track") },
        Hit::Solo if head.cue.is_some() => if head.cue == Some(true) { format!("{name} is cued: you hear it on Cue Out, before its fader · click to stop · Cmd-click: cue it alone") }
            else { format!("Cue {name}: hear it on Cue Out before its fader, Main stays as it is · Cmd-click: cue it alone · Option-click: every track") },
        Hit::Solo => solo_words(head, name),
        Hit::Vol => format!("{name} volume: drag or scroll to change it, double-click to type, Option-click for 0 dB"),
        Hit::Output => format!("{name} Output: where it plays · {}", head.output.as_deref().unwrap_or("Main")),
        Hit::Input => format!("{name} Input: what it records · {}", head.input.as_deref().unwrap_or("None")),
        Hit::Pan => format!("{name} pan: drag or scroll to change it, double-click to type, Option-click to center"),
        Hit::Take => format!("{name} takes: {} · click to pick the take that plays, or Show Takes · the arrow shows or hides them", head.take.as_deref().unwrap_or("none")),
        Hit::Tag(Tag::Members) => match head.members { Some((true, n)) => format!("VCA: its fader, mute and solo move its {n} track{} too", if n == 1 { "" } else { "s" }), _ => "Group track: its tracks play into it; the arrow opens or closes it".into() },
        Hit::Tag(Tag::Midi) => "MIDI track: holds MIDI clips (notes) and plays them through its instrument · audio goes on audio tracks".into(),
        Hit::Tag(Tag::Inactive) => "Inactive: plays nothing and its plug-ins don't run · right-click the header: Make Active".into(),
        Hit::Tag(Tag::Time) => "Time track: clips and automation stay at their time when the tempo changes · right-click the header to change the timebase".into(),
    }
}

/// S's words (#919): a Solo Safe track says so and how the key set in use turns it off; else solo, and the set's way
/// to Solo Safe (`Head::safe_how`: a click, or "" for the track's menu only).
fn solo_words(head: &Head, name: &str) -> String {
    let how = head.safe_how.map(|g| if g.is_empty() { "the track's menu (Solo Safe)".to_string() } else { g.to_string() });
    if head.safe {
        let off = how.map_or(String::new(), |h| format!(" · {h} to turn it off"));
        let click = if head.solo { "click to turn its solo off" } else { "click to solo it" };
        return format!("{name} is Solo Safe: it plays through other tracks' solo{off} · {click}");
    }
    if head.solo { return format!("{name} is soloed, for you only · click to turn it off"); }
    let safe = how.map_or(String::new(), |h| format!(" · Solo Safe: {h}"));
    format!("Solo {name}: only you hear the soloed tracks{safe}")
}

/// "Anna", "3 tracks": a toast's subject (web `tracksText`).
pub fn subject(names: &[String]) -> String { if names.len() == 1 { names[0].clone() } else { format!("{} tracks", names.len()) } }

/// The words after Make Inactive or Make Active (web `toggleInactive`).
pub fn inactive_said(names: &[String], off: bool) -> String {
    let (name, one) = (subject(names), names.len() == 1);
    let (is, it) = if one { ("is", "it") } else { ("are", "them") };
    if off { format!("{name} {is} inactive: no playback and no plug-ins running. Make Active brings {it} back.") } else { format!("{name} {is} active again.") }
}

#[cfg(test)]
mod tests {
    use super::*;
    // #919: a Solo Safe track's S says it plays through other tracks' solo and how this key set turns it off.
    #[test]
    fn a_solo_safe_tracks_s_says_so_and_how_the_key_set_turns_it_off() {
        let safe = |how: &'static str| words(Hit::Solo, &Head { safe: true, safe_how: Some(how), ..Default::default() }, "Pad");
        assert_eq!(safe("Cmd-click S"), "Pad is Solo Safe: it plays through other tracks' solo · Cmd-click S to turn it off · click to solo it");
        assert!(safe("").contains("the track's menu (Solo Safe) to turn it off"), "Live's set has no click for it");
        let plain = |how: &'static str| words(Hit::Solo, &Head { safe_how: Some(how), ..Default::default() }, "Pad");
        assert!(plain("Control-click S").ends_with("· Solo Safe: Control-click S"));
        assert!(!plain("").contains("Cmd-click"), "Live's Cmd-click solos, it isn't Solo Safe");
    }
    #[test]
    fn the_status_slot_says_who_holds_the_track_back_and_is_empty_otherwise() {
        assert_eq!(status(Some("Claude"), false).as_deref(), Some("Muted while Claude works"));
        assert_eq!(status(None, false), None);
        // Rec 4: a track whose plug-ins still load after the project showed says so; an agent's hold comes first.
        assert_eq!(status(None, true).as_deref(), Some("Loading…"));
        assert_eq!(status(Some("Claude"), true).as_deref(), Some("Muted while Claude works"));
    }
    fn head() -> Head { Head { time: true, off: true, armed: false, can_arm: true, midi: true, takes: 2, take: Some("2 of 2".into()), ..Default::default() } }
    #[test]
    fn tags_in_the_webs_order() {
        let l: Vec<String> = head().tags().into_iter().map(|t| t.1).collect();
        assert_eq!(l, ["Inactive", "MIDI", "Time"], "takes have their chooser, no chip");
        assert!(Head::default().tags().is_empty());
    }
    #[test]
    fn hits() {
        let h = head();
        let chips = chips(&h.tags(), 30.0, NAME_DY.0, BODY_X);
        let name = (BODY_X, 14.0, 18.0);
        assert_eq!(hit(&h, 22.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Name));
        assert_eq!(hit(&h, chat().0 + 4.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Chat), "the chat button on every track");
        assert_eq!(hit(&h, chips[0].1 + 2.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Tag(Tag::Inactive)));
        assert_eq!(hit(&h, arm().0 + 4.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Arm));
        assert_eq!(hit(&h, mute().0 + 4.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Mute));
        assert_eq!(hit(&h, solo().0 + 4.0, 10.0, 64.0, name, &chips, Io::default()), Some(Hit::Solo));
        assert_eq!(hit(&h, 100.0, 50.0, 64.0, name, &chips, Io::default()), None);
        assert_eq!(hit(&h, vol().0 + 4.0, 30.0, 64.0, name, &chips, Io::default()), Some(Hit::Vol));
        assert_eq!(hit(&h, pan().0 + 4.0, 30.0, 64.0, name, &chips, Io::default()), Some(Hit::Pan));
        assert_eq!(hit(&h, pan().0 + 4.0, 30.0, 40.0, name, &chips, Io::default()), None, "a short header has no boxes");
        assert_eq!(hit(&Head { vca: true, ..h.clone() }, pan().0 + 4.0, 30.0, 64.0, name, &chips, Io::default()), None, "a VCA has no pan");
        assert_eq!(hit(&Head { can_arm: false, ..h.clone() }, arm().0 + 4.0, 10.0, 64.0, name, &[], Io::default()), None, "no button on a group");
    }
    #[test]
    fn the_gaps_between_buttons_belong_to_them() {
        let h = head();
        let name = (BODY_X, 34.0, 18.0);
        assert_eq!(hit(&h, mute().0 + mute().2 + 0.5, 10.0, 64.0, name, &[], Io::default()), Some(Hit::Mute), "in the gap right of the number");
        assert_eq!(hit(&h, solo().0 - 0.5, 10.0, 64.0, name, &[], Io::default()), Some(Hit::Solo), "in the gap left of S");
        assert_eq!(hit(&h, mute().0 + 4.0, mute().1 + mute().3 + 0.5, 64.0, name, &[], Io::default()), Some(Hit::Mute), "just under the number");
        assert_eq!(hit(&h, vol().0 + 4.0, vol().1 - 0.5, 64.0, name, &[], Io::default()), Some(Hit::Vol), "just over the volume box");
        assert_eq!(hit(&h, arm().0 + arm().2 + 0.5, 10.0, 64.0, name, &[], Io::default()), Some(Hit::Arm), "just right of Record Enable");
        assert_eq!(hit(&h, mute().0 + 4.0, 0.5, 64.0, name, &[], Io::default()), None, "the header's top edge stays the header's");
    }
    #[test]
    fn output_sits_under_the_name_and_input_shows_only_on_a_tall_track() {
        let h = Head { output: Some("Main".into()), input: Some("None".into()), ..Default::default() };
        let short = io(&h, NAME_DY.1, 64.0, false);
        assert_eq!((short.out, short.inp, short.y0), (Some(23.0), None, 43.0), "64 px: Output, then the plug-ins' one line");
        let tall = io(&h, NAME_DY.1, 120.0, false);
        assert_eq!((tall.out, tall.inp, tall.y0), (Some(23.0), Some(43.0), 63.0), "a tall track shows Input too");
        assert_eq!(io(&h, NAME_DY.1, 64.0, true).out, Some(43.0), "the automation pickers come first");
        assert_eq!(io(&h, NAME_DY.1, 40.0, false).out, None, "too short for Output");
        assert_eq!(io(&Head::default(), NAME_DY.1, 120.0, false).y0, 23.0, "a VCA has neither");
        assert_eq!(hit(&h, 40.0, 30.0, 64.0, (BODY_X, 30.0, 18.0), &[], short), Some(Hit::Output));
        assert_eq!(hit(&h, 40.0, 50.0, 120.0, (BODY_X, 30.0, 18.0), &[], tall), Some(Hit::Input));
        assert_eq!(hit(&h, 40.0, 50.0, 64.0, (BODY_X, 30.0, 18.0), &[], short), None, "no Input on a short track");
    }
    #[test]
    fn a_64_px_header_keeps_its_rows_as_far_from_its_bottom_as_from_its_top() {
        // sasa's bold themes review, comments 3 and 4: the name, Output and the plug-ins' line stand as far from the
        // header's top as the last row ends from its bottom, and the right grid (number, S, Record Enable over volume
        // and pan) the same; nothing reaches the line under the track.
        let h = Head { output: Some("Main".into()), ..Default::default() };
        let rows = io(&h, NAME_DY.1, 64.0, false);
        let last_end = rows.y0 + crate::inserts::H;
        assert_eq!(NAME_DY.0, 64.0 - last_end, "the body: top {} and bottom {}", NAME_DY.0, 64.0 - last_end);
        assert_eq!(mute().1, NAME_DY.0, "the right grid starts on the name's line");
        assert_eq!(vol().1, rows.out.unwrap(), "the volume box on Output's line");
        assert_eq!(chat().1, NAME_DY.0, "the chat button on the name's line");
        // A taller header: Input too, and every plug-in line ends inside it by the same room.
        let tall = io(&Head { input: Some("None".into()), ..h.clone() }, NAME_DY.1, 104.0, false);
        let n = crate::inserts::room(104.0 - TOP, tall.y0);
        assert!(tall.y0 + n as f32 * crate::inserts::STEP - crate::inserts::GAP <= 104.0 - TOP, "a tall header's last line stays {TOP} px off its bottom");
    }
    #[test]
    fn the_take_chooser_is_a_row_like_output_under_it() {
        let h = Head { output: Some("Main".into()), input: Some("None".into()), takes: 3, take: Some("2 of 3".into()), ..Default::default() };
        let short = io(&h, NAME_DY.1, 64.0, false);
        assert_eq!((short.out, short.take, short.inp, short.y0), (Some(23.0), Some(43.0), None, 63.0), "64 px: Output, then the take chooser");
        let tall = io(&h, NAME_DY.1, 120.0, false);
        assert_eq!((tall.out, tall.take, tall.inp, tall.y0), (Some(23.0), Some(43.0), Some(63.0), 83.0), "a tall track: Output, take, Input");
        assert_eq!(io(&h, NAME_DY.1, 48.0, false).take, None, "too short for the chooser");
        assert_eq!(io(&Head { take: None, ..h.clone() }, NAME_DY.1, 64.0, false).take, None, "no takes, no chooser");
        let r = io_rect(0.0, 44.0);
        assert_eq!((r.0, r.2, r.3), (io_rect(0.0, 24.0).0, io_rect(0.0, 24.0).2, io_rect(0.0, 24.0).3), "the same box as Output");
        assert_eq!(hit(&h, 40.0, 50.0, 64.0, (BODY_X, 30.0, 18.0), &[], short), Some(Hit::Take));
        assert_eq!(hit(&h, 40.0, 30.0, 64.0, (BODY_X, 30.0, 18.0), &[], short), Some(Hit::Output), "Output keeps its row");
        assert_eq!(hit(&h, 40.0, 70.0, 120.0, (BODY_X, 30.0, 18.0), &[], tall), Some(Hit::Input));
        assert!(words(Hit::Take, &h, "Vocals").contains("2 of 3"));
    }
    #[test]
    fn the_take_word_names_the_take_that_plays() {
        assert_eq!(take_label("Take 2"), "2");
        assert_eq!(take_label("Anna's take"), "Anna's take");
        assert_eq!(take_label("Take "), "Take ");
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut e = project::edit::Editor::new(doc, None, "ben", project::edit::Env::fixed(0.0));
        let t = e.add_track("Vocals", None, None);
        assert_eq!(take_word(&e.song(), project::edit::find_track(&e.song(), &t).unwrap()), None, "no takes");
        let lanes: Vec<String> = (1..=3).map(|n| e.add_lane(&t, &format!("Take {n}"), "", "", true)).collect();
        for l in &lanes { e.add_clip(project::edit::NewClip { lane: Some(l.clone()), ..project::edit::NewClip::audio(&t, 0.0, "b", 48000.0, "v") }, false); }
        e.commit();
        let word = |e: &project::edit::Editor| { let s = e.song(); take_word(&s, project::edit::find_track(&s, &t).unwrap()).unwrap() };
        assert_eq!(word(&e), "1 of 3", "the first take plays until one is picked");
        let (s, end) = takes_span(&e.song(), &t).unwrap();
        e.copy_to_main(&t, s, end, &lanes[1], true);
        assert_eq!(word(&e), "2 of 3", "picked: it plays throughout");
        e.copy_to_main(&t, s, (s + end) / 2.0, &lanes[2], true);
        assert_eq!(word(&e), "Comp of 3");
    }
    #[test]
    fn chips_wrap_under_the_name_when_they_do_not_fit() {
        let h = head();
        let near = chips(&h.tags(), 30.0, NAME_DY.0, BODY_X);
        assert_eq!(near[0].2, NAME_DY.0 + CHIP_DY, "the first fits after a short name");
        assert!(near.iter().all(|c| c.1 + c.3 <= chat().0 - 4.0 || c.1 == BODY_X));
        let far = chips(&h.tags(), 120.0, NAME_DY.0, BODY_X);
        assert_eq!((far[0].1, far[0].2), (BODY_X, NAME_DY.0 + 20.0 + CHIP_DY), "after a long name they go under it");
        assert_eq!(name_h(&far[..1], 1), 38.0, "one chip line under the name");
        assert_eq!(name_h(&[], 2), 28.0);
    }
    #[test]
    fn midi_tracks_arm_groups_do_not() {
        let t = |midi: bool, group: bool| project::types::Track { kind: "audio".into(), midi, group, ..Default::default() };
        assert!(can_arm(&t(false, false)));
        assert!(can_arm(&t(true, false)), "a MIDI track records from a controller");
        assert!(!can_arm(&t(false, true)));
    }
    #[test]
    fn toast_words() {
        assert_eq!(inactive_said(&["a".into(), "b".into()], true), "2 tracks are inactive: no playback and no plug-ins running. Make Active brings them back.");
    }
}
