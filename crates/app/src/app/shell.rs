//! The window: a Mac title bar on our own bar, and the shell (the panels around the timeline).
use crate::kit::theme::UiType;
use project::util::free_path; // `name` in `dir`, or "name 2.ext"... when it's taken (nothing in Bounced Files is replaced)
use super::*;

mod ask;
mod glance;
mod bringin;
mod export_aaf;
mod lock;
mod originals;
mod picture;
mod projects;
mod trackcopy;
mod templates;
mod clean;
mod collect;
mod qwerty;

/// The Mac's window buttons in the toolbar: their left edge, and the toolbar's left padding that keeps them clear
/// (three 14 px buttons 20 px apart, then the toolbar's own gap), as the web window's `html.in-app`.
pub(super) const CHROME_X: f32 = 18.0; // ds-ok: AppKit window buttons
pub(super) const CHROME_W: f32 = 86.0; // ds-ok: AppKit window buttons

/// A press on a bar of ours that is the Mac's title bar (`title_bar`): held for a window move until the pointer moves or
/// lets go, and whether it fell on the bar's empty space (no control on the bar took it).
#[derive(Default)]
pub(super) struct TitleBarPress {
    held: Cell<bool>,
    empty: Cell<bool>,
}

thread_local! {
    /// Title-bar double-clicks this run (zoom or minimize as System Settings says): what scripts check as `window_zooms`.
    static TITLE_DOUBLE_CLICKS: Cell<usize> = const { Cell::new(0) };
}
/// How many title-bar double-clicks zoomed (or minimized) the window this run.
pub(super) fn title_double_clicks() -> usize { TITLE_DOUBLE_CLICKS.with(|n| n.get()) }
/// A double-click on a title bar of ours: does what System Settings says for title bars (zoom or minimize).
pub(super) fn title_double_click(window: &mut gpui::Window) {
    TITLE_DOUBLE_CLICKS.with(|n| n.set(n.get() + 1));
    window.titlebar_double_click();
}

/// A Mac title bar's behavior on a bar of ours: its empty space moves the window, and a double-click there does what
/// System Settings says (zoom or minimize). A press moves it only once the pointer moves, so buttons on it still click.
/// A press a control took for itself (`prevent_default`: a value's drag or its double-click to type, a kit control,
/// `title_bar_control`) never moves or zooms the window (Leo 2026-12-07: double-clicking the tempo zoomed it).
pub(super) fn title_bar(d: gpui::Stateful<gpui::Div>, press: &Rc<TitleBarPress>) -> gpui::Stateful<gpui::Div> {
    let (down, up, moved, click) = (press.clone(), press.clone(), press.clone(), press.clone());
    d.on_mouse_down(MouseButton::Left, move |_, window, _| {
        let empty = !window.default_prevented();
        down.empty.set(empty);
        if empty { down.held.set(true) }
    })
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.held.set(false))
        .on_mouse_move(move |_, window, _| if moved.held.replace(false) { window.start_window_move() })
        .on_click(move |ev, window, _| if ev.click_count() == 2 && click.empty.get() { title_double_click(window) })
}
/// A control on a title bar (the toolbar's transport, displays, loop and icon pills): its presses, double-clicks
/// included, are its own and never move or zoom the window. Registered on the control's box, so it runs after the
/// controls inside it and keeps their pressed look.
pub(super) fn title_bar_control(d: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    d.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}
/// A panel drawn once and kept: GPUI reuses its last drawing until the panel (or something it read) is notified, so
/// a frame of playback redraws the timeline alone, not the browser list, the Chat and the device chain with it.
/// A kept view takes its size from this style, not from its content: each panel fills the box the shell gives it.
pub(super) fn kept() -> gpui::StyleRefinement {
    gpui::StyleRefinement::default().size_full()
}

/// The one Togeda Settings window, while it is open (every project window's Cmd+, brings it to the front).
/// The Togeda Settings window, and whether GPUI is opening it now (a second Cmd+, then waits for it).
struct SettingsWindow(Option<gpui::AnyWindowHandle>, bool);
impl gpui::Global for SettingsWindow {}

/// The window: the timeline alone for a made-up project, else the panels around it.
pub(super) struct Shell {
    /// The window was in front at the last frame (going behind ends any drag: its let-go may never come).
    was_active: bool,
    timeline: Entity<Timeline>,
    panels: Option<(Entity<BrowserPanel>, Entity<DevicePanel>, Entity<SidePanel>)>,
    /// The browser was shown only for a "+" or Swap… waiting for a plug-in: it hides again when that ends.
    browser_for_pick: bool,
    /// Puts the keyboard back on the timeline (or Session View) when what had it goes away: a closed panel's field kept
    /// the window's focus, and Edit › Undo, Cmd+Z and every key did nothing until a click (monkey 2026-12-04).
    focus_back: Option<gpui::Subscription>,
    /// The Session View (made the first time Tab shows it) and whether it shows in the timeline's place.
    doc: Option<Entity<Doc>>,
    mix: Entity<Mix>,
    session: Option<Entity<SessionView>>,
    in_session: bool,
    /// The Detail View showed the picture's Track View on the last frame (`detail_picture` for scripts).
    picture_shown: bool,
    /// The piano roll: it takes the device chain's place while a MIDI clip is selected.
    roll: Option<Entity<RollView>>,
    /// Clip View: it takes the device chain's place while an audio clip is selected.
    clip_view: Option<Entity<crate::panels::clip::ClipPanel>>,
    /// The picked automation points' typed Time, Value and Hold (shown in the Clip View's place).
    point_view: Option<Entity<crate::panels::point_props::PointPanel>>,
    /// The Detail View's bar: Clip | Track, the clip's name, Mute, Zoom to Clip and Hide.
    detail: Option<Entity<crate::panels::detail::DetailBar>>,
    /// The Detail View's top edge while it's held: where the press began (window y) and the height then.
    detail_grab: Option<(f32, f32)>,
    /// The Detail View's height as last drawn (the glance's `detail_h`).
    detail_drawn: f32,
    /// The info bar along the window's bottom edge.
    info: Entity<crate::info::InfoBar>,
    /// The Audio menu while it is open (Audio in the info bar).
    audio: Option<Entity<crate::panels::audio::AudioMenu>>,
    /// A sheet over the window: Export, an export running or done, Set Start Timecode.
    pub(super) sheet: Option<gpui::AnyView>,
    /// The export the app is rendering: set to stop it.
    export_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// For the Editor's picture as it was when its export started: the .mov pairs the mix with that one, whatever
    /// undo or a collaborator changes meanwhile (None for every other export).
    editor_pic: Option<editor_core::to_share::Pic>,
    /// A Share sheet closed while Put Online runs: kept so its end still lands (the window moves to a clean copy),
    /// and shown again, as it is then, by File › Share….
    share_behind: Option<Entity<crate::panels::share::ShareSheet>>,
    /// A Send for Review sheet still sending when another sheet came (shown again by File › Send for Review…).
    review_behind: Option<Entity<crate::panels::review::ReviewSheet>>,
    /// When the project began opening, and whether the loader over the window is done.
    pub(super) opened: std::time::Instant,
    loader_done: bool,
    /// The headers are being redrawn while plug-ins still load behind the project (rec 4, `poll_loads`).
    load_poll: bool,
    /// Session View drawn once, unseen, while the window is idle after opening (0 not yet, 1 waiting, 2 this frame,
    /// 3 done), so the first Tab finds its text laid out and its glyphs made (the first one took 60-108 ms on a Mac).
    warm: u8,
    /// The loader shows only past 150 ms and then stays 400 ms at least, so a quick open never flashes it.
    loader_wait: crate::kit::wait::Wait,
    /// The window, once it has drawn (a Timeline job asks for a sheet through it).
    win: Option<gpui::AnyWindowHandle>,
    /// Its project tab is behind another in the same window: the Computer MIDI Keyboard leaves the keys to the front tab.
    pub(super) behind: bool,
    /// The layer a sheet sits on takes the keyboard when the sheet opens, so Esc closes it (web Sheet).
    sheet_focus: gpui::FocusHandle,
    sheet_new: bool,
    /// The missing plug-ins bar: closed for this visit, and its list shown.
    missing_closed: bool,
    missing_list: bool,
    /// A comparison of two cuts waiting for the Conform sheet (the timeline can't open it: no window there).
    conform_ask: Rc<std::cell::RefCell<Option<editor_core::picture_conform::Report>>>,
    /// The toolbar across the window's top (old app: over the browser, the timeline and the side panel).
    toolbar: Entity<super::toolbar_view::ToolbarView>,
    /// The browser on the left (the toolbar's sidebar toggle) and the side panel on the right: closed, or open on
    /// Comments ("chat") or History ("versions"), as the old app's toolbar toggles. Both kept per person.
    browser_open: bool,
    side_open: Option<&'static str>,
    /// The browser's width (its right edge drags it, Live's splitter) and the held edge, the browser's or the headers'.
    browser_w: f32,
    split_grab: Option<(Split, super::splitter::Grab)>,
    /// The splitter edge under the pointer (the glance's cursor: the timeline under it keeps its own).
    split_hover: Option<Split>,
    /// The side panel's width (its left edge drags it, `Split::Side`); never kept, so a project opens at today's.
    side_w: f32,
    /// The window's width when last drawn: the side panel's widest is half of it.
    window_w: f32,
}

