//! Whether a command can run now (web main.tsx `canRun` and each command's `enabled`): one check for its key, the
//! menu bar and the right-click menus, by the command's name in the editor's table (crates/app/src/commands.rs).
//! Nothing runs in the middle of a drag but Esc, which cancels the drag (N4, F3); in Session View the arrangement's
//! own commands wait; the rest need what they act on: a clip, selected time, a track, the picture, a copy, a step to
//! undo.

/// What the commands' checks read: the window keeps it from the project, the selection and the view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    /// A drag runs (a clip, an edge, a fade, a knob, automation, notes, selected time...).
    pub dragging: bool,
    pub session_view: bool,
    /// A step to undo, a step to redo.
    pub undo: bool,
    pub redo: bool,
    /// Selected clips (web `clipIds()`).
    pub clips: usize,
    /// The clips the clip verbs act on: the selected ones, or the selected time's.
    pub picked: usize,
    /// Of those, the ones on the track itself (not on a take lane).
    pub picked_main: usize,
    pub picked_midi: usize,
    /// Of those, the audio clips (a file, no notes): what the audio-only verbs act on.
    pub picked_audio: usize,
    /// One of the picked MIDI clips is an alias.
    pub aliased: bool,
    /// One of the picked clips has an original time stamp.
    pub stamped: bool,
    /// Selected time (longer than nothing), an insert line.
    pub range: bool,
    pub insert: bool,
    /// Time selected on a take lane (Copy to Main).
    pub take_sel: bool,
    /// Something else Delete takes: a tempo change, automation points or time on a lane.
    pub other_sel: bool,
    /// A track picked by its header and nothing since (no clip, time or point): Delete takes the track, as in Live.
    pub track_picked: bool,
    /// The selected tracks are every track there is: Delete Track waits, a project keeps one (Leo 2026-12-07).
    pub last_track: bool,
    /// Clips copied here, or files copied in the Finder.
    pub clipboard: bool,
    /// Plug-in cards picked in Track View, and plug-ins copied (Copy and Paste of plug-ins, #930).
    pub fx_picked: usize,
    pub fx_copied: bool,
    /// The selected track (the Track menu's).
    pub track: Option<TrackNow>,
    /// Selected tracks, and how many of them could go into a group (not VCAs).
    pub tracks_selected: usize,
    pub groupable: usize,
    pub returns: usize,
    pub picture: Option<PictureNow>,
    /// An agent edit still open (Keep or Revert).
    pub agent_edits: bool,
    /// The waveforms are drawn bigger or smaller than 1x.
    pub wave_zoomed: bool,
    /// Drum kits can be made here (AUSampler: a Mac).
    pub kits: bool,
}

/// The selected track, as its commands need it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackNow {
    pub group: bool,
    pub vca: bool,
    pub ret: bool,
    /// An audio or MIDI track (not a group, VCA or return): it holds clips.
    pub holds_clips: bool,
}

/// The picture, as File › Picture ▸ needs it (web pictureEdit.ts menu).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PictureNow {
    pub locked: bool,
    /// Its cuts (versions) and cut marks.
    pub cuts: usize,
    pub marks: usize,
    pub pops: bool,
    pub guide: bool,
    /// A Share Copy is up.
    pub shared: bool,
}

/// What only means something in Arrangement View (web ARRANGE_ONLY): it waits in Session View.
pub const ARRANGE_ONLY: &[&str] = &[
    "Center Playhead", "Cut", "Copy", "Paste", "Duplicate", "Split", "Heal", "Crossfade", "Fade In to Insert Line",
    "Fade Out from Insert Line", "Remove Crossfade", "Clip Gain Up 1 dB", "Clip Gain Down 1 dB", "Delete Time", "Insert Silence",
    "Cut Time", "Paste Time", "Duplicate Time", "Delete", "Select All", "Deselect", "Nudge Left", "Nudge Right", "Select Previous Clip", "Select Next Clip",
    "Move Left One Frame", "Move Right One Frame", "Spot Clip…", "Go to Next Hit", "Go to Previous Hit", "Select to Next Hit",
    "Select to Previous Hit", "Select Track Above", "Select Track Below", "Taller Tracks", "Shorter Tracks", "Zoom In",
    "Zoom Out", "Zoom to Selection", "Zoom Back", "Zoom Toggle", "Fit Project in Window", "Fit Tracks in Window",
    "Narrow Grid", "Widen Grid", "Snap On or Off", "Play Selection", "Paste and Fill", "Repeat…", "Trim to Selection",
    "Trim Start to Insert Line", "Trim End to Insert Line", "Delete and Close Gap", "Restore Last Selection",
    "Restore Next Selection", "Move Selection to Track Above", "Move Selection to Track Below", "Extend Selection to Track Above",
    "Extend Selection to Track Below", "Rename Clip…", "Waveform Zoom In", "Waveform Zoom Out", "Taller Selected Tracks",
    "Shorter Selected Tracks", "Move Selected Tracks Up", "Move Selected Tracks Down",
];

