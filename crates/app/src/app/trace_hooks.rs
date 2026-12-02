//! The feedback trace's eyes in the window (editor_core::trace): the commands run (from the table, whichever way
//! they were started: a key, a menu, a button), keys no command took, presses on named controls (the kit logs
//! those), sheets, edits, play and stop, and the status line. Only ids and the app's own words: never a typed
//! character, a name or a picture of the screen.
//!
//! The senses (web trace/browser.ts, senses.ts): at each key or press the window's glance (Shell::trace_glance) is
//! read before anything handles it and again once the line it caused has settled, and what changed goes on that
//! line ("→ clips c1→c2", "→ nothing changed"); a click that ran nothing named is a `press` at its place; a key or
//! click that took 200 ms or more to show is a `lag` line, a drag that moved in jerks a `stutter`, a freeze nobody
//! waited on a `slow`; wheel gestures are `scroll` lines; after things settle, at most every 4 s and never while
//! playing, the window's layout problems that weren't there before are `looks` lines. The window's parts are named by
//! where they were drawn (`region`), so a line says "#browser", "#timeline", "#side".
use editor_core::trace::{self, Glance, Region, Want};
use gpui::{App, Bounds, DispatchPhase, Window, prelude::*};
#[cfg(test)]
use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Once at start: the trace opens on the data folder, keys are watched (before and after anything handles them),
/// and freezes are looked for.
pub fn init(data_dir: &std::path::Path, cx: &mut App) {
    trace::start(data_dir);
    cx.intercept_keystrokes(|ev, window, cx| {
        let k = &ev.keystroke;
        if k.is_modifier_key() { return; }
        // Typing is never logged: a plain character only says "keydown" (a command it ran says itself).
        let words = key_words(k);
        begin(false, cx);
        measure(if words.is_empty() { "keydown".into() } else { format!("keydown {words}") }, window, cx);
    }).detach();
    cx.observe_keystrokes(|ev, _, _| {
        // A key with a modifier, or a named key (Esc, Return, arrows), is logged; the commands it ran are logged by
        // `capture` as commands.
        let words = key_words(&ev.keystroke);
        if ev.action.is_none() && !words.is_empty() { trace::log("key", words); }
    }).detach();
    watch_freezes(cx);
}