impl Shell {
    pub(super) fn new(timeline: Entity<Timeline>, doc: Option<Entity<Doc>>, side: Option<Entity<SidePanel>>, mix: Entity<Mix>, cx: &mut Context<Self>) -> Self {
        let panels = doc.clone().zip(side).map(|(doc, side)| {
            let lib = cx.new(|_| Library::with_projects());
            let tl = timeline.clone();
            let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
            side.update(cx, |s, cx| s.set_live(live.clone(), cx));
            let browser = cx.new(|cx| BrowserPanel::new(doc.clone(), lib.clone(), cx).with_live(live.clone()));
            let devices = cx.new(|cx| DevicePanel::new(doc, cx).with_mix(mix.clone()).with_library(lib.clone(), cx).with_live(live, cx));
            // Plug-ins in the browser: a double-click puts one on the selected track, as Add Plug-in does.
            let dv = devices.clone();
            let tl2 = timeline.clone();
            let this = cx.entity();
            cx.subscribe(&browser, move |_, _, ev: &crate::panels::browser::BrowserEvent, cx| {
                use crate::panels::browser::BrowserEvent as B;
                match ev {
                    // New Device…: a blank device card on the selected track.
                    B::AddPlugin(id) if id == editor_core::devices::NEW => {
                        if let Err(e) = dv.update(cx, |d, cx| { d.cancel_pick(cx); d.new_device(cx) }) { *tl2.read(cx).shared.status.lock().unwrap() = e; }
                    }
                    // A plug-in, or one with a sound from inside its row (the sound goes in once the plug-in plays):
                    // where a waiting "+" or Swap… says, else at the end of the selected track's chain.
                    B::AddPlugin(_) | B::AddPluginSound { .. } => {
                        let (id, sound) = match ev { B::AddPluginSound { id, sound } => (id, Some(sound.clone())), B::AddPlugin(id) => (id, None), _ => return };
                        let p = lib.read(cx).plugins.iter().find(|p| &p.id == id).cloned();
                        if let Some(p) = p {
                            // A My Devices file gone or broken since the list was read says why on the status line.
                            if let Err(e) = dv.update(cx, |d, cx| d.place(&p, sound, cx)) { *tl2.read(cx).shared.status.lock().unwrap() = e; }
                        }
                    }
                    // A saved rack or plug-in preset: in a Swap…'s place, else at the end of the selected track's chain.
                    B::AddPreset(id) => dv.update(cx, |d, cx| d.place_preset(id, cx)),
                    B::CancelPick => dv.update(cx, |d, cx| d.cancel_pick(cx)),
                    // A section dragged in the Sections list: its time moves (or is copied) there.
                    B::MoveSection { key, onto, after, copy } => tl2.update(cx, |t, cx| t.drop_section(key, onto, *after, *copy, cx)),
                    // A My Library file: fetched, then on the selected track at the playhead, else a new track.
                    B::AddFetched { name, from } => tl2.update(cx, |t, cx| t.add_fetched_file(name, from, cx)),
                    B::Say(line) => tl2.update(cx, |t, cx| { t.status(line.clone()); cx.notify() }),
                    // Projects: the sheets and the window need `window`, which the active window has.
                    B::OpenProject(_) | B::NewProject | B::RenameProject(_) | B::RevealProject(_) | B::TrashProjects(_) | B::DeleteProjects(_)
                    | B::CopyAgentLink(_) | B::LockProject(..) | B::ImportTracksFrom(_) | B::Combine(_) => {
                        let (ev, this) = (ev.clone(), this.clone());
                        cx.defer(move |cx| {
                            if let Some(w) = cx.windows().into_iter().next() {
                                let _ = w.update(cx, move |_, window, cx| this.update(cx, |s, cx| s.projects_event(ev, window, cx)));
                            }
                        });
                    }
                }
            }).detach();
            // A "+" or Swap… waits for a plug-in: the browser shows (only for this, if it was hidden) with its plug-ins.
            cx.subscribe(&devices, |s: &mut Shell, _, _: &crate::panels::devices::PickInBrowser, cx| {
                if !s.browser_open { s.browser_for_pick = true; s.browser_open = true; s.timeline.update(cx, |t, cx| { t.browser_open = true; cx.notify(); }); }
                s.sync_placing(cx);
                cx.notify();
            }).detach();
            // The pick's place, kept in step: the browser's strip, the header's mark; when it ends, a browser shown
            // only for it hides again.
            cx.observe(&devices, |s: &mut Shell, _, cx| s.sync_placing(cx)).detach();
            (browser, devices, side)
        });
        let roll = doc.clone().map(|doc| {
            let (mix, tl) = (mix.clone(), timeline.clone());
            let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
            cx.new(|cx| RollView::new(doc, cx).with_saved_prefs().with_mix(mix).with_live(live))
        });
        let clip_view = doc.clone().map(|doc| { let mix = mix.clone(); cx.new(|cx| crate::panels::clip::ClipPanel::new(doc, mix, cx)) });
        if let Some(v) = &clip_view { let peaks = timeline.read(cx).data.peaks.clone(); v.update(cx, |v, cx| v.set_peaks(peaks, cx)); }
        if let Some(v) = &clip_view { let tl = timeline.clone(); let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live()); v.update(cx, |v, cx| v.set_live(live, cx)); }
        // Clip FX: the timeline's Render with Plug-in seen from the clip; the column redraws when what it shows changes.
        if let Some(v) = &clip_view {
            let (t1, t2) = (timeline.downgrade(), timeline.downgrade());
            let fx = crate::panels::clip::FxLink {
                view: Rc::new(move |cx: &App| t1.upgrade().map(|t| t.read(cx).clip_fx_view(cx)).unwrap_or_default()),
                act: Rc::new(move |a, cx: &mut App| { let _ = t2.update(cx, |t, cx| t.clip_fx(a, cx)); }),
            };
            v.update(cx, |v, _| v.set_fx(fx));
            let (v, mut was) = (v.clone(), crate::panels::clip::FxView::default());
            cx.observe(&timeline, move |_, t, cx| {
                let now = t.read(cx).clip_fx_view(cx);
                if now != was { was = now; v.update(cx, |_, cx| cx.notify()); }
            }).detach();
        }
        // Dock in Detail View and Float move the picture between the timeline and the Detail View: redraw then.
        {
            let mut was = None;
            cx.observe(&timeline, move |_, t, cx| {
                let now = t.read(cx).docked_picture(cx).map(|p| p.entity_id());
                if now != was { was = now; cx.notify(); }
            }).detach();
        }
        let point_view = doc.clone().map(|doc| {
            let lanes = timeline.read(cx).lanes.clone();
            cx.observe(&lanes, |_, _, cx| cx.notify()).detach();
            cx.new(|cx| crate::panels::point_props::PointPanel::new(doc, lanes, cx))
        });
        let detail = doc.clone().map(|doc| cx.new(|cx| crate::panels::detail::DetailBar::new(doc, cx)));
        if let Some(d) = &detail {
            cx.subscribe(d, |this, _, ev: &crate::panels::detail::BarEvent, cx| match ev {
                crate::panels::detail::BarEvent::Zoom => this.zoom_to_clips(cx),
                crate::panels::detail::BarEvent::Hide => this.toggle_detail(cx),
                crate::panels::detail::BarEvent::Reverse => this.timeline.update(cx, |t, cx| { t.reverse_clips(cx); cx.notify() }),
            }).detach();
            cx.observe(d, |_, _, cx| cx.notify()).detach();
            // The roll and the Clip View draw the bar's ends in their one row (pick 1).
            if let Some(r) = &roll { let d = d.clone(); r.update(cx, |r, cx| r.set_bar(d, cx)); }
            if let Some(v) = &clip_view { let d = d.clone(); v.update(cx, |v, cx| v.set_bar(d, cx)); }
            if let Some(p) = &panels { let dev = p.1.clone(); d.update(cx, |b, cx| b.set_devices(&dev, cx)); }
        }
        // Bring Back Tracks… asks for the window's sheet.
        if let Some(d) = &doc {
            let this = cx.entity();
            cx.subscribe(d, move |_, _, ev: &crate::panels::DocEvent, cx| {
                let crate::panels::DocEvent::BringBack(id) = ev else { return };
                let (id, this) = (id.clone(), this.clone());
                cx.defer(move |cx| {
                    if let Some(w) = cx.windows().into_iter().next() {
                        let _ = w.update(cx, move |_, window, cx| this.update(cx, |s, cx| s.bring_back(&id, window, cx)));
                    }
                });
            }).detach();
        }
        // Show in Track View (or a picker with no header line to open under): the detail view shows that track's devices.
        if let Some(d) = &doc {
            cx.subscribe(d, |s: &mut Shell, _, ev: &crate::panels::DocEvent, cx| {
                if !matches!(ev, crate::panels::DocEvent::PickPlugin { at: None, .. } | crate::panels::DocEvent::TrackView) { return; }
                if let Some(b) = &s.detail { b.update(cx, |b, cx| b.show_track(cx)); }
            }).detach();
        }
        // A menu's Add Comment… or Ask Agent… (timeline, plug-ins, notes, slots, scenes): the Chat opens, its box on that
        // place and taking the keyboard, also when the side panel was closed or on History (the old app's commentOn).
        if let Some(d) = &doc {
            cx.subscribe(d, |s: &mut Shell, _, ev: &crate::panels::DocEvent, cx| {
                match ev {
                    crate::panels::DocEvent::ShowChat { again: true } if s.chat_showing(cx) => s.set_side(None, cx),
                    crate::panels::DocEvent::Compose | crate::panels::DocEvent::ShowChat { .. } => s.show_side("chat", cx),
                    _ => {}
                }
            }).detach();
        }
        timeline.update(cx, |t, _| t.in_shell = true);
        // The toolbar's Comments and History pick the side panel's tab; a comparison of cuts asks for the Conform sheet.
        let conform_ask: Rc<std::cell::RefCell<Option<editor_core::picture_conform::Report>>> = Rc::default();
        {
            let (side, ask) = (panels.as_ref().map(|p| p.2.clone()), conform_ask.clone());
            cx.subscribe(&timeline, move |this: &mut Shell, _, ev: &super::timeline::ToolbarEvent, cx| match ev {
                super::timeline::ToolbarEvent::Side(tab) => {
                    if this.side_open == Some(*tab) { this.set_side(None, cx); } else if let Some(side) = &side { side.update(cx, |s, cx| s.show(tab, cx)); this.set_side(Some(tab), cx); }
                }
                super::timeline::ToolbarEvent::Browser => { let on = !this.browser_open; this.set_browser(on, cx); }
                super::timeline::ToolbarEvent::Conform(r) => { *ask.borrow_mut() = Some((**r).clone()); cx.notify(); }
            }).detach();
        }
        // The side panel's Close (its head's ✕).
        if let Some((_, _, side)) = &panels {
            cx.subscribe(side, |this: &mut Shell, _, _: &crate::panels::side::SideClose, cx| this.set_side(None, cx)).detach();
        }
        // Consolidate, Commit Track and Render with Plug-in check for quick copies through the window.
        cx.subscribe(&timeline, |this, _, ask: &super::timeline::OriginalsAsk, cx| this.timeline_originals(ask, cx)).detach();
        // An online project's window keeps its online copy current once the app is connected (and again after Put Online).
        if let Some(d) = &doc {
            let (tl, sh) = (timeline.clone(), timeline.read(cx).shared.clone());
            let front = tl.downgrade();
            // In front: the app is the active one and this tab is linked to the engine (only the front tab is).
            let visible = move |cx: &App| cx.active_window().is_some() && front.read_with(cx, |t, _| t.live().is_some()).unwrap_or(false);
            crate::push::follow(d, move |cx| tl.read(cx).live(), cx, move |_, line| *sh.status.lock().unwrap() = line, visible);
            // Reviewers' comments, versions' mixes and Download Originals (online.rs).
            let (t1, t2, sh) = (timeline.clone(), timeline.downgrade(), timeline.read(cx).shared.clone());
            crate::online::follow(d, crate::online::Hooks {
                live: Rc::new(move |cx| t1.read(cx).live()),
                say: Rc::new(move |_, line| *sh.status.lock().unwrap() = line),
                took: Rc::new(move |cx, got| { t2.update(cx, |t, cx| t.took_files(got, cx)).ok(); }),
            }, cx);
        }
        let info = cx.new(|cx| crate::info::InfoBar::new(doc.clone(), cx));
        if let Some((browser, _, _)) = &panels { Self::feed_plugins(timeline.clone(), browser.read(cx).library(), cx); }
        let toolbar = { let tl = timeline.clone(); cx.new(|cx| super::toolbar_view::ToolbarView::new(tl, cx)) };
        let browser_open = crate::prefs::get_bool("browser").unwrap_or(true);
        super::splitter::load_header();
        let side_open = crate::prefs::get("side").and_then(|v| match v.as_str() { Some("chat") => Some("chat"), Some("versions") => Some("versions"), _ => None });
        timeline.update(cx, |t, _| { t.browser_open = browser_open; t.side_open = side_open; });
        // The side panel opens on the tab it was closed on.
        if let (Some(tab), Some((_, _, side))) = (side_open, &panels) { side.update(cx, |s, cx| s.show(tab, cx)); }
        let shell = Shell { was_active: false, browser_for_pick: false, focus_back: None, toolbar, browser_open, side_open, timeline, panels, doc, mix, session: None, in_session: false, picture_shown: false, roll, clip_view, point_view, detail, info, audio: None, sheet: None, export_cancel: None, editor_pic: None, share_behind: None, review_behind: None, opened: std::time::Instant::now(), loader_done: false, load_poll: false, warm: 0, loader_wait: Default::default(), missing_closed: false, missing_list: false, conform_ask, win: None, behind: false, detail_grab: None, detail_drawn: 0.0, sheet_focus: cx.focus_handle(), sheet_new: false, browser_w: super::splitter::kept_browser(), split_grab: None, split_hover: None, side_w: super::splitter::SIDE_MIN, window_w: 0.0 };
        Self::watch_qwerty(cx);
        shell.claim_sign_in(cx);
        shell
    }
    /// The project's document, its timeline and whether an export is running (the tabs ask).
    pub(in crate::app) fn doc(&self) -> Option<Entity<Doc>> { self.doc.clone() }
    pub(in crate::app) fn timeline(&self) -> Entity<Timeline> { self.timeline.clone() }
    #[cfg(test)]
    pub(in crate::app) fn roll(&self) -> Option<Entity<RollView>> { self.roll.clone() }
    /// Session View in front (the timeline is behind it, its parts not on screen).
    pub(in crate::app) fn showing_session(&self) -> bool { self.in_session }
    /// The side panel's tab when open ("chat" or "versions").
    #[cfg(test)]
    pub(in crate::app) fn side_open(&self) -> Option<&'static str> { self.side_open }
    /// The Chat's box has the keyboard.
    #[cfg(test)]
    pub(in crate::app) fn chat_box_focused(&self, window: &Window, cx: &App) -> bool { self.panels.as_ref().is_some_and(|p| p.2.read(cx).box_focused(window, cx)) }
    /// The side panel on a tab, as View › Show Notes does.
    #[cfg(any(test, feature = "shots"))]
    pub(in crate::app) fn show_tab(&mut self, tab: &str, cx: &mut Context<Self>) { self.show_side(tab, cx) }
    #[cfg(feature = "shots")]
    pub(in crate::app) fn devices(&self) -> Option<Entity<DevicePanel>> { self.panels.as_ref().map(|p| p.1.clone()) }
    pub(in crate::app) fn browser(&self) -> Option<Entity<BrowserPanel>> { self.panels.as_ref().map(|p| p.0.clone()) }
    /// The panels drawn as cached views (browser, devices, the Chat side), notified so the next frame draws them
    /// again when notified: `shots` reads what every control drew (crate::targets).
    pub(in crate::app) fn cached_views(&self) -> Vec<gpui::EntityId> {
        self.panels.as_ref().map(|(b, d, s)| vec![b.entity_id(), d.entity_id(), s.entity_id()]).unwrap_or_default()
    }
    pub(in crate::app) fn exporting(&self) -> bool { self.export_cancel.is_some() }
    pub(in crate::app) fn note(&self, cx: &App, line: impl Into<String>) { self.say(cx, line) }
    /// The sign-in page's togeda-bridge://auth link, when the system hands it to this program, goes on to the
    /// app's sign-in over the connection of the project in front.
    pub(in crate::app) fn claim_sign_in(&self, cx: &mut App) {
        let shared = self.timeline.read(cx).shared.clone();
        cx.set_global(crate::panels::share::SignInLink(Arc::new(move |url| {
            if let Some(l) = shared.live.lock().unwrap().clone() { let _ = l.client.send(&applink::ClientMsg::SignInBack { url }); }
        })));
    }
    /// Hide or show the Detail View (Option+D, the bar's Hide).
    fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &self.detail { d.update(cx, |d, cx| d.toggle_hidden(cx)); }
        cx.notify();
    }
    /// The Detail View's top edge (Live's splitter): a drag up or down sizes it, a double-click fills the room and back.
    fn detail_edge(&self, h: f32, window_h: f32, cx: &Context<Self>) -> impl IntoElement + use<> {
        // The edge is a 1 px line; it takes presses over `hit` 16 pt centered on it (Leo 2026-12-04, hit size).
        crate::info::tip(crate::targets::mark(div().id("detail-edge"), "Detail View edge", "edge").absolute().top(px(-theme::P_HIT / 2.0)).left_0().w_full().h(px(theme::P_HIT)).cursor(gpui::CursorStyle::ResizeUpDown),
            DETAIL_EDGE_WORDS.to_string())
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    this.detail_grab = None;
                    this.set_detail_h(editor_core::detail::toggle_height(h, window_h), true, cx);
                } else {
                    this.detail_grab = Some((f32::from(ev.position.y), h));
                    // Its words stay while it's held (the drag layer covers it; bug hunt 2026-12-10, as the splitters).
                    crate::info::drag(cx, DETAIL_EDGE_WORDS);
                    cx.notify();
                }
            }))
    }
    /// While the edge is held: a layer over the window keeps the up-down cursor and the pointer from everything under it.
    /// The pointer is followed by `detail_follow` from this layer, or from the window's root before it is drawn.
    fn detail_drag_layer(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        self.detail_grab?;
        Some(div().id("detail-drag").absolute().top_0().left_0().size_full().occlude().cursor(gpui::CursorStyle::ResizeUpDown)
            // A new press while a drag is still held means its release was missed: that drag ends, keeping nothing.
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| { this.detail_grab = None; crate::info::drag(cx, ""); this.forget_detail_h(cx); }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| this.detail_moved(ev, window, cx)))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| this.detail_follow(ev.position.y, true, window, cx))))
    }
    /// The held edge at window y: the height follows; `done` (letting go) keeps it.
    fn detail_follow(&mut self, y: gpui::Pixels, done: bool, window: &Window, cx: &mut Context<Self>) {
        let Some((y0, h0)) = self.detail_grab else { return };
        if done { self.detail_grab = None; crate::info::drag(cx, ""); }
        let h = editor_core::detail::clamp_height(h0 + y0 - f32::from(y), f32::from(window.viewport_size().height));
        // A press that never moved keeps nothing: the height a short window squeezed it to isn't the person's choice.
        let keep = done && (f32::from(y) - y0).abs() >= 1.0;
        if done && !keep { return self.forget_detail_h(cx); }
        self.set_detail_h(h, keep, cx);
    }
    /// A move while the edge is held; with the button already up (a release the window never saw) the drag ends and keeps nothing.
    fn detail_moved(&mut self, ev: &gpui::MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if self.detail_grab.is_none() { return; }
        if ev.pressed_button != Some(gpui::MouseButton::Left) {
            self.detail_grab = None;
            crate::info::drag(cx, "");
            return self.forget_detail_h(cx);
        }
        self.detail_follow(ev.position.y, false, window, cx);
    }
    /// Back to the kept height: what the drag showed was never saved.
    fn forget_detail_h(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = &self.detail { b.update(cx, |b, cx| b.forget_height(cx)); }
        cx.notify();
    }
    pub(in crate::app) fn set_detail_h(&mut self, h: f32, keep: bool, cx: &mut Context<Self>) {
        if let Some(b) = &self.detail { b.update(cx, |b, cx| b.set_height(h, keep, cx)); }
        cx.notify();
    }
    /// Zoom to Clip: the timeline shows the selected clips, with a little air each side.
    fn zoom_to_clips(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.doc.as_ref() else { return };
        let d = d.read(cx);
        let ids = d.selected_clips.ids();
        let spans: Vec<(f64, f64)> = d.song.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.span.s / project::PPQ, c.end_tick / project::PPQ)).collect();
        if spans.is_empty() { return; }
        let (s, e) = spans.iter().fold((f64::MAX, 0.0f64), |(s, e), &(a, b)| (s.min(a), e.max(b)));
        let (s, e) = editor_core::detail::zoom_range(s, e);
        self.timeline.update(cx, |t, cx| { t.zoom_beats(s, e); cx.notify() });
    }
    /// Audio in the info bar: the Audio menu over the bar's right end, or closes it.
    fn toggle_audio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.audio.take().is_some() {
            window.focus(&self.timeline.read(cx).focus.clone(), cx);
            return cx.notify();
        }
        self.timeline.update(cx, |t, cx| t.midi_menu_close(cx));
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let tl2 = self.timeline.clone();
        let heavy: crate::panels::audio::HeavyOf = Rc::new(move |cx: &App| tl2.read(cx).heaviest(cx));
        let (tl3, doc) = (self.timeline.clone(), self.doc.clone());
        let missing: crate::panels::audio::MissingOf = Rc::new(move |cx: &App| {
            let song = doc.as_ref()?.read(cx).song.clone();
            { let l = tl3.read(cx).live()?; editor_core::missing::of_live(&song, &l) }
        });
        let (sh1, sh2) = (self.timeline.read(cx).shared.clone(), self.timeline.read(cx).shared.clone());
        let why: crate::panels::audio::WhyOf = Rc::new(move |_: &App| sh1.why.lock().unwrap().clone());
        let retry: crate::panels::audio::RetryFn = Rc::new(move |_: &App| sh2.retry.notify_one());
        let menu = cx.new(|cx| crate::panels::audio::AudioMenu::new(live, cx).with_heavy(heavy).with_missing(missing).with_start(why, retry));
        cx.subscribe_in(&menu, window, |this, _, ev: &crate::panels::audio::AudioEvent, window, cx| match ev {
            crate::panels::audio::AudioEvent::Close => this.toggle_audio(window, cx),
            crate::panels::audio::AudioEvent::Track(id) => {
                this.timeline.update(cx, |t, cx| { t.show_track(id); cx.notify(); });
                // A missing plug-in's line: that track in Track View (a heavy one's too, as the web's).
                if let Some(d) = &this.doc { let id = id.clone(); d.update(cx, |d, cx| { d.select_track(Some(id), cx); cx.emit(crate::panels::DocEvent::TrackView); }); }
            }
            crate::panels::audio::AudioEvent::Monitor => this.timeline.update(cx, |t, cx| t.sync_monitor(cx)),
            crate::panels::audio::AudioEvent::Click => this.timeline.update(cx, |t, cx| t.click_changed(cx)),
            crate::panels::audio::AudioEvent::Cue => this.timeline.update(cx, |t, cx| t.cue_changed(cx)),
            crate::panels::audio::AudioEvent::Jump(frame) => this.timeline.update(cx, |t, cx| t.jump_to_frame(*frame, cx)),
            crate::panels::audio::AudioEvent::Safe(on) => { this.timeline.update(cx, |t, cx| t.set_safe(*on, cx)); cx.notify(); }
            crate::panels::audio::AudioEvent::SafeNext => { this.timeline.update(cx, |t, cx| t.safe_load(None, cx)); cx.notify(); }
            crate::panels::audio::AudioEvent::Rate(r) => { this.timeline.update(cx, |t, cx| t.set_engine_rate(*r, cx)); cx.notify(); }
        }).detach();
        window.focus(&menu.read(cx).focus_handle().clone(), cx);
        self.audio = Some(menu);
        cx.notify();
    }
    /// The open Audio menu (shots set its status).
    #[cfg(feature = "shots")]
    pub(crate) fn audio_menu(&self) -> Option<Entity<crate::panels::audio::AudioMenu>> { self.audio.clone() }
    /// MIDI in the info bar: the MIDI menu where the Audio menu opens, one at a time.
    fn toggle_midi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.audio.take().is_some() { window.focus(&self.timeline.read(cx).focus.clone(), cx); }
        self.timeline.update(cx, |t, cx| t.midi_menu_toggle(cx));
        cx.notify();
    }
    /// Cmd+M (Option+M, the MIDI menu's Map Mode): MIDI Map Mode on or off. It maps the arrangement's controls and reads
    /// controllers there: Session View gives way to it.
    fn toggle_map_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.audio.take().is_some() { window.focus(&self.timeline.read(cx).focus.clone(), cx); }
        self.timeline.update(cx, |t, cx| t.midi_map_toggle(cx));
        if self.in_session && self.timeline.read(cx).midi_map_on() { self.toggle_session(window, cx); }
        cx.notify();
    }
    /// What floats over the window: the Audio or MIDI menu above the info bar's right end, with a layer that closes it
    /// on a click anywhere else.
    fn floating(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let at = || div().absolute().right(theme::sp(2.)).bottom(theme::sp(7.)).occlude();
        if let Some(menu) = self.audio.clone() {
            // The layer occludes: a press on it only closes the menu (kit::menu::swallow), so the Audio button under
            // it doesn't open it again and nothing else under it acts (Leo 2026-12-07). Any button closes it.
            return Some(div().absolute().inset_0()
                .child(div().id("audio-away").absolute().inset_0().occlude()
                    .on_any_mouse_down(cx.listener(|this, _, window, cx| this.toggle_audio(window, cx))))
                // The menu's own box is the pop-up for `shots` (what floats over the controls under it, `looks`).
                .child(at().child(crate::targets::mark(div().id("audio-menu-box").child(menu), "popup:audio-menu", "popup"))));
        }
        let menu = self.timeline.update(cx, |t, cx| t.midi_menu(cx))?;
        Some(div().absolute().inset_0()
            .child(div().id("midi-away").absolute().inset_0().occlude()
                .on_any_mouse_down(cx.listener(|this, _, _, cx| this.timeline.update(cx, |t, cx| t.midi_menu_close(cx)))))
            .child(at().child(crate::targets::mark(div().id("midi-menu-box").child(menu), "popup:midi-menu", "popup"))))
    }
    /// While a version is previewed it is shown read-only: a layer over the timeline takes the mouse (the wheel still
    /// scrolls), so nothing can be dragged, clicked or dropped on what isn't the project.
    fn preview_guard(&self, area: gpui::Div, cx: &App) -> gpui::Div {
        let on = self.doc.as_ref().is_some_and(|d| d.read(cx).preview.is_some());
        area.when(on, |a| a.child(div().id("preview-guard").absolute().inset_0().block_mouse_except_scroll()))
    }
    /// Puts away the sheet shown now; a Share sheet whose Put Online still runs is kept (`share_behind`), so its end
    /// still lands whatever replaced it.
    fn put_away_sheet(&mut self, cx: &App) {
        if let Some(old) = self.sheet.take() {
            if let Ok(s) = old.clone().downcast::<crate::panels::share::ShareSheet>() {
                if s.read(cx).going() { self.share_behind = Some(s); }
            } else if let Ok(r) = old.downcast::<crate::panels::review::ReviewSheet>() {
                if r.read(cx).sending() { self.review_behind = Some(r); }
            }
        }
    }
    fn set_sheet(&mut self, v: gpui::AnyView, cx: &App) {
        editor_core::trace::log("sheet", super::trace_hooks::sheet_name(&v));
        self.put_away_sheet(cx);
        self.sheet = Some(v);
        self.sheet_new = true;
    }
    /// The dimmed layer under a sheet: it holds the keyboard unless the sheet focused something of its own, and Esc
    /// closes the sheet (a field or a pop-up in it answers Esc first). An export's status keeps its own Esc.
    fn sheet_layer(&mut self, v: gpui::AnyView, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        // Checked once this frame is drawn: before that the sheet's own field (focused by whoever opened it) isn't in
        // the layer yet, and taking the keyboard here left typing to the window's keys (Space in Send Feedback played).
        if std::mem::take(&mut self.sheet_new) {
            cx.defer_in(window, |this, window, cx| {
                if this.sheet.is_some() && !this.sheet_focus.contains_focused(window, cx) { window.focus(&this.sheet_focus, cx); }
            });
        }
        crate::kit::focus::set_trap(window, Some(self.sheet_focus.clone()));
        crate::kit::focus::tabbing(div().absolute().inset_0().occlude().track_focus(&self.sheet_focus).key_context("Sheet"))
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                let m = ev.keystroke.modifiers;
                if ev.keystroke.key == "escape" && this.export_cancel.is_none() && this.sheet.is_some() { cx.stop_propagation(); this.close_sheet(window, cx); }
                // Return with no field or button taking it: the sheet's Main (blue) button, as the Mac's default button.
                else if ev.keystroke.key == "enter" && !m.modified() && crate::kit::focus::press_default(window, cx) { cx.stop_propagation(); }
            }))
            .child(crate::targets::cover_all())
            .child(v)
            .child(crate::targets::cover_end())
    }
    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = &self.sheet { editor_core::trace::log("sheet", format!("{} closed", super::trace_hooks::sheet_name(v))); }
        self.put_away_sheet(cx);
        window.focus(&self.timeline.read(cx).focus.clone(), cx);
        cx.notify();
    }
    /// Togeda › Settings… (Cmd+,): the app's one "Togeda Settings" window (General, Plug-ins), brought to
    /// the front when it is already open (old app App.mm showSettings).
    fn open_app_settings(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::app_settings::{AppSettings, AppSettingsEvent, System};
        if let Some(h) = cx.try_global::<SettingsWindow>().and_then(|g| g.0)
            && h.update(cx, |_, w, _| w.activate_window()).is_ok() { return; }
        if cx.try_global::<SettingsWindow>().is_some_and(|g| g.1) { return; }
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        #[allow(unused_mut)]
        let mut system = System::default();
        #[cfg(all(feature = "native", target_os = "macos"))]
        {
            use macshell::mac;
            system.login = mac::open_at_login().map(|on| (on, Rc::new(mac::set_open_at_login) as Rc<dyn Fn(bool) -> bool>));
            system.check_updates = Some(Rc::new(|| { mac::check_for_updates(); }));
        }
        let size = gpui::size(px(460.), px(400.)); // ds-ok: the old app's Settings window width
        let opts = gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some("Togeda Settings".into()), ..Default::default() }),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(None, size, cx))),
            is_resizable: false,
            ..Default::default()
        };
        // GPUI opens windows on the next turn of the loop (0.3.0): the outcome comes back in a task.
        let opening = cx.open_window(crate::kit::theme::p3_window(opts), move |window, cx| {
            let v = cx.new(|cx| AppSettings::new(live, system, cx));
            window.focus(&v.read(cx).focus_handle().clone(), cx);
            let me = window.window_handle();
            cx.subscribe(&v, move |_, _: &AppSettingsEvent, cx| { let _ = me.update(cx, |_, w, _| w.remove_window()); }).detach();
            v
        });
        cx.set_global(SettingsWindow(None, true));
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let _ = this.update(cx, |this, cx| match opened {
                Ok(h) => cx.set_global(SettingsWindow(Some(h.into()), false)),
                Err(e) => {
                    cx.set_global(SettingsWindow(None, false));
                    this.timeline.update(cx, |t, _| t.status(format!("Couldn't open Togeda Settings: {e}")))
                }
            });
        })
        .detach();
    }
    /// File › Set Start Timecode… (and a click on the picture header's Starts line).
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let v = cx.new(|cx| crate::panels::settings::SettingsSheet::new(doc.clone(), !doc.read(cx).read_only, cx));
        cx.subscribe_in(&v, window, |this, _, _: &crate::panels::settings::SettingsEvent, window, cx| this.close_sheet(window, cx)).detach();
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// File › Share…: sign in, Put Online and Share, or the online project's people and link (panels/share.rs).
    fn open_share(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.open_share_with(false, window, cx) }
    /// File › Stop Sharing…: the same sheet, with its Stop Sharing confirm up.
    fn open_stop_sharing(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.open_share_with(true, window, cx) }
    fn open_share_with(&mut self, stop: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::share::{ShareEvent, ShareSheet};
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; } // an export's status keeps the sheet
        if let Some(s) = self.sheet.clone().and_then(|s| s.downcast::<ShareSheet>().ok()) { // already shown
            if stop { s.update(cx, |s, cx| s.ask_stop(cx)); }
            return;
        }
        // A sheet closed while Put Online ran comes back as it is now: still going, or how it ended (an error too).
        if let Some(v) = self.share_behind.take() {
            window.focus(&v.read(cx).focus_handle().clone(), cx);
            if stop { v.update(cx, |s, cx| s.ask_stop(cx)); }
            self.set_sheet(v.into(), cx);
            return cx.notify();
        }
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let v = cx.new(|cx| ShareSheet::new(doc, live, cx));
        if stop { v.update(cx, |s, cx| s.ask_stop(cx)); }
        cx.subscribe_in(&v, window, |this, v, ev: &ShareEvent, window, cx| {
            // Closing keeps a sheet whose Put Online runs (close_sheet); once it moved the window, it is done.
            if this.sheet.as_ref().is_some_and(|s| s.entity_id() == v.entity_id()) { this.close_sheet(window, cx); }
            if let ShareEvent::Stopped(line) = ev {
                if this.share_behind.as_ref().is_some_and(|b| b.entity_id() == v.entity_id()) { this.share_behind = None; }
                this.say(cx, line.clone());
            }
            if let ShareEvent::Moved(placed, online) = ev {
                if this.share_behind.as_ref().is_some_and(|b| b.entity_id() == v.entity_id()) { this.share_behind = None; }
                this.moved_to_copy(placed, online, cx);
            }
            match ev {
                ShareEvent::Review => this.open_review(window, cx),
                _ => {}
            }
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// Help › Send Feedback… and the info bar's bug icon: the words box, what's sent with it, Send (panels/feedback.rs).
    fn open_feedback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::feedback::{FeedbackEvent, FeedbackSheet};
        if self.sheet.clone().is_some_and(|s| s.downcast::<FeedbackSheet>().is_ok()) { return; } // already shown
        let at = self.feedback_where(window, cx);
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let v = cx.new(|cx| FeedbackSheet::new(live, at, cx));
        cx.subscribe_in(&v, window, |this, _, _: &FeedbackEvent, window, cx| this.close_sheet(window, cx)).detach();
        window.focus(&v.read(cx).focus_handle(cx), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// Help › Keyboard Shortcuts (Cmd+/): every command with its keys, and the mouse.
    fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::shortcuts::{ShortcutsEvent, ShortcutsSheet};
        if self.sheet.clone().is_some_and(|s| s.downcast::<ShortcutsSheet>().is_ok()) { return self.close_sheet(window, cx); }
        if self.export_cancel.is_some() { return; } // an export's status keeps the sheet
        let v = cx.new(ShortcutsSheet::new);
        cx.subscribe_in(&v, window, |this, _, ev: &ShortcutsEvent, window, cx| match ev {
            ShortcutsEvent::Close => this.close_sheet(window, cx),
            ShortcutsEvent::Keys(k) => this.timeline.read(cx).keep_keys_with_account(*k),
        }).detach();
        let f = v.read(cx).focus_handle().clone();
        window.focus(&f, cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// Where the person is, for the feedback trace: names for the ids in its lines, the view's ids, and the window as
    /// text (which panels show and how big), read before the sheet covers it.
    fn feedback_where(&self, window: &Window, cx: &App) -> crate::panels::feedback::Where {
        let mut w = crate::panels::feedback::Where::default();
        let vp = window.viewport_size();
        let tl = self.timeline.read(cx);
        let view = if self.in_session { "session" } else { "arrangement" };
        w.layout.push(format!("window {:.0}x{:.0} px", f32::from(vp.width), f32::from(vp.height)));
        w.layout.push(format!("view {view}"));
        w.layout.push(format!("panels: browser {}, side {}", if self.panels.is_some() { "shown" } else { "none" }, if self.panels.is_some() { "shown" } else { "none" }));
        w.layout.push(format!("clip launcher {}, overview {}", if tl.launcher_on { "on" } else { "off" }, if tl.overview_on { "on" } else { "off" }));
        if let Some(b) = &self.detail {
            let b = b.read(cx);
            w.layout.push(format!("detail view {} ({})", if b.hidden() { "hidden" } else { "shown" }, match b.view() { editor_core::detail::View::Clip => "Clip", _ => "Track" }));
        }
        if let Some(s) = &self.sheet { w.layout.push(format!("sheet open: {}", super::trace_hooks::sheet_name(s))); }
        if self.audio.is_some() { w.layout.push("Audio menu open".into()); }
        // What looks wrong, then each part of the window as "#id x,y wxh" (browser.ts layoutLines).
        w.layout.extend(super::trace_hooks::problems(window));
        w.layout.extend(super::trace_hooks::regions_text());
        w.state.insert("view".into(), view.into());
        if let Some(d) = &self.doc {
            let d = d.read(cx);
            w.project = d.edit.project_id().map(String::from);
            w.known.push(("project".into(), d.name().to_string()));
            for t in d.song.tracks.iter().chain(d.song.returns.iter()) {
                w.known.push((t.id.clone(), t.name.clone()));
            }
            for c in d.song.clips.iter() { w.known.push((c.id.clone(), c.name.clone())); }
            w.state.insert("tracks".into(), d.song.tracks.len().into());
            w.state.insert("returns".into(), d.song.returns.len().into());
            w.state.insert("clips".into(), d.song.clips.len().into());
            w.state.insert("selectedClips".into(), d.selected_clips.ids().len().into());
            w.state.insert("selectedTrack".into(), d.selected_track.clone().map_or(serde_json::Value::Null, serde_json::Value::from));
            w.state.insert("bpm".into(), d.song.bpm.into());
            w.layout.push(format!("{} tracks, {} clips, {} selected", d.song.tracks.len(), d.song.clips.len(), d.selected_clips.ids().len()));
        }
        w.state.insert("playing".into(), tl.want_playing.into());
        w
    }
    /// File › Send for Review…: the review's name and people, then the app makes the mix and it goes up (panels/review.rs).
    fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::review::{ReviewEvent, ReviewSheet};
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; } // an export's status keeps the sheet
        if self.sheet.clone().is_some_and(|s| s.downcast::<ReviewSheet>().is_ok()) { return; } // already shown
        // A send that went on behind another sheet comes back as it is now: still going, or its links or error.
        if let Some(v) = self.review_behind.take() {
            window.focus(&v.read(cx).focus_handle().clone(), cx);
            self.set_sheet(v.into(), cx);
            return cx.notify();
        }
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let v = cx.new(|cx| ReviewSheet::new(doc, live, cx));
        cx.subscribe_in(&v, window, |this, v, ev: &ReviewEvent, window, cx| match ev {
            ReviewEvent::Close => this.close_sheet(window, cx),
            ReviewEvent::Ended => if this.review_behind.as_ref().is_some_and(|b| b.entity_id() == v.entity_id()) {
                this.say(cx, "Send for Review finished. Open File › Send for Review… to see the result.".to_string());
            },
        }).detach();
        window.focus(&v.read(cx).focus_handle().clone(), cx);
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// File › Export…: the sheet, then the app renders into Bounced Files with its progress and how it ended.
    fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; } // one at a time; its status shows
        let has_sel = doc.read(cx).range.is_some();
        // To Share needs the app to have an encoder for it (the Mac's AVFoundation, ffmpeg on Linux).
        let can_video = self.timeline.read(cx).live().is_some_and(|l| l.can_share_video());
        // A cut list's video needs the app to draw it from its own text.
        let can_video = can_video && (editor_core::to_share::cut_of(&doc.read(cx).song).is_none()
            || self.timeline.read(cx).live().is_some_and(|l| l.can("exportCutList")));
        // The loop brace, on or off (the sheet's Loop range; #934).
        let looped = { let l = self.timeline.read(cx).looped; l.has().then_some((l.s * project::PPQ, l.e * project::PPQ)) };
        let v = cx.new(|cx| crate::panels::export::ExportSheet::new(doc, looped, has_sel, can_video, cx));
        cx.subscribe_in(&v, window, |this, _, ev: &crate::panels::export::ExportEvent, window, cx| match ev {
            crate::panels::export::ExportEvent::Cancel => this.close_sheet(window, cx),
            crate::panels::export::ExportEvent::Run(o, name) => this.export_where(o.clone(), name.clone(), window, cx),
        }).detach();
        self.set_sheet(v.into(), cx);
        cx.notify();
    }
    /// Export asks where first (#905): the Mac's save panel, as Save As uses, starting in the project's Bounced Files
    /// with the export's name (the project's, to start with). The app still renders into Bounced Files; once it is
    /// kept it moves where the panel said (`ExportOpts::to`). `TOGEDA_TEST_EXPORT_TO` stands in for the panel.
    fn export_where(&mut self, mut o: crate::panels::export::ExportOpts, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let ext = crate::panels::export::file_ext(&o, &name);
        if let Ok(p) = std::env::var("TOGEDA_TEST_EXPORT_TO") {
            o.to = Some(editor_core::export::export_target(std::path::Path::new(&p), &ext));
            return self.export_originals(o, window, cx);
        }
        let bounced = doc.read(cx).folder().join("Bounced Files");
        let _ = std::fs::create_dir_all(&bounced);
        let rx = cx.prompt_for_new_path(&bounced, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(picked))) = rx.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                o.to = Some(editor_core::export::export_target(&picked, &ext));
                this.export_originals(o, window, cx)
            });
        }).detach();
    }
    /// Export waits for the originals of the files it prints, or goes ahead With Quick Copies (shell/originals.rs).
    fn export_originals(&mut self, o: crate::panels::export::ExportOpts, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        // Stems come with a reference mix of the whole project, so every file it plays counts.
        let hashes = editor_core::quick::used_hashes(&doc.read(cx).song, None);
        self.originals_first("Export", "Export", hashes, window, cx, Box::new(move |this, quick, window, cx| this.run_export(o, false, quick, window, cx)));
    }
    /// Measure Loudness… (right-click on selected time or a lane): the mix of the selection, else the whole
    /// project, measured in the app without writing a file.
    fn measure_loudness(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::export::{ExportOpts, Kind, Range};
        let Some(doc) = self.doc.clone() else { return };
        if self.export_cancel.is_some() { return; }
        let d = doc.read(cx);
        let mut o = ExportOpts::new(&d.song);
        o.kind = Kind::Mix;
        o.range = if d.range.is_some() { Range::Selection } else { Range::Song };
        self.run_export(o, true, vec![], window, cx);
    }
    /// The app renders `o` (or, `measure`, only measures its mix) with its progress and how it ended. With plug-ins
    /// printed, each chain's print copy loads first, one after another (nativeExport.ts renderInApp).
    fn run_export(&mut self, o: crate::panels::export::ExportOpts, measure: bool, quick: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::panels::export::{ExportStatus, Status, StatusEvent, Range};
        let Some(doc) = self.doc.clone() else { return };
        let status = cx.new(|cx| ExportStatus::new(measure, cx));
        let live = self.timeline.read(cx).live();
        cx.subscribe_in(&status, window, |this, st, ev: &StatusEvent, window, cx| match ev {
            StatusEvent::Cancel => if let Some(c) = &this.export_cancel { c.store(true, std::sync::atomic::Ordering::Relaxed) },
            StatusEvent::Close => {
                // A clip question closed unanswered: its files go (ExportDialog.tsx dropClipped).
                if let (Some((_, _, d, _)), Some(l)) = (st.update(cx, |s, _| s.held.take()), this.timeline.read(cx).live()) { l.discard(crate::export_job::tokens(&d)); }
                this.close_sheet(window, cx)
            }
            // A file the editor wrote itself (For the Editor's .mov) is named by its path; the rest by the app's token.
            StatusEvent::Reveal(t) => match t.strip_prefix("file:") {
                Some(path) => projects::reveal_file(std::path::Path::new(path)),
                None => if let Some(l) = this.timeline.read(cx).live() { l.reveal(t, false) },
            },
            StatusEvent::KeepClipped => if let Some((o, job, d, quick)) = st.update(cx, |s, _| s.held.take()) { this.export_finished(&o, &job, &d, quick, st.clone(), cx) },
            StatusEvent::TurnDown | StatusEvent::Float => if let Some((mut o, _, d, quick)) = st.update(cx, |s, _| s.held.take()) {
                if let Some(l) = this.timeline.read(cx).live() { l.discard(crate::export_job::tokens(&d)); }
                // A video's turn-down was set when it was held (its loudness against the target).
                if *ev == StatusEvent::Float { o.format = crate::panels::export::Format::Float32; }
                else if o.kind != crate::panels::export::Kind::Video || d.files.iter().any(|f| f.overs > 0.0) { o.gain_db = crate::export_job::turned_down(&o.gain_db, &d); }
                this.run_export(o, false, quick, window, cx);
            },
        }).detach();
        window.focus(&status.read(cx).focus_handle().clone(), cx);
        self.set_sheet(status.clone().into(), cx);
        cx.notify();
        let Some(live) = live else {
            return status.update(cx, |s, cx| s.set(Status::Failed(crate::panels::audio::needs_engine(if measure { "Measure Loudness" } else { "Export" })), cx));
        };
        // An AAF is written here from the project's own clips (the app only decodes and warps the audio).
        if o.kind == crate::panels::export::Kind::Aaf && !measure { return self.run_aaf(o, status, live, cx); }
        let d = doc.read(cx);
        let song = d.song.clone();
        let looped = { let l = self.timeline.read(cx).looped; l.has().then_some((l.s * project::PPQ, l.e * project::PPQ)) };
        let range = match o.range {
            Range::Selection => d.range.as_ref().map(|r| (r.s, r.e)),
            Range::Loop => looped,
            Range::Bars => o.span,
            Range::Song => None,
        };
        let job = o.job(d.name(), range);
        // Export Video: To Share of the picture file (its frames follow the same range) or of a cut list, or the mix
        // For the Editor (the .mov is written when it's kept, export_finished).
        let share = if o.kind == crate::panels::export::Kind::Video {
            use crate::mix_render::Video;
            match (editor_core::to_share::cut_of(&song), editor_core::to_share::picture_of(&song)) {
                (Some(c), _) => Some(Video::Cut(c)),
                (None, Ok(p)) if o.for_editor => Some(Video::Editor(p)),
                (None, Ok(p)) => Some(Video::Share(p, o.share(range))),
                (None, Err(e)) => return status.update(cx, |s, cx| s.set(Status::Failed(e), cx)),
            }
        } else { None };
        self.editor_pic = match &share { Some(crate::mix_render::Video::Editor(p)) => Some(p.clone()), _ => None };
        let editor = self.editor_pic.is_some();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        let printed = o.printed;
        let kept_job = job.clone();
        cx.spawn(async move |this, cx| {
            let tell = RefCell::new(cx.clone());
            let st = status.clone();
            let progress = Rc::new(move |p| { let _ = st.update(&mut *tell.borrow_mut(), |s, cx| s.set(Status::Running(p), cx)); });
            let is_video = share.is_some();
            let done = match share {
                Some(video) => crate::mix_render::render_video_in_app(live, song, job, printed, video, cancel, progress, cx).await,
                None => crate::mix_render::render_in_app(live, song, job, printed, measure, cancel, progress, cx).await,
            };
            let _ = this.update(cx, |this, cx| {
                this.export_cancel = None;
                match done {
                    Ok(d) if measure => status.update(cx, |s, cx| s.set(Status::Measured(crate::export_job::loudness_rows(&d)), cx)),
                    // A 16 or 24-bit file would clip: ask before keeping it (the files wait in Bounced Files). To Share's
                    // sound is AAC, so it has no such question; For the Editor's PCM has, without 32-bit Float.
                    // For the Editor's mix is 24-bit PCM even when 32-bit Float is picked (to_share::editor_body).
                    Ok(d) => match crate::export_job::clip_question(&d, if editor && kept_job.format == editor_core::export::Format::Float32 { editor_core::export::Format::Int24 } else { kept_job.format }).filter(|_| !is_video || editor) {
                        Some((title, lines, note)) => status.update(cx, |s, cx| {
                            s.held = Some((o, kept_job, d, quick.clone()));
                            s.set(Status::Clipped { title, lines, note: note.into(), float: !editor }, cx);
                        }),
                        None => this.export_finished(&o, &kept_job, &d, quick.clone(), status.clone(), cx),
                    },
                    Err(e) => {
                        let why = if !e.starts_with("cancel") { e } else if measure { "Measure canceled.".into() } else { "Export canceled. Nothing was kept.".into() };
                        status.update(cx, |s, cx| s.set(Status::Failed(why), cx));
                    }
                }
            });
        }).detach();
    }
    /// An export kept: a stems folder gets its Session info.txt (with the project's Notes), the mix goes into Project
    /// Audio when asked (ExportDialog.tsx finishInApp), and the sheet says where it went.
    fn export_finished(&mut self, o: &crate::panels::export::ExportOpts, job: &crate::export_job::Job, d: &crate::export_job::Done, quick: Vec<String>,
        status: Entity<crate::panels::export::ExportStatus>, cx: &mut Context<Self>) {
        use crate::panels::export::Status;
        if o.kind == crate::panels::export::Kind::Video { return self.video_finished(o, job, d, quick, status, cx); }
        // Where the save panel said (#905): moved there from Bounced Files, the line and Show in Finder follow it.
        let mut placed = d.clone();
        if let Some(to) = &o.to && let Err(e) = editor_core::export::place_done(&mut placed, job.stems, to) {
            return status.update(cx, |s, cx| s.set(Status::Failed(format!("{e}. The export is in Bounced Files.")), cx));
        }
        let moved = o.to.is_some();
        let d = &placed;
        let mut line = crate::export_job::done_line(d, job.stems);
        if let Some(doc) = &self.doc {  // no tempo in the files when it changes in the range (deeper recs 12)
            let song = doc.read(cx).song.clone();
            let (s, e) = job.range.unwrap_or((0.0, editor_core::export::song_end_tick(&song)));
            if editor_core::export::fixed_tempo(&song, s, e).is_none() { line = format!("{line} {}", editor_core::export::TEMPO_CHANGES); }
        }
        if let (Some(doc), Some(live)) = (self.doc.clone(), self.timeline.read(cx).live()) {
            if let Some(folder) = crate::export_job::stems_folder(d).filter(|_| job.stems) {
                let dr = doc.read(cx);
                let (song, project) = (dr.song.clone(), dr.name().to_string());
                // Tracks whose plug-ins were printed (the same list render_in_app prints: outboard gear left out).
                let printed: std::collections::HashSet<String> = if o.printed { editor_core::hardware::split_gear(&song, editor_core::export::export_print_tracks(&song)).1.into_iter().collect() } else { Default::default() };
                let (job, d) = (job.clone(), d.clone());
                let st = status.downgrade();
                cx.spawn(async move |_, cx| {
                    let site = editor_core::share::Site::from_env();
                    // The lookup's timeout needs the link's Tokio runtime, not this GPUI task.
                    let sl = live.clone();
                    let user = match live.handle.spawn(async move { editor_core::share::session(&sl.client, &site).await }).await { Ok(Some(s)) => s.who(), _ => "Togeda".to_string() };
                    let text = editor_core::session_info::session_info(&editor_core::session_info::Context {
                        song: &song, project: &project, version: None, user: &user, now_ms: crate::panels::now_ms(), printed: &printed, quick: &quick, engine_rate: live.rate,
                    }, &job, &d);
                    let l = live.clone();
                    // A note that can't be written doesn't undo the export; the line says so. A folder moved out of
                    // Bounced Files gets it here (the app writes only there).
                    let err = if moved {
                        std::fs::write(std::path::Path::new(&d.dir).join("Session info.txt"), &text).err().map(|e| e.to_string())
                    } else {
                        let wrote = live.handle.spawn(async move { l.export_note(&folder, "Session info.txt", &text).await }).await;
                        match wrote { Ok(Ok(())) => None, Ok(Err(e)) => Some(e), Err(e) => Some(e.to_string()) }
                    };
                    if let Some(e) = err {
                        let _ = st.update(cx, |s, cx| if let Status::Done { line, token } = s.status.clone() {
                            s.set(Status::Done { line: format!("{line} Session info.txt wasn't written: {e}."), token }, cx);
                        });
                    }
                }).detach();
            }
        }
        let token = if let Some(to) = o.to.as_ref() { Some(format!("file:{}", to.display())) }
            else { d.video.as_ref().map(|v| v.1.clone()).or_else(|| d.files.first().map(|f| f.token.clone())) };
        status.update(cx, |s, cx| s.set(Status::Done { line, token }, cx));
    }
    /// A video made: For the Editor's .mov written here (the picture copied as it is beside the mix the app made, which
    /// goes after), then its loudness against the target, with Turn Down and Export Again when it's louder.
    fn video_finished(&mut self, o: &crate::panels::export::ExportOpts, job: &crate::export_job::Job, d: &crate::export_job::Done, quick: Vec<String>,
        status: Entity<crate::panels::export::ExportStatus>, cx: &mut Context<Self>) {
        use crate::panels::export::Status;
        let (Some(doc), Some(live)) = (self.doc.clone(), self.timeline.read(cx).live()) else { return };
        let song = doc.read(cx).song.clone();
        let editor = self.editor_pic.is_some();
        // What the sheet says once the file is there.
        let shown = {
            let (o, job, d, quick, status) = (o.clone(), job.clone(), d.clone(), quick.clone(), status.clone());
            // `path`: the file made, moved where the save panel said when it did (#905).
            move |name: String, path: Option<std::path::PathBuf>, size: f64, token: Option<String>, cx: &mut App| {
                let (name, token, place) = match (o.to.as_ref(), path) {
                    (Some(to), Some(path)) => match editor_core::export::place(&path, to) {
                        Ok(()) => (to.file_name().map_or(name, |n| n.to_string_lossy().to_string()), Some(format!("file:{}", to.display())),
                            editor_core::export::place_words(to.parent().unwrap_or(to), false)),
                        Err(e) => return status.update(cx, |s, cx| s.set(Status::Failed(format!("{e}. The video is in Bounced Files.")), cx)),
                    },
                    _ => (name, token, "Bounced Files".to_string()),
                };
                let mut rows: Vec<(&'static str, String)> = crate::export_job::loudness_rows(&d).into_iter().take(3).collect();
                let mb = if size >= 1e9 { format!("{:.1} GB", size / 1e9) } else { format!("{} MB", (size / 1e6).round().max(1.0)) };
                let secs = (d.frames / 48000.0).round() as i64;
                rows.push(("Length", format!("{}:{:02}, {mb}", secs / 60, secs % 60)));
                let (verdict, over) = match (o.target, d.lufs) {
                    (Some(t), Some(l)) => { let (v, x) = crate::panels::export::loudness_verdict(l, t); (Some(v), x) }
                    _ => (None, None),
                };
                status.update(cx, |s, cx| {
                    if let Some(x) = over {
                        // Turn Down and Export Again: the same video with the mix lowered by exactly that.
                        let mut o = o.clone();
                        let was = o.gain_db.iter().find(|g| g.0 == "mix").map_or(0.0, |g| g.1);
                        o.gain_db.retain(|g| g.0 != "mix");
                        o.gain_db.push(("mix".into(), ((was - x) * 10.0).round() / 10.0));
                        s.held = Some((o, job.clone(), crate::export_job::Done { files: vec![], m4a: None, ..d.clone() }, quick.clone()));
                    }
                    s.set(Status::Video { line: format!("Saved {name} in {place}."), rows, verdict, over, token }, cx);
                });
            }
        };
        if !editor {
            let (name, token) = d.video.clone().map_or((String::new(), None), |(n, t)| (n, Some(t)));
            // To Share's file is in the project's Bounced Files (the mix was made aside).
            let path = (!name.is_empty()).then(|| doc.read(cx).folder().join("Bounced Files").join(&name));
            return shown(name, path, d.video_size, token, cx);
        }
        // For the Editor: the original in the project folder's Picture, copied as it is, with the mix as PCM.
        let Some(pic) = self.editor_pic.clone() else { return };
        let src = doc.read(cx).edit.path.parent().map(|f| f.join("Picture").join(&pic.name));
        let wav = crate::export_job::mix_path(d);
        let tokens = crate::export_job::tokens(d);
        let (Some(src), Some(wav)) = (src, wav) else { return status.update(cx, |s, cx| s.set(Status::Failed("The mix wasn't written.".into()), cx)) };
        let name = editor_core::to_share::editor_name(&song, &job.project, &pic, &o.name);
        let out = free_path(std::path::Path::new(&d.dir), &name);
        let bits = if o.format == crate::panels::export::Format::Int16 { 16 } else { 24 };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        status.update(cx, |s, cx| s.set(Status::Running(0.0), cx));
        let prog = Arc::new(std::sync::Mutex::new(0.0f64));
        let result: Arc<std::sync::Mutex<Option<Result<(), String>>>> = Arc::default();
        {
            let (prog, result, out, cancel) = (prog.clone(), result.clone(), out.clone(), cancel.clone());
            std::thread::spawn(move || {
                let r = editor_core::movwrite::probe(&src).map_err(|e| format!("Couldn't read {}: {e}", pic.name)).and_then(|m| match &m.problem {
                    Some(p) => Err(p.clone()),
                    None => editor_core::movwrite::write_mov(&src, &m, &wav, bits, &out, &mut |p| *prog.lock().unwrap() = p, &cancel),
                });
                *result.lock().unwrap() = Some(r);
            });
        }
        cx.spawn(async move |this, cx| {
            let r = loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                if let Some(r) = result.lock().unwrap().take() { break r; }
                let p = *prog.lock().unwrap();
                let _ = status.update(cx, |s, cx| s.set(Status::Running(p), cx));
            };
            // The mix was only for the .mov: it goes either way.
            live.discard(tokens);
            let _ = this.update(cx, |this, cx| {
                this.export_cancel = None;
                match r {
                    Ok(()) => {
                        let size = out.metadata().map_or(0.0, |m| m.len() as f64);
                        let file = out.file_name().map_or(name.clone(), |n| n.to_string_lossy().to_string());
                        shown(file, Some(out.clone()), size, Some(format!("file:{}", out.display())), cx);
                    }
                    Err(e) => status.update(cx, |s, cx| s.set(Status::Failed(if e.starts_with("cancel") { "Export canceled. Nothing was kept.".into() } else { format!("Couldn't make the video: {e}") }), cx)),
                }
            });
        }).detach();
    }
    /// The app's plug-in list into the Library (the browser's Plug-ins, the chain's picker), whenever it sends one.
    fn feed_plugins(timeline: Entity<Timeline>, lib: Entity<Library>, cx: &mut Context<Self>) {
        let (timeline, lib) = (timeline.downgrade(), lib.downgrade());
        cx.spawn(async move |this, cx| {
            let mut seen: (u64, Option<(Option<std::time::SystemTime>, std::time::SystemTime)>) = (0, None);
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let Ok(list) = timeline.read_with(cx, |t, _| t.live().map(|l| l.plugins.lock().unwrap().clone())) else { return };
                // My Devices (issue #631) sit beside the installed plug-ins, read again with each new list and
                // whenever a file comes into or leaves their folder (its modified time).
                let dir = editor_core::devices::dir();
                // The folder's time and each device file's (a file finished in place changes only its own).
                let stamp = dir.as_ref().and_then(|d| std::fs::read_dir(d).ok()).map(|rd| {
                    rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "togeda-device"))
                        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok()).max()
                }).zip(dir.as_ref().and_then(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok()));
                let Some(list) = list.filter(|l| (l.count, stamp) != seen) else { continue };
                seen = (list.count, stamp);
                let mut all = list.list;
                if let Some(d) = dir { all.extend(editor_core::devices::as_plugins(&d)); }
                if lib.update(cx, |l, cx| { l.plugins = all; l.scanning = list.scanning; l.app = true; cx.notify() }).is_err() { return; }
                let _ = this.update(cx, |_, cx| cx.notify()); // the missing plug-ins bar reads the new list
            }
        }).detach();
    }
    /// Tab: the Session View in the timeline's place, and back.
    /// The Session View, made the first time it's wanted (the first Tab, or drawn unseen while idle).
    fn ensure_session(&mut self, cx: &mut Context<Self>) -> Entity<SessionView> {
        if let Some(v) = &self.session { return v.clone(); }
        let doc = self.doc.clone().expect("a project is open");
        let mix = self.mix.clone();
        let peaks = self.timeline.read(cx).data.peaks.clone();
        let v = cx.new(|cx| { let mut v = SessionView::new(doc.clone(), mix, cx); v.set_peaks(peaks); { let tl = self.timeline.clone(); v.set_live(Rc::new(move |cx: &App| tl.read(cx).live())); } v });
        let tl = self.timeline.clone();
        cx.subscribe(&v, move |this, _, ev: &crate::session_view::SessionEvent, cx| match ev {
            crate::session_view::SessionEvent::Files { paths, track, scene } =>
                tl.update(cx, |t, cx| t.drop_files(paths.clone(), track.clone(), scene.clone(), cx)),
            // Its status words show in the window's status line, as the timeline's do.
            crate::session_view::SessionEvent::Said(m) => tl.update(cx, |t, cx| { t.status(m.clone()); cx.notify(); }),
            // A new MIDI clip in a slot: the Detail View shows (its pick turns it to Clip View by itself).
            crate::session_view::SessionEvent::ShowClip => {
                if let Some(d) = &this.detail { d.update(cx, |d, cx| if d.hidden() { d.toggle_hidden(cx) }); }
                cx.notify();
            }
        }).detach();
        self.session = Some(v);
        self.session.clone().unwrap()
    }
    /// Once the window is idle after opening: Session View drawn one frame, unseen, under the timeline (not while
    /// playing; tried again later then).
    fn warm_later(&mut self, cx: &mut Context<Self>) {
        self.warm = 1;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            let _ = this.update(cx, |this, cx| {
                if this.in_session || this.session.is_some() || this.doc.is_none() { this.warm = 3; return; }
                if this.timeline.read(cx).live().is_some() { this.warm = 0; return; } // playing: later
                this.ensure_session(cx);
                this.warm = 2;
                cx.notify();
            });
        }).detach();
    }
    pub(in crate::app) fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let view = self.ensure_session(cx);
        // Live: Tab while dragging clips carries them into the other view, let go there.
        let carry = if self.in_session { view.update(cx, |v, cx| v.take_clip_drag(cx)).map(crate::panels::state::Carry::Session) }
            else { self.timeline.update(cx, |t, cx| t.take_clip_drag(cx)).map(crate::panels::state::Carry::Arrangement) };
        if let Some(c) = carry {
            doc.update(cx, |d, _| d.carry = Some(c));
            crate::info::drag(cx, if self.in_session { "Let go on the timeline: the clip goes there" } else { "Let go on a slot: the clips go there" });
        }
        self.in_session = !self.in_session;
        // Into Session View MIDI Map Mode ends (it maps the arrangement's controls).
        if self.in_session && self.timeline.read(cx).midi_map_on() {
            self.timeline.update(cx, |t, cx| t.midi_map_set(false, cx));
        }
        crate::info::session(cx, self.in_session);
        let on = self.in_session;
        self.timeline.update(cx, |t, cx| { t.in_session = on; cx.notify(); }); // the toolbar hides Snap, Nudge and the loop
        let f = if self.in_session { view.read(cx).focus_handle().clone() } else { self.timeline.read(cx).focus.clone() };
        window.focus(&f, cx);
        cx.notify();
    }
}