/// Clip verbs that work on audio only (Pro Tools' AudioSuite and clip tools, #839): with only MIDI clips picked they
/// grey out and `why_not` says so, never "nothing in the audio track". Consolidate works on MIDI too (Live's Cmd+J).
pub const AUDIO_ONLY: &[&str] = &[
    "Strip Silence…", "Quantize Audio…", "Normalize…", "Reverse", "Separate Clip at Transients", "Separate Clip on Grid",
    "Render with Plug-in…", "Slice to MIDI Track at Transients", "Slice to MIDI Track on Grid", "New Drum Kit from Clips",
    "Fades…", "Crossfade", "Delete Fades", "Remove Crossfade",
];

/// Why the command named `name` can't run now, in words for the status line, where its rule has one to say (only
/// MIDI clips picked for an audio-only verb). None when it can run or has nothing more to say than its grey.
pub fn why_not(name: &str, n: &Now) -> Option<String> {
    if can_run(name, n) || n.dragging || !AUDIO_ONLY.contains(&name) || n.picked == 0 || n.picked_audio > 0 { return None; }
    let verb = name.trim_end_matches('…');
    Some(format!("{verb} works on audio clips: the selection has only MIDI clips"))
}

/// Every name the rules below check (a test holds them to the table's names, so a renamed item can't lose its check).
pub const RULED: &[&str] = &[
    "Undo", "Redo", "Paste", "Paste and Fill", "Cut", "Copy", "Repeat…", "Heal", "Crossfade", "Fades…", "Strip Silence…",
    "Quantize Audio…", "Delete Fades", "Remove Crossfade", "Lock Clip", "Normalize…", "Trim End to Next Clip",
    "Trim Start to Previous Clip", "Reverse", "Consolidate", "Separate Clip at Transients", "Separate Clip on Grid",
    "Reset Clip Gain", "Slice to MIDI Track at Transients", "Slice to MIDI Track on Grid", "New Drum Kit from Clips",
    "Mute Clip", "Rename Clip…", "Spot Clip…", "Render with Plug-in…", "Close Gaps", "Move Clip Start to Playhead",
    "Move Clip End to Playhead", "Save as MIDI File…", "Duplicate as Alias", "Link as Aliases", "Unlink Alias",
    "Spot to Original Time Stamp", "Duplicate", "Trim to Selection", "Delete Time", "Insert Silence", "Cut Time", "Paste Time",
    "Duplicate Time",
    "Insert Silence on These Tracks", "Delete and Close Gap", "Trim Start to Insert Line", "Trim End to Insert Line",
    "Copy Selection to Main", "Delete", "Rename Track…", "Solo", "Move Selected Tracks Up", "Move Selected Tracks Down",
    "Delete Track", "Mute", "Solo Safe", "Make Inactive", "Timebase: Bars", "Timebase: Time",
    "Duplicate Track", "Commit Track", "Ungroup Tracks", "Group Tracks", "Taller Selected Tracks", "Shorter Selected Tracks",
    "New Return Track", "Revert Last Agent Edit", "Reset Waveform Zoom", "Move Left One Frame", "Move Right One Frame", "Next Cut Mark",
    "Previous Cut Mark", "Show Picture Window", "Quarter Size", "Half Size", "Actual Size", "Double Size",
    "Full Screen Picture", "Timecode Overlay", "Keep Picture on Top", "Offset for You…", "Lock Picture", "Add New Cut…",
    "Spot Video…", "Set Picture Timecode…", "Make Playable Copy…", "Delete Picture Track…", "New Cut from Link…",
    "Compare with Earlier Cut…", "Add Head and Tail Pops…", "Check 2-Pop Sync", "Sections from Cut Marks",
    "Add Guide Audio from Video", "Share Picture Copy…", "Stop Sharing the Picture…",
];