/// A key as the trace writes it ("cmd-shift-z", "escape"), or "" for typing (a plain character, Space, Return,
/// Backspace or Delete with no modifier).
fn key_words(k: &gpui::Keystroke) -> String {
    let named = k.key.chars().count() > 1;
    let modified = k.modifiers.platform || k.modifiers.control || k.modifiers.alt;
    let typed = matches!(k.key.as_str(), "space" | "backspace" | "delete" | "enter") && !modified;
    if typed || !(named || modified) { return String::new(); }
    let m = &k.modifiers;
    let mut s = String::new();
    for (on, w) in [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-")] { if on { s.push_str(w); } }
    s.push_str(&k.key);
    s
}

// ---------- the glance ----------

thread_local! {
    /// The project in front (the Shell that drew last): its glance is the window's.
    static FRONT: RefCell<Option<gpui::WeakEntity<super::shell::Shell>>> = const { RefCell::new(None) };
    /// The window's parts as drawn this frame, outermost first.
    static REGIONS: RefCell<Vec<Region>> = const { RefCell::new(Vec::new()) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
}

/// The Shell drawing now is the one in front; its parts are drawn again.
pub(super) fn front(shell: gpui::WeakEntity<super::shell::Shell>, playing: bool) {
    FRONT.with(|f| *f.borrow_mut() = Some(shell));
    PLAYING.with(|p| p.set(playing));
    new_frame();
}

/// A frame begins: the window's parts are named again as they are drawn.
pub(crate) fn new_frame() { REGIONS.with(|r| r.borrow_mut().clear()); }

fn glance(cx: &App) -> Glance {
    FRONT.with(|f| f.borrow().as_ref().and_then(|s| s.upgrade())).map(|s| s.read(cx).trace_glance(cx)).unwrap_or_default()
}

/// Names the part of the window its parent draws ("#browser"), as drawn this frame; `min_w`/`min_h` are the least
/// room it needs to show anything (less is "squeezed"). The parent must be `relative`.
pub(crate) fn region(name: &'static str, min_w: f32, min_h: f32) -> impl IntoElement {
    gpui::canvas(move |b: Bounds<gpui::Pixels>, _, _| {
        REGIONS.with(|r| r.borrow_mut().push(Region { name: name.into(), x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into(), min_w, min_h }));
    }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

/// The window's parts as text ("#browser 0,52 280x841"), for the layout sent with feedback.
pub(super) fn regions_text() -> Vec<String> { REGIONS.with(|r| r.borrow().iter().map(Region::text).collect()) }

/// What looks wrong in the window now (editor_core::trace::layout_problems).
pub(super) fn problems(window: &Window) -> Vec<String> {
    let vp = window.viewport_size();
    REGIONS.with(|r| trace::layout_problems(vp.width.into(), vp.height.into(), &r.borrow()))
}

fn region_at(x: f32, y: f32) -> String {
    REGIONS.with(|r| trace::region_at(&r.borrow(), x, y).map(|r| r.name.clone())).unwrap_or_default()
}

/// A key or press begins: the glance now, then again once its line has settled (300 ms after it), or dropped when
/// nothing came of it. Then, when due, the layout is checked.
fn begin(press: bool, cx: &mut App) {
    let g = glance(cx);
    let id = trace::global().lock().map(|mut t| t.begin(trace::now_ms(), g, press)).unwrap_or(0);
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_millis(trace::SETTLE_MS as u64)).await;
        let want = trace::global().lock().map(|mut t| t.probe_wants(id, trace::now_ms())).unwrap_or(Want::Gone);
        match want {
            Want::Wait => continue,
            Want::Gone => return,
            Want::Finish => {
                cx.update(|cx| {
                    let g = glance(cx);
                    if let Ok(mut t) = trace::global().lock() { t.finish(trace::now_ms(), g); }
                    look(cx);
                });
                return;
            }
        }
    }).detach();
}

/// Layout problems that first show now: checked after a key or press settled, at most every 4 s, never while playing.
fn look(cx: &mut App) {
    let now = trace::now_ms();
    let due = trace::global().lock().is_ok_and(|t| t.looks_due(now, PLAYING.with(Cell::get)));
    if !due { return; }
    let Some(w) = cx.active_window() else { return };
    let _ = w.update(cx, |_, window, _| {
        let p = problems(window);
        if let Ok(mut t) = trace::global().lock() { t.looks(now, &p); }
    });
}

// ---------- timing ----------

// When the last keys and clicks were waited on (start, end), so a freeze inside one isn't said twice.
thread_local! { static WAITED: RefCell<Vec<(Instant, Instant)>> = const { RefCell::new(Vec::new()) }; }

/// How long a key or click took to show anything: its handlers (until the effects after them ran), then until the
/// next frame was drawn. 200 ms or more is a `lag` line; "in" is the command or press it ran.
fn measure(on: String, window: &Window, cx: &mut App) {
    let t0 = Instant::now();
    let t0_ms = trace::now_ms();
    let ran = Rc::new(Cell::new(None::<Instant>));
    let r = ran.clone();
    cx.defer(move |_| r.set(Some(Instant::now())));
    window.on_next_frame(move |_, _| {
        let end = Instant::now();
        let total = (end - t0).as_millis() as i64;
        if total < 200 { return; }
        // Only a wait that has its lag line covers a freeze.
        WAITED.with(|w| { let mut w = w.borrow_mut(); w.push((t0, end)); if w.len() > 30 { w.remove(0); } });
        let run = (ran.get().unwrap_or(end).max(t0) - t0).as_millis() as i64;
        let cause = trace::global().lock().map(|t| t.cause_since(t0_ms)).unwrap_or_default();
        trace::log_at(t0_ms, "lag", trace::lag_text(&on, total, run, (total - run).max(0), &cause));
    });
}

/// A freeze nobody's key or click was waiting on: the window's own clock ticks every 250 ms; one that came 450 ms or
/// more late (with a window in front) is a `slow` line, a second after, unless a lag line covers it.
fn watch_freezes(cx: &mut App) {
    cx.spawn(async move |cx| loop {
        let t = Instant::now();
        cx.background_executor().timer(Duration::from_millis(250)).await;
        let late = t.elapsed().saturating_sub(Duration::from_millis(250));
        if late < Duration::from_millis(200) { continue; }
        let (from, to) = (t + Duration::from_millis(250), Instant::now());
        let from_ms = trace::now_ms() - late.as_millis() as i64;
        let front = cx.update(|cx| cx.active_window().is_some());
        if !front { continue; }
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let told = WAITED.with(|w| w.borrow().iter().any(|(a, b)| *a < to && *b > from));
        if !told { trace::log_at(from_ms, "slow", format!("{}ms", late.as_millis())); }
    }).detach();
}

// ---------- the pointer ----------

/// A press held and moved: frames that took over 50 ms to show a move.
struct Drag { t0: Instant, on: String, n: u32, worst: i64, waiting: bool }
/// A wheel gesture: where, how far, keys held, and its number (a newer one ends it).
struct Roll { on: String, dy: f32, at: i64, with: String, n: u64 }
thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    static ROLL: RefCell<Option<Roll>> = const { RefCell::new(None) };
    static ROLLS: Cell<u64> = const { Cell::new(0) };
    /// The window's size last frame and its changes so far: a resize is checked for layout once it rests.
    static SIZE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static RESIZES: Cell<u64> = const { Cell::new(0) };
}

