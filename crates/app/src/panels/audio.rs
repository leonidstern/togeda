//! The Audio menu (web ui/Audio.tsx, Native's NativeBody; Leo 2026-11-09 picks 1-3), opened from Audio in the info
//! bar, in three tabs (Leo 2026-12-02, "split to the tabs"), as Live's, Logic's and Bitwig's audio settings:
//! Output (the device, Engine Rate, Buffer Size, the latency they make, the dropouts heard while playing and why, a
//! warning for a slow Bluetooth output), Input (the Hardware Interface, Calibrate, Input Monitoring) and Plug-ins (how
//! many found with Rescan, Safe mode, sleeping, the project's missing ones, the heaviest). MIDI has its own menu of the
//! same look (MIDI in the info bar, `pop` and `tab_row` here). Short settings text (Leo 2026-11-10): numbers and
//! settings, a line only where something needs doing.
use crate::kit::ScrollBar;
use crate::audio::{self, AudioStatus, BUFFER_SIZES, ENGINE_RATES, HIGH_LATENCY_MS};
use crate::kit::{theme, Checkbox, Push, Seg, Select};
use crate::session::Live;
use crate::kit::Tone;
use gpui::{App, Context, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, SharedString, Window, div, prelude::*, px};
use std::sync::atomic::{AtomicU8, Ordering};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent { Close, /// A dropout in the list was clicked: the playhead goes there (frame at the app's rate).
    Jump(f64),
    /// Input Monitoring was switched (the pref is written, the window tells the app).
    Monitor,
    /// Click, Countoff or Low Latency Monitoring changed (the pref is written, the window tells the app).
    Click,
    /// A line of the Heaviest list: go to that track.
    Track(String),
    /// Safe mode was switched in the menu: the window sends the chains and the snapshot again.
    Safe(bool),
    /// Load Next Track (safe mode): the next track whose plug-ins are off loads them.
    SafeNext,
    /// Engine Rate picked (Hz): the pref is written, the window starts the engine again at it.
    Rate(u32),
    /// Cue Out or Preview to Cue / Click to Cue changed (the prefs are written and sent to the app): the window
    /// sends the snapshot again (surfed tracks may go to Cue only).
    Cue }

/// How the menu reaches the app's connection (the window's; None until it connected, or with --no-app).
pub type LiveOf = Rc<dyn Fn(&App) -> Option<Arc<Live>>>;

/// The plug-ins taking the most of one core, from the open project.
pub type HeavyOf = Rc<dyn Fn(&App) -> Vec<editor_core::plugparams::Heavy>>;

/// The project's plug-ins this Mac doesn't have (editor_core::missing; None while the app can't say).
pub type MissingOf = Rc<dyn Fn(&App) -> Option<Vec<editor_core::missing::Missing>>>;

/// Why the app couldn't be reached (the window's connect failed), and a way to try now.
pub type WhyOf = Rc<dyn Fn(&App) -> Option<String>>;
pub type RetryFn = Rc<dyn Fn(&App)>;

pub const WIDTH: f32 = crate::kit::theme::P_PANEL_LG;

