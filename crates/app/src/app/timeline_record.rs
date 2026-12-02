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
        let Some(live) = self.live() else { return self.say("Recording needs the Togeda app") };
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
        self.stop_following();
        self.rec_busy = true;
        { let mut a = live.audio.lock().unwrap(); a.recording = true; a.rec_full = false; }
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
                        if !t.want_playing { t.toggle_play(); }
                        // Over Loop Playback each time round is a pass (Live's and the web's loop recording).
                        let lp = t.looped.heard().then(|| (live.frame_of_beat(t.looped.s) as f64, live.frame_of_beat(t.looped.e) as f64));
                        t.rec = Some(Rec { track, source, from: t.view.playhead, lp });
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
        let (song, folder, user) = { let d = doc.read(cx); (d.song.clone(), d.folder(), d.user.clone()) };
        // Calibrate stays off until the take is saved (cleared when saving ends).
        // A track deleted while recording: the app still stops and keeps the take (in Audio Files).
        let gone = !song.tracks.iter().any(|t| t.id == r.track);
        let name = song.tracks.iter().find(|t| t.id == r.track).map_or_else(|| "Recording".to_string(), |t| format!("{} take {}", t.name, t.lanes.len() + 1));
        let (src, mic) = (r.source.words(&song), r.source == Source::Mic);
        self.stop_following();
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
                let scale = if song.rate > 0.0 { song.rate / live.rate as f64 } else { 1.0 };
                let tp = record::take_passes(&passes, scale, |f| live.beat_of_frame(f) * project::PPQ);
                // The info bar shows the step's name once it's saved: a take the Mac lost audio from says so there.
                let step = if got.full { "Record (the disk filled up: the take ends there)" }
                    else if got.lost { "Record (the Mac was too busy and lost some audio: try a larger Buffer Size)" } else { "Record" };
                let lanes = tl.write(step, cx, |e| e.add_takes(&r.track, &got.hash, &name, &user, &src, &tp, false)).unwrap_or_default();
                if lanes.is_empty() { tl.say("Recording not saved: the track is protected"); }
                cx.notify();
            });
        }).detach();
    }

    /// Panic (recs 28): every instrument lets go of every note and every plug-in's tail is cut; playback goes on.
    pub(in crate::app) fn panic(&mut self, _cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.say("Panic needs the Togeda app") };
        self.say(if live.panic() { "All notes off" } else { "The Togeda app isn't connected" });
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
}
