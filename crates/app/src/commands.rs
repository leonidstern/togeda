//! The editor's commands, in one table: each has a name (as its menu item reads), the menu it sits in, where it works
//! (a GPUI key context) and its keys in each key set (Pro Tools, Live, Logic: docs/guide/11-shortcuts.md). The menu
//! bar, the key bindings and whatever lists shortcuts are all built from `COMMANDS`, so a key is written once.
//! A view takes a command with `.on_action(cx.listener(...))` inside its `.key_context(...)`; a key nobody bound
//! still reaches `on_key_down`. A new command: one `actions!` name, one row here, one `on_action` in its view.
//! Text fields keep every key: no command runs while one is typed in.
use gpui::{actions, Action, App, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, OsAction};
use std::rc::Rc;

actions!(
    togeda,
    [
        /// Space: play from the playhead, or stop.
        PlayStop,
        /// R, F9: record a take on the track with Record Enable (else the selected empty track), or stop and keep it.
        Record,
        GoToStart,
        Undo,
        Redo,
        /// File › Save (Cmd+S): the only way the person's edits reach the project's .togeda (explicit save, Leo
        /// 2026-12-03, as Logic and Pro Tools); between Saves they are kept in a hidden copy beside it.
        Save,
        /// Splits the selected clips (or every clip under the playhead) at the playhead.
        Split,
        /// The selected clips (or time) cut at every hit in their own audio (Pro Tools' Separate Clip › At Transients).
        SeparateAtTransients,
        /// ... or at every grid line the timeline shows (Separate Clip › On Grid).
        SeparateOnGrid,
        /// Strip Silence's panel: the quiet parts of the selected clips (or time) cut out, with a preview.
        StripSilence,
        /// Edit › Automation Follows Edit (per person, off by default): moved clips take their volume and pan lines along.
        AutomationFollowsEdit,
        /// Cmd+F: the Fades dialog (fade in and out lengths and shapes for the picked clips).
        FadesDialog,
        /// Quantize Audio's panel: the hits in the selection moved onto the grid (Beat Detective).
        QuantizeAudio,
        /// Audio › MIDI Map Mode (Cmd+M as Live's, Option+M too): Map mode on or off (Esc also leaves it).
        MidiMapMode,
        /// Slice to MIDI Track › At Transients: the selection's hits become a sorted drum kit (AUSampler, Mac).
        SliceAtTransients,
        /// ... › On Grid: the selection's grid chops become a kit's pads in order from key 36.
        SliceOnGrid,
        /// ... › New Drum Kit from Clips: a pad a selected clip.
        DrumKitFromClips,
        /// Convert to MIDI › Melody: the selection's audio heard as one voice's notes on a new MIDI track (the panel).
        ConvertMelodyToMidi,
        /// ... › Drums: each hit a note on its General MIDI key.
        ConvertDrumsToMidi,
        /// ... › Beatbox to Drums: mouth sounds as Kick, Snare and Hat.
        ConvertBeatboxToDrums,
        /// ... › Chords: a chord a beat, held.
        ConvertChordsToMidi,
        Delete,
        /// The selected time's audio, or the selected clips, to the clipboard and out of the project.
        Cut,
        Copy,
        /// At the insert line (else the playhead), from its track (else the selected one) down.
        Paste,
        /// The selected time right after itself, or the clips right after themselves.
        Duplicate,
        /// The selected clips (or the playhead) one grid step earlier or later.
        NudgeLeft,
        NudgeRight,
        /// The selected time out of the whole project; what follows moves up.
        DeleteTime,
        /// The selected time's length of silence into the whole project at its start.
        InsertSilence,
        /// Live's time commands on every track: the selected time to the clipboard and out of the project; the copy's
        /// time put in at the selected time (else the insert line, else the playhead); the selected time again after
        /// itself. What follows moves (issue #840).
        CutTime,
        PasteTime,
        DuplicateTime,
        SelectAll,
        /// Esc: no clips and no time selected.
        Deselect,
        /// Cmd+Option+Z: the clip and time selection from before (again: further back); Shift: forward again.
        RestoreSelection,
        RestoreNextSelection,
        /// Control+Cmd+L and ': the clip before or after the selected one on its track.
        SelectPreviousClip,
        SelectNextClip,
        /// Cmd+G, Cmd+Shift+G: the selected tracks into a group track, and back out.
        GroupTracks,
        UngroupTracks,
        /// Option+= and -: every track taller or shorter; with Cmd the selected tracks only.
        TallerTracks,
        ShorterTracks,
        TallerSelectedTracks,
        ShorterSelectedTracks,
        /// Tab: Arrangement and Session View.
        ToggleSessionView,
        /// D: the clips under the insert line fade in from their start to it.
        FadeIn,
        /// G: they fade out from it to their end.
        FadeOut,
        /// The selected clips' fades and crossfades off.
        DeleteFades,
        /// Control+Shift+↑ and ↓: the selected clips' gain 1 dB up or down.
        ClipGainUp,
        ClipGainDown,
        /// U: the selected track's take lanes show or hide (Pro Tools' Playlists view).
        ShowTakes,
        /// Cmd+Option+O: the overview above the ruler on or off (per person).
        ShowOverview,
        ShowTempoTrack,
        ShowTimeSignatures,
        /// Shift+Option+↑: the selection on a take lane plays on its track (Pro Tools' Copy Selection to Target Playlist).
        CopyToMain,
        /// L (Cmd+Shift+L): the selected time becomes the loop, else the loop goes on or off (timeline_loop.rs).
        LoopPlayback,
        /// I and O: the loop's start and end at the insert line (the playhead while playing).
        SetLoopStart,
        SetLoopEnd,
        /// Option+Shift+. and ,: the picture's next and previous cut mark.
        NextCut,
        PreviousCut,
        /// File › Import Video… (and the corner's + Video): a video from the Finder becomes the picture, or a new cut.
        AddVideo,
        /// File › Picture ▸: the picture's own setup (web pictureEdit.ts menu).
        NewCut,
        /// File › Picture ▸ Compare with Earlier Cut…: what changed between the cut before and this one, and Conform.
        CompareCuts,
        SpotVideo,
        PictureOffset,
        PictureTimecode,
        LockPicture,
        AddPops,
        CheckPops,
        CutSections,
        GuideAudio,
        PlayableCopy,
        /// File › Video from Link… and File › Picture ▸ New Cut from Link…: the app downloads an https video file.
        VideoFromLink,
        /// File › Picture ▸ Share Picture Copy… and Stop Sharing the Picture….
        SharePicture,
        StopSharingPicture,
        DeletePicture,
        /// View: Cmd+9 / Option+V the picture window, its size, full screen and the timecode overlay.
        ShowPictureWindow,
        PictureFullScreen,
        PictureOverlay,
        PictureQuarter,
        PictureHalf,
        PictureActual,
        PictureDouble,
        /// Control+Option+. and ,: the next and previous comment's place (its bars selected, stopped, its card open).
        NextComment,
        PreviousComment,
        /// C (Pro Tools keys; Live's C is Record Enable and Logic's Cycle): Pick a Spot, then click a moment or drag bars to comment there.
        AddComment,
        /// Cmd+Shift+K: the Chat's box asks the agent, about the selected track when one is (Leo 2026-12-08, "shortcut?").
        AskAgent,
        /// Cmd+F while the Chat has the keyboard: the find line under its tabs (#912); elsewhere Cmd+F keeps its meaning.
        FindInChat,
        /// Live's and Logic's Cmd+F: the browser shows with its search box ready.
        SearchBrowser,
        /// Live's C, Logic's Control+R: Record Enable on the selected track, or off.
        RecordEnableTrack,
        /// The Comments panel's Export Comments: the open comments as a spreadsheet or as markers, into Bounced Files.
        ExportCommentsCsv,
        ExportCommentsMidi,
        /// File › Export…: the Export sheet (a mix or stems rendered by the app into Bounced Files).
        Export,
        /// File › Share…: sign in, Put Online and Share, or the online project's people and link.
        Share,
        /// File › Stop Sharing…: an online project's owner takes it back to this Mac (the Share sheet's confirm).
        StopSharing,
        /// File › Send for Review…: a mix and the section names go up for reviewers, who comment on its page.
        SendForReview,
        /// File › Set Start Timecode…: the project's Start Timecode (Project Settings was removed, Leo 2026-12-02).
        SetStartTimecode,
        /// File › Save Version…: the project as it is now, under a name (Versions tab).
        SaveVersion,
        /// Option+Shift+I: File › Import Tracks…, tracks of another project on this Mac (Pro Tools' Import Session Data).
        ImportTracks,
        /// Cmd+Shift+I: File › Import Audio…, audio files from the Finder on new tracks at the insert line (Pro Tools' Import Audio).
        ImportAudio,
        /// File › Save as New Project… (and a track header's menu): the selected tracks as a project of their own.
        SaveAsNewProject,
        /// Cmd+Shift+S: File › Save As…, the project (unsaved edits too) under a new name and place picked in the Mac's
        /// save panel, its whole folder with it; the window then has the new one open (#835).
        SaveAs,
        /// File › Collect All and Save (Live's): what the project uses from outside its folder copied in, the project
        /// pointed at the copies, then saved; a sheet lists it by where it is first (#834). No key (Live has none).
        CollectAllAndSave,
        /// File › Save a Copy…: the whole project (history, versions, audio) into a new folder in Music › Togeda, opened
        /// there; for a read-only project (deeper recs 9).
        SaveACopy,
        /// File › Find Missing Audio…: the Finder picks a folder; files missing from Audio Files are found in it by
        /// their bytes and copied in (deeper recs 10).
        FindMissingAudio,
        /// File › Clean Up Project…: what the folder holds that nothing needs (old caches, unused audio, plug-in
        /// settings nothing names, bounces unticked), the ticked ones to the Trash (project::clean).
        CleanUpProject,
        /// File › Save as Template…: the project's tracks, returns, plug-ins and their settings, without clips unless
        /// asked, in Music › Togeda › Templates (editor_core::templates).
        SaveAsTemplate,
        /// File › Show in Finder: the project's folder in Music › Togeda.
        ShowInFinder,
        /// File › Reopen with Plug-ins Off: the project plays without its plug-ins for this session (safe mode; nothing
        /// is written into the project). After a crash the project offers it by itself (editor_core::safe).
        ReopenPluginsOff,
        /// File › Close Window (Cmd+Shift+W; Cmd+W closes a tab): the save question, then the window
        /// closes and Togeda keeps running; Window › Togeda (Cmd+0) opens it again.
        CloseWindow,
        /// File › Close Tab (Cmd+W): the project's tab closes; the last tab closes the window.
        CloseTab,
        /// File › Reopen Closed Tab (Cmd+Shift+T; Live keys: Cmd+Option+Shift+T): the project closed last, in a tab again.
        ReopenClosedTab,
        /// Control+Tab and Control+Shift+Tab: the next and the previous project tab.
        NextTab,
        PreviousTab,
        /// Cmd+1 to Cmd+8: that project tab (bound beside the table, not in the menus).
        ShowTab1, ShowTab2, ShowTab3, ShowTab4, ShowTab5, ShowTab6, ShowTab7, ShowTab8,
        /// File › Lock to This Mac: the project never goes online and the app uploads nothing of it (on and off).
        LockToThisMac,
        /// File › Unlock from This Mac: Share can put it online again.
        UnlockFromThisMac,
        /// File › Copy Link for Agent: `togeda://project/<id>/<name>` and what to run, on the clipboard.
        CopyLinkForAgent,
        /// Option+Shift+3 (Pro Tools, Logic), Cmd+J (Live): the selection on each track becomes one new clip.
        Consolidate,
        /// Option+Shift+P (Pro Tools; Logic's Selection-Based Processing), Option+R (Live): a plug-in rendered onto the selected clips (AudioSuite).
        RenderWithPlugin,
        /// Cmd+Option+Shift+T: a new MIDI track after the selected one (the corner's "+ MIDI").
        NewMidiTrack,
        /// Cmd+Option+R (Live: Cmd+Option+T; its Cmd+Option+R shows or hides returns): a return track (at most four).
        NewReturnTrack,
        /// Cmd+Shift+. (Pro Tools' All MIDI Notes Off): every instrument lets go of every note, plug-in tails cut.
        Panic,
        /// Keypad 7 (Pro Tools), K (Logic): the click on every beat, heard only here (recs 1).
        ClickToggle,
        /// Cmd+K (Logic's Musical Typing): the letter keys play notes on the armed or selected MIDI track.
        ComputerMidiKeyboard,
        /// Keypad 8 (Pro Tools), Shift+K (Logic): Record counts in first (recs 2).
        CountoffToggle,
        /// Cmd+Shift+P (Pro Tools' QuickPunch): Record keeps only the punch range, set from the selected time (recs 3).
        PunchInOut,
        /// The Audio menu's Low Latency Monitoring (Logic's): plug-ins with latency go off while recording (recs 4).
        LowLatencyMonitoring,
        /// Main heard in mono, to check the mix: only I hear it.
        MonoCheck,
        /// Every plug-in bypassed, for a before and after: only I hear it.
        BypassAll,
        /// Measure Loudness… (right-click menus, no key): the mix of the selected time, else the whole project.
        MeasureLoudness,
        /// Togeda › Settings… (Cmd+,): the app's Settings (General, Plug-ins).
        AppSettings,
        /// The info bar's Audio: the Audio menu (Output, Input, Plug-ins), or closes it.
        ShowAudio,
        /// The info bar's MIDI: the MIDI menu (Controllers, Map), or closes it.
        ShowMidi,
        /// Option+4: Snap on and off. Option+1 and 2: a narrower or wider grid. Option+3: triplets on and off.
        /// Option+5: Fixed or Adaptive Grid. Live keys: Cmd+1 to 5 as in Live.
        SnapToggle,
        NarrowGrid,
        WidenGrid,
        TripletGrid,
        FixedOrAdaptiveGrid,
        /// Live's Option+← and →: the insert line to the previous or next clip edge or section on the selected tracks.
        InsertToPreviousEdge,
        InsertToNextEdge,
        /// Live's Cmd+↑ / ↓ / → / ←: the loop twice or half as long, a grid step longer or shorter.
        DoubleLoop,
        HalveLoop,
        LengthenLoop,
        ShortenLoop,
        /// Live's Cmd+Shift+L: the loop's time on every track is selected.
        SelectLoopContents,
        /// = and - (Cmd+] and Cmd+[ in Pro Tools): zoom in or out round the playhead.
        ZoomIn,
        ZoomOut,
        /// Z, Control+Cmd+]: the selected time (else clips) fills the window. X: back to the zoom before.
        ZoomToSelection,
        ZoomBack,
        /// Control+E (Pro Tools), Z (Logic): to the selection and back.
        ZoomToggle,
        /// W: the whole project in the window.
        FitProject,
        /// Cmd+Shift+F (Live: Option+Shift+F, Logic: Control+` and `): the view follows the playhead (turns the page), or stays where it is.
        FollowPlayback,
        /// Control+N (Pro Tools): Stop puts the playhead back where play started (per person, off to start).
        StopReturns,
        /// Cmd+Option+] and [: the waveforms draw taller or shorter (only the picture, not the sound); Reset puts them back.
        WaveformZoomIn,
        WaveformZoomOut,
        ResetWaveformZoom,
        /// Option+Return, End.
        GoToEnd,
        /// , and .: the bar before or after the playhead.
        BackOneBar,
        ForwardOneBar,
        /// Option+[: plays the selected time once, then stops where it began.
        PlaySelection,
        /// Option+G, /: type a position (bars.beats.sixteenths) in the toolbar.
        GoToPosition,
        /// View › Show Clip Launcher (the web's menu item; not a toolbar button).
        ShowClipLauncher,
        /// Option+D (Live: also Cmd+Option+L): the Detail View under the tracks, hidden or shown.
        ShowDetailView,
        /// View › Show or Hide Browser (Live: Cmd+Option+B): the browser on the left, as the toolbar's button.
        ShowBrowser,
        /// Cmd+Shift+C (Live's): the last phrase played on a controller, kept as a MIDI clip without Record.
        CaptureMidi,
        /// Option+R (Pro Tools): the selection N more times, end to end.
        Repeat,
        /// Cmd+J (Pro Tools, Logic): pieces of one recording that sit end to end become one clip again.
        Heal,
        /// F: crossfades where the selected clips meet (or across the selected time).
        Crossfade,
        RemoveCrossfade,
        /// Trim Clip: to the selected time (Option+Shift+T), start or end to the insert line (Option+Shift+[ and ]),
        /// end to the next clip, start to the previous one.
        TrimToSelection,
        TrimStartToInsertLine,
        TrimEndToInsertLine,
        TrimToNextClip,
        TrimToPreviousClip,
        /// Edit: the newest agent edit not yet kept is taken back, one Undo step.
        RevertLastAgentEdit,
        /// Clip: Option+Shift+N renames, Control+M (Live: 0) mutes, Lock Clip is Pro Tools' Time Lock.
        RenameClip,
        /// Shift+F10 (the UI SDK's key; the Mac has none): the selection's right-click menu, for the keyboard and VoiceOver.
        ShowMenu,
        MuteClip,
        LockClip,
        ResetClipGain,
        NormalizeClips,
        /// Option+Shift+R: each selected clip plays its audio backwards from a new file.
        ReverseClips,
        ClipColorTrack, ClipColor0, ClipColor1, ClipColor2, ClipColor3, ClipColor4, ClipColor5, ClipColor6, ClipColor7, ClipColor8, ClipColor9, ClipColor10, ClipColor11,
        /// Track: the selected track's own commands (the header's right-click menu).
        RenameTrack,
        TrackColor0, TrackColor1, TrackColor2, TrackColor3, TrackColor4, TrackColor5, TrackColor6, TrackColor7, TrackColor8, TrackColor9, TrackColor10, TrackColor11,
        TimebaseBars,
        TimebaseTime,
        MakeInactive,
        DuplicateTrack,
        DeleteTrack,
        NewAudioTrack,
        CommitTrack,
        /// Help › Send Feedback… and the info bar's bug icon: the Send Feedback sheet.
        SendFeedback,
        /// Help › Keyboard Shortcuts (Cmd+/): every command with its keys in this person's key set, and the mouse.
        KeyboardShortcuts,
        /// Edit › Paste and Fill (Cmd+Option+V): the copy repeated across the selected time (Pro Tools' Paste to Fill Selection).
        PasteAndFill,
        /// Edit › Time › Delete and Close Gap (Shift+Delete): the selected time out of the selected tracks only, their later clips move up.
        ShuffleDelete,
        /// Edit › Time › Insert Silence on These Tracks: silence as long as the selected time, on its tracks only.
        InsertSilenceHere,
        /// Edit › Time › Close Gaps: each picked clip reaches the next one on its track, with a crossfade at the join.
        CloseGaps,
        /// Edit › Select › All After Insert Line: every clip from the insert line on (on the selected tracks, else all).
        SelectAfterInsertLine,
        /// Clip › Move Clip Start / End to Playhead: the selected clips move so their start (or end) is at the playhead.
        MoveClipStartToPlayhead,
        /// Option+→ and ←: the playhead to the next or previous hit in the selected tracks' audio (Pro Tools' Tab to Transients).
        GoToNextHit,
        GoToPreviousHit,
        /// Shift+Option+→ and ←: the selected time grown to the next or previous hit.
        SelectToNextHit,
        SelectToPreviousHit,
        /// Control+P and Control+;: the selected time (or the insert line) to the track above or below.
        MoveSelectionUp,
        MoveSelectionDown,
        /// Control+Shift+P and Control+Shift+;: the selected time takes in the track above or below.
        ExtendSelectionUp,
        ExtendSelectionDown,
        /// Option+P: the selected clips move to a start you type (a position, a time or the picture's timecode).
        SpotClip,
        /// Pro Tools' Spot to Original Time Stamp: the selected clips back at the time they were recorded (their WAV's BWF stamp).
        SpotToTimeStamp,
        /// View › Keep Picture on Top: the picture in its own window above the other windows (other apps' too).
        PictureOnTop,
        /// Cmd+Shift+M: an empty MIDI clip over the selected time on a MIDI track, else one bar at the insert line.
        InsertMidiClip,
        MoveClipEndToPlayhead,
        /// Clip › Save as MIDI File…: the selected MIDI clips as a .mid, a part per track.
        SaveAsMidiFile,
        /// Clip › Duplicate as Alias, Link as Aliases, Unlink Alias (Bitwig's aliases: one set of notes, many clips).
        DuplicateAsAlias,
        LinkAsAliases,
        UnlinkAlias,
        /// Track › Mute, Solo (for me only) and Solo Safe on the selected track.
        MuteTrack,
        SoloTrack,
        SoloSafe,
        /// Track › Find Track… (Option+Cmd+F in Pro Tools' keys): type a name, the track is selected and shown.
        FindTrack,
        /// Track › Move Selected Tracks Up / Down (Option+Cmd+↑ ↓).
        MoveTracksUp,
        MoveTracksDown,
        /// Track › Timebase › Set All Tracks to Bars / Time.
        AllTracksBars,
        AllTracksTime,
        /// View › Track Height › Standard: the selected tracks back to the default height.
        TrackHeightStandard,
        /// View › Show Comments, Notes, Version History, Undo History: the side panel's tabs.
        ShowComments,
        ShowNotes,
        ShowVersionHistory,
        ShowUndoHistory,
        /// Transport › Add Section at Playhead, Go to Previous / Next Section.
        AddSection,
        PreviousSection,
        NextSection,
        /// Audio › Buffer Size › n Samples, and Rescan Plug-ins.
        Buffer64, Buffer128, Buffer256, Buffer512, Buffer1024, Buffer2048,
        /// Audio › Engine Rate › 44.1 to 96 kHz (Leo 2026-12-02, Ableton's way: this Mac's rate).
        Rate44, Rate48, Rate88, Rate96,
        RescanPlugins,
        /// Help › Info Bar Help: the info bar's words on or off.
        InfoBarHelp,
        /// ↑ and ↓: the track above or below the selected one is selected (and shown).
        SelectTrackAbove,
        SelectTrackBelow,
        /// Shift+, and Shift+.: a frame back or on (the selected clips a frame, with a picture).
        MoveLeftOneFrame,
        MoveRightOneFrame,
        /// H: every track's height so they all fit in the window.
        FitTracks,
        /// Option+C: the playhead to the middle of the view.
        CenterPlayhead,
        /// Keypad =: the toolbar's Position in bars or in minutes and seconds.
        BarsOrTime,
        /// Live's Shift+Tab, Logic's Option+Shift+D: the Detail View's Clip View or Track View.
        ClipOrTrackView,
    ]
);