/// Listens to the pointer before anything else in the window handles it (a paint-time listener of the window, so
/// sheets and pop-ups that cover the rest are seen too). Drawn once per frame inside the Shell.
pub(crate) fn senses() -> impl IntoElement {
    gpui::canvas(|_, _, _| {}, |_, _, window, cx| {
        // A resize squeezes parts with no key or press to check after: check once it has rested half a second.
        let vp = window.viewport_size();
        let size = (f32::from(vp.width).round() as i32, f32::from(vp.height).round() as i32);
        if SIZE.with(|s| s.replace(size)) != size {
            let n = RESIZES.with(|r| { r.set(r.get() + 1); r.get() });
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if RESIZES.with(Cell::get) == n { cx.update(look); }
            }).detach();
        }
        window.on_mouse_event(|ev: &gpui::MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture { return; }
            let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
            let on = region_at(x, y);
            trace::set_pointer(trace::Pointer { at: trace::now_ms(), x, y, on: on.clone() });
            begin(true, cx);
            measure(format!("pointerdown {on}").trim().to_string(), window, cx);
            DRAG.with(|d| *d.borrow_mut() = Some(Drag { t0: Instant::now(), on, n: 0, worst: 0, waiting: false }));
        });
        window.on_mouse_event(|ev: &gpui::MouseMoveEvent, phase, window, _| {
            if phase != DispatchPhase::Capture || ev.pressed_button.is_none() { return; }
            let go = DRAG.with(|d| d.borrow_mut().as_mut().is_some_and(|d| !std::mem::replace(&mut d.waiting, true)));
            if !go { return; }
            let t = Instant::now();
            let of = DRAG.with(|d| d.borrow().as_ref().map(|d| d.t0));
            window.on_next_frame(move |_, _| {
                let ms = t.elapsed().as_millis() as i64;
                // Only for the drag that asked: a frame after its release isn't the next drag's.
                DRAG.with(|d| if let Some(d) = d.borrow_mut().as_mut().filter(|d| Some(d.t0) == of) {
                    d.waiting = false;
                    if ms > 50 { d.n += 1; d.worst = d.worst.max(ms); }
                });
            });
        });
        window.on_mouse_event(|ev: &gpui::MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture { return; }
            let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
            let on = region_at(x, y);
            measure(format!("click {on}").trim().to_string(), window, cx);
            if let Some(d) = DRAG.with(|d| d.borrow_mut().take()) {
                let held = d.t0.elapsed();
                if held >= Duration::from_millis(300) && d.n >= 3 {
                    let cause = trace::global().lock().map(|t| t.cause_since(trace::now_ms() - held.as_millis() as i64)).unwrap_or_default();
                    trace::log("stutter", trace::stutter_text(&d.on, d.n, held.as_secs_f64(), d.worst, &cause));
                }
            }
            // After every handler and the commands they sent (a button's command runs deferred, so this waits behind
            // it): a click that logged nothing of its own (no command, press or edit) is a press at its place, so what
            // it did still has a line.
            let at = trace::pointer().map_or((x, y, on), |p| (p.x, p.y, p.on));
            cx.defer(move |cx| cx.defer(move |_| {
                let bare = trace::global().lock().is_ok_and(|t| t.probe_open() && !t.probe_took());
                if bare { trace::log("press", format!("{} at {:.0},{:.0}", if at.2.is_empty() { "window" } else { at.2.as_str() }, at.0, at.1)); }
            }));
        });
        window.on_mouse_event(|ev: &gpui::ScrollEvent, phase, _, cx| {
            if phase != DispatchPhase::Capture { return; }
            let d = ev.delta.pixel_delta(gpui::px(16.));
            let (dx, dy) = (f32::from(d.x), -f32::from(d.y)); // the web's sign: down is more
            if dy.abs() < dx.abs() { return; }
            let on = region_at(f32::from(ev.position.x), f32::from(ev.position.y));
            let m = &ev.modifiers;
            let with: Vec<&str> = [(m.shift, "Shift"), (m.control, "Ctrl"), (m.alt, "Alt"), (m.platform, "Meta")].iter().filter(|(on, _)| *on).map(|(_, w)| *w).collect();
            let other = ROLL.with(|r| r.borrow().as_ref().is_some_and(|r| r.on != on));
            if other { end_roll(); }
            let n = ROLLS.with(|c| { c.set(c.get() + 1); c.get() });
            ROLL.with(|r| {
                let mut r = r.borrow_mut();
                let g = r.get_or_insert_with(|| Roll { on, dy: 0.0, at: trace::now_ms(), with: String::new(), n });
                g.dy += dy;
                g.n = n;
                if !with.is_empty() { g.with = with.join("+"); }
            });
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if ROLL.with(|r| r.borrow().as_ref().is_some_and(|r| r.n == n)) { end_roll(); }
            }).detach();
        });
    }).absolute().size_0()
}