/// The Audio menu's tabs; the one last shown opens again (this run of the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab { Output, Input, Plugins }
impl Tab {
    pub const ALL: [(Tab, &'static str); 3] = [(Tab::Output, "Output"), (Tab::Input, "Input"), (Tab::Plugins, "Plug-ins")];
    pub fn name(self) -> &'static str { Self::ALL.iter().find(|t| t.0 == self).map_or("Output", |t| t.1) }
}
static LAST_TAB: AtomicU8 = AtomicU8::new(0);
fn last_tab() -> Tab { Tab::ALL.get(LAST_TAB.load(Ordering::Relaxed) as usize).map_or(Tab::Output, |t| t.0) }

/// The frame of the info bar's menus (Audio, MIDI): a float over the bar's right end.
pub fn pop(id: &'static str, label: &'static str, width: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Dialog)
        .aria_label(label)
        .w(px(width))
        .max_h(theme::sp(140.))
        .flex()
        .flex_col()
        .gap(theme::sp(3.))
        .p(px(theme::INSET_POP))
        .rounded(px(theme::R2))
        .bg(theme::c(theme::FLOAT))
        .border_1()
        .border_color(crate::kit::line::outline())
        .shadow(theme::shadow_pop())
        .text_size(px(theme::T_XS))
        .text_color(theme::c(theme::FG))
}

/// The menus' tabs as Settings' (a row of buttons, the chosen one blue); `pick` gets the tab clicked.
pub fn tab_row<T: Copy + PartialEq + 'static>(prefix: &'static str, tabs: &[(T, &'static str)], now: T,
    pick: impl Fn(T, &mut Window, &mut App) + Clone + 'static) -> gpui::Div {
    div().flex().gap(theme::sp(0.5)).children(tabs.iter().map(|&(t, label)| {
        let pick = pick.clone();
        Push::new(SharedString::from(format!("{prefix}-{}", label.to_lowercase())), label).small()
            .tone(if t == now { Tone::Lit } else { Tone::Plain }) // the picked tab: lit (the state contract's Tab on)
            .on_click(move |_, w, cx| pick(t, w, cx))
    }))
}

pub struct AudioMenu {
    live: LiveOf,
    heavy: Option<HeavyOf>,
    missing: Option<MissingOf>,
    start: Option<(WhyOf, RetryFn)>,
    start_why: Option<String>,
    status: AudioStatus,
    /// A status set by `show_status` (pictures): the app's answers don't replace it.
    held: bool,
    tab: Tab,
    focus: FocusHandle,
}

/// What the app says when its own audio engine (plug-ins, files, exports) didn't start: the window is Togeda, so it never
/// says "the Togeda app isn't connected" (Leo 2026-12-03, pick 1 of the dialogs hunt).
pub const ENGINE_DOWN: &str = "The audio engine didn't start.";
/// "<what> needs the audio engine, which didn't start. …": the line for a step that waits on the engine.
pub fn needs_engine(what: &str) -> String {
    format!("{what} needs the audio engine, which didn't start. Choose Try Native in the Audio menu to try again.")
}

impl EventEmitter<AudioEvent> for AudioMenu {}

impl AudioMenu {
    pub fn with_heavy(mut self, h: HeavyOf) -> Self { self.heavy = Some(h); self }
    pub fn with_missing(mut self, m: MissingOf) -> Self { self.missing = Some(m); self }
    /// Why Native can't start while the app isn't connected, and Try Again's action.
    pub fn with_start(mut self, why: WhyOf, retry: RetryFn) -> Self { self.start = Some((why, retry)); self }

    pub fn new(live: LiveOf, cx: &mut Context<Self>) -> Self {
        let status = live(cx).map(|l| l.audio()).unwrap_or_default();
        // The app's answers land in the connection's status: look at it a few times a second while the menu is open.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let alive = this.update(cx, |m, cx| {
                if m.held { return; }
                let now = (m.live)(cx).map(|l| l.audio()).unwrap_or_default();
                let why = m.start.as_ref().and_then(|(w, _)| w(cx));
                if now.stamp != m.status.stamp || now.out != m.status.out || why != m.start_why { m.status = now; m.start_why = why; cx.notify(); }
            });
            if alive.is_err() { break; }
        }).detach();
        AudioMenu { live, heavy: None, missing: None, start: None, start_why: None, status, held: false, tab: last_tab(), focus: cx.focus_handle() }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    pub fn tab(&self) -> Tab { self.tab }
    pub fn set_tab(&mut self, t: Tab, cx: &mut Context<Self>) {
        self.tab = t;
        LAST_TAB.store(Tab::ALL.iter().position(|x| x.0 == t).unwrap_or(0) as u8, Ordering::Relaxed);
        cx.notify();
    }
    /// The menu as an app with this status would show it (guide pictures, which have no Togeda app).
    #[cfg(feature = "shots")]
    pub fn show_status(&mut self, st: AudioStatus, cx: &mut Context<Self>) { self.status = st; self.held = true; cx.notify(); }
    fn with_live(&self, cx: &App, f: impl FnOnce(&Arc<Live>)) {
        if let Some(l) = (self.live)(cx) { f(&l); }
    }
}

