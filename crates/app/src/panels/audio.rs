//! The Audio menu (web ui/Audio.tsx, Native's NativeBody; Leo 2026-11-09 picks 1-3): opened from Audio in the info
//! bar. Buffer Size at the Mac's output (64 to 2048, kept per Mac), the output latency it makes, the dropouts heard
//! while playing and why, the output device, a warning for a slow (Bluetooth) output; then Plug-ins (how many found,
//! Rescan), the Hardware Interface outboard gear plays through, and the MIDI controllers (Use, Feedback). Short
//! settings text (Leo 2026-11-10): numbers and settings, a line only where something needs doing.
use crate::audio::{self, AudioStatus, BUFFER_SIZES, ENGINE_RATES, HIGH_LATENCY_MS};
use crate::kit::{theme, Checkbox, Push, Seg, Select};
use crate::session::Live;
use gpui::{App, Context, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, SharedString, Window, div, prelude::*, px};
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
    Rate(u32) }

/// How the menu reaches the app's connection (the window's; None until it connected, or with --no-app).
pub type LiveOf = Rc<dyn Fn(&App) -> Option<Arc<Live>>>;

/// The plug-ins taking the most of one core, from the open project.
pub type HeavyOf = Rc<dyn Fn(&App) -> Vec<editor_core::plugparams::Heavy>>;

/// The project's plug-ins this Mac doesn't have (editor_core::missing; None while the app can't say).
pub type MissingOf = Rc<dyn Fn(&App) -> Option<Vec<editor_core::missing::Missing>>>;

/// Why the app couldn't be reached (the window's connect failed), and a way to try now.
pub type WhyOf = Rc<dyn Fn(&App) -> Option<String>>;
pub type RetryFn = Rc<dyn Fn(&App)>;

pub const WIDTH: f32 = 340.0;

pub struct AudioMenu {
    live: LiveOf,
    heavy: Option<HeavyOf>,
    missing: Option<MissingOf>,
    start: Option<(WhyOf, RetryFn)>,
    start_why: Option<String>,
    status: AudioStatus,
    /// A status set by `show_status` (pictures): the app's answers don't replace it.
    held: bool,
    focus: FocusHandle,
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
        AudioMenu { live, heavy: None, missing: None, start: None, start_why: None, status, held: false, focus: cx.focus_handle() }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// The menu as an app with this status would show it (guide pictures, which have no Togeda app).
    #[cfg(feature = "shots")]
    pub fn show_status(&mut self, st: AudioStatus, cx: &mut Context<Self>) { self.status = st; self.held = true; cx.notify(); }
    fn with_live(&self, cx: &App, f: impl FnOnce(&Arc<Live>)) {
        if let Some(l) = (self.live)(cx) { f(&l); }
    }
}

fn section(title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(theme::sp(1.5)).pt(theme::sp(2.5)).border_t_1().border_color(theme::ca(theme::WHITE, 0.1))
        .child(div().font_weight(FontWeight::MEDIUM).text_size(px(theme::T_BASE)).child(title))
}
fn line(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::FG_2)).child(s.into()) }
fn warn(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::WARNING)).child(s.into()) }
/// A label in grey and its value, one row of the status list.
fn pair(k: &'static str, v: impl IntoElement) -> gpui::Div {
    div().flex().gap(theme::sp(3.)).child(div().w(theme::sp(24.)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(div().flex_1().min_w_0().child(v))
}

/// The MIDI controllers with Use and Feedback (the Audio menu and Settings › MIDI).
pub fn controllers(st: &AudioStatus, live: bool, of: &LiveOf) -> gpui::Div {
    let ctl = st.controllers();
    let mut list = div().flex().flex_col().gap(theme::sp(1.5));
    if !live { return list.child(line("They work once the Togeda app is running.")); }
    if ctl.is_empty() { return list.child(line("None connected.")); }
    for (i, (name, inp, out)) in ctl.into_iter().enumerate() {
        let err = inp.and_then(|p| p.error.clone()).or_else(|| out.and_then(|p| p.error.clone()));
        let mut row = div().flex().items_center().gap(theme::sp(3.))
            .child(div().flex_1().min_w_0().child(name.clone()).when_some(err, |d, e| d.child(warn(e))));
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
                .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Jump(frame))))
                .child(div().flex_none().text_color(theme::c(theme::FG_2)).child(format!("{bar}.{}", in_bar.floor() as i64)))
                .child(div().min_w_0().child(audio::drop_text(l))));
        }
        list
    }
}

