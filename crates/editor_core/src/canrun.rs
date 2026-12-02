//! Whether a command can run now (web main.tsx `canRun` and each command's `enabled`): one check for its key, the
//! menu bar and the right-click menus, by the command's name in the editor's table (crates/app/src/commands.rs).
//! Nothing runs in the middle of a drag but Esc, which cancels the drag (N4, F3); in Session View the arrangement's
//! own commands wait; the rest need what they act on: a clip, selected time, a track, the picture, a copy, a step to
//! undo. Clip edits wait too when every clip they would change sits on a protected track (Model.shut).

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
    /// One of the picked MIDI clips is an alias.
    pub aliased: bool,
    /// One of the picked clips has an original time stamp.
    pub stamped: bool,
    /// Every picked clip sits on a protected track.
    pub picked_protected: bool,
    /// Selected time (longer than nothing), an insert line.
    pub range: bool,
    pub insert: bool,
    /// Time selected on a take lane (Copy to Main).
    pub take_sel: bool,
    /// Something else Delete takes: a tempo change, automation points or time on a lane, bars of the Plan row.
    pub other_sel: bool,
    /// Clips copied here, or files copied in the Finder.
    pub clipboard: bool,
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
    /// The open project is an alternative, not the Main.
    pub alternative: bool,
    /// Drum kits can be made here (AUSampler: a Mac).
    pub kits: bool,
}

/// The selected track, as its commands need it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackNow {
    pub group: bool,
    pub vca: bool,
    pub ret: bool,
    pub protected: bool,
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
    "Delete", "Select All", "Deselect", "Nudge Left", "Nudge Right", "Select Previous Clip", "Select Next Clip",
    "Move Left One Frame", "Move Right One Frame", "Spot Clip…", "Go to Next Hit", "Go to Previous Hit", "Select to Next Hit",
    "Select to Previous Hit", "Select Track Above", "Select Track Below", "Taller Tracks", "Shorter Tracks", "Zoom In",
    "Zoom Out", "Zoom to Selection", "Zoom Back", "Zoom Toggle", "Fit Project in Window", "Fit Tracks in Window",
    "Narrow Grid", "Widen Grid", "Snap On or Off", "Play Selection", "Paste and Fill", "Repeat…", "Trim to Selection",
    "Trim Start to Insert Line", "Trim End to Insert Line", "Delete and Close Gap", "Restore Last Selection",
    "Restore Next Selection", "Move Selection to Track Above", "Move Selection to Track Below", "Extend Selection to Track Above",
    "Extend Selection to Track Below", "Rename Clip…", "Waveform Zoom In", "Waveform Zoom Out", "Taller Selected Tracks",
    "Shorter Selected Tracks", "Move Selected Tracks Up", "Move Selected Tracks Down",
];

/// Clip edits that change the picked clips: they wait when all of them sit on protected tracks.
const CLIP_EDITS: &[&str] = &[
    "Cut", "Heal", "Crossfade", "Fades…", "Strip Silence…", "Quantize Audio…", "Delete Fades", "Remove Crossfade", "Lock Clip",
    "Mute Clip", "Normalize…", "Reverse", "Consolidate", "Trim to Selection", "Trim Start to Insert Line", "Trim End to Insert Line",
    "Trim End to Next Clip", "Trim Start to Previous Clip", "Clip Gain Up 1 dB", "Clip Gain Down 1 dB", "Reset Clip Gain",
    "Rename Clip…", "Separate Clip at Transients", "Separate Clip on Grid", "Close Gaps", "Move Clip Start to Playhead",
    "Move Clip End to Playhead", "Render with Plug-in…", "Spot Clip…", "Spot to Original Time Stamp", "Nudge Left", "Nudge Right",
];

/// Every name the rules below check (a test holds them to the table's names, so a renamed item can't lose its check).
pub const RULED: &[&str] = &[
    "Undo", "Redo", "Paste", "Paste and Fill", "Cut", "Copy", "Repeat…", "Heal", "Crossfade", "Fades…", "Strip Silence…",
    "Quantize Audio…", "Delete Fades", "Remove Crossfade", "Lock Clip", "Normalize…", "Trim End to Next Clip",
    "Trim Start to Previous Clip", "Reverse", "Consolidate", "Separate Clip at Transients", "Separate Clip on Grid",
    "Reset Clip Gain", "Slice to MIDI Track at Transients", "Slice to MIDI Track on Grid", "New Drum Kit from Clips",
    "Mute Clip", "Rename Clip…", "Spot Clip…", "Render with Plug-in…", "Close Gaps", "Move Clip Start to Playhead",
    "Move Clip End to Playhead", "Save as MIDI File…", "Duplicate as Alias", "Link as Aliases", "Unlink Alias",
    "Spot to Original Time Stamp", "Duplicate", "Trim to Selection", "Delete Time", "Insert Silence",
    "Insert Silence on These Tracks", "Delete and Close Gap", "Trim Start to Insert Line", "Trim End to Insert Line",
    "Copy Selection to Main", "Delete", "Rename Track…", "Solo", "Move Selected Tracks Up", "Move Selected Tracks Down",
    "Delete Track", "Mute", "Solo Safe", "Make Inactive", "Timebase: Bars", "Timebase: Time", "Protect Track",
    "Duplicate Track", "Commit Track", "Ungroup Tracks", "Group Tracks", "Taller Selected Tracks", "Shorter Selected Tracks",
    "New Return Track", "Revert Last Agent Edit", "Reset Waveform Zoom", "Use as Main", "Bring Tracks to Main…",
    "Rename Alternative…", "Delete Alternative…", "Move Left One Frame", "Move Right One Frame", "Next Cut Mark",
    "Previous Cut Mark", "Show Picture Window", "Quarter Size", "Half Size", "Actual Size", "Double Size",
    "Full Screen Picture", "Timecode Overlay", "Keep Picture on Top", "Offset for You…", "Lock Picture", "Add New Cut…",
    "Spot Video…", "Set Picture Timecode…", "Make Playable Copy…", "Delete Picture Track…", "New Cut from Link…",
    "Compare with Earlier Cut…", "Add Head and Tail Pops…", "Check 2-Pop Sync", "Sections from Cut Marks",
    "Add Guide Audio from Video", "Share Picture Copy…", "Stop Sharing the Picture…",
];