impl Shell {
    /// What the loader shows now, and whether the wait is over: `app` is the connection (None: still connecting).
/// Plug-ins still loading after the project showed (rec 4): the headers say "Loading…" until they answer.
fn plugins_loading(&self, cx: &App) -> bool {
    let (Some(doc), Some(l)) = (self.doc.as_ref(), self.timeline.read(cx).live()) else { return false };
    self.opened.elapsed().as_millis() < editor_core::loader::WAIT_MS as u128
        && editor_core::loader::loading(&editor_core::loader::progress(&doc.read(cx).song, &l.chains.lock().unwrap()))
}
/// While plug-ins load behind the shown project, the timeline draws again four times a second, so each header's
/// "Loading…" goes as its track comes up (the app's answers redraw nothing by themselves).
fn poll_loads(&mut self, cx: &mut Context<Self>) {
    if self.load_poll || !self.plugins_loading(cx) { return; }
    self.load_poll = true;
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
        let more = this.update(cx, |s, cx| {
            s.timeline.update(cx, |_, cx| cx.notify());
            let more = s.plugins_loading(cx);
            if !more { s.load_poll = false; }
            more
        });
        if !matches!(more, Ok(true)) { return; }
    }).detach();
}
fn loader_state(&self, cx: &App) -> Option<(Option<editor_core::loader::Progress>, bool)> {
    let doc = self.doc.as_ref()?;
    let ms = self.opened.elapsed().as_millis() as u64;
    let sh = &self.timeline.read(cx).shared;
    let failed = sh.status.lock().unwrap().starts_with("No app");
    let p = self.timeline.read(cx).live().map(|l| editor_core::loader::progress(&doc.read(cx).song, &l.chains.lock().unwrap()));
    // TOGEDA_LOADER_HOLD_MS keeps the loader up that long (to look at it).
        let hold = std::env::var("TOGEDA_LOADER_HOLD_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let done = ms >= hold && editor_core::loader::finished(p.as_ref(), p.is_some(), failed, ms);
    Some((p, done))
}

}

