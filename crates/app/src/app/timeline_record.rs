//! Recording (parity M8; web main.tsx startRecording, stopRecording; Leo 2026-11-10 "add it back"): Record (R, F9,
//! the toolbar's Record) records a take on the track with Record Enable, else on the selected track while it holds
//! no clips, from the track's Input (the microphone, an interface pair, another track's output). The app records on
//! the output's clock; Stop (Space, or Record again) brings the take back as a new take lane that plays on the track.
//! Over Loop Playback each pass round becomes its own lane and the last whole pass plays.
use super::Timeline;
use crate::record::{self, Source};
use crate::session;
use gpui::Context;

/// A take being recorded.
pub struct Rec {
    pub track: String,
    pub source: Source,
    /// Where the take started, in beats (for drawing it while it grows).
    pub from: f64,
    /// The loop it goes round, in the engine's frames.
    pub lp: Option<(f64, f64)>,
    /// Punch In/Out (recs 3): only this range (the engine's frames) of the take is kept.
    pub punch: Option<(f64, f64)>,
}

impl Timeline {
    fn say(&self, m: impl Into<String>) { *self.shared.status.lock().unwrap() = m.into(); }

    /// Record: starts a take, or stops the one recording and keeps it.
    pub(super) fn record(&mut self, cx: &mut Context<Self>) {
        if self.rec.is_some() { return self.stop_record(cx); }
        // Only one recording mode at a time: a take starting or being saved (audio) comes before anything new.
        if self.midi_rec.is_none() && self.rec_busy { return; }
        if self.midi_record(cx) { return; }
        let Some(doc) = self.doc.clone() else { return };
        let Some(live) = self.live() else { return self.say(crate::panels::audio::needs_engine("Recording")) };
        let (song, selected) = { let d = doc.read(cx); (d.song.clone(), d.selected_track.clone()) };
        let armed = self.mix.read(cx).armed.clone();
        let Some(track) = record::target(&song, armed.as_deref(), selected.as_deref()) else {
            return self.say("Pick a track's Input, then turn on its Record Enable to record on it");
        };
        let source = match record::source(&song, &track) { Ok(s) => s, Err(e) => return self.say(e) };
        let index = match &source {
            Source::Track(id) => session::snapshot_track_ids(&song, &self.data.project).iter().position(|t| t == id).map(|i| i as i32),
            _ => None,
        };
        self.mix.update(cx, |m, cx| m.set_armed(Some(track.clone()), cx));
        self.rec_busy = true;
        { let mut a = live.audio.lock().unwrap(); a.recording = true; a.rec_full = false; a.rec_peaks.clear(); }
        // Little room left on the disk (recs 17): said, and the take still starts.
        let low = record::free_bytes(&doc.read(cx).folder())
            .and_then(|free| record::space_warning(free, live.rate as f64, if source == Source::Mic { 1 } else { 2 }));
        self.say("Starting the input…");
        cx.spawn(async move |this, cx| {
            let started = live.clone().record_start(source.clone(), index).await;
            // Here, not in the update: a closed window must not leave Calibrate blocked.
            if started.is_err() { live.audio.lock().unwrap().recording = false; }
            let _ = this.update(cx, |t, cx| {
                t.rec_busy = false;
                match started {
                    Err(e) => t.say(format!("Can't record: {e}")),
                    Ok(()) => {
                        // Low Latency Monitoring (recs 4): the armed track's and Main's plug-ins with latency go off.
                        if t.click.low_latency {
                            let main = t.doc.as_ref().and_then(|d| d.read(cx).song.main.as_ref().map(|m| m.id.clone()));
                            let _ = live.set_low_latency(&t.click, std::iter::once(track.clone()).chain(main).collect());
                        }
                        // Punch In/Out (recs 3): play from a bar before the punch-in; Countoff (recs 2) first.
                        let punch = t.punch.filter(|_| t.punch_on);
                        let from = match punch {
                            Some((a, _)) => record::punch_preroll(a, super::BEATS_PER_BAR),
                            None => t.play_from.unwrap_or(t.stopped_at),
                        };
                        if !t.want_playing { t.start_play(from, t.click.count()); }
                        // Over Loop Playback each time round is a pass (Live's and the web's loop recording).
                        let lp = t.looped.heard().then(|| (live.frame_of_beat(t.looped.s) as f64, live.frame_of_beat(t.looped.e) as f64));
                        let at = punch.map_or(if t.want_playing { t.view.playhead } else { from }, |(a, _)| a);
                        let punch = punch.map(|(a, b)| (live.frame_of_beat(a) as f64, live.frame_of_beat(b) as f64));
                        t.rec = Some(Rec { track, source, from: at, lp, punch });
                        t.say(low.map_or_else(|| "Recording".to_string(), |w| format!("Recording. {w}")));
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    /// Stop while recording: the take comes back from the app, into Audio Files, and onto its track as new take
    /// lanes, the newest whole pass playing (one Undo step, "Record").
    pub(super) fn stop_record(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.rec.take() else { return };
        if self.want_playing { self.toggle_play(); }
        let (Some(doc), Some(live)) = (self.doc.clone(), self.live()) else { return };
        if self.click.low_latency { let _ = live.set_low_latency(&self.click, vec![]); } // the plug-ins come back
        let (song, folder, user) = { let d = doc.read(cx); (d.song.clone(), d.folder(), d.user.clone()) };
        // Calibrate stays off until the take is saved (cleared when saving ends).
        // A track deleted while recording: the app still stops and keeps the take (in Audio Files).
        let gone = !song.tracks.iter().any(|t| t.id == r.track);
        let name = song.tracks.iter().find(|t| t.id == r.track).map_or_else(|| "Recording".to_string(), |t| format!("{} take {}", t.name, t.lanes.len() + 1));
        let (src, mic) = (r.source.words(&song), r.source == Source::Mic);
        self.rec_busy = true;
        self.say("Saving the take…");
        let peaks = self.data.peaks.clone();
        cx.spawn(async move |this, cx| {
            let got = live.clone().record_stop(name.clone(), mic, folder).await;
            live.audio.lock().unwrap().recording = false; // saving ended, window or not
            let _ = this.update(cx, |tl, cx| {
                tl.rec_busy = false;
                let got = match got { Ok(g) => g, Err(e) => { tl.say(format!("Recording not saved: {e}")); return cx.notify(); } };
                if gone { tl.say(format!("The track was deleted while recording: “{name}” is kept in Audio Files")); return cx.notify(); }
                if let Some(pk) = got.peaks.clone() { peaks.lock().unwrap().insert(got.hash.clone(), pk); }
                let passes = record::passes(got.start, got.frames, r.lp, live.rate as f64);
                let passes = match r.punch { Some((a, b)) => record::punch_passes(&passes, a, b), None => passes };
                if passes.is_empty() { tl.say(format!("Nothing was recorded inside the punch range: “{name}” is kept in Audio Files")); return cx.notify(); }
                let scale = if song.rate > 0.0 { song.rate / live.rate as f64 } else { 1.0 };
                let tp = record::take_passes(&passes, scale, |f| live.beat_of_frame(f) * project::PPQ);
                // The info bar shows the step's name once it's saved: a take the Mac lost audio from says so there.
                let step = if got.full { "Record (the disk filled up: the take ends there)" }
                    else if got.lost { "Record (the Mac was too busy and lost some audio: try a larger Buffer Size)" } else { "Record" };
                let lanes = tl.write(step, cx, |e| e.add_takes(&r.track, &got.hash, &name, &user, &src, &tp, false)).unwrap_or_default();
                if lanes.is_empty() { tl.say("Recording not saved: the track can't take it"); }
                cx.notify();
            });
        }).detach();
    }

    /// Panic (recs 28): every instrument lets go of every note and every plug-in's tail is cut; playback goes on.
    pub(in crate::app) fn panic(&mut self, _cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.say(crate::panels::audio::needs_engine("Panic")) };
        self.say(if live.panic() { "All notes off" } else { crate::panels::audio::ENGINE_DOWN });
    }

    /// The app ended the take because the disk filled up (recs 17): stop and keep what was recorded, as Stop would.
    pub(in crate::app) fn take_rec_full(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return };
        if !std::mem::take(&mut live.audio.lock().unwrap().rec_full) || self.rec.is_none() { return; }
        self.stop_record(cx);
        self.say("The disk is full: recording stopped, saving what was recorded…");
    }

    /// The take growing while it records: its track row and where it started (beats); once a loop has gone round,
    /// the loop's start (the pass recording now).
    pub(super) fn recording_ov(&self) -> Option<(usize, f64)> {
        let r = self.rec.as_ref()?;
        let from = if r.lp.is_some() && self.looped.heard() && self.view.playhead < r.from { self.looped.s } else { r.from };
        Some((self.data.project.tracks.iter().position(|t| t.id == r.track)?, from))
    }

    /// The take's waveform as it comes in (motion rec 26): the peaks of this pass (a loop's passes each start at the
    /// loop), from where it started to the last peak in, laid on beats by the tempo at its two ends.
    pub(super) fn rec_wave_ov(&self) -> Option<(f64, f64, Vec<u8>)> {
        let (_, from) = self.recording_ov()?;
        let live = self.live()?;
        let peaks = live.audio.lock().unwrap().rec_peaks.clone();
        if peaks.is_empty() { return None; }
        let per = live.rate as f64 / editor_core::audio::REC_PEAKS_PER_SECOND;
        let f0 = live.frame_of_beat(from) as f64;
        let n = (((live.frame_of_beat(self.view.playhead) as f64 - f0) / per).floor().max(0.0) as usize).min(peaks.len());
        if n == 0 { return None; }
        let end = live.beat_of_frame(f0 + n as f64 * per);
        Some((from, end, peaks[peaks.len() - n..].to_vec()))
    }

    /// Record is on but not taking yet (motion rec 8): a Countoff is running, or the playhead is before the punch-in.
    pub(in crate::app) fn rec_waiting(&self) -> bool {
        if !self.want_playing { return false; }
        if self.count_left().is_some() { return true; }
        let Some((a, _)) = self.rec.as_ref().and_then(|r| r.punch) else { return false };
        self.live().is_some_and(|l| l.heard_frame() < a)
    }

    // ---------- Click, Countoff, Punch In/Out and Low Latency Monitoring (Leo 2026-12-02, recs 1-4) ----------

    /// The settings changed (a key, the menu bar, the Audio menu): kept for this Mac, and the click goes to the app now.
    pub(in crate::app) fn click_changed(&mut self, cx: &mut Context<Self>) {
        self.click = record::ClickPrefs::load();
        if let Some(l) = self.live() { let _ = l.set_click(&self.click); }
        self.sync_menus(cx);
        cx.notify();
    }
    /// Cue Out or Preview to Cue changed in the Audio menu: the snapshot goes again (surfed tracks to Cue only or back).
    pub(in crate::app) fn cue_changed(&mut self, cx: &mut Context<Self>) {
        let mix = self.mix.clone();
        self.on_mix(mix, &crate::mixer::MixEvent::Solo, cx);
    }
    fn change_click(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut record::ClickPrefs) -> String) {
        let mut c = record::ClickPrefs::load();
        let said = f(&mut c);
        c.save();
        self.click_changed(cx);
        self.say(said);
    }
    /// Click (keypad 7, Logic's K): the metronome on or off.
    pub(in crate::app) fn toggle_click(&mut self, cx: &mut Context<Self>) {
        self.change_click(cx, |c| { c.on = !c.on; if c.on { "Click on".into() } else { "Click off".into() } });
    }
    /// Countoff (keypad 8, Logic's Shift+K): Record counts in first.
    pub(in crate::app) fn toggle_countoff(&mut self, cx: &mut Context<Self>) {
        self.change_click(cx, |c| {
            c.count_in = !c.count_in;
            if c.count_in { format!("Countoff on: {} before Record", bars(c.count_bars)) } else { "Countoff off".into() }
        });
    }
    /// Low Latency Monitoring (Audio menu): plug-ins with latency go off while a take records.
    pub(in crate::app) fn toggle_low_latency(&mut self, cx: &mut Context<Self>) {
        self.change_click(cx, |c| { c.low_latency = !c.low_latency; format!("Low Latency Monitoring {}", if c.low_latency { "on" } else { "off" }) });
    }
    /// Punch In/Out (Cmd+Shift+P, Pro Tools' QuickPunch): the selected time becomes the punch range and it goes on;
    /// with no time selected it goes on or off.
    pub(super) fn punch_selection(&mut self, cx: &mut Context<Self>) {
        match self.range(cx).filter(|r| r.e > r.s) {
            Some(r) => { self.punch = Some((r.s / project::PPQ, r.e / project::PPQ)); self.punch_on = true; }
            None if self.punch.is_some() => self.punch_on = !self.punch_on,
            None => return self.say("Select the time to punch in and out, then Punch In/Out"),
        }
        self.say(if self.punch_on { "Punch In/Out on: Record keeps only the red range" } else { "Punch In/Out off" });
        self.sync_menus(cx);
        cx.notify();
    }
    /// The punch range to draw (beats), while it's on.
    pub(super) fn punch_ov(&self) -> Option<(f64, f64)> { self.punch.filter(|_| self.punch_on) }
}

fn bars(n: u32) -> String { if n == 1 { "1 bar".into() } else { format!("{n} bars") } }
