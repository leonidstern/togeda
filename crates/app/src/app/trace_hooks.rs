//! The feedback trace's eyes in the window (editor_core::trace): the commands run (from the table, whichever way
//! they were started: a key, a menu, a button), keys no command took, presses on named controls (the kit logs
//! those), sheets, edits, play and stop, and the status line. Only ids and the app's own words: never a typed
//! character, a name or a picture of the screen.
use editor_core::trace;
use gpui::{App, prelude::*};
#[cfg(test)]
use std::any::TypeId;

/// Once at start: the trace opens on the data folder, and keys that run no command are logged.
pub fn init(data_dir: &std::path::Path, cx: &mut App) {
    trace::start(data_dir);
    cx.observe_keystrokes(|ev, _, _| {
        // Typing is never logged. A key with a modifier, or a named key (Esc, Return, arrows), is; the commands
        // it ran are logged by `capture` as commands.
        let k = &ev.keystroke;
        let named = k.key.chars().count() > 1;
        let modified = k.modifiers.platform || k.modifiers.control || k.modifiers.alt;
        let typed = matches!(k.key.as_str(), "space" | "backspace" | "delete" | "enter") && !modified;
        if ev.action.is_none() && !typed && (named || modified) { {
            let m = &k.modifiers;
            let mut s = String::new();
            for (on, w) in [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-")] { if on { s.push_str(w); } }
            trace::log("key", format!("{s}{}", k.key));
        }; }
    }).detach();
}

/// Every action of the editor, so each can be seen on its way to whoever handles it.
macro_rules! every_action {
    ($apply:ident) => {
        $apply!(
    PlayStop, Record, GoToStart, Undo, Redo, Save, Split, SeparateAtTransients, SeparateOnGrid, StripSilence,
    QuantizeAudio, MidiMapMode, FadesDialog, AutomationFollowsEdit, SliceAtTransients, SliceOnGrid, DrumKitFromClips, Delete, Cut, Copy, Paste, Duplicate,
    NudgeLeft, NudgeRight, DeleteTime, InsertSilence, SelectAll, Deselect, ToggleSessionView, FadeIn, FadeOut,
    DeleteFades, ClipGainUp, ClipGainDown, ShowTakes, ShowOverview, ShowTempoTrack, ShowPlanRow, CopyToMain,
    LoopPlayback, SetLoopStart, SetLoopEnd, NextCut, PreviousCut, NextComment, PreviousComment, AddComment, ExportCommentsCsv, ExportCommentsMidi, Export, Share,
    AddVideo, NewCut, CompareCuts, SpotVideo, PictureOffset, PictureTimecode, LockPicture, AddPops, CheckPops, CutSections, GuideAudio,
    PlayableCopy, VideoFromLink, SharePicture, StopSharingPicture, DeletePicture, ShowPictureWindow, PictureFullScreen, PictureOverlay, PictureOnTop, PictureQuarter, PictureHalf, PictureActual,
    PictureDouble,
    ProjectSettings, SaveVersion, ImportTracks, ImportAudio, SaveAsNewProject, ShowInFinder, CloseWindow,
    Alternatives, NewAlternative, UseAsMain, BringTracksToMain, LockToThisMac, UnlockFromThisMac,
    CopyLinkForAgent, RenameAlternative, DeleteAlternative, Consolidate, RenderWithPlugin, NewMidiTrack,
    NewReturnTrack, MonoCheck, BypassAll, MeasureLoudness, AppSettings, ShowAudio, ExpandClipView, SnapToggle,
    NarrowGrid, WidenGrid, TripletGrid, ZoomIn, ZoomOut, ZoomToSelection, ZoomBack, ZoomToggle, FitProject,
    FollowPlayback, StopReturns, WaveformZoomIn, WaveformZoomOut, ResetWaveformZoom, GoToEnd, BackOneBar, ForwardOneBar, PlaySelection, GoToPosition, ShowClipLauncher,
    ShowDetailView, CaptureMidi, Repeat, Heal, Crossfade, RemoveCrossfade, TrimToSelection,
    TrimStartToInsertLine, TrimEndToInsertLine, TrimToNextClip, TrimToPreviousClip, RevertLastAgentEdit,
    RenameClip, MuteClip, LockClip, ResetClipGain, NormalizeClips, ReverseClips, ClipColorTrack, ClipColor0,
    ClipColor1, ClipColor2, ClipColor3, ClipColor4, ClipColor5, ClipColor6, ClipColor7, ClipColor8,
    ClipColor9, ClipColor10, ClipColor11, RenameTrack, TrackColor0, TrackColor1, TrackColor2, TrackColor3,
    TrackColor4, TrackColor5, TrackColor6, TrackColor7, TrackColor8, TrackColor9, TrackColor10, TrackColor11,
    TimebaseBars, TimebaseTime, ProtectTrack, MakeInactive, DuplicateTrack, DeleteTrack, NewAudioTrack,
    CommitTrack, SendFeedback, KeyboardShortcuts, CloseTab, ReopenClosedTab, NextTab, PreviousTab,
    GroupTracks, RestoreNextSelection, RestoreSelection, SelectNextClip, SelectPreviousClip, ShorterSelectedTracks,
    ShorterTracks, TallerSelectedTracks, TallerTracks, UngroupTracks, SendForReview, StopSharing,
    PasteAndFill, ShuffleDelete, InsertSilenceHere, CloseGaps, SelectAfterInsertLine, MoveClipStartToPlayhead,
    GoToNextHit, GoToPreviousHit, SelectToNextHit, SelectToPreviousHit, MoveSelectionUp, MoveSelectionDown,
    ExtendSelectionUp, ExtendSelectionDown, SpotClip, SpotToTimeStamp, InsertMidiClip,
    MoveClipEndToPlayhead, SaveAsMidiFile, DuplicateAsAlias, LinkAsAliases, UnlinkAlias, MuteTrack, SoloTrack, SoloSafe,
    FindTrack, MoveTracksUp, MoveTracksDown, AllTracksBars, AllTracksTime, TrackHeightStandard, ShowComments, ShowNotes,
    ShowVersionHistory, ShowUndoHistory, AddSection, PreviousSection, NextSection, Buffer64, Buffer128, Buffer256,
    Buffer512, Buffer1024, Buffer2048, RescanPlugins, InfoBarHelp,
    SelectTrackAbove, SelectTrackBelow, MoveLeftOneFrame, MoveRightOneFrame, FitTracks, CenterPlayhead, BarsOrTime, ClipOrTrackView
        )
    };
}

/// The root takes a capture listener for each action: it logs the command by its action's name ("Split", "ExportAudio")
/// and never stops it, so it is seen whether a key, a menu or a button started it.
pub fn capture<E: InteractiveElement>(root: E) -> E {
    macro_rules! hook {
        ($($a:ident),* $(,)?) => {{
            let mut root = root;
            $( root = root.capture_action(|_: &crate::commands::$a, _, _| trace::log("cmd", stringify!($a))); )*
            root
        }};
    }
    every_action!(hook)
}

/// The root checks each command before whoever handles it (editor_core::canrun, web main.tsx `canRun`): one that
/// can't run now (a drag in its middle, no clip, no selected time, nothing to undo...) stops there, whether a key,
/// the menu bar or a button sent it. Put it before `capture`, so the trace logs only what ran.
pub(super) fn gate<E: InteractiveElement>(root: E, tl: gpui::WeakEntity<super::timeline::Timeline>) -> E {
    macro_rules! hook {
        ($($a:ident),* $(,)?) => {{
            let mut root = root;
            $( { let tl = tl.clone(); root = root.capture_action(move |_: &crate::commands::$a, _, cx| allow(std::any::TypeId::of::<crate::commands::$a>(), &tl, cx)); } )*
            root
        }};
    }
    every_action!(hook)
}

/// The table's command an action runs, by the action's type.
fn command_of(t: std::any::TypeId) -> Option<&'static str> {
    static BY_TYPE: std::sync::OnceLock<std::collections::HashMap<std::any::TypeId, &'static str>> = std::sync::OnceLock::new();
    BY_TYPE.get_or_init(|| crate::commands::COMMANDS.iter().map(|c| ((c.action)().as_any().type_id(), c.name)).collect()).get(&t).copied()
}