impl Shell {
    /// Plug-ins this Mac doesn't have, said once when the project opens (web MissingBar.tsx, Pro Tools' Opening a
    /// Session with Missing Plugins): which and where, that those tracks play without them. Close hides it for this
    /// visit; the Audio menu keeps the list. Information only, never a gate.
    fn missing_bar(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.missing_closed { return None; }
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let live = self.timeline.read(cx).live()?;
        let list = editor_core::missing::of_live(&song, &live)?;
        if list.is_empty() { return None; }
        let mut rows = div().flex().flex_col();
        if self.missing_list {
            let mut n = 0usize;
            for m in &list {
                for (id, track) in &m.tracks {
                    let (id, doc) = (id.clone(), self.doc.clone());
                    let by = if m.by.is_empty() { String::new() } else { format!(" · added by {}", m.by.join(", ")) };
                    rows = rows.child(div().id(("missing", n)).flex().flex_wrap().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R1))
                        .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.timeline.update(cx, |t, cx| { t.show_track(&id); cx.notify(); });
                            if let Some(d) = &doc { let id = id.clone(); d.update(cx, |d, cx| { d.select_track(Some(id), cx); cx.emit(crate::panels::DocEvent::TrackView); }); }
                        }))
                        .child(div().child(m.name.clone()))
                        .child(div().text_color(theme::c(theme::FG_2)).child(format!("· {track}{by}"))));
                    n += 1;
                }
            }
        }
        Some(div().id("missing-bar").role(gpui::Role::Status).flex_none().flex().flex_col().gap(theme::sp(1.5)).px(theme::sp(3.)).py(theme::sp(1.5))
            .bg(theme::c(theme::FILL_2)).border_b_1().border_color(crate::kit::line::edge_color()).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG))
            .child(div().flex().flex_wrap().items_center().gap(theme::sp(2.5))
                .child(div().flex_1().min_w_0().child(editor_core::missing::bar_words(&list)))
                .child(crate::kit::Push::new("missing-list", if self.missing_list { "Hide List" } else { "Show List" }).small()
                    .on_click(cx.listener(|this, _, _, cx| { this.missing_list = !this.missing_list; cx.notify(); })))
                .child(crate::kit::Push::new("missing-close", "Close").small()
                    .on_click(cx.listener(|this, _, _, cx| { this.missing_closed = true; cx.notify(); }))))
            .child(rows)
            .into_any_element())
    }
    /// The side panel is open on the Chat.
    pub(in crate::app) fn chat_showing(&self, cx: &App) -> bool {
        self.side_open == Some("chat") && self.panels.as_ref().is_some_and(|(_, _, s)| s.read(cx).chat_open())
    }
    /// View › Show Comments, Notes, Version History, Undo History: the side panel on that tab.
    fn show_side(&mut self, tab: &str, cx: &mut Context<Self>) {
        if let Some((_, _, side)) = self.panels.clone() { side.update(cx, |s, cx| { s.show(tab, cx); if tab == "chat" { s.focus_box(cx); } }); }
        self.set_side(Some(if matches!(tab, "versions" | "undo") { "versions" } else { "chat" }), cx);
    }
    /// The side panel open on Comments or History, or closed; the toolbar's buttons light to match.
    pub(in crate::app) fn set_side(&mut self, open: Option<&'static str>, cx: &mut Context<Self>) {
        self.side_open = open;
        crate::prefs::set("side", open.map_or(serde_json::Value::Null, |t| t.into()));
        self.timeline.update(cx, |t, cx| { t.side_open = open; cx.notify(); });
        cx.notify();
    }
    /// Puts where a waiting "+" or Swap… goes into the browser's strip and the track headers; once it stops waiting, a
    /// browser shown only for it hides again.
    fn sync_placing(&mut self, cx: &mut Context<Self>) {
        let Some((browser, devices, _)) = self.panels.clone() else { return };
        // The chain notifies often (its app ticks): nothing to do while no pick waits or ends.
        if !devices.read(cx).picking() && browser.read(cx).placing().is_none() { return; }
        let place = devices.read(cx).placing(cx);
        let words = place.as_ref().map(|p| p.words.clone());
        if browser.read(cx).placing().map(str::to_string) == words { return; }
        browser.update(cx, |b, cx| b.set_placing(words, cx));
        let Some(doc) = self.doc.clone() else { return };
        let ended = place.is_none();
        doc.update(cx, |d, _| d.plugin_place = place);
        if ended && std::mem::take(&mut self.browser_for_pick) { self.browser_open = false; }
        let open = self.browser_open;
        self.timeline.update(cx, |t, cx| { t.browser_open = open; cx.notify(); });
        cx.notify();
    }
    /// The toolbar's sidebar toggle.
    fn set_browser(&mut self, on: bool, cx: &mut Context<Self>) {
        self.browser_for_pick = false;
        self.browser_open = on;
        crate::prefs::set("browser", on.into());
        self.timeline.update(cx, |t, cx| { t.browser_open = on; cx.notify(); });
        cx.notify();
    }
    /// A splitter's edge (Live's): the browser's right edge, or the track headers' right edge at `x` in the row under
    /// the toolbar. A drag sizes it; a double-click puts back the width it starts at.
    fn split_edge(&self, which: Split, x: f32, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (id, name, words, w, left) = match which {
            Split::Browser => ("browser-edge", "Browser edge", "Browser's edge: drag left or right to size it · double-click: back to its first width", self.browser_w, x - theme::P_HIT / 2.0),
            // Wholly over the header's right margin (only the meter there), so a clip starting at the lanes' left keeps
            // its trim edge (#951: the handle reached 4 pt into the lanes and took a bar-1 clip's start).
            Split::Header => ("header-edge", "Track headers edge", "Track headers' edge: drag left or right to size them · double-click: back to their first width", crate::header::w(), x - theme::P_HIT),
            // Mostly over the timeline, so the panel's own words and buttons keep their presses.
            Split::Side => ("side-edge", "Side panel edge", "Side panel's edge: drag left to widen it, up to half the window · double-click: back to its first width", self.side_w, x - theme::P_HIT * 0.75),
        };
        super::splitter::edge(id, name, words, left)
            .on_hover(cx.listener(move |this, over: &bool, window, cx| {
                crate::info::hover(words)(over, window, cx);
                let now = if *over { Some(which) } else { this.split_hover.filter(|&h| h != which) };
                if now != this.split_hover { this.split_hover = now; cx.notify(); }
            }))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    this.split_grab = None;
                    this.set_split_w(which, which.first(), true, cx);
                } else {
                    this.split_grab = Some((which, super::splitter::Grab { x0: f32::from(ev.position.x), w0: w }));
                    // The held edge keeps its words: the drag layer covers it, so its hover ends while it's held, and
                    // the bar fell back to "Point at anything" for the press (bug hunt 2026-12-10, monkey flicker).
                    crate::info::drag(cx, words);
                    cx.notify();
                }
            }))
    }
    /// While a splitter's edge is held: the layer that follows the pointer anywhere in the window.
    fn split_drag_layer(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        self.split_grab?;
        Some(super::splitter::layer("split-drag")
            // A new press while a drag is still held means its release was missed: that drag ends, keeping nothing.
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.split_let_go(None, cx))))
    }
    /// The held edge follows every move and release in the window, ahead of what is under the pointer (the capture
    /// phase), from the press on: the moves before the layer above is first drawn included, over the timeline too.
    fn split_follow(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity().downgrade();
        gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            let m = me.clone();
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture { return; }
                let _ = m.update(cx, |this, cx| if this.split_grab.is_some() { cx.stop_propagation(); this.split_moved(ev, cx); });
            });
            let m = me.clone();
            window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || ev.button != gpui::MouseButton::Left { return; }
                let _ = m.update(cx, |this, cx| if this.split_grab.is_some() { cx.stop_propagation(); this.split_let_go(Some(f32::from(ev.position.x)), cx); });
            });
        }).absolute().size_0()
    }
    /// A move while an edge is held; with the button already up (a release the window never saw) the drag ends and
    /// keeps nothing.
    fn split_moved(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((which, g)) = self.split_grab else { return };
        if ev.pressed_button != Some(gpui::MouseButton::Left) { return self.split_let_go(None, cx); }
        let w = self.split_width(which, g, f32::from(ev.position.x));
        if w != which.now(self) { self.set_split_w(which, w, false, cx); }
    }
    /// Letting go of an edge at x keeps the width; with no x (a missed release, a new press) or a press that never
    /// moved, the kept width comes back.
    fn split_let_go(&mut self, x: Option<f32>, cx: &mut Context<Self>) {
        let Some((which, g)) = self.split_grab.take() else { return };
        crate::info::drag(cx, "");
        match x.filter(|&x| g.moved(x)) {
            Some(x) => { let w = self.split_width(which, g, x); self.set_split_w(which, w, true, cx) }
            // The side panel keeps nothing: it goes back to where the press found it.
            None => { let w = if which == Split::Side { g.w0 } else { which.kept() }; self.set_split_w(which, w, false, cx) }
        }
    }
    /// The width a held edge gives with the pointer at `x`: the browser and headers grow to the right, the side panel
    /// (its edge on its left) to the left.
    fn split_width(&self, which: Split, g: super::splitter::Grab, x: f32) -> f32 {
        match which {
            Split::Side => g.width_left(x, |w| self.clamp_split(which, w)),
            _ => g.width(x, |w| self.clamp_split(which, w)),
        }
    }
    fn clamp_split(&self, which: Split, w: f32) -> f32 {
        if which == Split::Side { super::splitter::clamp_side(w, self.window_w) } else { which.clamp(w) }
    }
    /// Sizes the browser or the header column; `keep` saves it in this Mac's prefs.
    pub(in crate::app) fn set_split_w(&mut self, which: Split, w: f32, keep: bool, cx: &mut Context<Self>) {
        let w = self.clamp_split(which, w);
        match which {
            Split::Browser => self.browser_w = w,
            Split::Side => { self.side_w = w; cx.notify(); return; }
            Split::Header => {
                crate::header::set_w(w);
                self.timeline.update(cx, |_, cx| cx.notify());
            }
        }
        if keep { crate::prefs::set(which.key(), (w as f64).into()); }
        cx.notify();
    }
    /// An empty text box hands Cmd+A to the editor (#935): focus the editor in front, then run its Select All.
    fn select_all_in_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let f = match (&self.session, self.in_session) { (Some(v), true) => v.read(cx).focus_handle().clone(), _ => self.timeline.read(cx).focus.clone() };
        if f.is_focused(window) { return; }
        window.focus(&f, cx);
        window.defer(cx, |window, cx| window.dispatch_action(Box::new(crate::commands::SelectAll), cx));
    }
}