/// Which keys the keyboard follows (the web's `togeda.keys`; kept per person in the editor's prefs as "keys").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
// The order is the `keys` arrays' (Pro Tools, Live, Logic); `ALL` is the picker's, Live first (Leo 2026-12-02).
pub enum KeySet { ProTools, #[default] Live, Logic }

impl KeySet {
    pub const ALL: [KeySet; 3] = [KeySet::Live, KeySet::ProTools, KeySet::Logic];
    pub fn code(self) -> &'static str { match self { KeySet::ProTools => "pt", KeySet::Live => "live", KeySet::Logic => "logic" } }
    pub fn name(self) -> &'static str { match self { KeySet::ProTools => "Pro Tools", KeySet::Live => "Live", KeySet::Logic => "Logic" } }
    /// A saved code; anything else (a set removed since) reads as Live, the default.
    pub fn from_code(c: &str) -> KeySet { KeySet::ALL.into_iter().find(|k| k.code() == c).unwrap_or_default() }
    pub fn saved() -> KeySet { crate::prefs::get("keys").and_then(|v| v.as_str().map(KeySet::from_code)).unwrap_or_default() }
    /// Remembers this person's key set on this computer.
    pub fn save(self) { crate::prefs::set("keys", serde_json::Value::from(self.code())); }
    /// A press on S that toggles Solo Safe instead of soloing, as each DAW publishes it (Leo 2026-12-18, #919 option
    /// 1): Pro Tools' Cmd-click, Logic's Control-click (a right-click on a Mac, where Control-click is one); Live has
    /// none (its Cmd-click adds to the solo), so Solo Safe is only in the track's menu there. `right`: a right press.
    pub fn solo_safe_click(self, cmd: bool, right: bool) -> bool {
        match self { KeySet::ProTools => cmd && !right, KeySet::Logic => right, KeySet::Live => false }
    }
    /// How Solo Safe is reached from S in this set, in the guide's words (None: the track's menu only).
    pub fn solo_safe_gesture(self) -> Option<&'static str> {
        match self { KeySet::ProTools => Some("Cmd-click S"), KeySet::Logic => Some("Control-click S"), KeySet::Live => None }
    }
}

/// Where a command's keys work. `Editor` is the whole window (the shell and a timeline alone both carry it),
/// `Timeline` the arrangement while it has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place { Editor, Timeline, Chat }

impl Place {
    pub fn context(self) -> &'static str { match self { Place::Editor => "Editor", Place::Timeline => "Timeline", Place::Chat => "Chat" } }
    /// The binding's predicate: never while a text field is typed in, except in the Chat, whose box is a text field
    /// (Find in Chat's Cmd+F types nothing there); the deeper Chat wins over the editor's key.
    fn predicate(self) -> String { if self == Place::Chat { self.context().to_string() } else { format!("{} && !TextField", self.context()) } }
}

pub struct Command {
    /// The menu item's words.
    pub name: &'static str,
    /// The menu bar's menu it sits in.
    pub menu: &'static str,
    pub place: Place,
    /// GPUI keystrokes ("cmd-shift-z") per key set: Pro Tools, Live, Logic. The first is the one a menu shows.
    pub keys: [&'static [&'static str]; 3],
    pub action: fn() -> Box<dyn Action>,
    /// A line before it in its menu.
    pub line: bool,
}

const fn same(k: &'static [&'static str]) -> [&'static [&'static str]; 3] { [k, k, k] }

/// The table of commands. One list gives `COMMANDS` and `table_actions!`, which calls a macro with every action of the
/// table (and any extras given), so the trace's hooks on the window's root need no second list of the names.
macro_rules! table {
    ($d:tt; $( Command { name: $n:expr, menu: $m:expr, place: $p:expr, keys: $k:expr, action: || Box::new($a:ident), line: $l:expr } ),* $(,)?) => {
        pub static COMMANDS: &[Command] = &[ $( Command { name: $n, menu: $m, place: $p, keys: $k, action: || Box::new($a), line: $l } ),* ];
        macro_rules! table_actions {
            ($d cb:ident $d(, $d extra:ident)*) => { $d cb!($($a,)* $d($d extra),*) };
        }
        pub(crate) use table_actions;
    };
}

