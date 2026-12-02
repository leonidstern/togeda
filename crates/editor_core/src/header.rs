//! A track header's tags and buttons (web Headers.tsx): the chips after the name (Protected by, Inactive, Time), the
//! Record Enable button and where the name can be double-clicked, as geometry and words with no drawing. Header
//! coordinates: x from the header's left edge, `dy` down from the track row's top.

/// Header width of the web's track headers (the app's `HEADER_W`).
pub const W: f32 = 260.0;
/// Record Enable's button: x, dy, width, height (left of M and S).
pub const ARM: (f32, f32, f32, f32) = (W - 76.0, 8.0, 20.0, 18.0);
/// The activator (the track's number) and S: x, dy, width, height. Main's row has Mono and Bypass in the same line.
pub const MUTE: (f32, f32, f32, f32) = (W - 52.0, 8.0, 20.0, 18.0);
pub const SOLO: (f32, f32, f32, f32) = (W - 28.0, 8.0, 20.0, 18.0);
pub const MONO: (f32, f32, f32, f32) = (W - 136.0, 8.0, 52.0, 18.0);
pub const BYPASS: (f32, f32, f32, f32) = (W - 80.0, 8.0, 54.0, 18.0);
/// The info bar's words for Main's checks (web MainChecks.tsx `data-info`).
pub fn mono_words(on: bool) -> &'static str {
    if on { "Mono is on: you hear Main in mono, to check the mix. Only you hear it." } else { "Mono: hear Main in mono, to check the mix. Only you hear it." }
}
pub fn bypass_words(on: bool) -> &'static str {
    if on { "Every plug-in is bypassed: you hear the project dry. Only you hear it." } else { "Bypass all plug-ins: hear the project dry for a before and after. Only you hear it." }
}
/// The name's line: where a double-click renames; the chips sit on it after the name (dy, height), as the takes chip.
pub const NAME_DY: (f32, f32) = (6.0, 23.0);
pub const CHIP_DY: (f32, f32) = (9.0, 15.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag { Protected, Inactive, Time }

/// What a header shows beyond its name (read from the track).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub time: bool, pub off: bool, pub protect: Option<String>, pub armed: bool, pub can_arm: bool,
    /// Live's track activator: the track's number, lit (yellow) while the track plays, grey while it is muted.
    pub label: String, pub mute: bool,
    /// Soloed, for me only.
    pub solo: bool,
}

/// Whether a track's header and menu offer Record Enable: any track that takes clips, MIDI tracks too (pick 1: an
/// armed MIDI track records and plays what a controller plays); not groups, VCAs or returns.
pub fn can_arm(t: &project::types::Track) -> bool { project::edit::holds_clips(Some(t)) }

impl Head {
    /// The chips in the web's order, each with its label.
    pub fn tags(&self) -> Vec<(Tag, String)> {
        let mut v = vec![];
        if let Some(by) = &self.protect { v.push((Tag::Protected, format!("Protected by {by}"))); }
        if self.off { v.push((Tag::Inactive, "Inactive".to_string())); }
        if self.time { v.push((Tag::Time, "Time".to_string())); }
        v
    }
}

/// A chip's width for a label (11 px text, 4 px padding each side).
pub fn chip_w(label: &str) -> f32 { label.chars().count() as f32 * 6.0 + 8.0 }