/// The two splitters across the row under the toolbar: the browser's right edge and the track headers' right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Split { Browser, Header, Side }

impl Split {
    /// The browser's and headers' range (the side panel's depends on the window: `Shell::clamp_split`).
    fn clamp(self, w: f32) -> f32 { match self { Split::Browser => super::splitter::clamp_browser(w), Split::Header => crate::header::clamp_w(w), Split::Side => w } }
    fn first(self) -> f32 { match self { Split::Browser => theme::W_BROWSER, Split::Header => crate::header::DEFAULT_W, Split::Side => super::splitter::SIDE_MIN } }
    fn key(self) -> &'static str { match self { Split::Browser => super::splitter::BROWSER_KEY, Split::Header => super::splitter::HEADER_KEY, Split::Side => "" } }
    fn now(self, s: &Shell) -> f32 { match self { Split::Browser => s.browser_w, Split::Header => crate::header::w(), Split::Side => s.side_w } }
    fn kept(self) -> f32 {
        match self {
            Split::Side => super::splitter::SIDE_MIN,
            Split::Browser => super::splitter::kept_browser(),
            Split::Header => crate::prefs::get_f64(super::splitter::HEADER_KEY).map_or(crate::header::DEFAULT_W, |w| crate::header::clamp_w(w as f32)),
        }
    }
}