impl Render for AudioMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = &self.status;
        let live = (self.live)(cx).is_some();
        let view = cx.entity().downgrade();
        let mut body = div().flex().flex_col().gap(theme::sp(2.5));
        match &st.out {
            None => {
                let connected = (self.live)(cx).is_some();
                let why = if connected { st.why.clone() } else { self.start.as_ref().and_then(|(w, _)| w(cx)) };
                body = body.child(match &why {
                    Some(w) => warn(format!("Native can't start: {w}")),
                    None => line(if connected { "Starting the output…" } else { "Audio starts with the Togeda app." }),
                });
                if why.is_some() || !connected {
                    body = body.child(Push::new("audio-try-native", "Try Native").small().on_click(cx.listener(move |m, _, _, cx| {
                        if connected { m.with_live(cx, |l| l.try_native()); }
                        else if let Some((_, r)) = &m.start { r(cx); }
                    })));
                }
            }
            Some(out) => {
                let sizes: Vec<u32> = BUFFER_SIZES.iter().copied().filter(|&n| n as i64 >= out.min && n as i64 <= out.max).collect();
                let mut seg = Seg::new("audio-buffer", out.buffer.to_string()).fill();
                for n in &sizes { seg = seg.item(n.to_string(), n.to_string()); }
                let v = view.clone();
                let seg = seg.on_change(move |s: &SharedString, _, cx| {
                    let Ok(n) = s.parse::<u32>() else { return };
                    v.update(cx, |m, cx| m.with_live(cx, |l| l.set_buffer(n))).ok();
                });
                let total = audio::output_ms(out);
                // Output (rec 20): the device picked here plays while it's connected, the Mac's default meanwhile.
                let (picked, picked_name) = (audio::saved_output(), audio::saved_output_name());
                let options = audio::output_options(out, &picked, &picked_name);
                let mut outs = Select::new("audio-output", picked.clone()).width(WIDTH - 32.);
                for (uid, label, _) in &options { outs = outs.option(uid.clone(), label.clone()); }
                let v = view.clone();
                let outs = outs.on_change(move |uid: &SharedString, _, cx| {
                    let uid = uid.to_string();
                    let name = options.iter().find(|o| o.0 == uid).map(|o| o.1.clone()).unwrap_or_default();
                    v.update(cx, |m, cx| m.with_live(cx, |l| l.set_output(&uid, &name))).ok();
                });
                // Engine Rate (Leo 2026-12-02, Ableton's way): this Mac's, not the project's. The engine starts again.
                let running = (self.live)(cx).map(|l| l.rate).unwrap_or(audio::saved_rate());
                let mut rates = Seg::new("audio-rate", running.to_string()).fill();
                for r in ENGINE_RATES { rates = rates.item(r.to_string(), audio::khz(r as f64)); }
                let rates = rates.on_change(cx.listener(|_, s: &SharedString, _, cx| {
                    let Ok(r) = s.parse::<u32>() else { return };
                    cx.emit(AudioEvent::Rate(r));
                }));
                body = body
                    .child(div().flex().flex_col().gap(theme::sp(1.5))
                        .child(div().font_weight(FontWeight::MEDIUM).child("Output"))
                        .child(outs)
                        .children(audio::fallback_line(out, &picked_name).map(warn)))
                    .child(div().flex().flex_col().gap(theme::sp(1.5))
                        .child(div().flex().items_center().gap(theme::sp(2.))
                            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child("Engine Rate"))
                            .child(div().text_color(theme::c(theme::FG_2)).child(audio::khz(running as f64))))
                        .child(rates)
                        .when(out.rate > 0.0 && (out.rate - running as f64).abs() > 0.5, |d| d.child(line(format!("{} runs at {}: macOS converts.",
                            if out.device.is_empty() { "This output" } else { out.device.as_str() }, audio::khz(out.rate))))))
                    .child(div().flex().flex_col().gap(theme::sp(1.5))
                        .child(div().flex().items_center().gap(theme::sp(2.))
                            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child("Buffer Size"))
                            .child(div().text_color(theme::c(theme::FG_2)).child(format!("{} samples · {:.1} ms", out.buffer, audio::buffer_ms(out)))))
                        .child(seg)
                        .when(out.min > BUFFER_SIZES[0] as i64, |d| d.child(line(format!("{} can't go below {}.",
                            if out.device.is_empty() { "This output" } else { out.device.as_str() }, out.min)))))
                    .child(div().flex().flex_col().gap(theme::sp(1.))
                        .child(pair("Output latency", div().flex().flex_wrap().gap(theme::sp(1.)).child(format!("{total:.1} ms"))
                            .child(div().text_color(theme::c(theme::FG_3)).child(format!("({:.1} buffer + {:.1} device)", audio::buffer_ms(out), out.device_ms)))))
                        .child(pair("Dropouts", div().flex().gap(theme::sp(2.)).child(audio::drops_line(st))
                            .when(st.drop_total() > 0, |d| d.child(Push::new("audio-drops-clear", "Clear").text().small()
                                .on_click(cx.listener(|m, _, _, cx| {
                                    m.with_live(cx, |l| l.audio.lock().unwrap().clear_drops());
                                    m.status.clear_drops();
                                    cx.notify();
                                }))))))
                        .child(pair("Output device", format!("{}{}", if out.device.is_empty() { String::new() } else { format!("{} · ", out.device) }, audio::khz(out.rate)))))
                    .children(audio::drop_kinds(st).into_iter().map(line))
                    .when(!st.drop_log.is_empty(), |d| d.child(self.drop_list(cx)))
                    .when(total > HIGH_LATENCY_MS, |d| d.child(warn("Slow output, likely Bluetooth: use wired headphones or your interface.")));
            }
        }
        // Recording: takes move back by the round trip Calibrate measured (the app keeps it per interface and buffer).
        // The interface runs at the engine's rate, so its round trip is in the engine's frames.
        let engine_rate = (self.live)(cx).map(|l| l.rate).unwrap_or(audio::saved_rate()) as f64;
        if st.out.is_some() {
            let running = st.calibration == audio::Calibration::Running;
            let blocked = (self.live)(cx).is_some_and(|l| l.calibrate_blocked());
            let interface = st.calibrates_interface();
            let mut rec = section("Recording").child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1().text_color(theme::c(theme::FG_2))
                    .child(st.hardware.as_ref().and_then(|h| audio::takes_line(h, engine_rate)).unwrap_or_default()))
                .child(Push::new("audio-calibrate", if running { "Calibrating…" } else { "Calibrate" }).small().disabled(running || !live || blocked)
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.with_live(cx, |l| l.calibrate());
                        m.status = (m.live)(cx).map(|l| l.audio()).unwrap_or_default();
                        cx.notify();
                    }))))
                .child(line(if blocked { "Stop playing or recording to calibrate." } else { audio::calibrate_hint(interface) }));
            {
                let view = cx.entity().downgrade();
                rec = rec.child(Checkbox::new("audio-monitor", "Input Monitoring", editor_core::record::monitoring()).on_toggle(move |on, _, cx| {
                    editor_core::record::set_monitoring(on);
                    view.update(cx, |_, cx| { cx.emit(AudioEvent::Monitor); cx.notify(); }).ok();
                }));
            }
            // Click, Countoff and Low Latency Monitoring (Leo 2026-12-02, recs 1, 2 and 4): this Mac's.
            {
                use editor_core::record::{ClickPrefs, CLICK_SOUNDS, COUNT_IN_BARS};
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
                rec = rec
                    .child(div().flex().items_center().gap(theme::sp(2.))
                        .child(Checkbox::new("audio-click", "Click", c.on).on_toggle(move |on, _, cx| c1(cx, &|c| c.on = on)))
                        .child(Checkbox::new("audio-click-rec", "Only While Recording", c.only_rec).on_toggle(move |on, _, cx| c2(cx, &|c| c.only_rec = on))))
                    .child(sounds.on_change(move |v: &SharedString, _, cx| { let n = v.parse().unwrap_or(0); c3(cx, &|c| c.sound = n) }))
                    .child(levels.on_change(move |v: &SharedString, _, cx| { let db = v.parse().unwrap_or(-6.0); c4(cx, &|c| c.level = db) }))
                    .child(Checkbox::new("audio-countoff", "Countoff before Record", c.count_in).on_toggle(move |on, _, cx| c5(cx, &|c| c.count_in = on)))
                    .child(counts.on_change(move |v: &SharedString, _, cx| { let n = v.parse().unwrap_or(1); c6(cx, &|c| c.count_bars = n) }))
                    .child(Checkbox::new("audio-low-latency", "Low Latency Monitoring", c.low_latency).on_toggle(move |on, _, cx| c7(cx, &|c| c.low_latency = on)))
                    .when(c.low_latency, |d| d.child(line(format!("Plug-ins over {} ms on the recording track and Main are off while recording.", c.low_ms))))
                    .when(!st.low_off.is_empty(), |d| d.child(line(format!("Off now: {}", st.low_off.join(", ")))));
            }
            if let audio::Calibration::Failed(e) = &st.calibration { rec = rec.child(warn(format!("Couldn't calibrate: {e}"))); }
            body = body.child(rec);
        }
        // Plug-ins: how many the app found, Rescan.
        body = body.child(section("Plug-ins").child(div().flex().items_center().gap(theme::sp(2.))
            .child(div().flex_1().text_color(theme::c(theme::FG_2)).child(if !live { "The plug-in host isn't running.".to_string() }
                else if st.scanning { format!("{} found, looking for more", st.plugins) } else { format!("{} found", st.plugins) }))
            .when(live, |d| d.child(Push::new("audio-rescan", "Rescan").small().on_click(cx.listener(|m, _, _, cx| m.with_live(cx, |l| l.rescan())))))));
        // Safe mode (plug-ins off for this project) and sleeping on silence.
        if live {
            let safe = (self.live)(cx).is_some_and(|l| l.safe());
            let (v, v2) = (view.clone(), view.clone());
            body = body.child(div().flex().flex_col().gap(theme::sp(1.5))
                .child(Checkbox::new("audio-safe", "Safe mode: plug-ins off for this project", safe)
                    .on_toggle(move |on, _, cx| { v.update(cx, |_, cx| { cx.emit(AudioEvent::Safe(on)); cx.notify(); }).ok(); }))
                .when(safe, |d| d.child(div().child(Push::new("audio-safe-next", "Load Next Track").small()
                    .on_click(cx.listener(|_, _, _, cx| { cx.emit(AudioEvent::SafeNext); cx.notify(); })))))
                .child(Checkbox::new("audio-sleep", "Sleep silent plug-ins", crate::session::sleep_silent())
                    .on_toggle(move |on, _, cx| { v2.update(cx, |m, cx| { m.with_live(cx, |l| l.set_sleep(on)); cx.notify(); }).ok(); })));
        }
        // The project's plug-ins this Mac doesn't have (information only): a click opens that track in Track View.
        let missing = self.missing.as_ref().and_then(|m| m(cx)).unwrap_or_default();
        if !missing.is_empty() {
            let mut list = div().id("audio-missing").flex().flex_col();
            let mut n = 0usize;
            for m in &missing {
                for (id, track) in &m.tracks {
                    let id = id.clone();
                    let by = if m.by.is_empty() { String::new() } else { format!(" · added by {}", m.by.join(", ")) };
                    list = list.child(div().id(("audio-missing", n)).flex().flex_wrap().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                        .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Track(id.clone()))))
                        .child(div().text_color(theme::c(theme::WARNING)).child("Missing"))
                        .child(div().child(m.name.clone()))
                        .child(div().text_color(theme::c(theme::FG_3)).child(format!("· {track}{by}"))));
                    n += 1;
                }
            }
            body = body.child(list);
        }
        // Heaviest: the plug-ins taking the most of one core while playing; a click goes to the track.
        let top = self.heavy.as_ref().map(|h| h(cx)).unwrap_or_default();
        if !top.is_empty() {
            let mut list = section("Heaviest plug-ins").child(line("Share of one core"));
            for (i, h) in top.into_iter().enumerate() {
                let track = h.track.clone();
                list = list.child(div().id(("audio-heavy", i)).flex().gap(theme::sp(2.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                    .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(AudioEvent::Track(track.clone()))))
                    .child(div().flex_1().min_w_0().child(format!("{} · {}", h.name, h.track_name)))
                    .child(div().flex_none().text_color(theme::c(theme::FG_2)).child(if h.asleep { "Asleep".to_string() } else { format!("{:.*}%", if h.load < 0.1 { 1 } else { 0 }, h.load * 100.0) })));
            }
            body = body.child(list);
        }
        // The Hardware Interface (only an app with outboard gear answers).
        if let Some(hw) = &st.hardware {
            let mut sel = Select::new("audio-hardware", hw.picked.clone()).width(WIDTH - 32.);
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
        // MIDI controllers: Use takes its knobs and buttons, Feedback lights its LEDs and moves its motor faders.
        let midi = section("MIDI Controllers").child(controllers(st, live, &self.live));
        body = body.child(midi);

        div()
            .id("audio-menu")
            .role(gpui::Role::Dialog)
            .aria_label("Audio")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(AudioEvent::Close) }))
            .w(px(WIDTH))
            .max_h(theme::sp(140.))
            .overflow_y_scroll()
            .p(theme::sp(3.5))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(theme::ca(theme::WHITE, 0.08))
            .shadow(theme::shadow_pop())
            .text_size(px(theme::T_SM))
            .text_color(theme::c(theme::FG))
            .child(body)
    }
}