/// Whether the command can run now: the timeline's state and the drags. One that can't goes no further.
fn allow(t: std::any::TypeId, tl: &gpui::WeakEntity<super::timeline::Timeline>, cx: &mut App) {
    let Some(name) = command_of(t) else { return };
    let mut now = tl.upgrade().map(|t| t.read(cx).can_now(cx)).unwrap_or_default();
    now.dragging = crate::drags::active(cx);
    if !editor_core::canrun::can_run(name, &now) {
        trace::log("cmd-off", name);
        cx.stop_propagation();
    }
}

/// The type of each action `capture` watches (a test checks the table's are all there).
#[cfg(test)]
fn watched() -> Vec<TypeId> {
    macro_rules! ids {
        ($($a:ident),* $(,)?) => { vec![$(TypeId::of::<crate::commands::$a>()),*] };
    }
    every_action!(ids)
}

/// What a sheet is called in the trace.
pub fn sheet_name(v: &gpui::AnyView) -> &'static str {
    use crate::panels::{export::ExportSheet, settings::SettingsSheet, share::ShareSheet, feedback::FeedbackSheet};
    if v.clone().downcast::<ShareSheet>().is_ok() { "Share" }
    else if v.clone().downcast::<ExportSheet>().is_ok() { "Export" }
    else if v.clone().downcast::<SettingsSheet>().is_ok() { "Project Settings" }
    else if v.clone().downcast::<FeedbackSheet>().is_ok() { "Send Feedback" }
    else if v.clone().downcast::<crate::panels::picture_ask::AskSheet>().is_ok() { "Picture" }
    else if v.clone().downcast::<crate::panels::review::ReviewSheet>().is_ok() { "Send for Review" }
    else if v.clone().downcast::<crate::panels::conform::ConformSheet>().is_ok() { "Conform" }
    else if v.clone().downcast::<crate::panels::app_settings::AppSettings>().is_ok() { "Settings" }
    else if v.clone().downcast::<crate::panels::shortcuts::ShortcutsSheet>().is_ok() { "Keyboard Shortcuts" }
    else { "sheet" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_of_the_table_is_watched() {
        let seen = watched();
        for c in crate::commands::COMMANDS {
            assert!(seen.contains(&(c.action)().as_any().type_id()), "{} is not in every_action!", c.name);
        }
    }
}