/// A group of a tab: its name, then its settings.
fn section(title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(theme::sp(1.5)).child(div().font_weight(FontWeight::NORMAL).child(title))
}
/// A group's name with its value at the right ("Buffer Size  256 samples · 5.3 ms").
fn head(title: &'static str, value: impl Into<SharedString>) -> gpui::Div {
    div().flex().items_center().gap(theme::sp(2.))
        .child(div().flex_1().font_weight(FontWeight::NORMAL).child(title))
        .child(div().text_color(theme::c(theme::FG_2)).child(value.into()))
}
fn line(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::FG_2)).child(s.into()) }
fn warn(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::WARNING)).child(s.into()) }
/// A label in grey and its value, one row of the status list.
fn pair(k: &'static str, v: impl IntoElement) -> gpui::Div {
    div().flex().gap(theme::sp(3.)).child(div().w(theme::sp(24.)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(div().flex_1().min_w_0().child(v))
}

/// The MIDI controllers with Use and Feedback (the MIDI menu's Controllers tab): a dot lights while one sends
/// (`lit`, the ports heard just now), so you can tell which is which.
pub fn controllers(st: &AudioStatus, live: bool, of: &LiveOf, lit: &[String]) -> gpui::Div {
    let ctl = st.controllers();
    let mut list = div().flex().flex_col().gap(theme::sp(1.5));
    if !live { return list.child(line("They work once the audio engine starts.")); }
    if ctl.is_empty() { return list.child(line("None connected.")); }
    for (i, (name, inp, out)) in ctl.into_iter().enumerate() {
        let err = inp.and_then(|p| p.error.clone()).or_else(|| out.and_then(|p| p.error.clone()));
        let on = lit.iter().any(|p| *p == name);
        let dot = div().flex_none().size(theme::sp(1.5)).rounded_full()
            .bg(if on { theme::c(theme::LEVEL) } else { theme::c(theme::PRESSED) });
        let mut row = div().flex().items_center().gap(theme::sp(3.))
            .child(div().flex().items_center().gap(theme::sp(2.)).flex_1().min_w_0().child(dot)
                .child(div().min_w_0().child(name.clone()).when_some(err, |d, e| d.child(warn(e)))));
        for (input, p) in [(true, inp), (false, out)] {
            let Some(p) = p else { continue };
            let (of, n) = (of.clone(), name.clone());
            let id = if input { ("midi-use", i) } else { ("midi-feedback", i) };
            row = row.child(Checkbox::new(id, if input { "Use" } else { "Feedback" }, p.on)
                .on_toggle(move |on, _, cx| if let Some(l) = of(cx) { l.midi_set(&n, input, on) }));
        }
        list = list.child(row);
    }
    list
}

impl AudioMenu {
    /// Each dropout heard while playing, newest first: where, why; a click goes there (Ardour's xrun markers).
    fn drop_list(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let live = (self.live)(cx);
        let mut list = div().id("drop-rows").flex().flex_col().max_h(theme::sp(33.)).overflow_y_scroll().child(line("Click one to go there."));
        for (i, l) in self.status.drop_log.iter().rev().take(50).enumerate() {
            let beat = live.as_ref().map_or(0.0, |lv| lv.beat_of_frame(l.frame));
            let (bar, in_bar) = ((beat / 4.0).floor() as i64 + 1, beat % 4.0 + 1.0);
            let frame = l.frame;
            list = list.child(div().id(("audio-drop", i)).flex().gap(theme::sp(2.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Jump(frame))))
                .child(div().flex_none().text_color(theme::c(theme::FG_2)).child(format!("{bar}.{}", in_bar.floor() as i64)))
                .child(div().min_w_0().child(audio::drop_text(l))));
        }
        list.scroll_bar("drop-rows")
    }
}

impl AudioMenu {
    /// Output: the device first, then what it runs at (Engine Rate, Buffer Size), what that costs (latency) and what
    /// went wrong (dropouts).
    fn output(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let st = &self.status;
        let view = cx.entity().downgrade();
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        let Some(out) = &st.out else { return body }; // the line above the tabs says why
        let device = if out.device.is_empty() { "This output".to_string() } else { out.device.clone() };
        let sizes: Vec<u32> = BUFFER_SIZES.iter().copied().filter(|&n| n as i64 >= out.min && n as i64 <= out.max).collect();
        let mut seg = Seg::new("audio-buffer", out.buffer.to_string()).fill();
        for n in &sizes { seg = seg.item(n.to_string(), n.to_string()); }
        let v = view.clone();
        let seg = seg.on_change(move |s: &SharedString, _, cx| {
            let Ok(n) = s.parse::<u32>() else { return };
            v.update(cx, |m, cx| m.with_live(cx, |l| l.set_buffer(n))).ok();
        });
        let total = audio::output_ms(out);
        // Engine Rate (Leo 2026-12-02, Ableton's way): this Mac's, not the project's. The engine starts again.
        let running = (self.live)(cx).map(|l| l.rate).unwrap_or(audio::saved_rate());
        let mut rates = Seg::new("audio-rate", running.to_string()).fill();
        for r in ENGINE_RATES { rates = rates.item(r.to_string(), audio::khz(r as f64)); }
        let rates = rates.on_change(cx.listener(|_, s: &SharedString, _, cx| {
            let Ok(r) = s.parse::<u32>() else { return };
            cx.emit(AudioEvent::Rate(r));
        }));
        // Output Device (Leo 2026-12-02, rec 1): System Output follows System Settings › Sound, or one device picked
        // here for this Mac (Logic's and Live's Output Device).
        let pick = if out.devices.is_empty() { None } else {
            let mut sel = Select::new("audio-device", audio::picked_option(out)).width(WIDTH - 28.);
            let options = audio::device_options(out);
            for (id, label) in &options { sel = sel.option(id.clone(), label.clone()); }
            let v = view.clone();
            Some(sel.on_change(move |id: &SharedString, _, cx| {
                let uid = id.to_string();
                let name = options.iter().find(|(u, _)| *u == uid).map(|(_, n)| n.clone()).unwrap_or_default();
                v.update(cx, |m, cx| m.with_live(cx, |l| l.set_device(&uid, &name))).ok();
            }))
        };
        let has_pick = pick.is_some();
        // Sound System (Linux, io/LinuxAudio.h): PipeWire, JACK or ALSA; a pick plays that system's own output.
        let systems = audio::system_options(out).map(|options| {
            let mut seg = Seg::new("audio-system", out.system.clone()).fill();
            for (id, name) in &options { seg = seg.item(id.clone(), name.clone()); }
            let v = view.clone();
            section("Sound System").child(seg.on_change(move |id: &SharedString, _, cx| {
                let uid = id.to_string();
                let name = options.iter().find(|(u, _)| *u == uid).map(|(_, n)| n.clone()).unwrap_or_default();
                v.update(cx, |m, cx| m.with_live(cx, |l| l.set_device(&uid, &name))).ok();
            }))
        });
        body = body
            .children(systems)
            .child(section("Output Device")
                .children(pick)
                .child(div().text_color(theme::c(theme::FG_2)).child(if has_pick { format!("Runs at {}", audio::khz(out.rate)) } else { format!("{device} · {}", audio::khz(out.rate)) }))
                .children(audio::device_line(out).map(warn))
                .when(total > HIGH_LATENCY_MS, |d| d.child(warn("Slow output, likely Bluetooth: use wired headphones or your interface."))))
            .child(self.cue_section(out, cx))
            .child(section("Engine Rate").child(rates)
                .when(out.rate > 0.0 && (out.rate - running as f64).abs() > 0.5, |d| d.child(line(format!("{device} runs at {}: macOS converts.", audio::khz(out.rate))))))
            .child(div().flex().flex_col().gap(theme::sp(1.5))
                .child(head("Buffer Size", format!("{} samples · {:.1} ms", out.buffer, audio::buffer_ms(out))))
                .child(seg)
                .when(out.wireless, |d| d.child(line(format!("{device} keeps the size macOS sets."))))
                .when(!out.wireless && out.min > BUFFER_SIZES[0] as i64, |d| d.child(line(format!("{device} can't go below {}.", out.min)))))
            .child(div().flex().flex_col().gap(theme::sp(1.))
                .child(pair("Latency", div().flex().flex_wrap().gap(theme::sp(1.)).child(format!("{total:.1} ms"))
                    .child(div().text_color(theme::c(theme::FG_3)).child(format!("({:.1} buffer + {:.1} device)", audio::buffer_ms(out), out.device_ms)))))
                .child(pair("Dropouts", div().flex().gap(theme::sp(2.)).child(audio::drops_line(st))
                    .when(st.drop_total() > 0, |d| d.child(Push::new("audio-drops-clear", "Clear").text().small()
                        .on_click(cx.listener(|m, _, _, cx| {
                            m.with_live(cx, |l| l.audio.lock().unwrap().clear_drops());
                            m.status.clear_drops();
                            cx.notify();
                        })))))))
            .children(audio::drop_kinds(st).into_iter().map(line))
            .when(!st.drop_log.is_empty(), |d| d.child(self.drop_list(cx)));
        body
    }

    /// Cue Out (Leo 2026-12-04, G1 + G3 of the cue options): a pair of this output for what the S buttons cue in Cue
    /// mode (Live's Cue Out), and previews and the Click there instead of Main. This Mac's.
    fn cue_section(&self, out: &applink::msg::NativeOutInfo, cx: &mut Context<Self>) -> gpui::Div {
        let view = cx.entity().downgrade();
        let options = audio::cue_options(out);
        let wanted = audio::cue_pair();
        let none = options.len() < 2;
        let mut sel = Select::new("audio-cue-out", if none { "0".to_string() } else { wanted.to_string() }).width(WIDTH - 28.).disabled(none)
            .info("Cue Out: the output pair the cued tracks, and previews or the Click when ticked, play on.");
        for (p, label) in &options { sel = sel.option(p.to_string(), label.clone()); }
        let v = view.clone();
        let sel = sel.on_change(move |s: &SharedString, _, cx| {
            let Ok(p) = s.parse::<u32>() else { return };
            audio::save_cue_pair(p);
            v.update(cx, |m, cx| { m.with_live(cx, |l| l.send_cue()); cx.emit(AudioEvent::Cue); cx.notify(); }).ok();
        });
        let tick = |id: &'static str, label: &'static str, on: bool, save: fn(bool)| {
            let v = view.clone();
            Checkbox::new(id, label, on).on_toggle(move |on, _, cx| {
                save(on);
                v.update(cx, |m, cx| { m.with_live(cx, |l| l.send_cue()); cx.emit(AudioEvent::Cue); cx.notify(); }).ok();
            })
        };
        let off_here = !none && wanted > 0 && out.cue_pair != wanted as i64 && out.channels > 0;
        section("Cue Out").child(sel)
            .when(none, |d| d.child(line(audio::CUE_NEEDS_PAIR)))
            .when(off_here, |d| d.child(warn(format!("{} isn't on this output: Cue Out is off.", audio::pair_name(wanted)))))
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(tick("audio-preview-cue", "Preview to Cue", audio::preview_to_cue(), audio::save_preview_to_cue))
                .child(tick("audio-click-cue", "Click to Cue", audio::click_to_cue(), audio::save_click_to_cue)))
    }

    /// Input: the interface outboard gear and inputs use, how far back takes move (Calibrate), Input Monitoring.
    fn input(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let st = &self.status;
        let live = (self.live)(cx).is_some();
        let view = cx.entity().downgrade();
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        if st.out.is_none() { return body; }
        // The interface runs at the engine's rate, so its round trip is in the engine's frames.
        let engine_rate = (self.live)(cx).map(|l| l.rate).unwrap_or(audio::saved_rate()) as f64;
        // The Hardware Interface (only an app with outboard gear answers).
        if let Some(hw) = &st.hardware {
            let mut sel = Select::new("audio-hardware", hw.picked.clone()).width(WIDTH - 28.);
            for (id, label) in audio::hardware_options(hw) { sel = sel.option(id, label); }
            let v = view.clone();
            let sel = sel.on_change(move |id: &SharedString, _, cx| {
                let id = id.to_string();
                v.update(cx, |m, cx| m.with_live(cx, |l| l.hw_pick(&id))).ok();
            });
            let words = audio::hardware_line(hw, engine_rate);
            body = body.child(section("Hardware Interface").child(sel)
                .child(if hw.error.is_some() { warn(words) } else { line(words) }));
        }
        // Recording: takes move back by the round trip Calibrate measured (the app keeps it per interface, buffer and rate).
        let running = st.calibration == audio::Calibration::Running;
        let blocked = (self.live)(cx).is_some_and(|l| l.calibrate_blocked());
        let interface = st.calibrates_interface();
        let takes = st.hardware.as_ref().and_then(|h| audio::takes_line(h, engine_rate));
        let mut rec = section("Recording Latency").child(div().flex().items_center().gap(theme::sp(2.))
            .child(div().flex_1().text_color(theme::c(theme::FG_2)).child(takes.unwrap_or_default()))
            .child(Push::new("audio-calibrate", if running { "Calibrating…" } else { "Calibrate" }).small().disabled(running || !live || blocked)
                .on_click(cx.listener(|m, _, _, cx| {
                    m.with_live(cx, |l| l.calibrate());
                    m.status = (m.live)(cx).map(|l| l.audio()).unwrap_or_default();
                    cx.notify();
                }))))
            .child(line(if blocked { "Stop playing or recording to calibrate." } else { audio::calibrate_hint(interface) }));
        if let audio::Calibration::Failed(e) = &st.calibration { rec = rec.child(warn(format!("Couldn't calibrate: {e}"))); }
        let v = view.clone();
        body.child(rec)
            .child(section("Monitoring").child(Checkbox::new("audio-monitor", "Input Monitoring", editor_core::record::monitoring()).on_toggle(move |on, _, cx| {
                editor_core::record::set_monitoring(on);
                v.update(cx, |_, cx| { cx.emit(AudioEvent::Monitor); cx.notify(); }).ok();
            })).child(line("The armed track plays its input.")))
            .child(self.click_section(cx))
    }

    /// Click, Countoff and Low Latency Monitoring (Leo 2026-12-02, recs 1, 2 and 4): this Mac's.
    fn click_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        use editor_core::record::{ClickPrefs, CLICK_SOUNDS, COUNT_IN_BARS};
        let st = &self.status;
        let c = ClickPrefs::load();
        let view = cx.entity().downgrade();
        let change = move |cx: &mut App, f: &dyn Fn(&mut ClickPrefs)| {
            let mut c = ClickPrefs::load();
            f(&mut c);
            c.save();
            view.update(cx, |_, cx| { cx.emit(AudioEvent::Click); cx.notify(); }).ok();
        };
        let (c1, c2, c3, c4, c5, c6, c7) = (change.clone(), change.clone(), change.clone(), change.clone(), change.clone(), change.clone(), change);
        let mut sounds = Seg::new("audio-click-sound", c.sound.to_string()).fill();
        for (i, n) in CLICK_SOUNDS.iter().enumerate() { sounds = sounds.item(i.to_string(), *n); }
        let mut levels = Seg::new("audio-click-level", format!("{}", c.level.round() as i64)).fill();
        for db in [-18i64, -12, -6, 0] { levels = levels.item(db.to_string(), format!("{db} dB")); }
        let mut counts = Seg::new("audio-count-bars", c.count_bars.to_string()).fill();
        for n in COUNT_IN_BARS { counts = counts.item(n.to_string(), if n == 1 { "1 Bar".to_string() } else { format!("{n} Bars") }); }
        section("Click and Countoff")
            .child(div().flex().items_center().gap(theme::sp(2.))
                .child(Checkbox::new("audio-click", "Click", c.on).on_toggle(move |on, _, cx| c1(cx, &|c| c.on = on)))
                .child(Checkbox::new("audio-click-rec", "Only While Recording", c.only_rec).on_toggle(move |on, _, cx| c2(cx, &|c| c.only_rec = on))))
            .child(sounds.on_change(move |v: &SharedString, _, cx| { let n = v.parse().unwrap_or(0); c3(cx, &|c| c.sound = n) }))
            .child(levels.on_change(move |v: &SharedString, _, cx| { let db = v.parse().unwrap_or(-6.0); c4(cx, &|c| c.level = db) }))
            .child(Checkbox::new("audio-countoff", "Countoff before Record", c.count_in).on_toggle(move |on, _, cx| c5(cx, &|c| c.count_in = on)))
            .child(counts.on_change(move |v: &SharedString, _, cx| { let n = v.parse().unwrap_or(1); c6(cx, &|c| c.count_bars = n) }))
            .child(Checkbox::new("audio-low-latency", "Low Latency Monitoring", c.low_latency).on_toggle(move |on, _, cx| c7(cx, &|c| c.low_latency = on)))
            .when(c.low_latency, |d| d.child(line(format!("Plug-ins over {} ms on the recording track and Main are off while recording.", c.low_ms))))
            .when(!st.low_off.is_empty(), |d| d.child(line(format!("Off now: {}", st.low_off.join(", ")))))
    }

    /// Plug-ins: how many this Mac has, this project's switches, the ones it misses, the heaviest.
    fn plugins(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let st = &self.status;
        let live = (self.live)(cx).is_some();
        let view = cx.entity().downgrade();
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        body = body.child(div().flex().items_center().gap(theme::sp(2.))
            .child(div().flex_1().text_color(theme::c(theme::FG_2)).child(if !live { "Plug-ins load once the audio engine starts.".to_string() }
                else if st.scanning { format!("{} found, looking for more", st.plugins) } else { format!("{} found on this Mac", st.plugins) }))
            .when(live, |d| d.child(Push::new("audio-rescan", "Rescan").small().on_click(cx.listener(|m, _, _, cx| m.with_live(cx, |l| l.rescan()))))));
        // Safe mode (plug-ins off for this project) and sleeping on silence.
        if live {
            let safe = (self.live)(cx).is_some_and(|l| l.safe());
            let (v, v2) = (view.clone(), view.clone());
            body = body.child(section("This Project")
                .child(Checkbox::new("audio-safe", "Safe mode: plug-ins off", safe)
                    .on_toggle(move |on, _, cx| { v.update(cx, |_, cx| { cx.emit(AudioEvent::Safe(on)); cx.notify(); }).ok(); }))
                .when(safe, |d| d.child(div().child(Push::new("audio-safe-next", "Load Next Track").small()
                    .on_click(cx.listener(|_, _, _, cx| { cx.emit(AudioEvent::SafeNext); cx.notify(); })))))
                .child(Checkbox::new("audio-sleep", "Sleep silent plug-ins", crate::session::sleep_silent())
                    .on_toggle(move |on, _, cx| { v2.update(cx, |m, cx| { m.with_live(cx, |l| l.set_sleep(on)); cx.notify(); }).ok(); })));
        }
        // The project's plug-ins this Mac doesn't have (information only): a click opens that track in Track View.
        let missing = self.missing.as_ref().and_then(|m| m(cx)).unwrap_or_default();
        if !missing.is_empty() {
            let mut list = section("Missing on This Mac").id("audio-missing");
            let mut n = 0usize;
            for m in &missing {
                for (id, track) in &m.tracks {
                    let id = id.clone();
                    let by = if m.by.is_empty() { String::new() } else { format!(" · added by {}", m.by.join(", ")) };
                    list = list.child(div().id(("audio-missing", n)).flex().flex_wrap().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                        .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Track(id.clone()))))
                        .child(div().text_color(theme::c(theme::WARNING)).child(m.name.clone()))
                        .child(div().text_color(theme::c(theme::FG_3)).child(format!("· {track}{by}"))));
                    n += 1;
                }
            }
            body = body.child(list);
        }
        // Heaviest: the plug-ins taking the most of one core while playing; a click goes to the track.
        let top = self.heavy.as_ref().map(|h| h(cx)).unwrap_or_default();
        if !top.is_empty() {
            let mut list = div().flex().flex_col().gap(theme::sp(1.5)).child(head("Heaviest", "Share of one core"));
            for (i, h) in top.into_iter().enumerate() {
                let track = h.track.clone();
                list = list.child(div().id(("audio-heavy", i)).flex().gap(theme::sp(2.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                    .hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Track(track.clone()))))
                    .child(div().flex_1().min_w_0().child(format!("{} · {}", h.name, h.track_name)))
                    .child(div().flex_none().text_color(theme::c(theme::FG_2)).child(if h.asleep { "Asleep".to_string() } else { format!("{:.*}%", if h.load < 0.1 { 1 } else { 0 }, h.load * 100.0) })));
            }
            body = body.child(list);
        }
        body
    }
}