/// A wheel gesture ended (half a second quiet, or the pointer went over another part): one `scroll` line.
fn end_roll() {
    if let Some(r) = ROLL.with(|r| r.borrow_mut().take()) && r.dy.abs() >= 1.0 {
        trace::log_at(r.at, "scroll", trace::scroll_text(if r.on.is_empty() { "window" } else { &r.on }, r.dy.round() as i64, &r.with));
    }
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
    ProjectSettings, SaveVersion, ImportTracks, ImportAudio, SaveAsNewProject, SaveAsTemplate, SaveACopy, FindMissingAudio, ShowInFinder, ReopenPluginsOff, CloseWindow,
    Alternatives, NewAlternative, UseAsMain, BringTracksToMain, LockToThisMac, UnlockFromThisMac,
    CopyLinkForAgent, RenameAlternative, DeleteAlternative, Consolidate, RenderWithPlugin, NewMidiTrack,
    NewReturnTrack, Panic, ClickToggle, CountoffToggle, PunchInOut, LowLatencyMonitoring, MonoCheck, BypassAll, MeasureLoudness, AppSettings, ShowAudio, ShowMidi, ExpandClipView, SnapToggle,
    NarrowGrid, WidenGrid, TripletGrid, FixedOrAdaptiveGrid, InsertToPreviousEdge, InsertToNextEdge, DoubleLoop, HalveLoop,
    LengthenLoop, ShortenLoop, SelectLoopContents, ZoomIn, ZoomOut, ZoomToSelection, ZoomBack, ZoomToggle, FitProject,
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
    Buffer512, Buffer1024, Buffer2048, Rate44, Rate48, Rate88, Rate96, RescanPlugins, InfoBarHelp,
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
