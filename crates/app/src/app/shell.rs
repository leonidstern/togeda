//! The window: a Mac title bar on our own bar, and the shell (the panels around the timeline).
use super::*;

/// The Mac's window buttons in the toolbar: their left edge, and the toolbar's left padding that keeps them clear
/// (three 14 px buttons 20 px apart, then the toolbar's own gap), as the web window's `html.in-app`.
pub(super) const CHROME_X: f32 = 18.0; // ds-ok: AppKit window buttons
pub(super) const CHROME_W: f32 = 86.0; // ds-ok: AppKit window buttons

/// A Mac title bar's behavior on a bar of ours: its empty space moves the window, and a double-click does what System
/// Settings says (zoom or minimize). A press moves it only once the pointer moves, so buttons on it still click.
pub(super) fn title_bar(d: gpui::Stateful<gpui::Div>, pressed: &Rc<Cell<bool>>) -> gpui::Stateful<gpui::Div> {
    let (down, up, moved) = (pressed.clone(), pressed.clone(), pressed.clone());
    d.on_mouse_down(MouseButton::Left, move |_, _, _| down.set(true))
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
        .on_mouse_move(move |_, window, _| if moved.replace(false) { window.start_window_move() })
        .on_click(|ev, window, _| if ev.click_count() == 2 { window.titlebar_double_click() })
}
/// A panel drawn once and kept: GPUI reuses its last drawing until the panel (or something it read) is notified, so
/// a frame of playback redraws the timeline alone, not the browser list, the Chat and the device chain with it.
/// A kept view takes its size from this style, not from its content: each panel fills the box the shell gives it.
pub(super) fn kept() -> gpui::StyleRefinement {
    gpui::StyleRefinement::default().size_full()
}

/// The window: the timeline alone for a made-up project, else the panels around it.
pub(super) struct Shell {
    /// A press on the sidebar's top strip (title_bar).
    chrome_move: Rc<Cell<bool>>,
    timeline: Entity<Timeline>,
    panels: Option<(Entity<BrowserPanel>, Entity<DevicePanel>, Entity<SidePanel>)>,
    /// The Session View (made the first time Tab shows it) and whether it shows in the timeline's place.
    doc: Option<Entity<Doc>>,
    mix: Entity<Mix>,
    session: Option<Entity<SessionView>>,
    in_session: bool,
    /// The piano roll: it takes the device chain's place while a MIDI clip is selected.
    roll: Option<Entity<RollView>>,
    /// Clip View: it takes the device chain's place while an audio clip is selected.
    clip_view: Option<Entity<crate::panels::clip::ClipPanel>>,
    /// The info bar along the window's bottom edge.
    info: Entity<crate::info::InfoBar>,
    /// The Audio menu while it is open (Audio in the info bar).
    audio: Option<Entity<crate::panels::audio::AudioMenu>>,
}