impl Render for AudioMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = (self.live)(cx).is_some();
        // Native not playing: said above the tabs, so every tab shows it.
        let mut top = None;
        if self.status.out.is_none() {
            let why = if connected { self.status.why.clone() } else { self.start.as_ref().and_then(|(w, _)| w(cx)) };
            let mut d = div().flex().flex_col().items_start().gap(theme::sp(1.5)).child(match &why {
                Some(w) => warn(format!("Native can't start: {w}")),
                None => line(if connected { "Starting the output…" } else { ENGINE_DOWN }),
            });
            if why.is_some() || !connected {
                d = d.child(Push::new("audio-try-native", "Try Native").small().on_click(cx.listener(move |m, _, _, cx| {
                    if connected { m.with_live(cx, |l| l.try_native()); }
                    else if let Some((_, r)) = &m.start { r(cx); }
                })));
            }
            top = Some(d);
        }
        let view = cx.entity().downgrade();
        let tabs = tab_row("audio-tab", &Tab::ALL, self.tab, move |t, _, cx| { view.update(cx, |m, cx| m.set_tab(t, cx)).ok(); });
        let page = match self.tab { Tab::Output => self.output(cx), Tab::Input => self.input(cx), Tab::Plugins => self.plugins(cx) };
        pop("audio-menu", "Audio", WIDTH)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(AudioEvent::Close) }))
            .child(tabs)
            .children(top)
            .child(div().id("audio-page").flex_1().min_h_0().overflow_y_scroll().child(page).scroll_bar("audio-page"))
    }
}