/// Every command name this module names (its rules and Session View's), for the table's test.
pub fn names() -> impl Iterator<Item = &'static str> { RULED.iter().chain(ARRANGE_ONLY).copied() }

/// Whether the command named `name` (its menu item's words in the table) can run now. A name with no rule runs.
pub fn can_run(name: &str, n: &Now) -> bool {
    if n.dragging { return false; } // no undo or edits in the middle of a drag (N4)
    // Plug-in cards picked in Track View copy, and copied plug-ins paste, in either view (#930).
    if (name == "Copy" && n.fx_picked > 0) || (name == "Paste" && n.fx_copied) { return true; }
    if n.session_view && ARRANGE_ONLY.contains(&name) { return false; }
    let sel = n.clips > 0 || n.range; // web hasSel
    let track = n.track.as_ref();
    let pic = n.picture.as_ref();
    let pic_open = pic.is_some_and(|p| !p.locked);
    // Only MIDI clips picked: the audio-only verbs have nothing to act on (#839).
    if AUDIO_ONLY.contains(&name) && n.picked > 0 && n.picked_audio == 0 { return false; }
    match name {
        "Undo" => n.undo,
        "Redo" => n.redo,
        "Paste" => n.clipboard,
        "Paste and Fill" => n.clipboard && n.range,
        "Cut" | "Copy" | "Repeat…" | "Heal" | "Crossfade" | "Fades…" | "Strip Silence…" | "Quantize Audio…" | "Delete Fades"
        | "Remove Crossfade" | "Lock Clip" | "Normalize…" | "Trim End to Next Clip" | "Trim Start to Previous Clip" | "Reverse"
        | "Consolidate" | "Separate Clip at Transients" | "Separate Clip on Grid" | "Reset Clip Gain" => sel,
        "Slice to MIDI Track at Transients" | "Slice to MIDI Track on Grid" => n.kits && sel,
        "New Drum Kit from Clips" => n.kits && n.clips > 0,
        "Mute Clip" => sel || track.is_some(), // with no clip, the selected track's mute (web muteClips)
        "Rename Clip…" => n.clips > 0 || n.track_picked,
        "Spot Clip…" => n.clips > 0,
        "Render with Plug-in…" => n.picked > 0,
        "Close Gaps" => n.picked > 1,
        "Move Clip Start to Playhead" | "Move Clip End to Playhead" => n.picked_main > 0,
        "Save as MIDI File…" | "Duplicate as Alias" => n.picked_midi > 0,
        "Link as Aliases" => n.picked_midi > 1,
        "Unlink Alias" => n.aliased,
        "Spot to Original Time Stamp" => n.stamped,
        "Duplicate" => sel || track.is_some_and(|t| t.holds_clips),
        "Paste Time" => n.clipboard,
        "Trim to Selection" | "Delete Time" | "Insert Silence" | "Cut Time" | "Duplicate Time" | "Insert Silence on These Tracks" | "Delete and Close Gap" => n.range,
        "Trim Start to Insert Line" | "Trim End to Insert Line" => n.clips > 0 || n.insert,
        "Copy Selection to Main" => n.take_sel,
        // A picked last track still takes the key, which says it stays.
        "Delete" => n.take_sel || n.other_sel || sel || n.track_picked,
        // The Track menu acts on the selected track.
        "Rename Track…" | "Solo" | "Move Selected Tracks Up" | "Move Selected Tracks Down" => track.is_some(),
        "Delete Track" => track.is_some() && !n.last_track,
        "Mute" => track.is_some(),
        "Solo Safe" | "Make Inactive" => track.is_some_and(|t| !t.vca),
        "Timebase: Bars" | "Timebase: Time" => track.is_some_and(|t| !t.ret && !t.vca),
        "Duplicate Track" => track.is_some_and(|t| !t.group && !t.vca),
        "Commit Track" => track.is_some_and(|t| t.holds_clips),
        "Ungroup Tracks" => track.is_some_and(|t| t.group),
        "Group Tracks" => n.groupable > 0,
        "Taller Selected Tracks" | "Shorter Selected Tracks" => n.tracks_selected > 0 || track.is_some(),
        "New Return Track" => n.returns < 4,
        "Revert Last Agent Edit" => n.agent_edits,
        "Reset Waveform Zoom" => n.wave_zoomed,
        // The picture's (web pictureEdit.ts): with none, only adding one.
        "Move Left One Frame" | "Move Right One Frame" | "Next Cut Mark" | "Previous Cut Mark" | "Show Picture Window"
        | "Quarter Size" | "Half Size" | "Actual Size" | "Double Size" | "Full Screen Picture" | "Timecode Overlay"
        | "Keep Picture on Top" | "Offset for You…" | "Lock Picture" => pic.is_some(),
        "Add New Cut…" | "Spot Video…" | "Set Picture Timecode…" | "Make Playable Copy…" | "Delete Picture Track…"
        | "New Cut from Link…" => pic_open,
        "Compare with Earlier Cut…" => pic.is_some_and(|p| p.cuts > 1),
        "Add Head and Tail Pops…" => pic.is_some_and(|p| !p.pops),
        "Check 2-Pop Sync" => pic.is_some_and(|p| p.pops),
        "Sections from Cut Marks" => pic.is_some_and(|p| p.marks > 0),
        "Add Guide Audio from Video" => pic.is_some_and(|p| !p.guide),
        "Share Picture Copy…" => pic.is_some_and(|p| !p.shared),
        "Stop Sharing the Picture…" => pic.is_some_and(|p| p.shared),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with a clip selected, an undo step, a track picked and a picture: most things can run.
    fn busy() -> Now {
        Now {
            undo: true, clips: 1, picked: 1, picked_main: 1, picked_audio: 1, insert: true, clipboard: true, tracks_selected: 1, groupable: 1,
            track: Some(TrackNow { holds_clips: true, ..Default::default() }),
            picture: Some(PictureNow { cuts: 2, marks: 3, ..Default::default() }), ..Default::default()
        }
    }

    #[test]
    fn the_old_apps_checks_command_by_command() {
        let empty = Now::default();
        let range = Now { range: true, ..Default::default() };
        let group = Now { track: Some(TrackNow { group: true, ..Default::default() }), ..Default::default() };
        let vca = Now { track: Some(TrackNow { vca: true, ..Default::default() }), ..Default::default() };
        let locked = Now { picture: Some(PictureNow { locked: true, ..Default::default() }), ..Default::default() };
        // (command, state, can run)
        let table: &[(&str, &Now, bool)] = &[
            ("Undo", &empty, false), ("Undo", &busy(), true), ("Redo", &busy(), false),
            ("Paste", &empty, false), ("Paste", &busy(), true),
            ("Paste and Fill", &busy(), false), ("Paste and Fill", &Now { range: true, clipboard: true, ..Default::default() }, true),
            ("Cut", &empty, false), ("Copy", &range, true), ("Heal", &busy(), true), ("Consolidate", &empty, false),
            ("Delete Time", &busy(), false), ("Delete Time", &range, true), ("Insert Silence", &range, true),
            ("Delete and Close Gap", &empty, false), ("Trim to Selection", &busy(), false),
            ("Trim Start to Insert Line", &Now { insert: true, ..Default::default() }, true), ("Trim End to Insert Line", &empty, false),
            ("Delete", &empty, false), ("Delete", &Now { other_sel: true, ..Default::default() }, true), ("Delete", &Now { take_sel: true, ..Default::default() }, true),
            ("Delete", &Now { track_picked: true, ..Default::default() }, true), ("Delete", &Now { track_picked: true, last_track: true, ..Default::default() }, true),
            ("Delete Track", &group, true), ("Delete Track", &Now { last_track: true, ..group.clone() }, false),
            ("Copy Selection to Main", &busy(), false), ("Copy Selection to Main", &Now { take_sel: true, ..Default::default() }, true),
            ("Close Gaps", &busy(), false), ("Close Gaps", &Now { picked: 2, ..Default::default() }, true),
            ("Link as Aliases", &Now { picked_midi: 1, ..Default::default() }, false), ("Duplicate as Alias", &Now { picked_midi: 1, ..Default::default() }, true),
            ("Unlink Alias", &busy(), false), ("Spot to Original Time Stamp", &busy(), false),
            ("Rename Clip…", &range, false), ("Render with Plug-in…", &busy(), true),
            ("Mute Clip", &empty, false), ("Mute Clip", &group, true),
            ("Duplicate", &empty, false), ("Duplicate", &busy(), true), ("Duplicate", &group, false),
            ("Slice to MIDI Track on Grid", &busy(), false), ("Slice to MIDI Track on Grid", &Now { kits: true, ..busy() }, true),
            ("Rename Track…", &empty, false), ("Ungroup Tracks", &busy(), false), ("Ungroup Tracks", &group, true),
            ("Group Tracks", &empty, false), ("Group Tracks", &busy(), true),
            ("Duplicate Track", &group, false), ("Commit Track", &busy(), true), ("Commit Track", &group, false),
            ("Make Inactive", &vca, false), ("Timebase: Time", &vca, false), ("Solo", &vca, true),
            ("New Return Track", &Now { returns: 4, ..Default::default() }, false), ("New Return Track", &empty, true),
            ("Revert Last Agent Edit", &empty, false), ("Reset Waveform Zoom", &empty, false),
            ("Show Picture Window", &empty, false), ("Show Picture Window", &locked, true), ("Next Cut Mark", &busy(), true),
            ("Spot Video…", &locked, false), ("Spot Video…", &busy(), true), ("Lock Picture", &locked, true),
            ("Compare with Earlier Cut…", &locked, false), ("Compare with Earlier Cut…", &busy(), true),
            ("Check 2-Pop Sync", &busy(), false), ("Add Head and Tail Pops…", &busy(), true),
            ("Stop Sharing the Picture…", &busy(), false), ("Sections from Cut Marks", &busy(), true), ("Import Video…", &empty, true),
            // Commands with nothing to check always run.
            ("Play or Stop", &empty, true), ("Zoom In", &empty, true), ("Save", &empty, true), ("Split", &empty, true),
        ];
        for (name, now, want) in table { assert_eq!(can_run(name, now), *want, "{name} with {now:?}"); }
    }

    #[test]
    fn audio_only_verbs_grey_on_midi_clips_and_say_why() {
        // #839: two MIDI clips picked (Cmd+J's case): Consolidate runs, the audio verbs grey with words that fit.
        let midi = Now { clips: 2, picked: 2, picked_main: 2, picked_midi: 2, ..Default::default() };
        assert!(can_run("Consolidate", &midi));
        for name in AUDIO_ONLY {
            assert!(!can_run(name, &midi), "{name} on MIDI clips");
            let why = why_not(name, &midi).unwrap();
            assert!(why.contains("MIDI") && !why.contains("audio track"), "{why}");
            let mixed = Now { picked_audio: 1, ..midi.clone() };
            assert!(why_not(name, &mixed).is_none(), "{name}: an audio clip among them runs");
        }
        assert!(why_not("Reverse", &Now::default()).is_none(), "nothing picked: just grey");
        assert_eq!(why_not("Normalize…", &midi).unwrap(), "Normalize works on audio clips: the selection has only MIDI clips");
    }

    #[test]
    fn nothing_runs_in_the_middle_of_a_drag() {
        let drag = Now { dragging: true, ..busy() };
        for name in ["Undo", "Paste", "Cut", "Delete", "Play or Stop", "Zoom In", "Rename Track…", "Save"] {
            assert!(can_run(name, &busy()), "{name} runs without the drag");
            assert!(!can_run(name, &drag), "{name} waits for the drag");
        }
    }

    #[test]
    fn session_view_keeps_the_arrangements_own_commands() {
        let s = Now { session_view: true, ..busy() };
        for name in ["Cut", "Paste", "Nudge Left", "Zoom In", "Select All"] { assert!(!can_run(name, &s), "{name}"); }
        for name in ["Undo", "Play or Stop", "Rename Track…", "Session View"] { assert!(can_run(name, &s), "{name}"); }
    }

    #[test]
    fn picked_plug_in_cards_copy_and_copied_plug_ins_paste() {
        let empty = Now::default();
        assert!(!can_run("Copy", &empty) && !can_run("Paste", &empty));
        assert!(can_run("Copy", &Now { fx_picked: 2, ..Default::default() }), "cards picked in Track View");
        assert!(can_run("Paste", &Now { fx_copied: true, session_view: true, ..Default::default() }), "in Session View too");
        assert!(!can_run("Paste", &Now { fx_copied: true, dragging: true, ..Default::default() }), "not in a drag");
    }

    #[test]
    fn every_ruled_name_has_a_rule() {
        // With nothing selected and no picture, every checked command waits; a return can still be added.
        for name in RULED { assert!(!can_run(name, &Now::default()) || *name == "New Return Track", "{name} has no rule in can_run"); }
    }

    #[test]
    fn every_arrange_only_name_is_distinct() {
        let mut v = ARRANGE_ONLY.to_vec();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), ARRANGE_ONLY.len());
    }
}