impl Shell {
    pub(super) fn new(timeline: Entity<Timeline>, doc: Option<Entity<Doc>>, side: Option<Entity<SidePanel>>, mix: Entity<Mix>, cx: &mut Context<Self>) -> Self {
        let panels = doc.clone().zip(side).map(|(doc, side)| {
            let lib = cx.new(|_| Library { projects: Library::scan_projects(&Library::projects_root()), ..Default::default() });
            let browser = cx.new(|cx| BrowserPanel::new(doc.clone(), lib.clone(), cx));
            let tl = timeline.clone();
            let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
            let devices = cx.new(|cx| DevicePanel::new(doc, cx).with_library(lib.clone(), cx).with_live(live, cx));
            // Plug-ins in the browser: a double-click puts one on the selected track, as Add Plug-in does.
            let dv = devices.clone();
            cx.subscribe(&browser, move |_, _, ev: &crate::panels::browser::BrowserEvent, cx| {
                if let crate::panels::browser::BrowserEvent::AddPlugin(id) = ev {
                    let p = lib.read(cx).plugins.iter().find(|p| &p.id == id).cloned();
                    if let Some(p) = p { dv.update(cx, |d, cx| { let _ = d.add(&p, cx); }); }
                }
            }).detach();
            (browser, devices, side)
        });
        let roll = doc.clone().map(|doc| cx.new(|cx| RollView::new(doc, cx).with_saved_prefs()));
        let clip_view = doc.clone().map(|doc| { let mix = mix.clone(); cx.new(|cx| crate::panels::clip::ClipPanel::new(doc, mix, cx)) });
        // Expand changes the shell's split: redraw it only when that flips, not on every roll redraw.
        if let Some(r) = &roll {
            let mut was = r.read(cx).expanded();
            cx.observe(r, move |_, r, cx| { let now = r.read(cx).expanded(); if now != was { was = now; cx.notify(); } }).detach();
        }
        timeline.update(cx, |t, _| t.in_shell = true);
        let info = cx.new(|cx| crate::info::InfoBar::new(doc.clone(), cx));
        if let Some((browser, _, _)) = &panels { Self::feed_plugins(timeline.clone(), browser.read(cx).library(), cx); }
        Shell { chrome_move: Rc::default(), timeline, panels, doc, mix, session: None, in_session: false, roll, clip_view, info, audio: None }
    }
    /// Audio in the info bar: the Audio menu over the bar's right end, or closes it.
    fn toggle_audio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.audio.take().is_some() {
            window.focus(&self.timeline.read(cx).focus.clone(), cx);
            return cx.notify();
        }
        let tl = self.timeline.clone();
        let live: crate::panels::audio::LiveOf = Rc::new(move |cx: &App| tl.read(cx).live());
        let menu = cx.new(|cx| crate::panels::audio::AudioMenu::new(live, cx));
        cx.subscribe_in(&menu, window, |this, _, _: &crate::panels::audio::AudioEvent, window, cx| this.toggle_audio(window, cx)).detach();
        window.focus(&menu.read(cx).focus_handle().clone(), cx);
        self.audio = Some(menu);
        cx.notify();
    }
    /// What floats over the window: the Audio menu above the info bar's right end, with a layer that closes it on a
    /// click anywhere else.
    fn floating(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let menu = self.audio.clone()?;
        Some(div().absolute().inset_0()
            .child(div().id("audio-away").absolute().inset_0()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.toggle_audio(window, cx))))
            .child(div().absolute().right(theme::sp(2.)).bottom(theme::sp(7.)).occlude().child(menu)))
    }
    /// The app's plug-in list into the Library (the browser's Plug-ins, the chain's picker), whenever it sends one.
    fn feed_plugins(timeline: Entity<Timeline>, lib: Entity<Library>, cx: &mut Context<Self>) {
        let (timeline, lib) = (timeline.downgrade(), lib.downgrade());
        cx.spawn(async move |_, cx| {
            let mut seen = 0;
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let Ok(list) = timeline.read_with(cx, |t, _| t.live().map(|l| l.plugins.lock().unwrap().clone())) else { return };
                let Some(list) = list.filter(|l| l.count != seen) else { continue };
                seen = list.count;
                if lib.update(cx, |l, cx| { l.plugins = list.list; l.scanning = list.scanning; l.app = true; cx.notify() }).is_err() { return; }
            }
        }).detach();
    }
    /// Tab: the Session View in the timeline's place, and back.
    fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let mix = self.mix.clone();
        let peaks = self.timeline.read(cx).data.peaks.clone();
        if self.session.is_none() {
            let v = cx.new(|cx| { let mut v = SessionView::new(doc, mix, cx); v.set_peaks(peaks); v });
            let tl = self.timeline.clone();
            cx.subscribe(&v, move |_, _, ev: &crate::session_view::SessionEvent, cx| match ev {
                crate::session_view::SessionEvent::Files { paths, track, scene } =>
                    tl.update(cx, |t, cx| t.drop_files(paths.clone(), track.clone(), scene.clone(), cx)),
            }).detach();
            self.session = Some(v);
        }
        let view = self.session.clone().unwrap();
        self.in_session = !self.in_session;
        crate::info::session(cx, self.in_session);
        let f = if self.in_session { view.read(cx).focus_handle().clone() } else { self.timeline.read(cx).focus.clone() };
        window.focus(&f, cx);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let floating = self.floating(cx);
        let Some((browser, devices, side)) = self.panels.clone() else {
            return div().size_full().relative().flex().flex_col()
                .key_context("Editor")
                .on_action(cx.listener(|this, _: &commands::ShowAudio, window, cx| this.toggle_audio(window, cx)))
                .child(div().flex_1().min_h_0().child(self.timeline.clone())).child(self.info.clone())
                .children(floating);
        };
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
        // The detail area: the piano roll for a selected MIDI clip, else the selected track's device chain.
        let clip = self.doc.as_ref().and_then(|d| roll::first_midi_clip(&d.read(cx).song, d.read(cx).selected_clips.ids()));
        let roll = self.roll.clone().filter(|r| { r.update(cx, |r, cx| r.set_clip(clip.clone(), cx)); clip.is_some() });
        // else Clip View for a selected audio clip.
        let audio = if roll.is_some() { None } else { self.doc.as_ref().and_then(|d| crate::panels::clip::first_audio_clip(&d.read(cx).song, d.read(cx).selected_clips.ids())) };
        let clip_view = self.clip_view.clone().filter(|v| { v.update(cx, |v, cx| v.set_clip(audio.clone(), cx)); audio.is_some() });
        div()
            .size_full()
            // The window's commands; the timeline answers Play, Undo and Redo itself while it has the keyboard.
            .key_context("Editor")
            .on_action(cx.listener(|this, _: &commands::ToggleSessionView, window, cx| this.toggle_session(window, cx)))
            .on_action(cx.listener(|this, _: &commands::PlayStop, _, cx| this.timeline.update(cx, |t, cx| { t.toggle_play(); cx.notify() })))
            .on_action(cx.listener(|this, _: &commands::Undo, _, cx| this.timeline.update(cx, |t, cx| t.undo(false, cx))))
            .on_action(cx.listener(|this, _: &commands::Redo, _, cx| this.timeline.update(cx, |t, cx| t.undo(true, cx))))
            .on_action(cx.listener(|this, _: &commands::ShowAudio, window, cx| this.toggle_audio(window, cx)))
            .on_action(cx.listener(|this, _: &commands::ExpandClipView, _, cx| {
                let Some(r) = this.roll.clone() else { return };
                r.update(cx, |r, cx| r.toggle_expanded(cx));
                // The strip left above shows the open clip's track (web main.tsx detail-expand).
                let track = this.doc.as_ref().and_then(|d| {
                    let d = d.read(cx);
                    let id = roll::first_midi_clip(&d.song, d.selected_clips.ids())?;
                    d.song.clips.iter().find(|c| c.id == id).map(|c| c.span.t.clone())
                });
                if let Some(t) = track.filter(|_| r.read(cx).expanded()) { this.timeline.update(cx, |tl, cx| { tl.show_track(&t); cx.notify() }); }
            }))
            .relative()
            .flex()
            .flex_col()
            .bg(theme::c(theme::PAGE))
            .child(div().flex_1().min_h_0().flex().child(
                // The sidebar runs the window's height, as Finder's and Mail's: its top strip, level with the toolbar,
                // holds the window buttons and moves the window.
                div()
                    .w(px(theme::W_BROWSER))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("sidebar-top")
                            .h(px(TOOLBAR_H))
                            .flex_none()
                            .bg(theme::c(theme::FILL_2))
                            .border_b_1()
                            .border_r_1()
                            .border_color(theme::c(theme::EDGE))
                            .map(|d| title_bar(d, &self.chrome_move)),
                    )
                    .child(div().flex_1().min_h_0().child(browser.cached(kept()))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().min_h_0().child(main))
                    .child(match (roll, clip_view) {
                        // Expand (pick 72): the Clip View takes the tracks' room, leaving the web's 280 px for them.
                        (Some(r), _) => {
                            let h = if r.read(cx).expanded() { (f32::from(window.viewport_size().height) - 280.).max(crate::panels::devices::HEIGHT) } else { crate::panels::devices::HEIGHT };
                            div().flex_none().h(px(h)).child(r)
                        }
                        (None, Some(v)) => div().flex_none().h(px(crate::panels::devices::HEIGHT)).child(v),
                        (None, None) => div().flex_none().h(px(crate::panels::devices::HEIGHT)).child(devices.cached(kept())),
                    }),
            )
            .child(div().w(px(theme::W_SIDE)).flex_none().h_full().child(side.cached(kept()))))
            .child(self.info.clone())
            .children(floating)
    }
}