/// Every command name this module names (its rules, Session View's and the clip edits'), for the table's test.
pub fn names() -> impl Iterator<Item = &'static str> { RULED.iter().chain(ARRANGE_ONLY).chain(CLIP_EDITS).copied() }

/// Whether the command named `name` (its menu item's words in the table) can run now. A name with no rule runs.
pub fn can_run(name: &str, n: &Now) -> bool {
    if n.dragging { return false; } // no undo or edits in the middle of a drag (N4)
    if n.session_view && ARRANGE_ONLY.contains(&name) { return false; }
    if n.picked_protected && n.picked > 0 && CLIP_EDITS.contains(&name) { return false; }
    let sel = n.clips > 0 || n.range; // web hasSel
    let track = n.track.as_ref();
    let pic = n.picture.as_ref();
    let pic_open = pic.is_some_and(|p| !p.locked);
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
        "Rename Clip…" | "Spot Clip…" => n.clips > 0,
        "Render with Plug-in…" => n.picked > 0,
        "Close Gaps" => n.picked > 1,
        "Move Clip Start to Playhead" | "Move Clip End to Playhead" => n.picked_main > 0,
        "Save as MIDI File…" | "Duplicate as Alias" => n.picked_midi > 0,
        "Link as Aliases" => n.picked_midi > 1,
        "Unlink Alias" => n.aliased,
        "Spot to Original Time Stamp" => n.stamped,
        "Duplicate" => sel || track.is_some_and(|t| t.holds_clips),
        "Trim to Selection" | "Delete Time" | "Insert Silence" | "Insert Silence on These Tracks" | "Delete and Close Gap" => n.range,
        "Trim Start to Insert Line" | "Trim End to Insert Line" => n.clips > 0 || n.insert,
        "Copy Selection to Main" => n.take_sel,
        // Clips all on protected tracks stay; a take, a tempo change or points still go.
        "Delete" => n.take_sel || n.other_sel || (sel && !(n.picked_protected && n.picked > 0)),
        // The Track menu acts on the selected track.
        "Rename Track…" | "Solo" | "Move Selected Tracks Up" | "Move Selected Tracks Down" | "Delete Track" => track.is_some(),
        "Mute" => track.is_some_and(|t| !t.protected),
        "Solo Safe" | "Make Inactive" => track.is_some_and(|t| !t.vca),
        "Timebase: Bars" | "Timebase: Time" => track.is_some_and(|t| !t.ret && !t.vca),
        "Protect Track" => track.is_some_and(|t| !t.group && !t.vca),
        "Duplicate Track" => track.is_some_and(|t| !t.group && !t.vca),
        "Commit Track" => track.is_some_and(|t| t.holds_clips && !t.protected),
        "Ungroup Tracks" => track.is_some_and(|t| t.group),
        "Group Tracks" => n.groupable > 0,
        "Taller Selected Tracks" | "Shorter Selected Tracks" => n.tracks_selected > 0 || track.is_some(),
        "New Return Track" => n.returns < 4,
        "Revert Last Agent Edit" => n.agent_edits,
        "Reset Waveform Zoom" => n.wave_zoomed,
        "Use as Main" | "Bring Tracks to Main…" | "Rename Alternative…" | "Delete Alternative…" => n.alternative,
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
            undo: true, clips: 1, picked: 1, picked_main: 1, insert: true, clipboard: true, tracks_selected: 1, groupable: 1,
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
            ("Make Inactive", &vca, false), ("Timebase: Time", &vca, false), ("Protect Track", &group, false), ("Solo", &vca, true),
            ("New Return Track", &Now { returns: 4, ..Default::default() }, false), ("New Return Track", &empty, true),
            ("Revert Last Agent Edit", &empty, false), ("Reset Waveform Zoom", &empty, false),
            ("Use as Main", &empty, false), ("Rename Alternative…", &Now { alternative: true, ..Default::default() }, true),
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
    fn clip_edits_wait_on_a_protected_track_but_copying_does_not() {
        let p = Now { picked_protected: true, ..busy() };
        assert!(!can_run("Heal", &p));
        assert!(!can_run("Cut", &p));
        assert!(can_run("Copy", &p));
        assert!(!can_run("Delete", &p));
        assert!(can_run("Delete", &Now { other_sel: true, ..p.clone() }), "selected automation points still go");
        assert!(!can_run("Mute", &Now { track: Some(TrackNow { protected: true, ..Default::default() }), ..Default::default() }));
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