table! { $;
    Command { name: "Save", menu: "File", place: Place::Timeline, keys: same(&["cmd-s"]), action: || Box::new(Save), line: false },
    // Save As is Cmd+Shift+S in Pro Tools, Live and Logic alike (#835).
    Command { name: "Save As…", menu: "File", place: Place::Editor, keys: [&["cmd-ctrl-s"], &["cmd-shift-s"], &["cmd-shift-s"]], action: || Box::new(SaveAs), line: false },
    // Live's File › Collect All and Save: no key in Live, Pro Tools or Logic (#834).
    Command { name: "Collect All and Save", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CollectAllAndSave), line: false },
    // Pro Tools' Bounce Mix, Live's Export Audio/Video, Logic's Bounce (docs/guide/11-shortcuts.md).
    Command { name: "Export…", menu: "File", place: Place::Editor, keys: [&["cmd-alt-b"], &["cmd-shift-r"], &["cmd-b"]], action: || Box::new(Export), line: true },
    // No key in any set, as the web's Share.
    Command { name: "Share…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(Share), line: false },
    Command { name: "Send for Review…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SendForReview), line: false },
    // No key in any set: the menu only.
    Command { name: "Stop Sharing…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(StopSharing), line: false },
    Command { name: "Set Start Timecode…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SetStartTimecode), line: false },
    Command { name: "Save Version…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SaveVersion), line: false },
    // Pro Tools' Import Session Data key in every set (docs/guide/11-shortcuts.md); Save as New Project has none.
    Command { name: "Import Audio…", menu: "File", place: Place::Editor, keys: same(&["cmd-shift-i"]), action: || Box::new(ImportAudio), line: true },
    Command { name: "Import Tracks…", menu: "File", place: Place::Editor, keys: same(&["alt-shift-i"]), action: || Box::new(ImportTracks), line: false },
    Command { name: "Import Video…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(AddVideo), line: false },
    Command { name: "Video from Link…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(VideoFromLink), line: false },
    Command { name: "Save as New Project…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SaveAsNewProject), line: false },
    Command { name: "Save a Copy…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SaveACopy), line: false },
    Command { name: "Find Missing Audio…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(FindMissingAudio), line: false },
    Command { name: "Clean Up Project…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CleanUpProject), line: false },
    Command { name: "Save as Template…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SaveAsTemplate), line: false },
    Command { name: "Show in Finder", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowInFinder), line: false },
    Command { name: "Close Tab", menu: "File", place: Place::Editor, keys: same(&["cmd-w"]), action: || Box::new(CloseTab), line: true },
    Command { name: "Close Window", menu: "File", place: Place::Editor, keys: same(&["cmd-shift-w"]), action: || Box::new(CloseWindow), line: false },
    Command { name: "Reopen Closed Tab", menu: "File", place: Place::Editor, keys: [&[], &["cmd-alt-shift-t"], &[]], action: || Box::new(ReopenClosedTab), line: false },
    Command { name: "Next Tab", menu: "View", place: Place::Editor, keys: [&[], &["ctrl-tab"], &["ctrl-tab"]], action: || Box::new(NextTab), line: true },
    Command { name: "Previous Tab", menu: "View", place: Place::Editor, keys: [&[], &["ctrl-shift-tab"], &["ctrl-shift-tab"]], action: || Box::new(PreviousTab), line: false },
    // No key in any set. Two commands, not a toggle (the menu bar has no check marks yet): a lock is lifted only by name.
    Command { name: "Lock to This Mac", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(LockToThisMac), line: true },
    Command { name: "Unlock from This Mac", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(UnlockFromThisMac), line: false },
    Command { name: "Copy Link for Agent", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CopyLinkForAgent), line: false },
    Command { name: "Undo", menu: "Edit", place: Place::Editor, keys: [&["cmd-z", "z"], &["cmd-z"], &["cmd-z"]], action: || Box::new(Undo), line: false },
    Command { name: "Redo", menu: "Edit", place: Place::Editor, keys: [&["cmd-shift-z", "shift-z"], &["cmd-shift-z"], &["cmd-shift-z"]], action: || Box::new(Redo), line: false },
    Command { name: "Revert Last Agent Edit", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(RevertLastAgentEdit), line: false },
    // Split: Cmd+E (Pro Tools also B, Separate Clip); Logic's Cmd+T (its Cmd+E is Export Track as Audio File).
    Command { name: "Split", menu: "Edit", place: Place::Timeline, keys: [&["cmd-e", "b"], &["cmd-e"], &["cmd-t"]], action: || Box::new(Split), line: true },
    Command { name: "Separate Clip at Transients", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(SeparateAtTransients), line: false },
    Command { name: "Separate Clip on Grid", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(SeparateOnGrid), line: false },
    // Pro Tools' Cmd+U; Logic's Control+X; Live has none.
    Command { name: "Strip Silence…", menu: "Clip", place: Place::Timeline, keys: [&["cmd-u"], &[], &["ctrl-x"]], action: || Box::new(StripSilence), line: false },
    Command { name: "Quantize Audio…", menu: "Clip", place: Place::Timeline, keys: [&[], &["cmd-u"], &["q"]], action: || Box::new(QuantizeAudio), line: false },
    Command { name: "Slice to MIDI Track at Transients", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(SliceAtTransients), line: false },
    Command { name: "Slice to MIDI Track on Grid", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(SliceOnGrid), line: false },
    Command { name: "New Drum Kit from Clips", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(DrumKitFromClips), line: false },
    Command { name: "Convert Melody to MIDI", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(ConvertMelodyToMidi), line: false },
    Command { name: "Convert Drums to MIDI", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(ConvertDrumsToMidi), line: false },
    Command { name: "Convert Beatbox to Drums", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(ConvertBeatboxToDrums), line: false },
    Command { name: "Convert Chords to MIDI", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(ConvertChordsToMidi), line: false },
    Command { name: "Delete", menu: "Edit", place: Place::Timeline, keys: [&["backspace", "delete", "cmd-b"], &["backspace", "delete"], &["backspace", "delete"]], action: || Box::new(Delete), line: false },
    Command { name: "Cut", menu: "Edit", place: Place::Timeline, keys: [&["cmd-x", "x"], &["cmd-x"], &["cmd-x"]], action: || Box::new(Cut), line: true },
    Command { name: "Copy", menu: "Edit", place: Place::Timeline, keys: [&["cmd-c", "c"], &["cmd-c"], &["cmd-c"]], action: || Box::new(Copy), line: false },
    Command { name: "Paste", menu: "Edit", place: Place::Timeline, keys: [&["cmd-v", "v"], &["cmd-v"], &["cmd-v"]], action: || Box::new(Paste), line: false },
    Command { name: "Paste and Fill", menu: "Edit", place: Place::Timeline, keys: [&["cmd-alt-v"], &[], &["cmd-alt-v"]], action: || Box::new(PasteAndFill), line: false },
    Command { name: "Duplicate", menu: "Edit", place: Place::Timeline, keys: same(&["cmd-d"]), action: || Box::new(Duplicate), line: false },
    // Pro Tools' Option+R (Render with Plug-in moves to Option+Shift+P there); the other sets have no key.
    Command { name: "Repeat…", menu: "Edit", place: Place::Timeline, keys: [&["alt-r"], &[], &["cmd-r"]], action: || Box::new(Repeat), line: false },
    // Cmd+J is Heal Separation in Pro Tools and Logic; Live's Cmd+J consolidates.
    Command { name: "Heal", menu: "Edit", place: Place::Timeline, keys: [&["cmd-h"], &[], &["cmd-j"]], action: || Box::new(Heal), line: false },
    // Pro Tools and Live nudge on the arrows (and Keypad − +), Logic on Option+arrows (its arrows pick clips).
    Command { name: "Nudge Left", menu: "Edit", place: Place::Timeline, keys: [&["numsub", ","], &["left", "numsub"], &["alt-left"]], action: || Box::new(NudgeLeft), line: true },
    Command { name: "Nudge Right", menu: "Edit", place: Place::Timeline, keys: [&["numadd", "."], &["right", "numadd"], &["alt-right"]], action: || Box::new(NudgeRight), line: false },
    Command { name: "Delete Time", menu: "Edit", place: Place::Timeline, keys: [&["cmd-shift-backspace"], &["cmd-shift-backspace"], &["cmd-shift-backspace"]], action: || Box::new(DeleteTime), line: true },
    // Live's time commands (Live 12 manual 42.16); Pro Tools publishes none, Logic only Repeat Section Between Locators.
    Command { name: "Cut Time", menu: "Edit", place: Place::Timeline, keys: [&[], &["cmd-shift-x"], &["ctrl-cmd-x"]], action: || Box::new(CutTime), line: false },
    Command { name: "Paste Time", menu: "Edit", place: Place::Timeline, keys: [&[], &["cmd-shift-v"], &["ctrl-cmd-v"]], action: || Box::new(PasteTime), line: false },
    // Logic keeps Cmd+Shift+D for Group Tracks.
    Command { name: "Duplicate Time", menu: "Edit", place: Place::Timeline, keys: [&[], &["cmd-shift-d"], &["ctrl-cmd-r"]], action: || Box::new(DuplicateTime), line: false },
    Command { name: "Insert Silence", menu: "Edit", place: Place::Timeline, keys: [&["cmd-shift-e"], &["cmd-i"], &["ctrl-cmd-i", "cmd-i"]], action: || Box::new(InsertSilence), line: false },
    Command { name: "Insert Silence on These Tracks", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(InsertSilenceHere), line: false },
    Command { name: "Delete and Close Gap", menu: "Edit", place: Place::Timeline, keys: same(&["shift-backspace"]), action: || Box::new(ShuffleDelete), line: false },
    Command { name: "Close Gaps", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(CloseGaps), line: false },
    Command { name: "Fade In to Insert Line", menu: "Edit", place: Place::Timeline, keys: [&["d", "ctrl-d"], &["d"], &["d"]], action: || Box::new(FadeIn), line: true },
    Command { name: "Fade Out from Insert Line", menu: "Edit", place: Place::Timeline, keys: [&["g", "ctrl-g"], &["g"], &["g"]], action: || Box::new(FadeOut), line: false },
    Command { name: "Fades…", menu: "Edit", place: Place::Timeline, keys: [&["cmd-f"], &[], &[]], action: || Box::new(FadesDialog), line: false },
    Command { name: "Search in Browser", menu: "View", place: Place::Editor, keys: [&[], &["cmd-f"], &["cmd-f"]], action: || Box::new(SearchBrowser), line: false },
    Command { name: "Automation Follows Edit", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(AutomationFollowsEdit), line: false },
    Command { name: "Delete Fades", menu: "Edit", place: Place::Timeline, keys: same(&["cmd-alt-backspace"]), action: || Box::new(DeleteFades), line: false },
    // F in Pro Tools; Live's Cmd+Option+F and F; Logic's Control+Option+X and Cmd+Option+F.
    Command { name: "Crossfade", menu: "Edit", place: Place::Timeline, keys: [&["f", "ctrl-cmd-f"], &["cmd-alt-f", "f"], &["ctrl-alt-x", "cmd-alt-f"]], action: || Box::new(Crossfade), line: false },
    Command { name: "Remove Crossfade", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(RemoveCrossfade), line: false },
    // Live's Crop is Cmd+Shift+J; Logic's Crop Regions outside Marquee Selection is Cmd+\ (its Option+Shift+T is the Tempo
    // List, Live's Add Take Lane). Logic's Set Region Start / End to Playhead (Cmd+[ / ]) trim at the insert line.
    Command { name: "Trim to Selection", menu: "Edit", place: Place::Timeline, keys: [&["cmd-t"], &["cmd-shift-j"], &["cmd-\\"]], action: || Box::new(TrimToSelection), line: true },
    Command { name: "Trim Start to Insert Line", menu: "Edit", place: Place::Timeline, keys: [&["a", "alt-shift-7", "alt-shift-["], &["alt-shift-["], &["cmd-[", "alt-shift-["]], action: || Box::new(TrimStartToInsertLine), line: false },
    Command { name: "Trim End to Insert Line", menu: "Edit", place: Place::Timeline, keys: [&["s", "alt-shift-8", "alt-shift-]"], &["alt-shift-]"], &["cmd-]", "alt-shift-]"]], action: || Box::new(TrimEndToInsertLine), line: false },
    Command { name: "Trim End to Next Clip", menu: "Edit", place: Place::Timeline, keys: [&[], &[], &["shift-\\"]], action: || Box::new(TrimToNextClip), line: false },
    Command { name: "Trim Start to Previous Clip", menu: "Edit", place: Place::Timeline, keys: same(&[]), action: || Box::new(TrimToPreviousClip), line: false },
    // Logic's ; is Move Region to Playhead Position (Pickup Clock); Logic has no key for moving a region's end there.
    Command { name: "Move Clip Start to Playhead", menu: "Edit", place: Place::Timeline, keys: [&["h"], &[], &[";"]], action: || Box::new(MoveClipStartToPlayhead), line: false },
    Command { name: "Move Clip End to Playhead", menu: "Edit", place: Place::Timeline, keys: [&["k"], &[], &[]], action: || Box::new(MoveClipEndToPlayhead), line: false },
    // Rename Clip is Option+Shift+N (Logic: Shift+N; its Option+Shift+N names regions by track); Mute Clip Control+M (Live's 0); Lock Clip has no key (Pro Tools' Time Lock).
    Command { name: "Rename Clip…", menu: "Clip", place: Place::Timeline, keys: [&["cmd-alt-shift-r"], &["cmd-r", "alt-shift-n"], &["shift-n"]], action: || Box::new(RenameClip), line: false },
    Command { name: "Show Menu", menu: "Edit", place: Place::Timeline, keys: same(&["shift-f10"]), action: || Box::new(ShowMenu), line: false },
    Command { name: "Mute Clip", menu: "Clip", place: Place::Timeline, keys: [&["cmd-m", "ctrl-m"], &["0"], &["ctrl-m"]], action: || Box::new(MuteClip), line: false },
    Command { name: "Lock Clip", menu: "Clip", place: Place::Timeline, keys: [&["ctrl-alt-l"], &[], &["cmd-pagedown"]], action: || Box::new(LockClip), line: false },
    Command { name: "Clip Gain Up 1 dB", menu: "Clip", place: Place::Timeline, keys: same(&["ctrl-shift-up"]), action: || Box::new(ClipGainUp), line: true },
    Command { name: "Clip Gain Down 1 dB", menu: "Clip", place: Place::Timeline, keys: same(&["ctrl-shift-down"]), action: || Box::new(ClipGainDown), line: false },
    Command { name: "Reset Clip Gain", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(ResetClipGain), line: false },
    Command { name: "Normalize…", menu: "Clip", place: Place::Timeline, keys: [&[], &[], &["ctrl-alt-g"]], action: || Box::new(NormalizeClips), line: true },
    Command { name: "Reverse", menu: "Clip", place: Place::Timeline, keys: [&["alt-shift-r"], &["r"], &["ctrl-shift-r"]], action: || Box::new(ReverseClips), line: false },
    Command { name: "Consolidate", menu: "Clip", place: Place::Timeline, keys: [&["alt-shift-3"], &["cmd-j"], &[]], action: || Box::new(Consolidate), line: false },
    // Pro Tools' Option+R is Repeat, so Render with Plug-in sits on Option+Shift+P there; the other sets keep Option+R.
    Command { name: "Render with Plug-in…", menu: "Clip", place: Place::Timeline, keys: [&[], &["alt-r"], &["alt-shift-p"]], action: || Box::new(RenderWithPlugin), line: false },
    Command { name: "Save as MIDI File…", menu: "Clip", place: Place::Timeline, keys: [&[], &["cmd-shift-e"], &["cmd-alt-e"]], action: || Box::new(SaveAsMidiFile), line: true },
    Command { name: "Duplicate as Alias", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(DuplicateAsAlias), line: false },
    Command { name: "Link as Aliases", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(LinkAsAliases), line: false },
    Command { name: "Unlink Alias", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(UnlinkAlias), line: false },
    Command { name: "Copy Selection to Main", menu: "Track", place: Place::Timeline, keys: same(&["alt-shift-up"]), action: || Box::new(CopyToMain), line: false },
    Command { name: "Rename Track…", menu: "Track", place: Place::Timeline, keys: [&[], &[], &["shift-enter"]], action: || Box::new(RenameTrack), line: true },
    // Pro Tools' Shift+M, M and 0 (Live's M, Logic's M); Shift+S and S (Logic's S): the selected tracks.
    Command { name: "Record Enable Track", menu: "Track", place: Place::Timeline, keys: [&["shift-r"], &["c"], &["ctrl-r"]], action: || Box::new(RecordEnableTrack), line: false },
    Command { name: "Mute", menu: "Track", place: Place::Timeline, keys: [&["shift-m"], &[], &["m"]], action: || Box::new(MuteTrack), line: false },
    Command { name: "Solo", menu: "Track", place: Place::Timeline, keys: [&["shift-s"], &["s", "shift-s"], &["s"]], action: || Box::new(SoloTrack), line: false },
    Command { name: "Solo Safe", menu: "Track", place: Place::Timeline, keys: same(&[]), action: || Box::new(SoloSafe), line: false },
    Command { name: "Timebase: Bars", menu: "Track", place: Place::Timeline, keys: same(&[]), action: || Box::new(TimebaseBars), line: false },
    Command { name: "Timebase: Time", menu: "Track", place: Place::Timeline, keys: same(&[]), action: || Box::new(TimebaseTime), line: false },
    Command { name: "Set All Tracks to Bars", menu: "Track", place: Place::Timeline, keys: same(&[]), action: || Box::new(AllTracksBars), line: false },
    Command { name: "Set All Tracks to Time", menu: "Track", place: Place::Timeline, keys: same(&[]), action: || Box::new(AllTracksTime), line: false },
    Command { name: "Make Inactive", menu: "Track", place: Place::Timeline, keys: [&[], &[], &["alt-m"]], action: || Box::new(MakeInactive), line: false },
    // Live's Cmd+T (Leo 2026-12-07, "cmd+t to add a track"): the Mac app has no browser tab to give it to. Pro Tools has
    // no key of its own for one audio track, so its set takes Live's too and keeps Cmd+Option+T; in Live's set
    // Cmd+Option+T is a return track and Cmd+Shift+T a MIDI track, as in Live (Leo 2026-12-07, "do new midi as live"):
    // Reopen Closed Tab moves to Cmd+Option+Shift+T there.
    Command { name: "New Audio Track", menu: "Track", place: Place::Timeline, keys: [&["cmd-shift-n"], &["cmd-t"], &["cmd-alt-a"]], action: || Box::new(NewAudioTrack), line: true },
    Command { name: "New MIDI Track", menu: "Track", place: Place::Timeline, keys: [&["cmd-alt-shift-t"], &["cmd-shift-t"], &["cmd-alt-s", "cmd-alt-shift-t"]], action: || Box::new(NewMidiTrack), line: false },
    Command { name: "New Return Track", menu: "Track", place: Place::Editor, keys: [&[], &["cmd-alt-t"], &["cmd-alt-r"]], action: || Box::new(NewReturnTrack), line: false },
    Command { name: "Group Tracks", menu: "Track", place: Place::Timeline, keys: [&["cmd-g"], &["cmd-g"], &["cmd-shift-d"]], action: || Box::new(GroupTracks), line: false },
    Command { name: "Ungroup Tracks", menu: "Track", place: Place::Timeline, keys: [&[], &["cmd-shift-g"], &["cmd-shift-u"]], action: || Box::new(UngroupTracks), line: false },
    // Logic's Option+Shift+D is Clip View or Track View: Duplicate Track has no key there.
    Command { name: "Duplicate Track", menu: "Track", place: Place::Timeline, keys: [&["alt-shift-d"], &["alt-shift-d"], &["cmd-alt-shift-d"]], action: || Box::new(DuplicateTrack), line: false },
    Command { name: "Delete Track", menu: "Track", place: Place::Timeline, keys: same(&["cmd-backspace"]), action: || Box::new(DeleteTrack), line: false },
    Command { name: "Find Track…", menu: "Track", place: Place::Timeline, keys: [&["cmd-alt-f"], &[], &["ctrl-cmd-t"]], action: || Box::new(FindTrack), line: true },
    Command { name: "Move Selected Tracks Up", menu: "Track", place: Place::Timeline, keys: [&[], &["cmd-alt-up"], &[]], action: || Box::new(MoveTracksUp), line: false },
    Command { name: "Move Selected Tracks Down", menu: "Track", place: Place::Timeline, keys: [&[], &["cmd-alt-down"], &[]], action: || Box::new(MoveTracksDown), line: false },
    Command { name: "Commit Track", menu: "Track", place: Place::Timeline, keys: [&["alt-shift-c"], &["cmd-b"], &["ctrl-cmd-b"]], action: || Box::new(CommitTrack), line: true },
    Command { name: "Select All", menu: "Edit", place: Place::Timeline, keys: same(&["cmd-a"]), action: || Box::new(SelectAll), line: true },
    Command { name: "Deselect", menu: "Edit", place: Place::Timeline, keys: [&[], &["escape"], &["escape", "shift-d"]], action: || Box::new(Deselect), line: false },
    Command { name: "Restore Last Selection", menu: "Edit", place: Place::Timeline, keys: same(&["cmd-alt-z"]), action: || Box::new(RestoreSelection), line: false },
    Command { name: "Restore Next Selection", menu: "Edit", place: Place::Timeline, keys: same(&["cmd-alt-shift-z"]), action: || Box::new(RestoreNextSelection), line: false },
    Command { name: "Select Previous Clip", menu: "Edit", place: Place::Timeline, keys: [&["ctrl-cmd-l", "ctrl-alt-tab"], &["ctrl-cmd-l"], &["left"]], action: || Box::new(SelectPreviousClip), line: false },
    Command { name: "Select Next Clip", menu: "Edit", place: Place::Timeline, keys: [&["ctrl-cmd-'", "ctrl-tab"], &["ctrl-cmd-'"], &["right"]], action: || Box::new(SelectNextClip), line: false },
    // Pro Tools' hit navigation (Logic: Control+. and ,); the Select to keys are the same in every set (docs/guide/11-shortcuts.md).
    // Live's Option+arrows go to clip edges (pick 10), so hits have no key in the Live set.
    Command { name: "Go to Next Hit", menu: "Edit", place: Place::Timeline, keys: [&["tab"], &[], &["ctrl-."]], action: || Box::new(GoToNextHit), line: false },
    Command { name: "Go to Previous Hit", menu: "Edit", place: Place::Timeline, keys: [&["alt-tab"], &[], &["ctrl-,"]], action: || Box::new(GoToPreviousHit), line: false },
    Command { name: "Insert Line to Next Clip Edge", menu: "Edit", place: Place::Timeline, keys: [&["'"], &["alt-right"], &[]], action: || Box::new(InsertToNextEdge), line: false },
    Command { name: "Insert Line to Previous Clip Edge", menu: "Edit", place: Place::Timeline, keys: [&["l"], &["alt-left"], &[]], action: || Box::new(InsertToPreviousEdge), line: false },
    Command { name: "Select to Next Hit", menu: "Edit", place: Place::Timeline, keys: [&["shift-tab"], &["shift-alt-right"], &["shift-right"]], action: || Box::new(SelectToNextHit), line: false },
    Command { name: "Select to Previous Hit", menu: "Edit", place: Place::Timeline, keys: [&["shift-alt-tab"], &["shift-alt-left"], &["shift-left"]], action: || Box::new(SelectToPreviousHit), line: false },
    Command { name: "Move Selection to Track Above", menu: "Edit", place: Place::Timeline, keys: same(&["ctrl-p"]), action: || Box::new(MoveSelectionUp), line: false },
    Command { name: "Move Selection to Track Below", menu: "Edit", place: Place::Timeline, keys: same(&["ctrl-;"]), action: || Box::new(MoveSelectionDown), line: false },
    Command { name: "Extend Selection to Track Above", menu: "Edit", place: Place::Timeline, keys: [&["ctrl-shift-p"], &["ctrl-shift-p"], &["shift-up", "ctrl-shift-p"]], action: || Box::new(ExtendSelectionUp), line: false },
    Command { name: "Extend Selection to Track Below", menu: "Edit", place: Place::Timeline, keys: [&["ctrl-shift-;"], &["ctrl-shift-;"], &["shift-down", "ctrl-shift-;"]], action: || Box::new(ExtendSelectionDown), line: false },
    Command { name: "Spot Clip…", menu: "Clip", place: Place::Timeline, keys: [&[], &["alt-p"], &["alt-p"]], action: || Box::new(SpotClip), line: false },
    // No key in any set (web main.tsx "spot-stamp", keys []).
    Command { name: "Spot to Original Time Stamp", menu: "Clip", place: Place::Timeline, keys: same(&[]), action: || Box::new(SpotToTimeStamp), line: false },
    Command { name: "Insert MIDI Clip", menu: "Clip", place: Place::Timeline, keys: same(&["cmd-shift-m"]), action: || Box::new(InsertMidiClip), line: false },
    Command { name: "Select All After Insert Line", menu: "Edit", place: Place::Timeline, keys: [&[], &[], &["shift-f"]], action: || Box::new(SelectAfterInsertLine), line: false },
    // Pro Tools' Mix/Edit key Cmd+= too; Logic's Option+V and X.
    Command { name: "Session View", menu: "View", place: Place::Editor, keys: [&["cmd-="], &["tab"], &["alt-v", "x", "tab"]], action: || Box::new(ToggleSessionView), line: false },
    Command { name: "Show or Hide Overview", menu: "View", place: Place::Timeline, keys: [&[], &["cmd-alt-o"], &["cmd-alt-o"]], action: || Box::new(ShowOverview), line: false },
    // Tempo on Main (Leo 2026-12-04): Main's Song Tempo lane, and the signature strip under the ruler.
    Command { name: "Show or Hide Song Tempo", menu: "View", place: Place::Timeline, keys: [&[], &[], &["cmd-shift-t"]], action: || Box::new(ShowTempoTrack), line: false },
    Command { name: "Show or Hide Time Signatures", menu: "View", place: Place::Timeline, keys: same(&[]), action: || Box::new(ShowTimeSignatures), line: false },
    Command { name: "Show or Hide Takes", menu: "Track", place: Place::Timeline, keys: [&[], &["u", "cmd-alt-u"], &["alt-f"]], action: || Box::new(ShowTakes), line: false },
    // Snap and grid (docs/guide/11-shortcuts.md "Narrow Grid / Widen Grid", "Triplet Grid", "Snap On or Off"): Option+1 to 5 in every
    // set; the Live set adds Live's Cmd+1 to 5 (Leo 2026-12-02, Live's small details pick 2), where project tabs keep Control+Tab.
    Command { name: "Snap On or Off", menu: "View", place: Place::Timeline, keys: [&["alt-4"], &["cmd-4", "alt-4"], &["cmd-g", "alt-4"]], action: || Box::new(SnapToggle), line: true },
    Command { name: "Narrow Grid", menu: "View", place: Place::Timeline, keys: [&[], &["cmd-1", "alt-1"], &["alt-1"]], action: || Box::new(NarrowGrid), line: false },
    Command { name: "Widen Grid", menu: "View", place: Place::Timeline, keys: [&[], &["cmd-2", "alt-2"], &["alt-2"]], action: || Box::new(WidenGrid), line: false },
    Command { name: "Triplet Grid On or Off", menu: "View", place: Place::Timeline, keys: [&[], &["cmd-3", "alt-3"], &["alt-3"]], action: || Box::new(TripletGrid), line: false },
    Command { name: "Fixed or Adaptive Grid", menu: "View", place: Place::Timeline, keys: [&["alt-5"], &["cmd-5", "alt-5"], &["alt-5"]], action: || Box::new(FixedOrAdaptiveGrid), line: false },
    // Zoom (guide 11): Pro Tools Cmd+] / Cmd+[, Live Cmd+= / Cmd+-, Logic Cmd+→ / Cmd+←, and = / - in all.
    Command { name: "Zoom In", menu: "View", place: Place::Timeline, keys: [&["cmd-]", "t", "="], &["cmd-=", "="], &["cmd-right", "="]], action: || Box::new(ZoomIn), line: true },
    Command { name: "Zoom Out", menu: "View", place: Place::Timeline, keys: [&["cmd-[", "r", "cmd--"], &["cmd--", "-"], &["cmd-left", "-"]], action: || Box::new(ZoomOut), line: false },
    Command { name: "Taller Tracks", menu: "View", place: Place::Timeline, keys: [&[], &[], &["cmd-down", "alt-="]], action: || Box::new(TallerTracks), line: true },
    Command { name: "Shorter Tracks", menu: "View", place: Place::Timeline, keys: [&[], &[], &["cmd-up", "alt--"]], action: || Box::new(ShorterTracks), line: false },
    Command { name: "Taller Selected Tracks", menu: "View", place: Place::Timeline, keys: [&["cmd-alt-=", "ctrl-up"], &["alt-=", "cmd-alt-="], &["cmd-alt-down", "cmd-alt-="]], action: || Box::new(TallerSelectedTracks), line: false },
    Command { name: "Shorter Selected Tracks", menu: "View", place: Place::Timeline, keys: [&["cmd-alt--", "ctrl-down"], &["alt--", "cmd-alt--"], &["cmd-alt-up", "cmd-alt--"]], action: || Box::new(ShorterSelectedTracks), line: false },
    Command { name: "Standard Track Height", menu: "View", place: Place::Timeline, keys: same(&[]), action: || Box::new(TrackHeightStandard), line: false },
    Command { name: "Zoom to Selection", menu: "View", place: Place::Timeline, keys: [&["ctrl-cmd-]", "alt-f"], &["z"], &[]], action: || Box::new(ZoomToSelection), line: false },
    Command { name: "Zoom Back", menu: "View", place: Place::Timeline, keys: [&["cmd-alt-e"], &["x", "cmd-alt-e"], &["alt-z"]], action: || Box::new(ZoomBack), line: false },
    Command { name: "Zoom Toggle", menu: "View", place: Place::Timeline, keys: [&["ctrl-e", "e"], &[], &["z"]], action: || Box::new(ZoomToggle), line: false },
    Command { name: "Fit Project in Window", menu: "View", place: Place::Timeline, keys: [&["ctrl-cmd-[", "alt-a"], &["w"], &["ctrl-cmd-[", "w"]], action: || Box::new(FitProject), line: false },
    Command { name: "Follow Playback", menu: "View", place: Place::Timeline, keys: [&["cmd-shift-f"], &["cmd-shift-f", "alt-shift-f"], &["ctrl-`", "`"]], action: || Box::new(FollowPlayback), line: false },
    Command { name: "Waveform Zoom In", menu: "View", place: Place::Timeline, keys: [&["cmd-alt-]"], &["cmd-alt-]"], &["cmd-=", "cmd-alt-]"]], action: || Box::new(WaveformZoomIn), line: false },
    Command { name: "Waveform Zoom Out", menu: "View", place: Place::Timeline, keys: [&["cmd-alt-["], &["cmd-alt-["], &["cmd--", "cmd-alt-["]], action: || Box::new(WaveformZoomOut), line: false },
    Command { name: "Reset Waveform Zoom", menu: "View", place: Place::Timeline, keys: same(&[]), action: || Box::new(ResetWaveformZoom), line: false },
    Command { name: "Stop Returns to Play Start", menu: "Transport", place: Place::Timeline, keys: [&["ctrl-n", "n"], &["ctrl-n"], &["ctrl-n"]], action: || Box::new(StopReturns), line: false },
    Command { name: "Show Clip Launcher", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowClipLauncher), line: false },
    // Live's Cmd+Option+B (Pro Tools' Bounce Mix in its set): the toolbar's browser button as a menu item.
    Command { name: "Show or Hide Browser", menu: "View", place: Place::Editor, keys: [&[], &["cmd-alt-b"], &["b"]], action: || Box::new(ShowBrowser), line: false },
    Command { name: "Show or Hide Detail View", menu: "View", place: Place::Editor, keys: [&["alt-d", "ctrl-="], &["alt-d", "cmd-alt-l"], &["e", "alt-d"]], action: || Box::new(ShowDetailView), line: false },
    Command { name: "Show Comments", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowComments), line: true },
    Command { name: "Show Notes", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowNotes), line: false },
    Command { name: "Show Version History", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowVersionHistory), line: false },
    Command { name: "Show Undo History", menu: "View", place: Place::Editor, keys: [&[], &["alt-h"], &["alt-h", "ctrl-alt-cmd-z"]], action: || Box::new(ShowUndoHistory), line: false },
    // The info bar's Audio and MIDI buttons as menu items.
    Command { name: "Audio Settings", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowAudio), line: false },
    Command { name: "MIDI Settings", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(ShowMidi), line: false },
    // Live's MIDI Map Mode key in the Live and Pro Tools sets (Leo 2026-12-02, MP6; the Mac's Window › Minimize gives it
    // up there, native_menus.rs). Logic's Cmd+M is Minimize Window and its Option+M Make Inactive: no key there (2026-12-11).
    Command { name: "MIDI Map Mode", menu: "Audio", place: Place::Editor, keys: [&[], &["cmd-m", "alt-m"], &[]], action: || Box::new(MidiMapMode), line: false },
    Command { name: "64 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer64), line: true },
    Command { name: "128 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer128), line: false },
    Command { name: "256 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer256), line: false },
    Command { name: "512 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer512), line: false },
    Command { name: "1024 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer1024), line: false },
    Command { name: "2048 Samples", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Buffer2048), line: false },
    Command { name: "44.1 kHz", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Rate44), line: false },
    Command { name: "48 kHz", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Rate48), line: false },
    Command { name: "88.2 kHz", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Rate88), line: false },
    Command { name: "96 kHz", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(Rate96), line: false },
    Command { name: "Low Latency Monitoring", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(LowLatencyMonitoring), line: true },
    Command { name: "Mono (only you hear it)", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(MonoCheck), line: false },
    Command { name: "Bypass All Plug-ins (only you hear it)", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(BypassAll), line: false },
    Command { name: "Rescan Plug-ins", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(RescanPlugins), line: true },
    Command { name: "Reopen with Plug-ins Off", menu: "Audio", place: Place::Editor, keys: same(&[]), action: || Box::new(ReopenPluginsOff), line: false },
    // The keypad is Pro Tools' Transport keypad (Logic: Keypad Enter plays too); `keypad` tells its keys apart.
    Command { name: "Play or Stop", menu: "Transport", place: Place::Editor, keys: [&["space", "num0"], &["space", "num0"], &["space", "numenter", "num0"]], action: || Box::new(PlayStop), line: false },
    Command { name: "Record", menu: "Transport", place: Place::Timeline, keys: [&["cmd-space", "f12", "num3"], &["f9"], &["r", "f9"]], action: || Box::new(Record), line: false },
    Command { name: "Click", menu: "Transport", place: Place::Editor, keys: [&["num7"], &["o", "num7"], &["k"]], action: || Box::new(ClickToggle), line: true },
    Command { name: "Countoff", menu: "Transport", place: Place::Editor, keys: [&["num8"], &["num8"], &["shift-k"]], action: || Box::new(CountoffToggle), line: false },
    Command { name: "Punch In/Out", menu: "Transport", place: Place::Timeline, keys: [&["cmd-shift-p"], &["cmd-shift-p"], &["cmd-shift-p", "ctrl-alt-cmd-p"]], action: || Box::new(PunchInOut), line: false },
    Command { name: "Panic (All Notes Off)", menu: "Transport", place: Place::Editor, keys: same(&["cmd-shift-."]), action: || Box::new(Panic), line: true },
    Command { name: "Capture MIDI", menu: "Transport", place: Place::Timeline, keys: [&["cmd-shift-c", "alt-shift-z"], &["cmd-shift-c"], &["cmd-shift-c", "shift-r"]], action: || Box::new(CaptureMidi), line: false },
    Command { name: "Computer MIDI Keyboard", menu: "Transport", place: Place::Editor, keys: [&["shift-k"], &["m"], &["cmd-k"]], action: || Box::new(ComputerMidiKeyboard), line: false },
    Command { name: "Go to Start", menu: "Transport", place: Place::Timeline, keys: same(&["enter", "home"]), action: || Box::new(GoToStart), line: false },
    Command { name: "Go to End", menu: "Transport", place: Place::Timeline, keys: same(&["alt-enter", "end"]), action: || Box::new(GoToEnd), line: false },
    Command { name: "Back One Bar", menu: "Transport", place: Place::Timeline, keys: [&["num1"], &[",", "num1"], &[","]], action: || Box::new(BackOneBar), line: false },
    Command { name: "Forward One Bar", menu: "Transport", place: Place::Timeline, keys: [&["num2"], &[".", "num2"], &["."]], action: || Box::new(ForwardOneBar), line: false },
    Command { name: "Go to Position…", menu: "Transport", place: Place::Timeline, keys: [&["nummul", "alt-g"], &["alt-g", "/", "nummul"], &["alt-g", "/", "nummul"]], action: || Box::new(GoToPosition), line: false },
    Command { name: "Play Selection", menu: "Transport", place: Place::Timeline, keys: [&["alt-[", "["], &["alt-["], &["shift-space", "alt-["]], action: || Box::new(PlaySelection), line: false },
    // Live's Cmd+L; Logic's Cycle keys C, U and Cmd+U.
    Command { name: "Loop Playback", menu: "Transport", place: Place::Timeline, keys: [&["cmd-shift-l", "num4"], &["cmd-l", "l", "num4"], &["c", "u", "cmd-u"]], action: || Box::new(LoopPlayback), line: true },
    Command { name: "Set Loop Start", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-f10"], &[]], action: || Box::new(SetLoopStart), line: false },
    Command { name: "Set Loop End", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-f11"], &[]], action: || Box::new(SetLoopEnd), line: false },
    // Live's loop brace keys (pick 11); a click on the brace selects it, then the arrows move it (timeline_loop.rs).
    Command { name: "Double Loop", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-up"], &["cmd-alt-shift-."]], action: || Box::new(DoubleLoop), line: false },
    Command { name: "Halve Loop", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-down"], &["cmd-alt-shift-,"]], action: || Box::new(HalveLoop), line: false },
    Command { name: "Lengthen Loop", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-right"], &[]], action: || Box::new(LengthenLoop), line: false },
    Command { name: "Shorten Loop", menu: "Transport", place: Place::Timeline, keys: [&[], &["cmd-left"], &[]], action: || Box::new(ShortenLoop), line: false },
    Command { name: "Select Loop Contents", menu: "Edit", place: Place::Timeline, keys: [&[], &["cmd-shift-l"], &["shift-l"]], action: || Box::new(SelectLoopContents), line: false },
    Command { name: "Next Cut Mark", menu: "Transport", place: Place::Editor, keys: same(&["alt-shift-."]), action: || Box::new(NextCut), line: true },
    Command { name: "Previous Cut Mark", menu: "Transport", place: Place::Editor, keys: same(&["alt-shift-,"]), action: || Box::new(PreviousCut), line: false },
    Command { name: "Add Section at Playhead", menu: "Transport", place: Place::Timeline, keys: [&["numenter"], &["numenter"], &["alt-'"]], action: || Box::new(AddSection), line: true },
    Command { name: "Go to Previous Section", menu: "Transport", place: Place::Timeline, keys: same(&["alt-,"]), action: || Box::new(PreviousSection), line: false },
    Command { name: "Go to Next Section", menu: "Transport", place: Place::Timeline, keys: same(&["alt-."]), action: || Box::new(NextSection), line: false },
    // The picture (web pictureEdit.ts): File › Import Video… and File › Picture, View's picture window and its sizes.
    Command { name: "New Cut from Link…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(VideoFromLink), line: false },
    Command { name: "Add New Cut…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(NewCut), line: false },
    Command { name: "Compare with Earlier Cut…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CompareCuts), line: false },
    Command { name: "Spot Video…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SpotVideo), line: false },
    Command { name: "Offset for You…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureOffset), line: false },
    Command { name: "Set Picture Timecode…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureTimecode), line: false },
    Command { name: "Lock Picture", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(LockPicture), line: false },
    Command { name: "Add Head and Tail Pops…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(AddPops), line: false },
    Command { name: "Check 2-Pop Sync", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CheckPops), line: false },
    Command { name: "Sections from Cut Marks", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(CutSections), line: false },
    Command { name: "Add Guide Audio from Video", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(GuideAudio), line: false },
    Command { name: "Share Picture Copy…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(SharePicture), line: false },
    Command { name: "Stop Sharing the Picture…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(StopSharingPicture), line: false },
    Command { name: "Make Playable Copy…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(PlayableCopy), line: false },
    Command { name: "Delete Picture Track…", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(DeletePicture), line: false },
    Command { name: "Show Picture Window", menu: "View", place: Place::Editor, keys: [&["cmd-9"], &["cmd-alt-v", "cmd-9", "alt-v"], &["cmd-9"]], action: || Box::new(ShowPictureWindow), line: true },
    Command { name: "Quarter Size", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureQuarter), line: false },
    Command { name: "Half Size", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureHalf), line: false },
    Command { name: "Actual Size", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureActual), line: false },
    Command { name: "Double Size", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureDouble), line: false },
    Command { name: "Full Screen Picture", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureFullScreen), line: false },
    Command { name: "Timecode Overlay", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureOverlay), line: false },
    // No key (web pictureEdit.ts "pic-top", in the picture's menu).
    Command { name: "Keep Picture on Top", menu: "View", place: Place::Editor, keys: same(&[]), action: || Box::new(PictureOnTop), line: false },
    // Pro Tools' memory-location recall (Leo 2026-10-29): Control+Option on a Mac, the same in every key set.
    Command { name: "Go to Next Comment", menu: "Transport", place: Place::Editor, keys: [&[], &["ctrl-alt-."], &["ctrl-alt-."]], action: || Box::new(NextComment), line: true },
    Command { name: "Add Comment", menu: "Transport", place: Place::Editor, keys: [&[], &[], &[]], action: || Box::new(AddComment), line: false },
    Command { name: "Ask Agent", menu: "Transport", place: Place::Editor, keys: [&["cmd-shift-k"], &["cmd-shift-k"], &["cmd-shift-k"]], action: || Box::new(AskAgent), line: false },
    Command { name: "Find in Chat", menu: "Edit", place: Place::Chat, keys: same(&["cmd-f"]), action: || Box::new(FindInChat), line: false },
    Command { name: "Export Comments as Spreadsheet (.csv)", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(ExportCommentsCsv), line: false },
    Command { name: "Export Comments as Markers (.mid)", menu: "File", place: Place::Editor, keys: same(&[]), action: || Box::new(ExportCommentsMidi), line: false },
    Command { name: "Go to Previous Comment", menu: "Transport", place: Place::Editor, keys: [&[], &["ctrl-alt-,"], &["ctrl-alt-,"]], action: || Box::new(PreviousComment), line: false },
    // No key (web: Edit, keys []): the mix of the selected time, else the whole project, measured by the app.
    Command { name: "Measure Loudness…", menu: "Edit", place: Place::Editor, keys: same(&[]), action: || Box::new(MeasureLoudness), line: false },
    Command { name: "Select Track Above", menu: "Track", place: Place::Timeline, keys: [&["p"], &["up"], &["up"]], action: || Box::new(SelectTrackAbove), line: true },
    Command { name: "Select Track Below", menu: "Track", place: Place::Timeline, keys: [&[";"], &["down"], &["down"]], action: || Box::new(SelectTrackBelow), line: false },
    // With a picture: the selected clips (else the playhead) a frame back or on (web pictureEdit.ts nudgeFrame).
    Command { name: "Move Left One Frame", menu: "Edit", place: Place::Timeline, keys: same(&["shift-,"]), action: || Box::new(MoveLeftOneFrame), line: false },
    Command { name: "Move Right One Frame", menu: "Edit", place: Place::Timeline, keys: same(&["shift-."]), action: || Box::new(MoveRightOneFrame), line: false },
    Command { name: "Fit Tracks in Window", menu: "View", place: Place::Timeline, keys: [&["ctrl-alt-cmd-up"], &["h"], &[]], action: || Box::new(FitTracks), line: false },
    Command { name: "Center Playhead", menu: "View", place: Place::Timeline, keys: [&[], &["alt-c"], &[]], action: || Box::new(CenterPlayhead), line: false },
    Command { name: "Bars or Time in Position", menu: "Transport", place: Place::Timeline, keys: same(&["numeq"]), action: || Box::new(BarsOrTime), line: false },
    // Pro Tools clicks Clip or Track (its Option+Shift+D is Duplicate Track).
    Command { name: "Clip View or Track View", menu: "View", place: Place::Editor, keys: [&[], &["shift-tab", "f12"], &["alt-shift-d"]], action: || Box::new(ClipOrTrackView), line: false },
}

/// The Help menu's two items with keys (the shell builds that menu; web main.tsx "shortcuts", "info-help"): bound
/// beside the table and listed in the Keyboard Shortcuts sheet under Help. `None`: anywhere in the window.
pub struct HelpKey { pub name: &'static str, pub place: Option<Place>, pub keys: [&'static [&'static str]; 3], pub action: fn() -> Box<dyn Action> }
pub static HELP_KEYS: &[HelpKey] = &[
    HelpKey { name: "Keyboard Shortcuts", place: None, keys: [&["cmd-/", "ctrl-shift-k"], &["cmd-/"], &["cmd-/", "alt-k"]], action: || Box::new(KeyboardShortcuts) },
    HelpKey { name: "Show or Hide Info Bar Help", place: Some(Place::Timeline), keys: same(&["?"]), action: || Box::new(InfoBarHelp) },
];
impl HelpKey { pub fn keys_in(&self, set: KeySet) -> &'static [&'static str] { self.keys[set as usize] } }

/// The piano roll's transpose keys (the roll reads them itself, roll/mod.rs; docs/guide/11-shortcuts.md "in the piano
/// roll"), per key set: Pro Tools, Live, Logic. Each set's published keys: Live's and Pro Tools' ↑/↓ a semitone and
/// Shift+↑/↓ an octave, Logic's Option+↑/↓ and Option+Shift+↑/↓ (its Shift+↑/↓ select, `ROLL_PICKS`); Cmd+Shift+↑/↓
/// an octave in the Live and Logic sets (#833, Leo 2026-12-10; Live's own is velocity deviation, which Togeda has not;
/// Pro Tools' is velocity ±15, so not there, 2026-12-11).
/// The plain arrows stay in Logic's set.
pub struct RollKey { pub name: &'static str, pub semis: i64, pub keys: [&'static [&'static str]; 3] }
pub static ROLL_KEYS: &[RollKey] = &[
    RollKey { name: "Transpose Up a Semitone", semis: 1, keys: [&["up"], &["up"], &["alt-up", "up"]] },
    RollKey { name: "Transpose Down a Semitone", semis: -1, keys: [&["down"], &["down"], &["alt-down", "down"]] },
    RollKey { name: "Transpose Up an Octave", semis: 12, keys: [&["shift-up"], &["shift-up", "cmd-shift-up"], &["alt-shift-up", "cmd-shift-up"]] },
    RollKey { name: "Transpose Down an Octave", semis: -12, keys: [&["shift-down"], &["shift-down", "cmd-shift-down"], &["alt-shift-down", "cmd-shift-down"]] },
];
impl RollKey { pub fn keys_in(&self, set: KeySet) -> &'static [&'static str] { self.keys[set as usize] } }

/// The piano roll's Select Highest Notes / Select Lowest Notes (Logic's Shift+↑ / Shift+↓, Leo 2026-12-10): the top or
/// bottom note of each chord (notes starting together), among the selected notes, or all of them with none selected.
/// Only Logic's set has them; the others' Shift+↑/↓ move an octave.
pub struct RollPick { pub name: &'static str, pub highest: bool, pub keys: [&'static [&'static str]; 3] }
pub static ROLL_PICKS: &[RollPick] = &[
    RollPick { name: "Select Highest Notes", highest: true, keys: [&[], &[], &["shift-up"]] },
    RollPick { name: "Select Lowest Notes", highest: false, keys: [&[], &[], &["shift-down"]] },
];
/// Whether a key typed in the piano roll selects the highest (true) or lowest (false) notes in this key set.
pub fn roll_pick(set: KeySet, key: &str) -> Option<bool> {
    let key = key.replace("ctrl-", "cmd-");
    ROLL_PICKS.iter().find(|r| r.keys[set as usize].contains(&key.as_str())).map(|r| r.highest)
}

/// The semitones a key typed in the piano roll transposes the selected notes by in this key set, if it is one of
/// `ROLL_KEYS` (`key` as GPUI writes a keystroke, "cmd-shift-up"; Control counts as Cmd, as the roll's other keys).
pub fn roll_transpose(set: KeySet, key: &str) -> Option<i64> {
    let key = key.replace("ctrl-", "cmd-");
    ROLL_KEYS.iter().find(|r| r.keys_in(set).contains(&key.as_str())).map(|r| r.semis)
}

/// The menus in the bar's order (the shell's own Togeda, Window and Help go around them).
pub const MENUS: [&str; 7] = ["File", "Edit", "Clip", "Track", "View", "Transport", "Audio"];

/// Items the bar shows inside a submenu of their menu (Edit › Trim Clip, Fades, Time; File › Import,
/// Picture; Clip › Separate Clip, Slice to MIDI Track, Alias, Spot, as the clip's right-click menu has them; Track ›
/// Timebase; View › Grid; Clip › Clip Gain; Audio › Buffer Size, Engine Rate).
pub const SUBMENUS: &[(&str, &str, &[&str])] = &[
    ("File", "Import", &["Import Audio…", "Import Tracks…", "Import Video…", "Video from Link…"]),
    ("Edit", "Trim Clip", &["Trim to Selection", "Trim Start to Insert Line", "Trim End to Insert Line", "Trim End to Next Clip", "Trim Start to Previous Clip", "Move Clip Start to Playhead", "Move Clip End to Playhead"]),
    ("Edit", "Fades", &["Fades…", "Fade In to Insert Line", "Fade Out from Insert Line", "Crossfade", "Remove Crossfade", "Delete Fades"]),
    ("Edit", "Time", &["Insert Silence on These Tracks", "Delete and Close Gap", "Close Gaps"]),
    ("Clip", "Separate Clip", &["Separate Clip at Transients", "Separate Clip on Grid"]),
    ("Clip", "Slice to MIDI Track", &["Slice to MIDI Track at Transients", "Slice to MIDI Track on Grid"]),
    ("Clip", "Convert to MIDI", &["Convert Melody to MIDI", "Convert Drums to MIDI", "Convert Beatbox to Drums", "Convert Chords to MIDI"]),
    ("Clip", "Clip Gain", &["Clip Gain Up 1 dB", "Clip Gain Down 1 dB", "Reset Clip Gain"]),
    ("Clip", "Alias", &["Duplicate as Alias", "Link as Aliases", "Unlink Alias"]),
    ("Clip", "Spot", &["Spot Clip…", "Spot to Original Time Stamp"]),
    ("Track", "Timebase", &["Timebase: Bars", "Timebase: Time", "Set All Tracks to Bars", "Set All Tracks to Time"]),
    ("View", "Grid", &["Snap On or Off", "Triplet Grid On or Off", "Narrow Grid", "Widen Grid", "Fixed or Adaptive Grid"]),
    ("File", "Picture", &["Add New Cut…", "Compare with Earlier Cut…", "Spot Video…", "Offset for You…", "Set Picture Timecode…", "Lock Picture", "Add Head and Tail Pops…", "Check 2-Pop Sync", "Sections from Cut Marks", "Add Guide Audio from Video", "Share Picture Copy…", "Stop Sharing the Picture…", "New Cut from Link…", "Make Playable Copy…", "Delete Picture Track…"]),
    ("Audio", "Buffer Size", &["64 Samples", "128 Samples", "256 Samples", "512 Samples", "1024 Samples", "2048 Samples"]),
    ("Audio", "Engine Rate", &["44.1 kHz", "48 kHz", "88.2 kHz", "96 kHz"]),
];

/// Commands that keep their keys (and their line in Keyboard Shortcuts, under their menu) but have no line in the
/// menu bar (Leo 2026-12-02, "do recs" on the menu bar trim): keys that move, select or zoom, as Logic and Pro Tools
/// keep them (pick 1), and items whose home is elsewhere: the Share sheet, the Projects list, the Chat panel's menu,
/// the picture window's menu and the track header's menu (picks 4, 5, 8).
pub const OFF_BAR: &[&str] = &[
    // Pick 1: keys only.
    "Nudge Left", "Nudge Right", "Show Menu", "Deselect", "Restore Last Selection", "Restore Next Selection",
    "Select Previous Clip", "Select Next Clip", "Select Loop Contents", "Insert Line to Previous Clip Edge", "Insert Line to Next Clip Edge",
    "Double Loop", "Halve Loop", "Lengthen Loop", "Shorten Loop", "Go to Next Hit", "Go to Previous Hit", "Select to Next Hit", "Select to Previous Hit",
    "Move Selection to Track Above", "Move Selection to Track Below", "Extend Selection to Track Above", "Extend Selection to Track Below",
    "Move Left One Frame", "Move Right One Frame", "Select Track Above", "Select Track Below", "Move Selected Tracks Up", "Move Selected Tracks Down",
    "Next Tab", "Previous Tab", "Zoom Toggle", "Zoom Back", "Waveform Zoom In", "Waveform Zoom Out",
    "Fit Tracks in Window", "Center Playhead", "Clip View or Track View",
    "Taller Tracks", "Shorter Tracks", "Taller Selected Tracks", "Shorter Selected Tracks",
    "Back One Bar", "Forward One Bar", "Go to Start", "Go to End", "Go to Previous Section", "Go to Next Section",
    "Go to Next Comment", "Go to Previous Comment", "Next Cut Mark", "Previous Cut Mark", "Bars or Time in Position", "Play Selection",
    // Pick 4: the Share sheet (Stop Sharing…), the Projects list (Lock, Unlock, Copy Link for Agent), the Chat's menu.
    "Stop Sharing…", "Lock to This Mac", "Unlock from This Mac", "Copy Link for Agent",
    "Export Comments as Spreadsheet (.csv)", "Export Comments as Markers (.mid)", "Find in Chat",
    // Pick 5: the picture window's own menu.
    "Quarter Size", "Half Size", "Actual Size", "Double Size", "Full Screen Picture", "Timecode Overlay", "Keep Picture on Top",
    // Pick 8: the track header's menu.
    "Save as New Project…",
];

/// Pick 1's part of `OFF_BAR` (keys that move, select or zoom): the names before "Stop Sharing…". The rest have
/// their home in another menu or sheet, so they leave the bar whatever the keys.
fn keys_only(name: &str) -> bool {
    OFF_BAR.iter().take_while(|n| **n != "Stop Sharing…").any(|n| *n == name)
}

/// An item's words inside its submenu: the submenu's name isn't said twice ("Separate Clip ▸ At Transients").
pub fn sub_label(sub: &str, name: &str) -> String {
    match name.strip_prefix(sub).and_then(|r| r.strip_prefix(' ')) {
        Some(r) if ["at ", "on ", "to "].iter().any(|p| r.starts_with(p)) => {
            let mut c = r.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
        // "Convert to MIDI" › "Convert Melody to MIDI" is Melody, "Convert Beatbox to Drums" Beatbox to Drums.
        _ => match sub.split_once(' ').and_then(|(first, rest)| Some((name.strip_prefix(first)?.strip_prefix(' ')?, rest))) {
            Some((r, rest)) if rest.starts_with("to ") => r.strip_suffix(rest).map_or(r, str::trim_end).to_string(),
            _ => name.into(),
        },
    }
}

impl Command {
    pub fn keys_in(&self, set: KeySet) -> &'static [&'static str] { self.keys[set as usize] }
}

/// A command's first key in this person's key set as a menu shows it, in Mac words ("Cmd+Shift+Delete"), for menus
/// drawn in the window (the right-click menus); the menu bar shows its own.
pub fn key_label(name: &str) -> Option<String> {
    let c = COMMANDS.iter().find(|c| c.name == name)?;
    Some(label(c.keys_in(KeySet::saved()).first()?))
}
/// The keys VoiceOver says for a button that runs `name` ("Cmd+Shift+R"; aria-keyshortcuts).
pub fn keys_said<E: gpui::StatefulInteractiveElement>(el: E, name: &str) -> E {
    match key_label(name) { Some(k) => el.aria_keyshortcuts(aria_keys(&k)), None => el }
}
/// A shown key ("Cmd+Option+S", "Cmd++") in aria-keyshortcuts' words, the UI Events key names ("Meta+Alt+S").
pub fn aria_keys(shown: &str) -> String {
    let (mods, key) = match shown.strip_suffix("++") { Some(m) => (m, "+"), None => shown.rsplit_once('+').unwrap_or(("", shown)) };
    let mut out: Vec<&str> = mods.split('+').filter(|m| !m.is_empty())
        .map(|m| match m { "Cmd" | "Super" => "Meta", "Option" => "Alt", "Ctrl" => "Control", x => x }).collect();
    out.push(key);
    out.join("+")
}
pub fn label(k: &str) -> String {
    // The minus key itself ("alt--") is the last part, not a separator.
    let (mods, key) = if k == "-" { ("", "-") } else if let Some(m) = k.strip_suffix("--") { (m, "-") } else { k.rsplit_once('-').unwrap_or(("", k)) };
    let parts: Vec<&str> = mods.split('-').filter(|m| !m.is_empty()).collect();
    // Linux's words for the same keys: Ctrl is the command key there, Super the Mac's Control (app/zoom.rs os_keys).
    let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
    let mut out: Vec<String> = parts.iter().map(|m| match (*m, linux) {
        ("cmd", false) => "Cmd", ("cmd", true) => "Ctrl", ("alt", false) => "Option", ("alt", true) => "Alt",
        ("ctrl", false) => "Control", ("ctrl", true) => "Super", ("shift", _) => "Shift", (x, _) => x,
    }.to_string()).collect();
    if let Some(n) = key.strip_prefix("num") {
        out.push(format!("Keypad {}", match n { "enter" => "Enter", "sub" => "−", "add" => "+", "mul" => "*", "eq" => "=", "div" => "/", "dec" => ".", d => d }));
        return out.join("+");
    }
    out.push(match key {
        // Linux keyboards name these keys Backspace, Delete and Enter.
        "backspace" if linux => "Backspace".into(),
        "delete" if linux => "Delete".into(),
        "enter" if linux => "Enter".into(),
        "backspace" => "Delete".into(),
        "delete" => "Forward Delete".into(),
        "escape" => "Esc".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "enter" => "Return".into(),
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
        x => x.to_uppercase(),
    });
    out.join("+")
}

/// One menu's rows in the Keyboard Shortcuts sheet: (menu, [(command, its keys)]).
pub type ShortcutSection = (&'static str, Vec<(&'static str, Vec<String>)>);

/// What the Keyboard Shortcuts sheet lists for a key set (web Shortcuts.tsx, built from the table): the menus in the
/// bar's order, each with the commands that have keys in this set, as (name, keys in Mac words). The undo and redo
/// words stay plain ("Undo"), colors and the bar's own Help items aren't commands here.
pub fn shortcut_sections(set: KeySet) -> Vec<ShortcutSection> {
    let mut out: Vec<ShortcutSection> = MENUS.iter().filter_map(|&menu| {
        let rows: Vec<_> = COMMANDS.iter().filter(|c| c.menu == menu && !c.keys_in(set).is_empty())
            .map(|c| (c.name, c.keys_in(set).iter().map(|k| label(k)).collect::<Vec<_>>())).collect();
        (!rows.is_empty()).then_some((menu, rows))
    }).collect();
    out.push(("Help", HELP_KEYS.iter().map(|h| (h.name, h.keys_in(set).iter().map(|k| label(k)).collect())).collect()));
    out
}

/// What a Mac reports for a key typed with Shift on a US layout: Shift+, arrives as "<" (GPUI keeps the typed
/// character and drops the Shift), so a binding written "shift-," also gets "<". The other way for a binding written
/// as the typed character ("?" is also "shift-/", as Linux reports it).
pub fn shifted_alias(k: &str) -> Option<String> {
    const PAIRS: [(&str, &str); 21] = [(",", "<"), (".", ">"), ("/", "?"), (";", ":"), ("'", "\""), ("[", "{"), ("]", "}"), ("=", "+"), ("-", "_"),
        ("`", "~"), ("\\", "|"), ("1", "!"), ("2", "@"), ("3", "#"), ("4", "$"), ("5", "%"), ("6", "^"), ("7", "&"), ("8", "*"), ("9", "("), ("0", ")")];
    let (mods, key) = if k == "-" { ("", "-") } else if let Some(m) = k.strip_suffix("--") { (m, "-") } else { k.rsplit_once('-').unwrap_or(("", k)) };
    let mut parts: Vec<&str> = mods.split('-').filter(|m| !m.is_empty()).collect();
    if let Some(i) = parts.iter().position(|m| *m == "shift") {
        let to = PAIRS.iter().find(|(a, _)| *a == key)?.1;
        parts.remove(i);
        parts.push(to);
        return Some(parts.join("-"));
    }
    let from = PAIRS.iter().find(|(_, b)| *b == key)?.0;
    parts.push("shift");
    parts.push(from);
    Some(parts.join("-"))
}

/// The command a key of the numeric keypad runs in this key set ("num0" is Play or Stop in every set), if any.
pub fn keypad_command(set: KeySet, key: &str) -> Option<&'static Command> { COMMANDS.iter().find(|c| c.keys_in(set).contains(&key)) }

/// The key bindings of a key set. Later ones win in GPUI, so a command's first key (the one its menu shows) goes last.
pub fn bindings(set: KeySet, cx: &App) -> Vec<KeyBinding> {
    let mut out = vec![];
    for c in COMMANDS {
        for k in c.keys_in(set).iter().rev() {
            let when = Rc::new(KeyBindingContextPredicate::parse(&c.place.predicate()).expect("a place's predicate parses"));
            // The typed character first, so the key as written (the one menus show) wins.
            if let Some(a) = shifted_alias(k) { out.push(KeyBinding::load(&a, (c.action)(), Some(when.clone()), false, None, cx).expect("an alias parses")); }
            out.push(KeyBinding::load(k, (c.action)(), Some(when), false, None, cx).expect("a key in COMMANDS parses"));
        }
    }
    out
}

/// Switches the keyboard and the menus to a key set and remembers it (the web's `setKeySet`): the bindings are made
/// again from the table, so the old set's keys stop working.
pub fn use_keys(set: KeySet, cx: &mut App) {
    set.save();
    cx.clear_key_bindings();
    crate::kit::field::bind_keys(cx);
    crate::kit::focus::bind_keys(cx);
    #[cfg(feature = "native")]
    crate::app::native_menus::bind_keys(cx);
    init(cx);
    if let Some(st) = STATE.lock().unwrap().as_mut() { st.key_set = set; }
    #[cfg(feature = "native")]
    crate::app::native_menus::refresh(cx);
}

/// Once at start (after `kit::init`): binds this person's key set.
pub fn init(cx: &mut App) {
    let mut keys = bindings(KeySet::saved(), cx);
    // Cmd+1 to Cmd+8 pick a project tab, except with Live's keys: Cmd+1 to 5 are Live's grid keys there, so tabs keep
    // Control+Tab (Leo 2026-12-02, Live's small details pick 2).
    macro_rules! tab_keys { ($($k:literal => $a:ident),*) => {$( if KeySet::saved() != KeySet::Live { keys.push(KeyBinding::new(concat!("cmd-", $k), $a, None)); } )*}; }
    tab_keys!("1" => ShowTab1, "2" => ShowTab2, "3" => ShowTab3, "4" => ShowTab4, "5" => ShowTab5, "6" => ShowTab6, "7" => ShowTab7, "8" => ShowTab8);
    keys.push(KeyBinding::new("cmd-,", AppSettings, None)); // the Mac's own key in every key set, not in the table
    // Help's Keyboard Shortcuts (Cmd+/, PUX-167; Logic also Option+K) and Info Bar Help (?, web InfoBar).
    let set = KeySet::saved();
    for h in HELP_KEYS {
        let when = h.place.map(|p| Rc::new(KeyBindingContextPredicate::parse(&p.predicate()).expect("a place's predicate parses")));
        for k in h.keys_in(set).iter().rev() {
            if let Some(a) = shifted_alias(k) { keys.push(KeyBinding::load(&a, (h.action)(), when.clone(), false, None, cx).expect("an alias parses")); }
            keys.push(KeyBinding::load(k, (h.action)(), when.clone(), false, None, cx).expect("a Help key parses"));
        }
    }
    cx.bind_keys(keys);
    watch_keypad(set, cx);
    crate::drags::init(cx); // Esc cancels a drag; no other key runs in its middle
}

/// The numeric keypad (Pro Tools' Transport keypad, Logic's keypad): a Mac reports its keys with the main keys'
/// characters (Keypad 0 is "0", Keypad Enter "enter"), so the Mac shell notes each key's code and this runs the
/// keypad key's command before the main key's binding would. A keypad key with no command in the set types as its
/// main key (Logic's Keypad 1 to 9 go to sections, as 1 to 9). Text fields keep every key.
fn watch_keypad(set: KeySet, cx: &mut App) {
    #[cfg(feature = "native")]
    {
        macshell::mac::watch_keys();
        cx.intercept_keystrokes(move |ev, window, cx| {
            let Some(code) = macshell::mac::last_key_code() else { return };
            let m = ev.keystroke.modifiers;
            if m.platform || m.control || m.alt { return; }
            let Some(key) = editor_core::keynav::keypad_key(code) else { return };
            if ev.context_stack.iter().any(|c| c.contains("TextField")) { return; }
            let Some(c) = keypad_command(set, key) else { return };
            if !ev.context_stack.iter().any(|x| x.contains(c.place.context())) { return; }
            window.dispatch_action((c.action)(), cx);
            cx.stop_propagation();
        }).detach();
    }
    #[cfg(not(feature = "native"))]
    let _ = (set, cx);
}

/// What the bar shows besides the table: the Undo and Redo steps' names ("Undo Split"), the check marks of property
/// items (Mute Clip, Lock Clip, the track's Timebase) and the verb pairs' words (Make Inactive/Active).
/// Commands of the Edit, Clip and Track menus that only look or select and so still run for a person who may only
/// comment (the old `viewer` flag on a command).
const VIEW_SAFE: &[&str] = &[
    "Copy", "Select All", "Deselect", "Restore Last Selection", "Restore Next Selection", "Select Previous Clip", "Select Next Clip",
    "Go to Next Hit", "Go to Previous Hit", "Select to Next Hit", "Select to Previous Hit", "Move Selection to Track Above",
    "Move Selection to Track Below", "Extend Selection to Track Above", "Extend Selection to Track Below", "Select All After Insert Line",
    "Show or Hide Takes", "Find Track…", "Measure Loudness…", "Save as MIDI File…", "Automation Follows Edit",
];

/// The commands that change the project: greyed (and refused) for a commenter or viewer ("View only").
pub fn edit_commands() -> Vec<&'static str> {
    COMMANDS.iter().filter(|c| matches!(c.menu, "Edit" | "Clip" | "Track") && !VIEW_SAFE.contains(&c.name)).map(|c| c.name).collect()
}

/// The timeline keeps it current (`set_menu_state`) and rebuilds the bar when it changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuState {
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// Names of the commands drawn with a check mark.
    pub checked: Vec<&'static str>,
    /// The selected track is inactive: its menu item reads Make Active.
    pub inactive: bool,
    /// The Clip Color checked: None the track's own, Some(i) the palette's.
    pub clip_color: Option<Option<i64>>,
    /// The selected track's color index.
    pub track_color: Option<i64>,
    /// Names of the commands that can't run now (greyed): no selected time, no clip, no track.
    pub disabled: Vec<&'static str>,
    /// Names of the commands left out of the bar now: Find Missing Audio… while no audio is missing.
    pub hidden: Vec<&'static str>,
    /// The person's key set: a keys-only command (`OFF_BAR`) keeps its bar line in a set that gives it no key.
    pub key_set: KeySet,
}

static STATE: std::sync::Mutex<Option<MenuState>> = std::sync::Mutex::new(None);

/// Keeps the state the bar reads; true when it changed (the bar needs rebuilding).
pub fn set_menu_state(s: MenuState) -> bool {
    let mut g = STATE.lock().unwrap();
    if g.as_ref() == Some(&s) { return false; }
    *g = Some(s);
    true
}
fn menu_state() -> MenuState { STATE.lock().unwrap().clone().unwrap_or_default() }

/// The names of Clip Color's and Track Color's twelve (web main.tsx COLOR_NAMES), in the palette's order.
pub const COLOR_NAMES: [&str; 12] = ["Orange", "Periwinkle", "Amber", "Indigo", "Vermilion", "Teal", "Pink", "Sky", "Sand", "Purple", "Lilac", "Gray"];

macro_rules! color_actions {
    ($($a:ident),*) => { vec![$(Box::new($a) as Box<dyn Action>),*] };
}
/// Clip Color ▸ and Track Color ▸ as submenus of the bar: each color by name, as the web's (the right-click menus draw
/// squares; a bar menu has words).
fn color_menu(name: &str, own: Option<&str>, picked: Option<Option<i64>>, actions: Vec<Box<dyn Action>>) -> MenuItem {
    let mut items = vec![];
    let mut it = actions.into_iter();
    if let Some(own) = own {
        items.push(MenuItem::Action { name: own.into(), action: it.next().unwrap(), os_action: None, checked: picked == Some(None), disabled: false });
        items.push(MenuItem::separator());
    }
    for (i, a) in it.enumerate() {
        items.push(MenuItem::Action { name: COLOR_NAMES[i].into(), action: a, os_action: None, checked: picked == Some(Some(i as i64)), disabled: false });
    }
    MenuItem::submenu(Menu { name: name.into(), items, disabled: false })
}

/// The editor's part of the menu bar, from the table. The bar shows each item's key from the bindings.
pub fn menus() -> Vec<Menu> { menus_for(&menu_state()) }
pub fn menus_for(st: &MenuState) -> Vec<Menu> {
    MENUS.iter().map(|&name| {
        let mut items = vec![];
        // Submenus (the old bar's Trim Clip, Time, Select...): each sits where its first item would have, in order.
        let mut groups: Vec<(usize, &'static str, Vec<MenuItem>)> = vec![];
        // A line before an item left out goes before the next one shown.
        let mut line = false;
        for c in COMMANDS.iter().filter(|c| c.menu == name) {
            let keyed_elsewhere = OFF_BAR.contains(&c.name) && (!keys_only(c.name) || !c.keys_in(st.key_set).is_empty());
            if keyed_elsewhere || st.hidden.contains(&c.name) { line |= c.line; continue; }
            let group = SUBMENUS.iter().find(|(m, _, names)| *m == name && names.contains(&c.name));
            let first = group.is_some_and(|(_, sub, _)| !groups.iter().any(|g| g.1 == *sub));
            if (c.line || line) && (group.is_none() || first) && !items.is_empty() { items.push(MenuItem::separator()); }
            line = false;
            let (mut label, mut disabled) = (c.name.to_string(), st.disabled.contains(&c.name));
            match c.name {
                "Undo" | "Redo" => {
                    let step = if c.name == "Undo" { &st.undo } else { &st.redo };
                    match step { Some(n) => label = format!("{} {n}", c.name), None => disabled = true }
                }
                "Make Inactive" if st.inactive => label = "Make Active".into(),
                _ => {}
            }
            if let Some((_, sub, _)) = group { label = sub_label(sub, &label); }
            // Edit's text commands go to a text field that has the keyboard (the field takes the action first); the
            // Mac also needs to know them as the standard ones, so its own key equivalents reach the field.
            let os_action = match c.name {
                "Undo" => Some(OsAction::Undo), "Redo" => Some(OsAction::Redo), "Cut" => Some(OsAction::Cut),
                "Copy" => Some(OsAction::Copy), "Paste" => Some(OsAction::Paste), "Select All" => Some(OsAction::SelectAll),
                _ => None,
            };
            let item = MenuItem::Action { name: label.into(), action: (c.action)(), os_action, checked: st.checked.contains(&c.name), disabled };
            match group {
                Some((_, sub, _)) => {
                    if first { groups.push((items.len(), sub, vec![])); items.push(MenuItem::separator()); } // placeholder
                    if let Some(g) = groups.iter_mut().find(|g| g.1 == *sub) { g.2.push(item); }
                }
                None => items.push(item),
            }
        }
        for (at, sub, list) in groups { items[at] = MenuItem::submenu(Menu { name: sub.into(), items: list, disabled: false }); }
        if name == "Clip" {
            items.push(MenuItem::separator());
            items.push(color_menu("Clip Color", Some("Track's Color"), st.clip_color, color_actions![ClipColorTrack, ClipColor0, ClipColor1, ClipColor2, ClipColor3, ClipColor4, ClipColor5, ClipColor6, ClipColor7, ClipColor8, ClipColor9, ClipColor10, ClipColor11]));
        }
        if name == "Track" {
            let at = items.iter().position(|i| matches!(i, MenuItem::Action { name, .. } if name.as_ref() == "Rename Track…")).map_or(items.len(), |p| p + 1);
            items.insert(at, color_menu("Track Color", None, st.track_color.map(Some), color_actions![TrackColor0, TrackColor1, TrackColor2, TrackColor3, TrackColor4, TrackColor5, TrackColor6, TrackColor7, TrackColor8, TrackColor9, TrackColor10, TrackColor11]));
        }
        Menu { name: name.into(), items, disabled: false }
    }).collect()
}

#[cfg(test)]
pub(crate) static PREFS_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// #919: Solo Safe is reached from S as each DAW publishes it. Live's Cmd-click adds to the solo, so no click
    /// makes a track Solo Safe there (only the track's menu); Logic's Control-click is a right press on a Mac.
    #[test]
    fn each_key_set_reaches_solo_safe_from_s_as_its_daw_does() {
        assert!(KeySet::ProTools.solo_safe_click(true, false) && !KeySet::ProTools.solo_safe_click(false, true));
        assert!(KeySet::Logic.solo_safe_click(false, true) && !KeySet::Logic.solo_safe_click(true, false), "Logic's Cmd-click is a plain solo");
        for (cmd, right) in [(true, false), (false, true), (false, false)] { assert!(!KeySet::Live.solo_safe_click(cmd, right), "Live: the track's menu only"); }
        assert!(!KeySet::ProTools.solo_safe_click(false, false) && !KeySet::Logic.solo_safe_click(false, false), "a plain click solos");
        assert_eq!(KeySet::ALL.map(KeySet::solo_safe_gesture), [None, Some("Cmd-click S"), Some("Control-click S")]);
        assert!(COMMANDS.iter().any(|c| c.name == "Solo Safe" && c.menu == "Track"), "Track › Solo Safe in every set");
    }

    /// The app's tests never read or write this Mac's prefs or app state (`cardView`, `theme`, `uiZoom`, the
    /// launcher, panel sizes…): every test binary has a data folder of its own (Leo 2026-12-04).
    #[test]
    fn a_test_run_never_touches_the_real_prefs() {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let real = home.join("Library/Application Support/DAW Bridge");
        assert!(editor_core::session::is_test_binary());
        assert!(!editor_core::session::default_data_dir().starts_with(&real), "{}", editor_core::session::default_data_dir().display());
    }
    #[test]
    fn a_picked_key_set_is_remembered_and_its_keys_are_the_ones_bound() {
        let _g = PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("togeda-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // a run before this one with the same process id (the Mac runner keeps temp)
        std::fs::create_dir_all(&dir).unwrap();
        // The only test that reads or writes the prefs file in this crate's unit tests.
        unsafe { std::env::set_var("DAW_BRIDGE_DATA", &dir); }
        assert_eq!(KeySet::saved(), KeySet::Live, "Live until a pick");
        KeySet::ProTools.save();
        assert_eq!(KeySet::saved(), KeySet::ProTools);
        let live_keys = |set: KeySet| COMMANDS.iter().flat_map(|c| c.keys_in(set).iter().copied()).collect::<Vec<_>>();
        assert!(live_keys(KeySet::Live).contains(&"cmd-shift-r"), "Live's Export Audio/Video");
        assert!(!live_keys(KeySet::Live).contains(&"ctrl-e"), "not Pro Tools' Zoom Toggle");
        KeySet::Logic.save();
        assert_eq!(KeySet::saved(), KeySet::Logic);
        // Back to the default: another test writing prefs meanwhile may carry this map on after the folder goes, and
        // the menu bar test counts by the saved key set.
        KeySet::Live.save();
        crate::prefs::flush(); // written behind: on disk before the folder goes
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn key_labels_read_in_linuxs_words() {
        assert_eq!(label("cmd-shift-backspace"), "Ctrl+Shift+Backspace");
        assert_eq!((label("alt-left"), label("ctrl-n"), label("cmd-m"), label("enter")), ("Alt+←".into(), "Super+N".into(), "Ctrl+M".into(), "Enter".into()));
    }

    #[test]
    #[cfg(target_os = "macos")] // the Mac's key words (Cmd, Option, Delete), as the guide writes them
    fn key_labels_read_as_on_a_mac() {
        assert_eq!(label("cmd-shift-backspace"), "Cmd+Shift+Delete");
        assert_eq!(label("alt-left"), "Option+←");
        assert_eq!(label("cmd-e"), "Cmd+E");
    }
    use std::collections::HashMap;

    #[test]
    fn every_key_parses_and_no_key_runs_two_commands_in_one_place() {
        for set in KeySet::ALL {
            let mut seen: HashMap<(&str, &str), &str> = HashMap::new();
            let help = HELP_KEYS.iter().map(|h| (h.name, h.place.unwrap_or(Place::Editor), h.keys_in(set)));
            for (name, at, keys) in COMMANDS.iter().map(|c| (c.name, c.place, c.keys_in(set))).chain(help) {
                for k in keys {
                    assert!(gpui::Keystroke::parse(k).is_ok(), "{k} ({name})");
                    let alias: Option<&'static str> = shifted_alias(k).map(|a| &*Box::leak(a.into_boxed_str()));
                    if let Some(a) = alias { assert!(gpui::Keystroke::parse(a).is_ok(), "{a} ({name})"); }
                    // A key bound for the whole editor also counts inside the timeline; so does a Shift key's typed character.
                    for k in std::iter::once(*k).chain(alias) {
                        // The Chat's keys are its own: Cmd+F there is Find in Chat, Search in Browser or Fades… elsewhere.
                        for place in match at { Place::Editor => vec!["Editor", "Timeline"], Place::Timeline => vec!["Timeline"], Place::Chat => vec!["Chat"] } {
                            if let Some(other) = seen.insert((place, k), name) {
                                panic!("{k} runs both {other} and {name} in {place} ({})", set.name());
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn no_command_takes_a_key_the_mac_or_the_windows_tabs_keep() {
        // macOS's own (Quit, Hide, Spotlight, app and window switching), the menu bar's New Project and the tab keys
        // bound beside the table (was web/scripts/keys-test.mjs's reserved and tab checks). Cmd+M is MIDI Map Mode, as
        // in Live: Minimize gave it up (Leo 2026-12-02, MP6).
        let mut kept = vec!["cmd-q", "cmd-h", "cmd-alt-h", "cmd-space", "cmd-tab", "cmd-`", "cmd-n", "cmd-,"];
        let tabs: Vec<String> = (1..=8).map(|n| format!("cmd-{n}")).collect();
        kept.extend(tabs.iter().map(String::as_str));
        let tab_commands = [("cmd-w", "Close Tab"), ("cmd-shift-w", "Close Window"), ("cmd-shift-t", "Reopen Closed Tab"), ("ctrl-tab", "Next Tab"), ("ctrl-shift-tab", "Previous Tab")];
        for set in KeySet::ALL {
            for c in COMMANDS {
                for k in c.keys_in(set) {
                    // Live's set gives Cmd+1..5 to the grid (Leo 2026-12-02, Live feel recs; tabs keep Control+Tab).
                    if set == KeySet::Live && ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5"].contains(k) && c.menu == "View" { continue; }
                    // Pro Tools' own Cmd+H Heal and Cmd+Space Record (its guide says to remap the Mac's; 2026-12-11).
                    if set == KeySet::ProTools && ((*k == "cmd-h" && c.name == "Heal") || (*k == "cmd-space" && c.name == "Record")) { continue; }
                    assert!(!kept.contains(k), "{} takes {k}, which the Mac keeps ({})", c.name, set.name());
                    // Live's set gives Cmd+Shift+T to New MIDI Track (Leo 2026-12-07); its tabs reopen on Cmd+Option+Shift+T.
                    if set == KeySet::Live && *k == "cmd-shift-t" && c.name == "New MIDI Track" { continue; }
                    // Logic's set gives it to Show/Hide Tempo Track (2026-12-11): its tabs reopen from the menu only.
                    if set == KeySet::Logic && *k == "cmd-shift-t" && c.name == "Show or Hide Song Tempo" { continue; }
                    // Pro Tools' Control+Tab / Control+Option+Tab select clips (2026-12-11): its tabs switch from the menu.
                    if set == KeySet::ProTools && c.name.starts_with("Select ") && c.name.ends_with(" Clip") { continue; }
                    if let Some((_, owner)) = tab_commands.iter().find(|(t, _)| t == k) { assert_eq!(&c.name, owner, "{k} is the tabs' ({})", set.name()); }
                }
            }
        }
    }

    #[test]
    fn every_command_is_in_a_menu_of_the_bar() {
        // The count reads the saved key set, which the key set tests change for a moment: wait for them.
        let _g = PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        // Not the kept state: another test's timeline may have hidden Find Missing Audio… meanwhile.
        let bar = menus_for(&MenuState::default());
        assert_eq!(bar.iter().map(|m| m.name.to_string()).collect::<Vec<_>>(), MENUS);
        for c in COMMANDS { assert!(MENUS.contains(&c.menu), "{} sits in no menu", c.name); }
        fn count(items: &[MenuItem]) -> usize { items.iter().map(|i| match i { MenuItem::Action { .. } => 1, MenuItem::Submenu(m) => count(&m.items), _ => 0 }).sum() }
        // Clip Color and Track Color's colors are actions of their own, outside the table.
        let items: usize = bar.iter().map(|m| count(&m.items)).sum::<usize>() - 13 - 12;
        let off = COMMANDS.iter().filter(|c| OFF_BAR.contains(&c.name) && (!keys_only(c.name) || !c.keys_in(KeySet::saved()).is_empty())).count();
        assert_eq!(items, COMMANDS.len() - off);
        for n in OFF_BAR { assert!(COMMANDS.iter().any(|c| c.name == *n), "{n} is off the bar but not a command"); }
        for (menu, sub, names) in SUBMENUS { for n in *names { assert!(COMMANDS.iter().any(|c| c.menu == *menu && c.name == *n), "{sub}: {n} is not a {menu} command"); } }
    }

    fn find_in<'a>(items: &'a [MenuItem], name: &str) -> Option<&'a MenuItem> {
        items.iter().find_map(|i| match i {
            MenuItem::Action { name: n, .. } if n.as_ref() == name => Some(i),
            MenuItem::Submenu(m) => find_in(&m.items, name),
            _ => None,
        })
    }

    #[test]
    fn keys_that_only_move_or_select_keep_their_keys_but_leave_the_bar() {
        let bar = menus_for(&MenuState::default());
        let anywhere = |n: &str| bar.iter().any(|m| find_in(&m.items, n).is_some());
        assert!(!anywhere("Nudge Left") && !anywhere("Go to Next Section") && !anywhere("Taller Selected Tracks"));
        let nudge = COMMANDS.iter().find(|c| c.name == "Nudge Left").unwrap();
        assert!(!nudge.keys_in(KeySet::ProTools).is_empty(), "the key stays");
        let listed = shortcut_sections(KeySet::ProTools).into_iter().flat_map(|(_, r)| r).any(|(n, _)| n == "Nudge Left");
        assert!(listed, "Keyboard Shortcuts still lists it");
    }

    #[test]
    fn a_keys_only_command_keeps_its_bar_line_in_a_key_set_without_its_key() {
        for set in KeySet::ALL {
            let bar = menus_for(&MenuState { key_set: set, ..Default::default() });
            for c in COMMANDS.iter().filter(|c| keys_only(c.name)) {
                let shown = bar.iter().any(|m| find_in(&m.items, c.name).is_some());
                assert_eq!(shown, c.keys_in(set).is_empty(), "{} in {}", c.name, set.name());
            }
        }
    }

    #[test]
    fn submenu_items_dont_repeat_the_submenus_name() {
        assert_eq!(sub_label("Separate Clip", "Separate Clip at Transients"), "At Transients");
        assert_eq!(sub_label("Slice to MIDI Track", "Slice to MIDI Track on Grid"), "On Grid");
        assert_eq!(sub_label("Convert to MIDI", "Convert Melody to MIDI"), "Melody");
        assert_eq!(sub_label("Convert to MIDI", "Convert Beatbox to Drums"), "Beatbox to Drums");
        assert_eq!(sub_label("Clip Gain", "Clip Gain Up 1 dB"), "Clip Gain Up 1 dB");
        assert_eq!(sub_label("Spot", "Spot to Original Time Stamp"), "To Original Time Stamp");
        assert_eq!(sub_label("Spot", "Spot Clip…"), "Spot Clip…");
        let bar = menus_for(&MenuState::default());
        let sub = |menu: &str, name: &str| bar.iter().find(|m| m.name == menu).unwrap().items.iter().find_map(|i| match i { MenuItem::Submenu(m) if m.name == name => Some(m.items.len()), _ => None });
        assert_eq!(sub("File", "Import"), Some(4));
        assert_eq!(sub("Clip", "Separate Clip"), Some(2));
        assert_eq!(sub("Edit", "Select"), None, "a one-line submenu is a plain line");
    }

    #[test]
    fn find_missing_audio_shows_only_while_audio_is_missing() {
        let shown = |st: &MenuState| menus_for(st).iter().any(|m| find_in(&m.items, "Find Missing Audio…").is_some());
        assert!(shown(&MenuState::default()));
        assert!(!shown(&MenuState { hidden: vec!["Find Missing Audio…"], ..Default::default() }));
    }

    fn item<'a>(bar: &'a [Menu], menu: &str, name: &str) -> Option<&'a MenuItem> {
        bar.iter().find(|m| m.name == menu)?.items.iter().find(|i| matches!(i, MenuItem::Action { name: n, .. } if n.as_ref() == name))
    }

    #[test]
    fn the_bar_names_undo_and_marks_properties() {
        let bar = menus_for(&MenuState::default());
        assert!(matches!(item(&bar, "Edit", "Undo"), Some(MenuItem::Action { disabled: true, .. })), "no step, nothing to undo");
        let st = MenuState { undo: Some("Split".into()), redo: Some("Nudge Left".into()), checked: vec!["Lock Clip"], inactive: true, ..Default::default() };
        let bar = menus_for(&st);
        assert!(matches!(item(&bar, "Edit", "Undo Split"), Some(MenuItem::Action { disabled: false, .. })));
        assert!(item(&bar, "Edit", "Redo Nudge Left").is_some());
        assert!(matches!(item(&bar, "Clip", "Lock Clip"), Some(MenuItem::Action { checked: true, .. })));
        assert!(matches!(item(&bar, "Clip", "Mute Clip"), Some(MenuItem::Action { checked: false, .. })));
        assert!(item(&bar, "Track", "Make Active").is_some(), "an inactive track's item flips its word");
        // Clip Color and Track Color are submenus of the colors' names.
        let colors = |menu: &str, name: &str| bar.iter().find(|m| m.name == menu).unwrap().items.iter().find_map(|i| match i { MenuItem::Submenu(m) if m.name == name => Some(m.items.len()), _ => None });
        assert_eq!(colors("Clip", "Clip Color"), Some(14), "the track's own, a line and the twelve");
        assert_eq!(colors("Track", "Track Color"), Some(12));
    }

    #[test]
    fn the_clip_verbs_have_the_old_apps_keys() {
        let key = |n: &str, set: KeySet| COMMANDS.iter().find(|c| c.name == n).unwrap().keys_in(set).first().copied();
        assert_eq!(key("Crossfade", KeySet::ProTools), Some("f"));
        // #849: Live's Create Fades/Crossfades is Cmd+Option+F; Pro Tools' Cmd+Option+F stays Find Track.
        assert_eq!(key("Crossfade", KeySet::Live), Some("cmd-alt-f"));
        let keys = |n: &str, set: KeySet| COMMANDS.iter().find(|c| c.name == n).unwrap().keys_in(set).to_vec();
        assert!(!keys("Crossfade", KeySet::ProTools).contains(&"cmd-alt-f") && keys("Find Track…", KeySet::ProTools) == vec!["cmd-alt-f"]);
        assert_eq!(key("Trim to Selection", KeySet::Logic), Some("cmd-\\"), "Logic's Crop Regions outside Marquee Selection");
        assert_eq!(key("Repeat…", KeySet::ProTools), Some("alt-r"));
        assert_eq!(key("Render with Plug-in…", KeySet::ProTools), None, "Pro Tools' Option+Shift+P is Save Track Preset");
        assert_eq!(key("Mute Clip", KeySet::Live), Some("0"));
        assert_eq!(key("Heal", KeySet::Live), None, "Cmd+J consolidates in Live");
    }

    #[test]
    #[cfg(target_os = "macos")] // the Mac's key words (Cmd, Option, Delete), as the guide writes them
    fn lives_track_and_view_keys_work_in_the_mac_app() {
        // Leo 2026-12-07, "cmd+t to add a track": Live's keys the browser used to keep.
        let keys = |n: &str, set: KeySet| COMMANDS.iter().find(|c| c.name == n).unwrap().keys_in(set).to_vec();
        assert_eq!(keys("New Audio Track", KeySet::Live), vec!["cmd-t"]);
        assert_eq!(keys("New Audio Track", KeySet::ProTools), vec!["cmd-shift-n"], "Pro Tools' New Track; its Cmd+Option+T is Thin Automation");
        assert_eq!(keys("New Audio Track", KeySet::Logic), vec!["cmd-alt-a"], "Logic's Cmd+T would be its Split");
        assert_eq!(keys("New Return Track", KeySet::Live), vec!["cmd-alt-t"], "Live's Cmd+Option+R shows or hides the returns");
        assert_eq!(keys("New MIDI Track", KeySet::Live), vec!["cmd-shift-t"], "Live's Insert MIDI Track");
        assert_eq!(keys("Reopen Closed Tab", KeySet::Live), vec!["cmd-alt-shift-t"]);
        assert_eq!(keys("New MIDI Track", KeySet::Logic), vec!["cmd-alt-s", "cmd-alt-shift-t"], "Logic's New Software Instrument Track first");
        for set in [KeySet::ProTools, KeySet::Logic] { assert!(keys("New MIDI Track", set).contains(&"cmd-alt-shift-t")); }
        assert!(keys("Reopen Closed Tab", KeySet::ProTools).is_empty(), "Pro Tools' Cmd+Shift+T is TrackPunch");
        assert_eq!(keys("Show or Hide Song Tempo", KeySet::Logic), vec!["cmd-shift-t"], "Logic's Show/Hide Tempo Track");
        assert!(keys("Show or Hide Detail View", KeySet::Live).contains(&"cmd-alt-l"));
        assert_eq!(keys("Show or Hide Browser", KeySet::Live), vec!["cmd-alt-b"]);
        assert!(keys("Show or Hide Browser", KeySet::ProTools).is_empty(), "Cmd+Option+B is Pro Tools' Bounce Mix (Export…)");
        assert_eq!(keys("Show or Hide Browser", KeySet::Logic), vec!["b"]);
        assert_eq!(keys("Quantize Audio…", KeySet::Live), vec!["cmd-u"]);
        for (n, k) in [("Group Tracks", "cmd-g"), ("Duplicate", "cmd-d"), ("Split", "cmd-e"), ("Consolidate", "cmd-j"), ("Loop Playback", "cmd-l"), ("Insert Silence", "cmd-i"), ("Trim to Selection", "cmd-shift-j"), ("Rename Clip…", "cmd-r"), ("Session View", "tab")] {
            assert!(keys(n, KeySet::Live).contains(&k), "{n}: Live's {k}");
        }
        // The list and the bar show them.
        let listed = |set, n: &str| shortcut_sections(set).into_iter().flat_map(|(_, r)| r).find(|r| r.0 == n).map(|r| r.1);
        assert_eq!(listed(KeySet::Live, "New Audio Track"), Some(vec!["Cmd+T".to_string()]));
        assert_eq!(listed(KeySet::Live, "New Return Track"), Some(vec!["Cmd+Option+T".to_string()]));
        let bar = menus_for(&MenuState { key_set: KeySet::Live, ..Default::default() });
        assert!(item(&bar, "Track", "New Audio Track").is_some() && item(&bar, "View", "Show or Hide Browser").is_some());
    }

    #[test]
    fn each_key_set_follows_its_daws_published_list() {
        // Leo 2026-12-07, "do recs" on the shortcut check (Live 12 manual, Pro Tools Shortcuts Guide 2026.4, Logic's
        // key command tables): each key below is that DAW's own for the command.
        let has = |n: &str, set: KeySet, k: &str| COMMANDS.iter().find(|c| c.name == n).unwrap().keys_in(set).contains(&k);
        for (n, k) in [("Export…", "cmd-shift-r"), ("Follow Playback", "alt-shift-f"), ("Show or Hide Takes", "cmd-alt-u"),
            ("Set Loop Start", "cmd-f10"), ("Set Loop End", "cmd-f11")] { assert!(has(n, KeySet::Live, k), "Live: {n} {k}"); }
        assert!(!has("Delete", KeySet::Live, "cmd-b"), "Live's Cmd+B is Bounce to New Track");
        for (n, k) in [("Trim to Selection", "cmd-t"), ("Trim Start to Insert Line", "alt-shift-7"), ("Trim End to Insert Line", "alt-shift-8"),
            ("Rename Clip…", "cmd-alt-shift-r"), ("Commit Track", "alt-shift-c"), ("Lock Clip", "ctrl-alt-l"), ("Record", "f12"), ("Record", "num3")] {
            assert!(has(n, KeySet::ProTools, k), "Pro Tools: {n} {k}");
        }
        for (n, k) in [("Split", "cmd-t"), ("Repeat…", "cmd-r"), ("Group Tracks", "cmd-shift-d"), ("Ungroup Tracks", "cmd-shift-u"),
            ("Snap On or Off", "cmd-g"), ("New MIDI Track", "cmd-alt-s"), ("Duplicate Track", "cmd-alt-shift-d"), ("Rename Clip…", "shift-n"),
            ("Rename Track…", "shift-enter"), ("Reverse", "ctrl-shift-r"), ("Commit Track", "ctrl-cmd-b"), ("Normalize…", "ctrl-alt-g"),
            ("Punch In/Out", "ctrl-alt-cmd-p"), ("Capture MIDI", "shift-r"), ("Follow Playback", "`"), ("Deselect", "shift-d"),
            ("Zoom Back", "alt-z"), ("Trim Start to Insert Line", "cmd-["), ("Trim End to Insert Line", "cmd-]"),
            ("Trim End to Next Clip", "shift-\\"), ("Waveform Zoom In", "cmd-="), ("Waveform Zoom Out", "cmd--"),
            ("Show Undo History", "ctrl-alt-cmd-z"), ("Make Inactive", "alt-m")] {
            assert!(has(n, KeySet::Logic, k), "Logic: {n} {k}");
        }
        assert!(!has("Group Tracks", KeySet::Logic, "cmd-g"), "Logic's Cmd+G is Snap");
    }

    #[test]
    fn the_second_and_third_sets_match_their_published_tables_command_by_command() {
        // Leo 2026-12-11, "map thoroughly ... and update us after": the Live 12 manual's chapter 42 and Apple's Logic
        // key command tables (Global, Main Window Tracks, Various Editors, Windows Showing Audio Files) against every row.
        let keys = |n: &str, set: KeySet| COMMANDS.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("{n}")).keys_in(set).to_vec();
        for (n, k) in [("Save as MIDI File…", "cmd-shift-e"), ("Commit Track", "cmd-b"), ("Show Picture Window", "cmd-alt-v"),
            ("Clip View or Track View", "f12")] {
            assert!(keys(n, KeySet::Live).contains(&k), "Live: {n} {k}");
        }
        // Live's own meaning wins for its keys: Cmd+Option+R shows or hides returns, Option+Shift+T adds a take lane,
        // Cmd+Option+V is the video window.
        assert_eq!(keys("New Return Track", KeySet::Live), vec!["cmd-alt-t"]);
        assert_eq!(keys("Trim to Selection", KeySet::Live), vec!["cmd-shift-j"]);
        assert!(keys("Paste and Fill", KeySet::Live).is_empty());
        for (n, k) in [("Cut Time", "ctrl-cmd-x"), ("Paste Time", "ctrl-cmd-v"), ("Trim to Selection", "cmd-\\"),
            ("Move Clip Start to Playhead", ";"), ("Render with Plug-in…", "alt-shift-p"), ("Find Track…", "ctrl-cmd-t"),
            ("Taller Selected Tracks", "cmd-alt-down"), ("Shorter Selected Tracks", "cmd-alt-up"), ("Extend Selection to Track Above", "shift-up"),
            ("Extend Selection to Track Below", "shift-down"), ("Select All After Insert Line", "shift-f"), ("Select Loop Contents", "shift-l"),
            ("Play Selection", "shift-space"), ("Double Loop", "cmd-alt-shift-."), ("Halve Loop", "cmd-alt-shift-,"),
            ("Follow Playback", "ctrl-`"), ("Quantize Audio…", "q"), ("Lock Clip", "cmd-pagedown"), ("Save as MIDI File…", "cmd-alt-e"),
            ("Select to Next Hit", "shift-right"), ("Select to Previous Hit", "shift-left")] {
            assert!(keys(n, KeySet::Logic).contains(&k), "Logic: {n} {k}");
        }
        // The menu shows Logic's own key first.
        for (n, k) in [("Split", "cmd-t"), ("New MIDI Track", "cmd-alt-s"), ("Waveform Zoom In", "cmd-="), ("Waveform Zoom Out", "cmd--")] {
            assert_eq!(keys(n, KeySet::Logic).first(), Some(&k), "Logic: {n}");
        }
        // Keys that mean something else in Logic leave its set: Option+Shift+T (Tempo List), Option+Shift+N (Name Regions
        // by Track Name), Option+Shift+R (Region Inspector Float), Option+R (Record Into Cell), Shift+Cmd+F (Folder
        // Stack), Option+Shift+→ (nudge length), Cmd+Option+↑ / ↓ (track zoom, not moving tracks), Control+Cmd+X (Cut Section).
        for (n, k) in [("Trim to Selection", "alt-shift-t"), ("Rename Clip…", "alt-shift-n"), ("Reverse", "alt-shift-r"),
            ("Render with Plug-in…", "alt-r"), ("Follow Playback", "cmd-shift-f"), ("Select to Next Hit", "shift-alt-right"),
            ("Move Selected Tracks Up", "cmd-alt-up"), ("Move Selected Tracks Down", "cmd-alt-down"), ("Delete Time", "ctrl-cmd-x"),
            ("Move Clip End to Playhead", "cmd-]")] {
            assert!(!keys(n, KeySet::Logic).contains(&k), "Logic: {n} without {k}");
        }
    }

    #[test]
    fn lives_time_commands_have_lives_keys_and_logic_keeps_its_group_key() {
        // Issue #840: Live 12's Cut Time, Paste Time, Duplicate Time and Delete Time keys.
        let keys = |n: &str, set: KeySet| COMMANDS.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("{n}")).keys_in(set).to_vec();
        for (n, k) in [("Cut Time", "cmd-shift-x"), ("Paste Time", "cmd-shift-v"), ("Duplicate Time", "cmd-shift-d"), ("Delete Time", "cmd-shift-backspace")] {
            assert!(keys(n, KeySet::Live).contains(&k), "Live: {n} {k}");
        }
        assert_eq!(keys("Duplicate Time", KeySet::Logic), vec!["ctrl-cmd-r"], "Logic's Repeat Section Between Locators");
        assert_eq!(keys("Group Tracks", KeySet::Logic), vec!["cmd-shift-d"], "Logic keeps Cmd+Shift+D for its group");
        for n in ["Cut Time", "Paste Time", "Duplicate Time"] { assert!(keys(n, KeySet::ProTools).is_empty(), "Pro Tools publishes no key for {n}"); }
        let bar = menus_for(&MenuState { key_set: KeySet::Live, ..Default::default() });
        for n in ["Cut Time", "Paste Time", "Duplicate Time", "Delete Time"] { assert!(item(&bar, "Edit", n).is_some(), "Edit › {n}"); }
    }

    #[test]
    #[cfg(target_os = "macos")] // the Mac's key words (Cmd, Option, Delete), as the guide writes them
    fn the_shortcut_list_follows_the_key_set() {
        let rows = |set| shortcut_sections(set).into_iter().flat_map(|(_, r)| r).collect::<Vec<_>>();
        let find = |set, n: &str| rows(set).into_iter().find(|r| r.0 == n).map(|r| r.1);
        assert_eq!(find(KeySet::ProTools, "Split"), Some(vec!["Cmd+E".to_string(), "B".to_string()]));
        assert_eq!(find(KeySet::Live, "Split"), Some(vec!["Cmd+E".to_string()]));
        assert_eq!(find(KeySet::Live, "Heal"), None, "no key in Live's set: not listed");
        assert_eq!((label("alt--"), label("cmd-alt-="), label("home"), label("cmd-shift-delete")), ("Option+-".into(), "Cmd+Option+=".into(), "Home".into(), "Cmd+Shift+Forward Delete".into()));
        // Every command with a key anywhere is listed once in its menu's group.
        let n = |set| shortcut_sections(set).iter().map(|(_, r)| r.len()).sum::<usize>();
        assert_eq!(n(KeySet::ProTools), COMMANDS.iter().filter(|c| !c.keys_in(KeySet::ProTools).is_empty()).count() + HELP_KEYS.len());
        assert_eq!(find(KeySet::Logic, "Keyboard Shortcuts"), Some(vec!["Cmd+/".to_string(), "Option+K".to_string()]));
        assert_eq!(find(KeySet::ProTools, "Play or Stop"), Some(vec!["Space".to_string(), "Keypad 0".to_string()]));
        assert!(shortcut_sections(KeySet::Logic).iter().all(|(_, r)| r.iter().all(|(_, k)| !k.is_empty())));
    }

    #[test]
    #[cfg(target_os = "macos")] // the Mac's key words (Cmd, Option, Delete), as the guide writes them
    fn cmd_m_is_midi_map_mode_only_in_lives_set() {
        let find = |set, n: &str| shortcut_sections(set).into_iter().flat_map(|(_, r)| r).find(|r| r.0 == n).map(|r| r.1);
        for set in KeySet::ALL {
            let takers: Vec<&str> = COMMANDS.iter().filter(|c| c.keys_in(set).contains(&"cmd-m")).map(|c| c.name).collect();
            // Logic's Cmd+M is Minimize Window (native_menus.rs) and its Option+M Make Inactive.
            if set == KeySet::Logic { assert!(takers.is_empty()); assert_eq!(find(set, "MIDI Map Mode"), None); continue; }
            // Pro Tools' Cmd+M is Mute/Unmute Clips and its Option+M Merge MIDI (2026-12-11).
            if set == KeySet::ProTools { assert_eq!(takers, vec!["Mute Clip"]); assert_eq!(find(set, "MIDI Map Mode"), None); continue; }
            assert_eq!(takers, vec!["MIDI Map Mode"], "{}", set.name());
            assert_eq!(find(set, "MIDI Map Mode"), Some(vec!["Cmd+M".to_string(), "Option+M".to_string()]));
        }
    }

    #[test]
    fn shift_keys_also_bind_the_typed_character() {
        assert_eq!(shifted_alias("shift-,").as_deref(), Some("<"));
        assert_eq!(shifted_alias("alt-shift-3").as_deref(), Some("alt-#"));
        assert_eq!(shifted_alias("ctrl-shift-;").as_deref(), Some("ctrl-:"));
        assert_eq!(shifted_alias("?").as_deref(), Some("shift-/"));
        assert_eq!((shifted_alias("shift-m"), shifted_alias("alt--")), (None, None));
        assert_eq!(label("numenter"), "Keypad Enter");
        assert_eq!(keypad_command(KeySet::Logic, "numenter").map(|c| c.name), Some("Play or Stop"));
        assert_eq!(keypad_command(KeySet::ProTools, "numenter").map(|c| c.name), Some("Add Section at Playhead"));
        assert!(keypad_command(KeySet::Logic, "num3").is_none(), "Logic's Keypad 3 goes to section 3, as 3 does");
    }

    // ---------- the guide's key tables (docs/guide/11-shortcuts.md) and the bindings, so they can't drift ----------

    /// A key as a comparable thing: its modifiers sorted and its key, in the guide's words.
    fn norm(label: &str) -> String {
        let label = label.trim().replace("Ctrl+", "Control+").replace("Alt+", "Option+");
        if let Some(k) = label.strip_prefix("Keypad ") { return format!("Keypad {}", k.replace('-', "−")); }
        let mut parts: Vec<&str> = label.split('+').collect();
        // "Cmd+=" and "Option++" end in the key itself.
        let key = if label.ends_with("++") { parts.truncate(parts.len() - 2); "+".to_string() } else { parts.pop().unwrap_or("").to_string() };
        let key = match key.as_str() { "Enter" => "Return".to_string(), "Escape" => "Esc".to_string(), k if k.chars().count() == 1 => k.to_uppercase(), k => k.to_string() };
        let mut mods: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        mods.sort();
        mods.push(&key);
        mods.join("+")
    }
    /// Whether a word of the guide is a key ("Cmd+E", "Keypad 0", "?", "F9"), not a word of a sentence.
    fn is_key(w: &str) -> bool {
        const NAMED: [&str; 19] = ["Space", "Return", "Enter", "Esc", "Tab", "Delete", "Home", "End", "F9", "F10", "F11", "F12", "←", "→", "↑", "↓", "Forward Delete", "Page Up", "Page Down"];
        if w.starts_with("Keypad ") { return true; }
        let last = if w.ends_with("++") { "+" } else { w.rsplit('+').next().unwrap_or(w) };
        let mods_ok = w.strip_suffix(last).unwrap_or("").split('+').filter(|m| !m.is_empty()).all(|m| ["Cmd", "Option", "Shift", "Control", "Alt", "Ctrl"].contains(&m));
        mods_ok && (NAMED.contains(&last) || (last.chars().count() == 1 && !last.chars().next().unwrap().is_lowercase()))
    }
    /// The keys a cell of the guide promises: Windows notes and asides in brackets left out, "1 to 9" too.
    fn cell_keys(cell: &str) -> Vec<String> {
        let mut text = String::new();
        let mut depth = 0;
        for ch in cell.chars() { match ch { '(' => depth += 1, ')' => depth -= 1, c if depth == 0 => text.push(c), _ => {} } }
        // Asides taken out leave "I , every key set"; "Option+G, / or …" names the / key itself.
        let text = text.replace("**", "").replace(" ,", ",").replace(", / or ", ", SLASH or ");
        // "Keypad 1 / 2" and "Keypad − +" are two keypad keys; "Control+Shift+↑ / ↓" two keys with the same modifiers.
        let mut text = text.replace("Keypad − +", "Keypad − or Keypad +");
        for d in ["1 / 2", "1 / Keypad 2"] { text = text.replace(&format!("Keypad {d}"), "Keypad 1 / Keypad 2"); }
        for (a, b) in [("↑ / ↓", "↓"), ("← / →", "→")] {
            if let Some(i) = text.find(a) {
                let start = text[..i].rfind(' ').map_or(0, |j| j + 1);
                let mods = text[start..i].to_string();
                text = text.replacen(a, &format!("{} / {mods}{b}", &a[..a.find(' ').unwrap()]), 1);
            }
        }
        // A comma or semicolon after a word separates; after a "+" or alone it is the key itself.
        let mut pieces = vec![String::new()];
        let chars: Vec<char> = text.chars().collect();
        for (i, &ch) in chars.iter().enumerate() {
            let sep = (ch == ',' || ch == ';') && chars.get(i + 1) == Some(&' ') && i > 0 && !matches!(chars[i - 1], '+' | ' ');
            if sep { pieces.push(String::new()); } else { pieces.last_mut().unwrap().push(ch); }
        }
        let mut out = vec![];
        for piece in pieces.iter().flat_map(|p| p.split(" / ")).flat_map(|p| p.split(" or ")) {
            let piece = piece.trim().trim_start_matches("or ").trim();
            if piece.contains(" to ") || piece == "none" { continue; }
            let piece = piece.replace("SLASH", "/");
            let words: Vec<&str> = piece.split_whitespace().collect();
            let mut i = 0;
            while i < words.len() {
                let w = if ["Keypad", "Forward", "Page"].contains(&words[i]) && i + 1 < words.len() { i += 1; format!("{} {}", words[i - 1], words[i]) } else { words[i].to_string() };
                if is_key(&w) { out.push(w); }
                i += 1;
            }
        }
        out
    }
    /// Words of a row or a command, for matching one to the other.
    fn stems(s: &str) -> Vec<String> {
        const SKIP: [&str; 14] = ["the", "and", "show", "hide", "selected", "with", "from", "for", "into", "only", "one", "its", "all", "selection"];
        s.split(|c: char| !c.is_alphanumeric()).map(|w| w.to_lowercase()).filter(|w| w.len() >= 3 && !SKIP.contains(&w.as_str()))
            .map(|w| w.chars().take(5).collect()).collect()
    }

    #[test]
    #[cfg(target_os = "macos")] // the Mac's key words (Cmd, Option, Delete), as the guide writes them
    fn the_guides_keys_are_the_bindings() {
        // Keys the timeline reads itself rather than through the table: A (automation), 1 to 9 (sections).
        const RAW: [&str; 1] = ["A"];
        // Rows the editor handles outside the table, each with why.
        const ELSEWHERE: [&str; 6] = [
            "in the Chat's box", // the box's own key (kit TextField's "TextField && multi" bindings)
            "in the piano roll", // the roll's own keys (roll/mod.rs)
            "Go to Section", // 1 to 9, read by the timeline
            "Solo Safe", // the set's click on S (KeySet::solo_safe_click) or the track's menu
            "New Project", // the Mac menu bar's own (native_menus.rs)
            "Go to Tab", // Cmd+1 to Cmd+8, bound beside the table
        ];
        // Bound keys the guide needn't name: the Mac's forward delete (Fn+Delete) does what Delete does.
        const UNLISTED: [&str; 1] = ["Forward Delete"];
        let guide = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide/11-shortcuts.md")).unwrap();
        let bound = |set: KeySet| -> Vec<(String, &'static str)> {
            let mut v: Vec<(String, &'static str)> = COMMANDS.iter().flat_map(|c| c.keys_in(set).iter().map(move |k| (norm(&label(k)), c.name))).collect();
            v.extend(HELP_KEYS.iter().flat_map(|h| h.keys_in(set).iter().map(move |k| (norm(&label(k)), h.name))));
            v
        };
        let mut seen_pt: Vec<String> = vec![];
        let mut wrong = vec![];
        let mut section = String::new();
        for line in guide.lines() {
            if let Some(h) = line.strip_prefix("## ") { section = h.to_string(); continue; }
            if section == "Mouse" || !line.starts_with('|') || line.starts_with("|---") || line.starts_with("| ---") { continue; }
            let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
            if ["Action", "Command"].contains(&cells[0]) { continue; }
            let action = cells[0];
            if ELSEWHERE.iter().any(|e| action.contains(e)) { continue; }
            let sets: Vec<(KeySet, &str)> = if cells.len() >= 4 { vec![(KeySet::ProTools, cells[1]), (KeySet::Live, cells[2]), (KeySet::Logic, cells[3])] } else { vec![(KeySet::ProTools, cells[1])] };
            for (set, cell) in sets {
                let b = bound(set);
                for k in cell_keys(cell) {
                    let n = norm(&k);
                    if set == KeySet::ProTools { seen_pt.push(n.clone()); }
                    if RAW.contains(&k.as_str()) { continue; }
                    let names: Vec<&str> = b.iter().filter(|(x, _)| *x == n).map(|(_, c)| *c).collect();
                    let fits = names.iter().any(|c| stems(c).iter().any(|w| stems(action).contains(w)));
                    if !fits { wrong.push(format!("{} keys: “{action}” says {k}, bound to {names:?}", set.name())); }
                }
            }
        }
        // And the other way: every Pro Tools key of the table is in the guide.
        for (n, c) in bound(KeySet::ProTools) {
            if !seen_pt.contains(&n) && !UNLISTED.iter().any(|u| norm(u) == n) { wrong.push(format!("{c}: {n} is not in docs/guide/11-shortcuts.md")); }
        }
        assert!(wrong.is_empty(), "the guide and the keys disagree:\n{}", wrong.join("\n"));
    }

    #[test]
    fn the_piano_rolls_transpose_keys_follow_each_key_set() {
        // #833: Cmd+Shift+↑/↓ an octave in the Live and Logic sets; Live's and Pro Tools' published ↑/↓ and Shift+↑/↓; Logic's
        // Option+↑/↓ and Option+Shift+↑/↓.
        for set in KeySet::ALL {
            // Pro Tools' Cmd+Shift+↑/↓ is velocity ±15 (2026-12-11), so only Live's and Logic's sets move an octave on it.
            let oct = |n: i64| (set != KeySet::ProTools).then_some(n);
            assert_eq!(roll_transpose(set, "cmd-shift-up"), oct(12), "{}", set.name());
            assert_eq!(roll_transpose(set, "cmd-shift-down"), oct(-12), "{}", set.name());
            assert_eq!(roll_transpose(set, "ctrl-shift-up"), oct(12), "Control counts as Cmd in the roll");
            assert_eq!(roll_transpose(set, "up"), Some(1));
            assert_eq!(roll_transpose(set, "cmd-up"), None, "{}: Cmd+↑ is not a transpose", set.name());
        }
        for set in [KeySet::ProTools, KeySet::Live] {
            assert_eq!(roll_transpose(set, "shift-down"), Some(-12));
            assert_eq!(roll_pick(set, "shift-up"), None);
        }
        // Logic's Shift+↑/↓ are Select Highest / Lowest Notes, not an octave.
        assert_eq!(roll_transpose(KeySet::Logic, "shift-up"), None);
        assert_eq!(roll_pick(KeySet::Logic, "shift-up"), Some(true));
        assert_eq!(roll_pick(KeySet::Logic, "shift-down"), Some(false));
        assert_eq!(roll_transpose(KeySet::Logic, "alt-up"), Some(1));
        assert_eq!(roll_transpose(KeySet::Logic, "alt-shift-down"), Some(-12));
        assert_eq!(roll_transpose(KeySet::ProTools, "alt-up"), None, "Pro Tools' Option+↑ copies and transposes");
        assert_eq!(roll_transpose(KeySet::Live, "alt-up"), None, "Live's Option+↑ selects the next note");
        // No key is two transposes in one set.
        for set in KeySet::ALL {
            let mut keys: Vec<&str> = ROLL_KEYS.iter().flat_map(|r| r.keys_in(set).iter().copied()).collect();
            keys.extend(ROLL_PICKS.iter().flat_map(|r| r.keys[set as usize].iter().copied()));
            let mut uniq = keys.clone();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), keys.len(), "{}: a roll key twice", set.name());
        }
    }

    #[test]
    fn a_removed_key_set_reads_as_live() {
        assert_eq!(KeySet::from_code("live"), KeySet::Live);
        assert_eq!(KeySet::from_code("cubase"), KeySet::Live);
    }
}

#[cfg(test)]
mod aria_tests {
    #[test]
    fn shortcuts_are_said_in_ui_events_key_names() {
        assert_eq!(super::aria_keys("Cmd+Option+S"), "Meta+Alt+S");
        assert_eq!(super::aria_keys("Cmd++"), "Meta++");
        assert_eq!(super::aria_keys("Control+Shift+Tab"), "Control+Shift+Tab");
        assert_eq!(super::aria_keys("B"), "B");
    }
}