/// Each chip's left edge and width, from `x0` (where the name and its takes chip end), 4 px apart.
pub fn chips(tags: &[(Tag, String)], x0: f32) -> Vec<(Tag, f32, f32)> {
    let mut x = x0;
    tags.iter().map(|(t, l)| { let w = chip_w(l); let r = (*t, x, w); x += w + 4.0; r }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit { Name, Arm, Mute, Solo, Tag(Tag) }

/// What is at (x, dy) of a header; `name_x` is where the name starts (after the takes' fold arrow), `chips_x` where
/// the chips start (as last painted).
pub fn hit(head: &Head, x: f32, dy: f32, name_x: f32, chips_x: f32) -> Option<Hit> {
    let on = |r: (f32, f32, f32, f32)| x >= r.0 && x < r.0 + r.2 && dy >= r.1 && dy < r.1 + r.3;
    if on(MUTE) { return Some(Hit::Mute); }
    if on(SOLO) { return Some(Hit::Solo); }
    if head.can_arm && x >= ARM.0 && x < ARM.0 + ARM.2 && dy >= ARM.1 && dy < ARM.1 + ARM.3 { return Some(Hit::Arm); }
    if dy >= CHIP_DY.0 && dy < CHIP_DY.0 + CHIP_DY.1 {
        if let Some((t, _, _)) = chips(&head.tags(), chips_x).into_iter().find(|(_, cx, w)| x >= *cx && x < cx + w) { return Some(Hit::Tag(t)); }
    }
    (x >= name_x && x < ARM.0 - 4.0 && dy >= NAME_DY.0 && dy < NAME_DY.1).then_some(Hit::Name)
}

/// The info bar's words for a hit (web Headers.tsx `data-info`).
pub fn words(h: Hit, head: &Head, name: &str) -> String {
    match h {
        Hit::Name => "Double-click to rename".into(),
        Hit::Arm => if head.armed { format!("{name} is armed: Record records on it · click to disarm") } else { format!("Arm {name} for recording: Record records on it (one track at a time)") },
        Hit::Mute => if head.mute { format!("{name} is off (muted) · click to turn it on · Option-click: every track") } else { format!("{name} is on · click to mute it · Option-click: every track") },
        Hit::Solo => if head.solo { format!("{name} is soloed, for you only · click to turn it off") } else { format!("Solo {name}: only you hear the soloed tracks · Cmd-click: Solo Safe") },
        Hit::Tag(Tag::Protected) => format!("Protected by {}: nothing on this track can change until someone unprotects it (right-click the header).", head.protect.as_deref().unwrap_or("")),
        Hit::Tag(Tag::Inactive) => "Inactive: plays nothing and its plug-ins don't run, for everyone · right-click the header: Make Active".into(),
        Hit::Tag(Tag::Time) => "Time track: clips and automation stay at their time when the tempo changes · right-click the header to change the timebase".into(),
    }
}

/// "Anna", "3 tracks": a toast's subject (web `tracksText`).
pub fn subject(names: &[String]) -> String { if names.len() == 1 { names[0].clone() } else { format!("{} tracks", names.len()) } }

/// The words after Protect Track or Unprotect Track (web `protectTracks`). `was` is who protected the clicked track.
pub fn protect_said(names: &[String], on: bool, was: Option<&str>, me: &str) -> String {
    let (name, one) = (subject(names), names.len() == 1);
    let (is, it) = if one { ("is", "it") } else { ("are", "them") };
    if on { format!("{name} {is} protected: nobody can change {it} until someone unprotects {it}.") }
    else { format!("{name} {is} unprotected{}.", was.filter(|w| *w != me).map(|w| format!(" ({w} protected {it})")).unwrap_or_default()) }
}

/// The words after Make Inactive or Make Active (web `toggleInactive`).
pub fn inactive_said(names: &[String], off: bool) -> String {
    let (name, one) = (subject(names), names.len() == 1);
    let (is, it) = if one { ("is", "it") } else { ("are", "them") };
    if off { format!("{name} {is} inactive: no playback and no plug-ins running, for everyone. Make Active brings {it} back.") } else { format!("{name} {is} active again.") }
}

/// A protected track turned an edit away (web `refusedText`).
pub fn refused_said(track: &str, by: &str) -> String { format!("{track} is protected by {by}: no edits on it until it's unprotected.") }

#[cfg(test)]
mod tests {
    use super::*;
    fn head() -> Head { Head { time: true, off: true, protect: Some("Anna".into()), armed: false, can_arm: true, ..Default::default() } }
    #[test]
    fn tags_in_the_webs_order() {
        let l: Vec<String> = head().tags().into_iter().map(|t| t.1).collect();
        assert_eq!(l, ["Protected by Anna", "Inactive", "Time"]);
        assert!(Head::default().tags().is_empty());
    }
    #[test]
    fn hits() {
        let h = head();
        assert_eq!(hit(&h, 30.0, 10.0, 12.0, 60.0), Some(Hit::Name));
        assert_eq!(hit(&h, 64.0, 12.0, 12.0, 60.0), Some(Hit::Tag(Tag::Protected)));
        assert_eq!(hit(&h, W - 70.0, 12.0, 12.0, 60.0), Some(Hit::Arm));
        assert_eq!(hit(&h, W - 45.0, 12.0, 12.0, 60.0), Some(Hit::Mute));
        assert_eq!(hit(&h, W - 20.0, 12.0, 12.0, 60.0), Some(Hit::Solo));
        assert_eq!(hit(&h, 100.0, 50.0, 12.0, 60.0), None);
        assert_eq!(hit(&Head { can_arm: false, ..h }, W - 70.0, 12.0, 12.0, W), None, "no button on a group");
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
        let one = vec!["Bass".to_string()];
        assert_eq!(protect_said(&one, false, Some("Anna"), "Ben"), "Bass is unprotected (Anna protected it).");
        assert_eq!(protect_said(&one, false, Some("Ben"), "Ben"), "Bass is unprotected.");
        assert_eq!(inactive_said(&["a".into(), "b".into()], true), "2 tracks are inactive: no playback and no plug-ins running, for everyone. Make Active brings them back.");
    }
}