/// The window closing mid-drag: a value drag's hidden pointer comes back (CodeRabbit on #737).
impl Drop for Shell {
    fn drop(&mut self) {
        // Only the drags of this window's own views (another window's drag keeps its pointer hidden).
        crate::kit::value::release_pointer_of(self.timeline.entity_id().as_u64());
        if let Some(r) = &self.roll { crate::kit::value::release_pointer_of(r.entity_id().as_u64()); }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_back.is_none() {
            self.focus_back = Some(cx.on_focus_lost(window, |this, window, cx| {
                let f = match (&this.session, this.in_session) { (Some(v), true) => v.read(cx).focus_handle().clone(), _ => this.timeline.read(cx).focus.clone() };
                window.focus(&f, cx);
            }));
        }
        // The feedback trace: this project is in front, and its parts are named where they are drawn.
        super::trace_hooks::front(cx.entity().downgrade(), self.timeline.read(cx).want_playing);
        // A comparison that finishes while an export's status (its progress, Cancel or result) is up waits until it closes.
        let export_up = self.export_cancel.is_some() || self.sheet.clone().is_some_and(|s| s.downcast::<crate::panels::export::ExportStatus>().is_ok());
        let asked = if export_up { None } else { self.conform_ask.borrow_mut().take() };
        if let Some(r) = asked { self.open_conform(r, window, cx); }
        let floating = self.floating(cx);
        let map_on = self.timeline.read(cx).midi_map_on();
        self.win = Some(window.window_handle());
        // Tab and Return go back to the window once no sheet is up; a sheet's Main button says again what Return does.
        crate::kit::focus::clear_default(window);
        // A knob's held arrow whose key-up went to another app still ends its Undo step.
        // (Not a Warp press still finding its clips' tempos: that step closes when the last is done.)
        let active = window.is_window_active();
        if self.was_active && !active {
            // The window went behind mid-drag (CodeRabbit on #737): its mouse-up goes to another app, so every drag
            // ends now: values keep where the pointer left them (#936; Esc still puts them back), the rest go back,
            // Undo steps close, the pointer comes back, presses clear.
            cx.defer_in(window, |_, window, cx| { crate::drags::let_go(window, cx); });
        }
        self.was_active = active;
        if !active {
            // (Nor a toolbar value held by the pointer: its drag's step closes when it lets go.)
            if let Some(d) = &self.doc && self.timeline.read(cx).warp_batch.get() == 0 && !self.timeline.read(cx).value_held() && !crate::kit::value::pointer_hidden() { d.update(cx, |d, cx| d.let_go(cx)); }
            // So do the Computer MIDI Keyboard's held notes.
            self.qwerty_let_go(cx);
        }
        crate::kit::focus::keep_focus_near(window, cx);
        if self.sheet.is_none() { crate::kit::focus::set_trap(window, None); }
        // The loader waits for the project's plug-ins (60 s at most), then the whole editor shows.
        let shot = cx.try_global::<super::loader::LoaderShot>().map(|s| (s.0.clone(), s.1));
        let still = cx.reduce_motion();
        let loading = if let Some((p, t)) = shot { Some(super::loader::view(p.as_ref(), t, still)) } else if self.loader_done { None } else {
            match self.loader_state(cx) {
                Some((p, done)) => {
                    let shown = self.loader_wait.show(!done, std::time::Instant::now());
                    if done && !shown { self.loader_done = true; None } else {
                        window.request_animation_frame();
                        // Before 150 ms: the page's color only, so the half-open editor doesn't show either.
                        Some(if shown { super::loader::view(p.as_ref(), self.opened.elapsed().as_millis() as u64, still) } else { super::loader::cover() })
                    }
                }
                None => None,
            }
        };
        if self.loader_done { self.poll_loads(cx); }
        let Some((browser, devices, side)) = self.panels.clone() else {
            return super::trace_hooks::hooks(self.timeline.downgrade(), div().size_full().ui_type().relative().flex().flex_col()
                .key_context("Editor"))
                .on_action(cx.listener(|this, _: &commands::ShowAudio, window, cx| this.toggle_audio(window, cx)))
                .on_action(cx.listener(|this, _: &commands::SaveVersion, window, cx| {
                if let Some((_, _, side)) = this.panels.clone() { side.update(cx, |s, cx| s.save_version(window, cx)); }
            }))
            .on_action(cx.listener(|this, _: &commands::AppSettings, window, cx| this.open_app_settings(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SendFeedback, window, cx| this.open_feedback(window, cx)))
            .on_action(cx.listener(|this, _: &commands::KeyboardShortcuts, window, cx| this.open_shortcuts(window, cx)))
            // An empty text box hands Cmd+A to the editor (#935).
            .on_action(cx.listener(|this, _: &crate::kit::field::SelectAll, window, cx| this.select_all_in_editor(window, cx)))
            .on_action(cx.listener(|this, _: &crate::commands::SelectAll, window, cx| this.select_all_in_editor(window, cx)))
                .child(self.toolbar.clone())
                .child(div().flex_1().min_h_0().relative()
                    .child(super::trace_hooks::region("#timeline", theme::W_HEADER + 120.0, theme::H_RULER + 40.0)).child(self.timeline.clone()))
                .child(self.info.clone())
                .children(floating)
                .children(self.sheet.clone().map(|v| self.sheet_layer(v, window, cx)))
                .child(div().absolute().top_0().left_0().w_full().h(px(super::TOOLBAR_H)).child(super::trace_hooks::region("#toolbar", 0.0, 0.0)))
                .child(div().absolute().bottom_0().left_0().w_full().h(theme::sp(6.)).child(super::trace_hooks::region("#info", 0.0, 0.0)))
                .child(super::trace_hooks::senses());
        };
        if loading.is_none() && self.warm == 0 && self.doc.is_some() { self.warm_later(cx); }
        // Drawn unseen this one frame, under the timeline (which covers it and takes the mouse).
        let warm = (self.warm == 2 && !self.in_session).then(|| { self.warm = 3; self.session.clone() }).flatten();
        // The timeline isn't drawn while the Session View shows: feed the mix its transport and meters from here.
        let main: gpui::AnyView = match (&self.session, self.in_session) {
            (Some(v), true) => {
                self.timeline.update(cx, |t, cx| t.feed_mix(true, cx));
                if self.timeline.read(cx).live().is_some() {
                    window.request_animation_frame();
                }
                v.clone().into()
            }
            _ => self.timeline.clone().into(),
        };
        // The detail area under the tracks: its bar, then the piano roll for a MIDI clip, Clip View for an audio clip, or
        // the selected track's device chain, as the bar's Clip | Track switch says.
        // In Session View the selected slot's MIDI clip (Live); the timeline's selection in Arrangement.
        let clip = self.doc.as_ref().and_then(|d| if self.in_session { roll::slot_midi_clip(&d.read(cx).song, d.read(cx).slot_clip.as_ref()) } else { roll::first_midi_clip(&d.read(cx).song, d.read(cx).selected_clips.ids()) });
        let audio = if clip.is_some() || self.in_session { None } else { self.doc.as_ref().and_then(|d| crate::panels::clip::first_audio_clip(&d.read(cx).song, d.read(cx).selected_clips.ids())) };
        let open = clip.clone().or(audio.clone());
        if let Some(b) = &self.detail { b.update(cx, |b, cx| b.set_context(open.clone(), cx)); }
        let which = self.detail.as_ref().map_or(editor_core::detail::View::Track, |b| b.read(cx).view());
        let show_clip = which == editor_core::detail::View::Clip;
        // Session View draws no timeline, which is what feeds the docked picture its frames: it shows only in Arrangement.
        let docked_pic = (!self.in_session).then(|| self.timeline.read(cx).docked_picture(cx)).flatten().map(|pv| { let a = { let i = pv.read(cx).model().info(); i.width.max(1) as f32 / i.height.max(1) as f32 }; (pv, a) });
        let roll = self.roll.clone().filter(|r| { r.update(cx, |r, cx| r.set_clip(clip.clone(), cx)); clip.is_some() && show_clip });
        let picture_view = (!self.in_session && self.doc.as_ref().is_some_and(|d| d.read(cx).picture_picked))
            .then(|| { let tl = self.timeline.clone(); tl.read(cx).picture_track_view(tl.clone(), window, cx) }).flatten();
        let points_open = self.point_view.as_ref().is_some_and(|p| p.read(cx).active(cx));
        let audio = if points_open { None } else { audio };
        let clip_view = self.clip_view.clone().filter(|v| { v.update(cx, |v, cx| v.set_clip(audio.clone(), cx)); audio.is_some() && show_clip });
        let picture_shown = !show_clip && picture_view.is_some() && roll.is_none() && clip_view.is_none();
        self.picture_shown = picture_shown;
        // The roll and the Clip View carry the bar in their row (pick 1); the bar draws itself only over Track View,
        // an empty Clip View and the automation point panel.
        let merged = (roll.is_some() || clip_view.is_some()) && !(points_open && show_clip);
        // The thread (pick 11): the timeline shades the open clip's body (#837) while its row shows.
        {
            let now = if merged && !self.detail.as_ref().is_some_and(|b| b.read(cx).hidden()) { open.clone() } else { None };
            let changed = { let d = &self.timeline.read(cx).data; let mut o = d.open.lock().unwrap(); if *o != now { *o = now; true } else { false } };
            if changed { self.timeline.update(cx, |_, cx| cx.notify()); }
            // The notes selected in the roll show on the open clip (#838): compared by key each render (no allocation),
            // rebuilt only when the selection changed.
            let sel = roll.as_ref().map(|r| r.read(cx).selected());
            let changed = {
                let d = &self.timeline.read(cx).data;
                let mut o = d.open_notes.lock().unwrap();
                let same = match sel { Some(s) => s.len() == o.len() && s.iter().all(|id| o.contains(&project::note_key(id))), None => o.is_empty() };
                if !same { *o = std::sync::Arc::new(sel.map(|s| s.iter().map(|id| project::note_key(id)).collect()).unwrap_or_default()); }
                !same
            };
            if changed { self.timeline.update(cx, |_, cx| cx.notify()); }
        }
        if let Some(b) = &self.detail { b.update(cx, |b, cx| b.set_merged(merged, cx)); }
        let detail_hidden = self.detail.as_ref().is_some_and(|b| b.read(cx).hidden());
        let window_h = f32::from(window.viewport_size().height);
        let detail_h = editor_core::detail::clamp_height(self.detail.as_ref().map_or(editor_core::detail::HEIGHT, |b| b.update(cx, |b, cx| b.height(cx))), window_h);
        self.detail_drawn = if detail_hidden { 0.0 } else { detail_h };
        let (edge, drag_layer) = (self.detail_edge(detail_h, window_h, cx), self.detail_drag_layer(cx));
        let browser_x = (self.browser_open || map_on).then_some(self.browser_w);
        let browser_edge = browser_x.map(|x| self.split_edge(Split::Browser, x, cx));
        let header_edge = (!self.in_session).then(|| self.split_edge(Split::Header, browser_x.unwrap_or(0.0) + crate::header::w(), cx));
        // The side panel's left edge: up to half the window, held there when the window gets narrower.
        self.window_w = f32::from(window.viewport_size().width);
        let side_w = super::splitter::clamp_side(self.side_w, self.window_w);
        let side_held = matches!(self.split_grab, Some((Split::Side, _)));
        self.timeline.read(cx).cover_r.set(if self.side_open.is_some() { side_w } else { 0.0 });
        let side_edge = self.side_open.is_some().then(|| self.split_edge(Split::Side, self.window_w - side_w, cx));
        let (split_layer, split_follow) = (self.split_drag_layer(cx), self.split_follow(cx));
        super::trace_hooks::hooks(self.timeline.downgrade(), div()
            .size_full().ui_type()
            // The window's commands; the timeline answers Play, Undo and Redo itself while it has the keyboard.
            .key_context("Editor"))
            .on_action(cx.listener(|this, _: &commands::ToggleSessionView, window, cx| this.toggle_session(window, cx)))
            .on_action(cx.listener(|this, _: &commands::PlayStop, _, cx| this.timeline.update(cx, |t, cx| { t.play_stop(cx); cx.notify() })))
            .on_action(cx.listener(|this, _: &commands::NewReturnTrack, _, cx| this.timeline.update(cx, |t, cx| { t.new_return(cx); cx.notify() })))
            .on_action(cx.listener(|this, _: &commands::Panic, _, cx| this.timeline.update(cx, |t, cx| { t.panic(cx); cx.notify() })))
            .on_action(cx.listener(|this, _: &commands::ClickToggle, _, cx| this.timeline.update(cx, |t, cx| t.toggle_click(cx))))
            .on_action(cx.listener(|this, _: &commands::ComputerMidiKeyboard, _, cx| this.timeline.update(cx, |t, cx| t.toggle_qwerty(cx))))
            // The Computer MIDI Keyboard's keys let go wherever the keyboard is (their presses: `watch_qwerty`).
            .capture_key_up(cx.listener(|this, ev: &gpui::KeyUpEvent, _, cx| this.qwerty_up(&ev.keystroke.key, cx)))
            .on_action(cx.listener(|this, _: &commands::CountoffToggle, _, cx| this.timeline.update(cx, |t, cx| t.toggle_countoff(cx))))
            .on_action(cx.listener(|this, _: &commands::LowLatencyMonitoring, _, cx| this.timeline.update(cx, |t, cx| t.toggle_low_latency(cx))))
            .on_action(cx.listener(|this, _: &commands::MonoCheck, _, cx| this.mix.update(cx, |m, cx| m.toggle_mono(cx))))
            .on_action(cx.listener(|this, _: &commands::BypassAll, _, cx| this.mix.update(cx, |m, cx| m.toggle_bypass(cx))))
            .on_action(cx.listener(|this, _: &commands::ReopenPluginsOff, _, cx| {
                this.timeline.update(cx, |t, cx| t.set_safe(true, cx));
                this.say(cx, "Plug-ins are off for this session. Load them again in the Audio menu.");
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &commands::Undo, _, cx| this.timeline.update(cx, |t, cx| t.undo(false, cx))))
            .on_action(cx.listener(|this, _: &commands::Redo, _, cx| this.timeline.update(cx, |t, cx| t.undo(true, cx))))
            // An empty text box hands Cmd+A to the editor (#935).
            .on_action(cx.listener(|this, _: &crate::kit::field::SelectAll, window, cx| this.select_all_in_editor(window, cx)))
            .on_action(cx.listener(|this, _: &crate::commands::SelectAll, window, cx| this.select_all_in_editor(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowAudio, window, cx| this.toggle_audio(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowMidi, window, cx| this.toggle_midi(window, cx)))
            .on_action(cx.listener(|this, _: &commands::MidiMapMode, window, cx| this.toggle_map_mode(window, cx)))
            .on_action(cx.listener(|this, _: &commands::Export, window, cx| this.open_export(window, cx)))
            .on_action(cx.listener(|this, _: &commands::Share, window, cx| this.open_share(window, cx)))
            .on_action(cx.listener(|this, _: &commands::StopSharing, window, cx| this.open_stop_sharing(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SendForReview, window, cx| this.open_review(window, cx)))
            // The Comments panel's buttons and C (Pick a Spot): the timeline owns the pins and the place.
            .on_action(cx.listener(|this, _: &commands::AddComment, _, cx| this.timeline.update(cx, |t, cx| t.new_comment(editor_core::chat::Where::PickSpot, cx))))
            // Ask Agent: the Chat narrowed to the selected track (its box asks about it), else the whole Chat's box.
            .on_action(cx.listener(|this, _: &commands::AskAgent, _, cx| {
                let track = this.doc.as_ref().and_then(|d| d.read(cx).selected_tracks().into_iter().next());
                match track { Some(id) => this.timeline.update(cx, |t, cx| t.chat_for(&id, cx)), None => this.show_side("chat", cx) }
            }))
            .on_action(cx.listener(|this, _: &commands::NextComment, _, cx| this.timeline.update(cx, |t, cx| t.step_comment(true, cx))))
            .on_action(cx.listener(|this, _: &commands::PreviousComment, _, cx| this.timeline.update(cx, |t, cx| t.step_comment(false, cx))))
            .on_action(cx.listener(|this, _: &commands::ExportCommentsCsv, _, cx| this.timeline.update(cx, |t, cx| t.export_comments(false, cx))))
            .on_action(cx.listener(|this, _: &commands::ExportCommentsMidi, _, cx| this.timeline.update(cx, |t, cx| t.export_comments(true, cx))))
            .on_action(cx.listener(|this, _: &commands::SetStartTimecode, window, cx| this.open_settings(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ImportAudio, window, cx| this.open_import_audio(window, cx)))
            .on_action(cx.listener(|this, _: &commands::AddVideo, window, cx| this.open_import_video(window, cx)))
            .on_action(cx.listener(|this, _: &commands::NewCut, window, cx| this.open_import_video(window, cx)))
            .on_action(cx.listener(|this, _: &commands::CompareCuts, _, cx| this.timeline.update(cx, |t, cx| t.compare_cuts(None, cx))))
            .on_action(cx.listener(|this, _: &commands::PlayableCopy, window, cx| this.open_playable_copy(window, cx)))
            .on_action(cx.listener(|this, _: &commands::VideoFromLink, window, cx| this.ask_video_link(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SharePicture, window, cx| this.ask_share_picture(window, cx)))
            .on_action(cx.listener(|this, _: &commands::StopSharingPicture, window, cx| this.ask_stop_sharing_picture(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SpotVideo, window, cx| this.ask_spot_video(window, cx)))
            .on_action(cx.listener(|this, _: &commands::PictureOffset, window, cx| this.ask_picture_offset(window, cx)))
            .on_action(cx.listener(|this, _: &commands::PictureTimecode, window, cx| this.ask_picture_timecode(window, cx)))
            .on_action(cx.listener(|this, _: &commands::AddPops, window, cx| this.ask_pops(window, cx)))
            .on_action(cx.listener(|this, _: &commands::DeletePicture, window, cx| this.ask_delete_picture(window, cx)))
            .on_action(cx.listener(|this, _: &commands::LockPicture, _, cx| this.timeline.update(cx, |t, cx| t.toggle_picture_lock(cx))))
            .on_action(cx.listener(|this, _: &commands::CheckPops, _, cx| this.timeline.update(cx, |t, cx| t.check_pops_now(cx))))
            .on_action(cx.listener(|this, _: &commands::CutSections, _, cx| this.timeline.update(cx, |t, cx| t.sections_from_cuts(cx))))
            .on_action(cx.listener(|this, _: &commands::GuideAudio, _, cx| this.timeline.update(cx, |t, cx| t.add_guide(cx))))
            .on_action(cx.listener(|this, _: &commands::ShowPictureWindow, _, cx| this.timeline.update(cx, |t, cx| t.show_picture_window(cx))))
            .on_action(cx.listener(|this, _: &commands::PictureFullScreen, _, cx| this.timeline.update(cx, |t, cx| t.picture_full_screen(cx))))
            .on_action(cx.listener(|this, _: &commands::PictureOnTop, _, cx| this.timeline.update(cx, |t, cx| t.keep_picture_on_top(cx))))
            .on_action(cx.listener(|this, _: &commands::PictureOverlay, _, cx| this.timeline.update(cx, |t, cx| t.change_person(|p| p.overlay.on = !p.overlay.on, cx))))
            .on_action(cx.listener(|this, _: &commands::PictureQuarter, _, cx| this.timeline.update(cx, |t, cx| t.picture_size(0.25, cx))))
            .on_action(cx.listener(|this, _: &commands::PictureHalf, _, cx| this.timeline.update(cx, |t, cx| t.picture_size(0.5, cx))))
            .on_action(cx.listener(|this, _: &commands::PictureActual, _, cx| this.timeline.update(cx, |t, cx| t.picture_size(1.0, cx))))
            .on_action(cx.listener(|this, _: &commands::PictureDouble, _, cx| this.timeline.update(cx, |t, cx| t.picture_size(2.0, cx))))
            .on_action(cx.listener(|this, _: &commands::ImportTracks, window, cx| this.open_import_tracks(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SaveAsNewProject, window, cx| this.open_save_as_new(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SaveACopy, window, cx| this.save_a_copy(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SaveAs, window, cx| this.save_as(window, cx)))
            .on_action(cx.listener(|this, _: &commands::CollectAllAndSave, window, cx| this.collect_all_and_save(window, cx)))
            .on_action(cx.listener(|this, _: &commands::FindMissingAudio, window, cx| this.find_missing_audio(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SaveAsTemplate, window, cx| this.save_as_template(window, cx)))
            .on_action(cx.listener(|this, _: &commands::CleanUpProject, window, cx| this.clean_up_project(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowInFinder, _, cx| this.show_in_finder(cx)))
            .on_action(cx.listener(|this, _: &commands::LockToThisMac, _, cx| this.lock_to_this_mac(true, cx)))
            .on_action(cx.listener(|this, _: &commands::UnlockFromThisMac, _, cx| this.lock_to_this_mac(false, cx)))
            .on_action(cx.listener(|this, _: &commands::CopyLinkForAgent, _, cx| this.copy_link_for_agent(cx)))
            .on_action(cx.listener(|this, _: &commands::AppSettings, window, cx| this.open_app_settings(window, cx)))
            .on_action(cx.listener(|this, _: &commands::SendFeedback, window, cx| this.open_feedback(window, cx)))
            .on_action(cx.listener(|this, _: &commands::KeyboardShortcuts, window, cx| this.open_shortcuts(window, cx)))
            // The info bar's Chat button and View › Show Comments toggle it: a second press closes the Chat it opened.
            .on_action(cx.listener(|this, _: &commands::ShowComments, _, cx| if this.chat_showing(cx) { this.set_side(None, cx) } else { this.show_side("chat", cx) }))
            .on_action(cx.listener(|this, _: &commands::ShowNotes, _, cx| this.show_side("notes", cx)))
            .on_action(cx.listener(|this, _: &commands::ShowVersionHistory, _, cx| this.show_side("versions", cx)))
            .on_action(cx.listener(|this, _: &commands::ShowUndoHistory, _, cx| this.show_side("undo", cx)))
            // File › Save Version…: History opens on Versions with its name field.
            .on_action(cx.listener(|this, _: &commands::SaveVersion, window, cx| {
                this.set_side(Some("versions"), cx);
                if let Some((_, _, side)) = this.panels.clone() { side.update(cx, |s, cx| s.save_version(window, cx)); }
            }))
            .on_action(cx.listener(|this, _: &commands::MeasureLoudness, window, cx| this.measure_loudness(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ShowDetailView, _, cx| this.toggle_detail(cx)))
            .on_action(cx.listener(|this, _: &commands::ShowBrowser, _, cx| { let on = !this.browser_open; this.set_browser(on, cx); }))
            .on_action(cx.listener(|this, _: &commands::SearchBrowser, _, cx| {
                this.set_browser(true, cx);
                if let Some(b) = this.browser() { b.update(cx, |b, cx| b.focus_search_box(cx)); }
            }))
            // The Detail View's held edge, until the layer over the window is drawn.
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| this.detail_moved(ev, window, cx)))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| this.detail_follow(ev.position.y, true, window, cx)))
            .on_action(cx.listener(|this, _: &commands::ClipOrTrackView, _, cx| { if let Some(d) = &this.detail { d.update(cx, |d, cx| d.toggle_view(cx)); } cx.notify() }))
            .on_action(cx.listener(|this, _: &commands::ZoomToSelection, _, cx| this.zoom_to_clips(cx)))
            .relative()
            .flex()
            .flex_col()
            .bg(theme::c(theme::PAGE))
            // The toolbar spans the window, as the old app's; under it the browser, the timeline and the side panel.
            .child(self.toolbar.clone())
            // The Detail View spans the window under the browser and the tracks (Leo 2026-12-04, "full width").
            .child(div().flex_1().min_h_0().flex().flex_col().child(div().flex_1().min_h_0().flex()
            // MIDI Map Mode shows the Mapping Browser in the browser's place (Live's), open or not.
            .when(self.browser_open || map_on, |d| d.child(
                div().w(px(self.browser_w)).flex_none().h_full().relative()
                    .child(super::trace_hooks::region("#browser", 0.0, 0.0))
                    .child(if map_on { self.timeline.update(cx, |t, cx| t.mapping_browser(cx)) } else { browser.cached(kept()).into_any_element() })
                    // A debossed line inside its right edge parts it from the Arrangement or Session View (Leo 2026-12-04,
                    // board pin 133 "maybe debossed line between browser and arrangement/session", strip-pack "do groove").
                    .child(crate::kit::line::groove(crate::kit::line::Side::Right)),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(self.doc.as_ref().and_then(|d| crate::panels::versions::banner(d, cx)))
                    .children(self.doc.as_ref().and_then(|d| {
                        let tl = self.timeline.clone();
                        crate::online::originals_bar(d, Rc::new(move |cx| tl.read(cx).live()), cx)
                    }))
                    .children(update_bar(cx))
                    .children(self.recover_bar(cx))
                    .children(self.safe_bar(cx))
                    .children(self.missing_bar(cx))
                    .child(self.preview_guard(div().flex_1().min_h_0().relative()
                        // At least the ruler and one track, and room for a clip beside the headers.
                        .child(super::trace_hooks::region(if self.in_session { "#session" } else { "#timeline" }, theme::W_HEADER + 120.0, theme::H_RULER + 40.0))
                        .children(warm.map(|v| div().absolute().inset_0().opacity(0.0).child(v))) // ds-ok: warmed up out of sight
                        .child(main)
                        // The Chat and History float over the timeline's right edge (Leo 2026-12-02, "Float over the
                        // timeline"): the tracks keep their width, so opening the Chat never looks like a zoom.
                        // It takes the mouse (occlude): a scroll, click or hover over it never reaches the tracks under it.
                        .when(self.side_open.is_some(), |d| d.child(div().absolute().top_0().right_0().bottom_0().w(px(side_w)).occlude().bg(theme::c(theme::PAGE))
                            .border_l_1().border_color(crate::kit::line::edge_color()).shadow(theme::shadow_pop())
                            .child(super::trace_hooks::region("#side", 0.0, 0.0)).child(crate::targets::cover()).child(side.clone().cached(kept())).child(crate::targets::cover_end())
                            // Its edge lit while held, as a drop mark: 1 pt of the accent on the edge, over the panel's own view.
                            .when(side_held, |d| d.child(div().absolute().top_0().bottom_0().left_0().w(px(theme::LINE_W)).bg(theme::c(theme::ACCENT)))))), cx))
            )
            // The browser's edge over both sides of the line between it and the tracks.
            .relative().children(browser_edge).children(header_edge).children(side_edge)
            )
            .when(!detail_hidden, |d| d.child(
                div().flex_none().h(px(detail_h)).relative().flex().flex_col().bg(theme::c(theme::PAGE)).shadow(theme::shadow_up())
                    .child(super::trace_hooks::region("#detail", 0.0, 0.0))
                    // The timeline's tracks are clipped only as they paint, so their targets run on under Detail View
                    // (monkey 2026-12-04: the Main track's volume read as overlapping Warp): it covers them.
                    .child(crate::targets::cover_all())
                    .children(self.detail.clone())
                    .child(div().flex_1().min_h_0().flex().child(div().flex_1().min_w_0().h_full().child(match (roll, clip_view) {
                        // The picture track picked (D2): its Track View (B), the picture docked in its first card.
                        (None, None) if !show_clip && picture_view.is_some() => picture_view.unwrap(),
                        _ if points_open && show_clip => div().size_full().children(self.point_view.clone()).into_any_element(),
                        (Some(r), _) => r.into_any_element(),
                        (None, Some(v)) => v.into_any_element(),
                        (None, None) if show_clip => div().size_full().bg(theme::c(theme::PAGE)).flex().items_center().justify_center()
                            .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Select a clip to see its details.").into_any_element(),
                        (None, None) => devices.cached(kept()).into_any_element(),
                    }))
                    // Dock in Detail View (Picture.tsx PictureDock): the picture right of the clip or track, at its shape.
                    .children(docked_pic.filter(|_| !picture_shown).map(|(pv, a)| div().flex_none().h_full().aspect_ratio(a).max_w(gpui::relative(0.45)).border_l_1()
                        .border_color(crate::kit::line::edge_color()).bg(theme::c(theme::EDGE)).child(pv))))
                    .child(edge)
                    .child(crate::targets::cover_end()),
            )),
            )
            .child(self.info.clone())
            .children(floating)
            .children(drag_layer)
            .children(split_layer)
            .child(split_follow)
            .children(self.sheet.clone().map(|v| self.sheet_layer(v, window, cx)))
            .children(loading)
            // The toolbar and the info bar, named where they are (a tab row may sit above the window's top).
            .child(div().absolute().top_0().left_0().w_full().h(px(super::TOOLBAR_H)).child(super::trace_hooks::region("#toolbar", 0.0, 0.0)))
            .child(div().absolute().bottom_0().left_0().w_full().h(theme::sp(6.)).child(super::trace_hooks::region("#info", 0.0, 0.0)))
            .child(super::trace_hooks::senses())
    }
}

impl Shell {
    /// After a launch that didn't quit cleanly: the project's recovery copy holds edits from after its last save
    /// (editor_core::crash). Recover brings them in as Bring In does (a version of the project first, then a merge,
    /// plug-in settings included); Open Last Saved keeps the copy in Backups and goes on with the file as saved.
    fn recover_bar(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use crate::kit::{Push, Tone};
        let doc = self.doc.clone()?;
        let file = doc.read(cx).edit.path.clone();
        let copy = editor_core::crash::offer(&file)?;
        let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        let (f1, f2, me) = (file.clone(), file, cx.entity().downgrade());
        Some(div().id("recover-bar").role(gpui::Role::Status).flex().flex_none().items_center().gap(theme::sp(2.)).min_h(px(theme::H_BAR)).px(theme::sp(3.)).py(theme::sp(1.))
            .bg(theme::c(theme::FILL_2)).border_b_1().border_color(crate::kit::line::edge_color())
            .text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG))
            .child(div().flex_1().min_w_0().child(editor_core::crash::RECOVER_TEXT))
            .child(Push::new("recover-no", "Open Last Saved").small().on_click(move |_, _, cx| { editor_core::crash::answered(&f1, false, now()); cx.refresh_windows(); }))
            .child(Push::new("recover-yes", "Recover").small().tone(Tone::Main).on_click(move |_, _, cx| {
                // The copy can be gone by now (deleted or moved in the Finder): say so plainly, nothing changes.
                if !copy.exists() {
                    editor_core::crash::failed(&f2);
                    let _ = me.update(cx, |s, cx| s.say(cx, editor_core::crash::RECOVER_GONE.to_string()));
                    cx.refresh_windows();
                    return;
                }
                let r = doc.update(cx, |d, cx| {
                    let r = editor_core::bringin::bring_in(&mut d.edit, &copy);
                    // The window's hidden copy holds them before the crash copy goes (a crash now loses nothing).
                    let kept = r.is_ok() && d.edit.keep_unsaved().is_ok();
                    if r.is_ok() { d.last_step = Some("Recover".into()); d.changed(cx); }
                    r.map(|_| kept)
                });
                let line = match r {
                    Ok(kept) => {
                        if kept { editor_core::crash::answered(&f2, true, now()); } else { editor_core::crash::failed(&f2); }
                        "Recovered the edits from after the last save. The project as it was is a version.".to_string()
                    }
                    Err(e) => { eprintln!("recover {copy:?}: {e}"); editor_core::crash::failed(&f2); editor_core::crash::RECOVER_FAILED.to_string() }
                };
                let _ = me.update(cx, |s, cx| s.say(cx, line));
                cx.refresh_windows();
            }))
            .into_any_element())
    }

    /// Safe mode's question (web ui/SafeBar.tsx): the project opened with its plug-ins off after two crashes in a row.
    fn safe_bar(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use crate::kit::{Push, Tone};
        let live = self.timeline.read(cx).live()?;
        let ask = live.safe_ask.lock().unwrap().clone();
        // Brought back one at a time (Load Next): the bar stays until they're all back or it's kept off.
        if ask.is_none() && !live.safe_stepping() { return None; }
        let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
        let name_of = |id: &str| song.as_ref().and_then(|s| project::edit::find_track(s, id).map(|t| t.name.clone()));
        let next = song.as_ref().and_then(|s| live.safe_next(s));
        let words = match &ask {
            Some(a) => editor_core::safe::bar_text(a, a.track.as_deref().and_then(name_of).as_deref()),
            None => editor_core::safe::step_text(next.as_ref().map(|n| n.2).unwrap_or(0)),
        };
        let (l1, tl, tl2) = (live.clone(), self.timeline.clone(), self.timeline.clone());
        Some(div().id("safe-bar").flex().flex_none().items_center().gap(theme::sp(2.)).min_h(px(theme::H_BAR)).px(theme::sp(3.)).py(theme::sp(1.))
            .bg(theme::c(theme::FILL_2)).border_b_1().border_color(crate::kit::line::edge_color())
            .text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG))
            .child(div().flex_1().min_w_0().child(words))
            .child(Push::new("safe-keep", "Keep Off").small().on_click(move |_, _, cx| { l1.keep_safe(); cx.refresh_windows(); }))
            .when_some(next.map(|n| n.1), |d, name| d.child(Push::new("safe-next", format!("Load Next: {name}")).small().on_click(move |_, _, cx| {
                tl2.update(cx, |t, cx| t.safe_load(None, cx));
                cx.refresh_windows();
            })))
            .child(Push::new("safe-load", "Load Plug-ins").small().tone(Tone::Main).on_click(move |_, _, cx| {
                tl.update(cx, |t, cx| t.set_safe(false, cx));
                cx.refresh_windows();
            }))
            .into_any_element())
    }
}

/// A downloaded update waiting for Restart (native.rs sets it from Sparkle): the update bar shows while it's set.
pub(crate) struct UpdateReady;
impl gpui::Global for UpdateReady {}

/// The update bar (old ui/UpdateBar.tsx, Leo 2026-10-27 "just new version is ready and reload"): one line and
/// Restart once Sparkle has downloaded a new Togeda; nothing installs or restarts until Restart.
fn update_bar(cx: &App) -> Option<gpui::AnyElement> {
    cx.try_global::<UpdateReady>()?;
    Some(div().id("update-bar").role(gpui::Role::Status).flex().flex_none().items_center().gap(theme::sp(2.5)).min_h(px(theme::H_BAR)).px(theme::sp(3.)).py(theme::sp(1.))
        .bg(theme::c(theme::FILL_2)).border_b_1().border_color(crate::kit::line::edge_color())
        .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG))
        .child(div().flex_1().min_w_0().child("New version is ready"))
        .child(crate::kit::Push::new("update-restart", "Restart").small().tone(crate::kit::Tone::Main)
            .on_click(|_, _, _cx| {
                #[cfg(feature = "native")]
                super::native::restart_for_update(_cx);
            }))
        .into_any_element())
}


impl Shell {
    /// A value being typed in place (values type on double-click only, `kit::types_on`): the toolbar display's name
    /// ("bpm"), "box" for a track header's volume or pan, the info bar's "start", "end" or "length", else "no". The
    /// glance's `typing`, and what the click tests read.
    pub(super) fn typing_glance(&self, cx: &App) -> String {
        let tl = self.timeline.read(cx);
        match (&tl.tb.edit, &tl.box_typing, self.info.read(cx).typing()) {
            (Some((f, _)), _, _) => format!("{f:?}").to_lowercase(),
            (None, Some(_), _) => "box".into(),
            (None, None, Some(w)) => w.into(),
            _ => "no".into(),
        }
    }
}

#[cfg(feature = "shots")]
impl Shell {
    /// What the window shows now, as words a test or an agent can check without pixels (shots.rs `state`,
    /// `expect:`): the view, what is open over it, the selection, the playhead and the info bar's words. Each key is
    /// one thing a person would read off the screen; a new thing a step can change goes here.
    /// What the detail area under the tracks shows, as `render` picks it.
    fn detail_glance(&self, cx: &App) -> &'static str {
        let Some(bar) = &self.detail else { return "" };
        if bar.read(cx).hidden() { return "hidden"; }
        if bar.read(cx).view() != editor_core::detail::View::Clip { return "track"; }
        if self.point_view.as_ref().is_some_and(|p| p.read(cx).active(cx)) { return "points"; }
        let Some(d) = &self.doc else { return "no clip" };
        let (song, ids) = (&d.read(cx).song, d.read(cx).selected_clips.ids());
        if roll::first_midi_clip(song, ids).is_some() { "piano roll" }
        else if crate::panels::clip::first_audio_clip(song, ids).is_some() { "clip" }
        else { "no clip" } // "Select a clip to see its details."
    }

    pub(super) fn glance(&self, cx: &App) -> Vec<(&'static str, String)> {
        let tl = self.timeline.read(cx);
        let yes = |b: bool| if b { "yes" } else { "no" }.to_string();
        let mut g = vec![
            ("view", if self.in_session { "session" } else { "arrangement" }.to_string()),
            ("sheet", self.sheet.as_ref().map_or("", super::trace_hooks::sheet_name).to_string()),
            ("menu", yes(tl.ctx_menu.is_some())),
            ("audio_menu", self.audio.as_ref().map_or("no".to_string(), |m| m.read(cx).tab().name().to_lowercase())),
            ("midi_menu", yes(tl.midi_menu_open())),
            ("map_mode", yes(tl.midi_map_on())),
            ("map_picked", tl.midi_map_picked().unwrap_or("").to_string()),
            ("mappings", tl.midi_map_count().to_string()),
            ("plugin_picker", yes(self.panels.as_ref().is_some_and(|p| p.1.read(cx).picking()))), // a "+" or Swap… waits in the browser
            ("detail", self.detail_glance(cx).to_string()),
            ("detail_h", format!("{:.0}", self.detail_drawn)),
            ("side", tl.side_open.unwrap_or("").to_string()),
            ("launcher", yes(tl.launcher_on)),
            ("browser", yes(tl.browser_open)),
            // Where a waiting "+" or Swap… puts the plug-in picked in the browser (its strip's words).
            ("placing", self.panels.as_ref().and_then(|p| p.0.read(cx).placing().map(str::to_string)).unwrap_or_default()),
            ("browser_w", format!("{:.0}", self.browser_w)),
            ("header_w", format!("{:.0}", crate::header::w())),
            ("side_w", format!("{:.0}", super::splitter::clamp_side(self.side_w, self.window_w))),
            ("picture_window", yes(tl.picture_window_shown(cx))),
            ("playing", yes(tl.want_playing)),
            ("playhead", format!("{:.2}", tl.view.playhead)),
            // A scrub click while playing waits for Launch Quantize's step: "20.00 at 8.00" (beats), else "none".
            ("scrub", tl.scrub_at.map_or("none".into(), |(at, to, _)| format!("{to:.2} at {at:.2}"))),
            // Dropouts heard while playing (the Audio menu's list), in beats: "24.20".
            ("dropouts", match tl.live() { Some(l) => l.audio.lock().unwrap().drop_log.iter().map(|d| format!("{:.2}", l.beat_of_frame(d.frame))).collect::<Vec<_>>().join(", "), None => tl.shot_drops.iter().map(|b| format!("{b:.2}")).collect::<Vec<_>>().join(", ") }),
            ("insert_pulses", if tl.insert_pulses(cx) { "yes" } else { "no" }.to_string()),
            ("snap_line", tl.snap_line_beat(cx).map_or("none".into(), |b| format!("{b:.2}"))), // motion rec 30, beats
            ("plays_from", format!("{:.2}", tl.play_from.unwrap_or(tl.stopped_at))), // where Play starts while stopped
            ("zoom", format!("{:.1}", tl.view.ppb)),
            // The grid by its id and Snap ("auto on", "8t off"), the Nudge amount, and the loop ("on 16.00-32.00",
            // beats; "" with none): what a guide script checks after Option+1..5, the arrows, Cmd+↑ (option 3).
            ("grid", format!("{} {}", tl.tb.grid.id(), if tl.tb.grid.on { "on" } else { "off" })),
            ("nudge", tl.tb.nudge.id()),
            ("loop", if tl.looped.has() { format!("{} {:.2}-{:.2}", if tl.looped.on { "on" } else { "off" }, tl.looped.s, tl.looped.e) } else { String::new() }),
            ("loop_end", if tl.looped.has() { format!("{:.2}", tl.looped.e) } else { String::new() }), // beats, for `expect:loop_end>…`
            // The timeline's scroll: beats from the left edge and pixels from the top.
            ("scroll_x", format!("{:.2}", tl.view.x_beats)),
            ("scroll_y", format!("{:.0}", tl.view.y_px)),
            // Follow Playback: off (the default), on, or paused by a scroll or zoom while playing.
            ("follow", (if !tl.tb.follow { "off" } else if tl.tb.follow_paused { "paused" } else { "on" }).to_string()),
            // Redraw work that should happen once, not on every redraw (ui-speed.test).
            ("fx_plans", tl.fx_copies.borrow().1.to_string()),
            ("overview_pictures", tl.ov_pic.borrow().made.to_string()),
            ("wave_builds", super::draw_keep::made().to_string()),
            ("wave_reads", super::draw_keep::reads().to_string()),
            ("session_built", yes(self.session.is_some())),
            // The filmstrip: shown tiles still waiting for their own picture, and pictures made in all.
            ("film_missing", tl.film_glance().0.to_string()),
            ("film_made", tl.film_glance().1.to_string()),
            // Over a splitter's edge, or holding one, the pointer is the edge's (its own hitbox over the timeline's).
            ("cursor", if self.split_grab.is_some() || self.split_hover.is_some() { "ResizeLeftRight".to_string() } else { format!("{:?}", tl.cursor) }),
            ("info", cx.try_global::<crate::info::Info>().map_or(String::new(), |i| i.text().to_string())),
            // The status line a step left (shown as the message at the bottom), so a menu item that only explains is seen.
            ("status", tl.shared.status.lock().unwrap().clone()),
            // Explicit save: "edited" while the project has edits since its last Save (the info bar's Edited), else "saved".
            ("saved", tl.doc.as_ref().map_or("", |d| if d.read(cx).unsaved() { "edited" } else { "saved" }).to_string()),
            // An arrow held on a knob or fader keeps one Undo step open until its key comes up: "yes" past a step means
            // every later edit joins it and Undo can't reach them (the monkey checks it after each action).
            // A name or note field open in place (a track's name, a section's name or Togeda Note): a press elsewhere keeps
            // its typing as an Undo step of its own.
            ("naming", yes(tl.naming.is_some() || tl.head_naming.is_some())),
            ("undo_steps", tl.doc.as_ref().map_or(0, |d| d.read(cx).edit.ed.undo.steps().0.len()).to_string()),
            ("undo_held", tl.doc.as_ref().map_or("no", |d| if d.read(cx).edit.ed.undo.holding() { "yes" } else { "no" }).to_string()),
            // A floating tool open over the timeline: Render with Plug-in, Quantize Audio, Strip Silence.
            ("panel", if tl.process_shown() { "render with plug-in" } else if tl.quant.is_some() { "quantize audio" } else if tl.strip.is_some() { "strip silence" } else if tl.ask.is_some() { "ask" } else if tl.fades.is_some() { "fades" } else if tl.to_midi.is_some() { "convert to midi" } else { "" }.to_string()),
            ("typing", self.typing_glance(cx)),
            // Title-bar double-clicks that zoomed the window (a double-click on a toolbar value must only type it).
            ("window_zooms", title_double_clicks().to_string()),
            // The toolbar's values ("1.1.1 120.00 4/4 | 1.1.1 4.0.0") and the one picked for the arrows ("Bpm Whole").
            ("toolbar", tl.toolbar_glance(cx).0),
            ("value_picked", tl.toolbar_glance(cx).1),
            ("pointer_hidden", yes(crate::kit::value::pointer_hidden())),
        ];
        if let Some(doc) = &self.doc {
            let d = doc.read(cx);
            let s = &d.song;
            let track = |id: &str| project::edit::find_track(s, id).map_or(id.to_string(), |t| t.name.clone());
            let names: std::collections::HashMap<&str, &str> = s.clips.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
            let clip = |id: &str| names.get(id).map_or(id.to_string(), |n| n.to_string());
            g.push(("tracks", s.tracks.len().to_string()));
            g.push(("clips", s.clips.len().to_string()));
            // Clips with a color of their own (Clip Color), not the track's (#920).
            g.push(("colored_clips", s.clips.iter().filter(|c| c.color.is_some()).count().to_string()));
            g.push(("selected_track", d.selected_track.as_deref().map_or(String::new(), track)));
            g.push(("armed_track", tl.mix.read(cx).armed.as_deref().map_or(String::new(), track)));
            // The picture track picked (its header clicked, D2), the Detail View showing its Track View, the burn-in's words.
            g.push(("picture_picked", yes(d.picture_picked)));
            g.push(("detail_picture", yes(self.picture_shown)));
            g.push(("picture_frame", tl.picture.as_ref().map_or(String::new(), |p| p.read(cx).frame_words())));
            g.push(("burn_in", tl.picture.as_ref().map_or(String::new(), |p| p.read(cx).burn_in_now())));
            g.push(("selected_tracks", d.selected_tracks().iter().map(|i| track(i)).collect::<Vec<_>>().join(", ")));
            // Tracks lit on the timeline: the picked ones and those holding a selected clip (the clip keeps its colors).
            g.push(("lit_tracks", tl.lit_tracks(cx).iter().map(|i| track(i)).collect::<Vec<_>>().join(", ")));
            // Where the next Shift-click on a header spans from (a plain click on a picked track moves only this).
            g.push(("track_anchor", tl.track_anchor.as_deref().map_or(String::new(), track)));
            // The clip the Detail View shows (#837, drawn in Live's selection shade), the notes selected in its roll by
            // pitch, and how many of its notes the timeline marks as selected (#838).
            let open = tl.data.open.lock().unwrap().clone();
            g.push(("open_clip", open.as_deref().map_or(String::new(), clip)));
            let roll_sel: Vec<i64> = self.roll.as_ref().map_or(vec![], |r| { let r = r.read(cx); let ids = r.selected(); open.as_deref().and_then(|o| crate::roll::clip_data(s, o)).map_or(vec![], |c| { let mut v: Vec<i64> = c.notes.iter().filter(|n| ids.contains(&n.id)).map(|n| n.p).collect(); v.sort(); v }) });
            g.push(("roll_selected", roll_sel.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ")));
            let keys = tl.data.open_notes.lock().unwrap().clone();
            let lit = open.as_deref().and_then(|o| tl.data.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == o)).map_or(0, |c| c.note_keys.iter().filter(|k| keys.contains(k)).count());
            g.push(("open_notes_lit", lit.to_string()));
            g.push(("selected_clips", d.selected_clips.len().to_string()));
            g.push(("selected_clip_names", d.selected_clips.ids().iter().map(|i| clip(i)).collect::<Vec<_>>().join(", ")));
            g.push(("range", d.range.as_ref().map_or(String::new(), |r| format!("{:.2}-{:.2} on {}", r.s / project::PPQ, r.e / project::PPQ, r.tracks.len()))));
            g.push(("insert", d.insert.as_ref().map_or(String::new(), |i| format!("{:.2} on {}", i.tick / project::PPQ, track(&i.track)))));
            g.push(("last_step", d.last_step.clone().unwrap_or_default()));
            // The comment being written from a menu: its place, and "(ask)" when it goes to the agent; the Chat box's words.
            g.push(("draft", d.draft.as_ref().map_or(String::new(), |x| format!("{}{}", x.place, if x.ask { " (ask)" } else { "" }))));
            g.push(("chat_box", self.panels.as_ref().map_or(String::new(), |p| p.2.read(cx).box_text(cx))));
            // Find in the Chat (#912): "2/3" (the current match of all), "0/0", "" while closed.
            g.push(("chat_find", self.panels.as_ref().map_or(String::new(), |p| p.2.read(cx).find_glance())));
            // The song as words, for scripts that check what an edit did (web scenarios moved over, T2).
            let names = |f: &dyn Fn(&project::types::Track) -> bool| s.tracks.iter().filter(|t| f(t)).map(|t| t.name.clone()).collect::<Vec<_>>().join(", ");
            let by_id: std::collections::HashMap<&str, &std::sync::Arc<project::types::Clip>> = s.clips.iter().map(|c| (c.id.as_str(), c)).collect();
            let sel: Vec<_> = d.selected_clips.ids().iter().filter_map(|i| by_id.get(i.as_str()).copied()).collect();
            g.push(("track_names", names(&|_| true)));
            // Every track's volume and pan, for scripts that check nothing changed them (the wheel only scrolls).
            g.push(("mix_values", s.tracks.iter().map(|t| format!("{:.1}/{:.2}", t.volume_db, t.pan)).collect::<Vec<_>>().join(" ")));
            g.push(("muted_tracks", names(&|t| t.mute)));
            // Soloed for me (the Mix) and Solo Safe (the song), by name.
            let solo = self.mix.read(cx).solo.clone();
            g.push(("soloed_tracks", names(&|t| solo.contains(&t.id))));
            g.push(("solo_safe_tracks", names(&|t| t.safe)));
            g.push(("hidden_tracks", names(&|t| d.hidden.contains(&t.id)))); // for this person (the Tracks list)
            g.push(("group_tracks", names(&|t| t.group)));
            // Each header's chips after its name as drawn ("Bass: Inactive, Time"), tracks without any left out.
            g.push(("header_tags", s.tracks.iter().filter_map(|t| {
                let tags = tl.head_of(&t.id, cx).tags();
                (!tags.is_empty()).then(|| format!("{}: {}", t.name, tags.into_iter().map(|(_, w)| w).collect::<Vec<_>>().join(", ")))
            }).collect::<Vec<_>>().join("; ")));
            // Each group and the tracks right inside it ("Group 1: Bass, Keys"; groups ";"-separated).
            g.push(("groups", s.tracks.iter().filter(|t| t.group).map(|gr| format!("{}: {}", gr.name, s.tracks.iter().filter(|t| t.parent.as_deref() == Some(gr.id.as_str())).map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ")));
            g.push(("vca_tracks", names(&|t| t.vca)));
            g.push(("mix_groups", s.mix_groups.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(", ")));
            // Each track's own clips (not takes) by name and beats, sorted ("Bass 16.00-32.00"): where a cut or trim landed.
            g.push(("track_clips", { let mut v: Vec<(String, f64, f64)> = s.clips.iter().filter(|c| c.lane.is_none()).map(|c| (track(&c.span.t), c.span.s, c.end_tick)).collect(); v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))); v.iter().map(|(t, a, b)| format!("{t} {:.2}-{:.2}", a / project::PPQ, b / project::PPQ)).collect::<Vec<_>>().join(", ") }));
            g.push(("sections", s.sections.iter().map(|x| format!("{}@{:.2}", x.name, x.start / project::PPQ)).collect::<Vec<_>>().join(", ")));
            g.push(("bpm", format!("{}", s.bpm)));
            g.push(("selected_clip_lengths", d.selected_clips.ids().iter().filter_map(|i| tl.data.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| &c.id == i)).map(|c| format!("{:.2}", c.len_beats)).collect::<Vec<_>>().join(", ")));
            g.push(("sig", s.tempo.as_ref().map_or(String::new(), |m| { let (n, d) = m.sig_at(0.0); format!("{n}/{d}") })));
            g.push(("selected_clip_starts", sel.iter().map(|c| format!("{:.2}", c.span.s / project::PPQ)).collect::<Vec<_>>().join(", ")));
            g.push(("selected_clip_tracks", sel.iter().map(|c| track(&c.span.t)).collect::<Vec<_>>().join(", ")));
            g.push(("selected_clip_gains", sel.iter().map(|c| format!("{}", c.gain_db)).collect::<Vec<_>>().join(", ")));
            g.push(("selected_clip_fades", sel.iter().filter(|c| c.fades.is_some()).count().to_string()));
            // Each selected clip's Fade In and Fade Out in ms, as Clip View shows them ("1318/122").
            g.push(("selected_clip_fade_ms", sel.iter().map(|c| { let t = crate::clipprops::texts(s, c, crate::clipprops::frames_of(s, c)); format!("{}/{}", t.fin, t.fout) }).collect::<Vec<_>>().join(", ")));
            // Every crossfade (#849): the track and edit, where the clip before fades out and the clip after fades in (beats),
            // and their shape ("Bass@32.00 out 31.00-34.00 in 31.00-34.00 eqp").
            g.push(("crossfades", project::edit::crossfades(s).iter().map(|(_, b, x)| {
                let t = by_id.get(b.as_str()).map_or(String::new(), |c| track(&c.span.t));
                let shape = match &x.shape { project::Shape::Eqp => "eqp".to_string(), project::Shape::Lin => "lin".to_string(), project::Shape::Bend(v) => format!("bend {v:.2}") };
                let q = |v: f64| format!("{:.2}", v / project::PPQ);
                format!("{t}@{} out {}-{} in {}-{} {shape}", q(x.edit), q(x.out.0), q(x.out.1), q(x.fin.0), q(x.fin.1))
            }).collect::<Vec<_>>().join(", ")));
            g.push(("selected_clip_muted", sel.iter().filter(|c| c.mute).count().to_string()));
            // The project's comment threads, from the comments doc the Chat lists (Song.comments is only filled when a file is
            // read, so it stayed 0 after a comment was sent).
            g.push(("comments", d.own_threads().len().to_string()));
            // The whole song as one number (its words hashed): `keep:song_sig` and `same:song_sig` check an Undo put
            // everything back, whatever the edit touched (the monkey's invariants, option 5 of the agentic UI testing
            // page). `sane` is "yes" unless the song holds something no edit should leave (`song_problems`).
            g.push(("song_sig", song_sig(s)));
            let bad = song_problems(s);
            g.push(("sane", if bad.is_empty() { "yes".to_string() } else { bad.join("; ") }));
            // The selected track's comp: each range copied to Main and the take it plays ("16.00-32.00 Take 3").
            let comps = d.selected_track.as_deref().and_then(|id| project::edit::find_track(s, id)).map_or(String::new(), |t| {
                let mut v: Vec<_> = t.comps.iter().collect();
                v.sort_by(|a, b| a.s.total_cmp(&b.s));
                v.iter().map(|c| format!("{:.2}-{:.2} {}", c.s / project::PPQ, c.e / project::PPQ, t.lanes.iter().find(|l| l.id == c.lane).map_or("Main", |l| l.name.as_str()))).collect::<Vec<_>>().join(", ")
            });
            g.push(("comps", comps));
            if let Some(p) = &self.panels { g.extend(p.1.read(cx).glance(cx)); }
        }
        g
    }
}

/// The song's words hashed (`serde_json` of `project::types::Song`): two songs with the same content have the same sig.
impl Shell {
    /// The open project's song as JSON lines (what `song_sig` hashes, pretty): `same:song_sig` names the lines that
    /// differ when it fails.
    pub(super) fn song_lines(&self, cx: &App) -> Vec<String> {
        self.doc.as_ref().map_or(vec![], |d| serde_json::to_string_pretty(&song_as_heard(&d.read(cx).song)).unwrap_or_default().lines().map(str::to_string).collect())
    }
}

/// The song for comparing: a comment's time shift of 0 is the same as none (Undo of Insert Silence leaves 0s behind,
/// as project/tests/undo_everything.rs reads them).
fn song_as_heard(s: &project::types::Song) -> serde_json::Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    if let Some(serde_json::Value::Object(m)) = v.get_mut("shifts") { m.retain(|_, x| x.as_f64() != Some(0.0)); }
    v
}

pub(crate) fn song_sig(s: &project::types::Song) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&song_as_heard(s)).unwrap_or_default().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// What no edit should leave in a song: a clip that starts before the project or has no length, numbers that aren't
/// numbers, two tracks with one id. (A deleted track's clips stay, for Bring Back Tracks: CD-24's soft delete.)
pub(crate) fn song_problems(s: &project::types::Song) -> Vec<String> {
    let mut out = vec![];
    let tracks: std::collections::HashSet<&str> = s.tracks.iter().chain(&s.returns).chain(s.main.iter()).map(|t| t.id.as_str()).collect();
    if tracks.len() < s.tracks.len() + s.returns.len() + s.main.iter().count() { out.push("two tracks share an id".to_string()); }
    for c in &s.clips {
        if !(c.span.s.is_finite() && c.span.o.is_finite() && c.span.n.is_finite()) { out.push(format!("clip {} has a number that isn't one", c.name)); }
        else if c.span.s < 0.0 { out.push(format!("clip {} starts before the project", c.name)); }
        else if c.span.n <= 0.0 { out.push(format!("clip {} has no length", c.name)); }
    }
    if !s.bpm.is_finite() || s.bpm <= 0.0 { out.push(format!("tempo {}", s.bpm)); }
    out
}

/// The Detail View's edge's words in the info bar (hovered, and while held).
const DETAIL_EDGE_WORDS: &str = "Detail View's edge: drag up or down to size it · double-click: fill the room and back";
