//! MIDI from controllers (parity; web main.tsx midiTarget, beginMidiRecording, putMidiTake, captureMidi; Leo
//! 2026-11-28, pick 1). A controller plays the armed MIDI track (else the selected one): its instrument sounds
//! right away (`midiThru`), Record takes what is played while the song plays into notes and lanes, and Capture
//! MIDI (Cmd+Shift+C, Live's key) keeps the last phrase played without Record. The ring and the note making are in
//! editor_core's midi.rs; this is the window's side.
use super::Timeline;
use editor_core::midi::{self, Played};
use gpui::Context;
use project::PPQ;

/// A MIDI take being recorded.
pub struct MidiRec {
    pub track: String,
}

impl Timeline {
    /// Computer MIDI Keyboard (Cmd+K) on or off; off lets go of the notes still down.
    pub(crate) fn toggle_qwerty(&mut self, cx: &mut Context<Self>) {
        match self.qwerty.take() {
            Some(mut q) => {
                for (k, d) in q.release_all() { self.qwerty_play(&k, d, cx); }
                self.status("Computer MIDI Keyboard off");
            }
            None => {
                let q = editor_core::qwerty::Qwerty::default();
                self.status(q.line());
                self.qwerty = Some(q);
            }
        }
        self.sync_menus(cx);
        cx.notify();
    }

    /// A key with the Computer MIDI Keyboard on: the note it plays (for step input), or None. `Not` keys go on to the
    /// window's commands; the caller stops the rest.
    pub(crate) fn qwerty_down(&mut self, key: &str, cx: &mut Context<Self>) -> Option<editor_core::qwerty::Press> {
        use editor_core::qwerty::Press;
        let q = self.qwerty.as_mut()?;
        let press = q.down(key);
        let line = q.line();
        match press {
            Press::Note(d) => self.qwerty_play(key, d, cx),
            Press::Octave(_) | Press::Velocity(_) => { self.status(line); cx.notify(); }
            Press::Held | Press::Not => {}
        }
        Some(press)
    }
    /// A key let go with the keyboard on: its note off, or None when it played nothing.
    pub(crate) fn qwerty_up(&mut self, key: &str, cx: &mut Context<Self>) -> Option<[u8; 3]> {
        let d = self.qwerty.as_mut()?.up(key)?;
        self.qwerty_play(key, d, cx);
        Some(d)
    }

    /// A note from the computer keyboard, as a controller's: heard on the track the controllers play (armed, else
    /// selected), and kept for Record and Capture MIDI.
    /// Lets go of every computer-keyboard note still down (the window went behind: their key-ups go to another app).
    /// True when some were down.
    pub(crate) fn qwerty_let_go(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(q) = self.qwerty.as_mut() else { return false };
        if q.idle() { return false; }
        for (k, d) in q.release_all() { self.qwerty_play(&k, d, cx); }
        true
    }

    /// `key` is the computer key that played it (one key holds one note at a time).
    pub(in crate::app) fn qwerty_play(&mut self, key: &str, d: [u8; 3], cx: &mut Context<Self>) {
        // A note off goes to the track its key's note on went to, even when the armed or selected track changed since
        // and another key plays the same pitch elsewhere.
        let key = editor_core::qwerty::norm(key); // "semicolon" down, ";" from release_all: one name
        let on = d[0] & 0xf0 == 0x90 && d[2] > 0;
        let held = if on { None } else { self.qwerty_tracks.iter().position(|(k, _)| k == key).map(|i| self.qwerty_tracks.remove(i).1) };
        let Some(track) = held.or_else(|| self.midi_target(cx)) else {
            if d[0] & 0xf0 == 0x90 { self.status("Computer MIDI Keyboard: select or arm a MIDI track to play it"); }
            return;
        };
        if on { self.qwerty_tracks.push((key.to_string(), track.clone())); }
        let Some(l) = self.live() else { return };
        let _ = l.client.send(&applink::msg::ClientMsg::MidiNote { track, d: d.to_vec() });
        let t = l.transport();
        let pos = t.playing.then(|| l.heard_frame());
        l.midi.lock().unwrap().add_from("Computer MIDI Keyboard", Played { at: midi::now_ms(), pos, d: d.to_vec() });
    }

    /// The MIDI track a controller plays now.
    fn midi_target(&self, cx: &Context<Self>) -> Option<String> {
        let doc = self.doc.clone()?;
        let armed = self.mix.read(cx).armed.clone();
        let d = doc.read(cx);
        midi::target(&d.song, armed.as_deref(), d.selected_track.as_deref())
    }

    /// Keeps the app's instrument for the controllers on the right track (the web does it every 200 ms): asked of
    /// every frame, sent only when the track changes.
    pub(super) fn midi_thru(&mut self, cx: &Context<Self>) {
        let Some(l) = self.live() else { return };
        let track = self.midi_target(cx);
        if track != self.midi_thru {
            let _ = l.client.send(&applink::msg::ClientMsg::MidiThru { track: track.clone() });
            self.midi_thru = track;
        }
    }

    /// Native's short lead (live edits, editor_core focus.rs): the selected track, the one the controllers play and
    /// those with a plug-in window open, with every track their sound goes through. Asked of every frame, sent only
    /// when it changes (bridge `nativeFocus`).
    pub(super) fn native_focus(&mut self, cx: &Context<Self>) {
        let Some(l) = self.live() else { return };
        let Some(doc) = self.doc.clone() else { return };
        let target = self.midi_target(cx);
        let open: Vec<String> = l.windows.lock().unwrap().open_tracks().map(str::to_string).collect();
        let d = doc.read(cx);
        let touched = d.selected_track.iter().chain(target.iter()).chain(open.iter()).map(String::as_str);
        let tracks = editor_core::focus::downstream(&d.song, touched);
        if tracks != self.native_focus {
            let _ = l.client.send(&applink::msg::ClientMsg::NativeFocus { tracks: tracks.clone() });
            self.native_focus = tracks;
        }
    }

    /// Record on a MIDI track: starts a take (and the song), or stops the one recording. False when this is not
    /// a MIDI take (the audio recording goes on as before).
    pub(super) fn midi_record(&mut self, cx: &mut Context<Self>) -> bool {
        if self.midi_rec.is_some() { self.stop_midi_record(cx); return true; }
        let Some(track) = self.midi_target(cx) else { return false };
        let Some(l) = self.live() else { return false };
        self.mix.update(cx, |m, cx| m.set_armed(Some(track.clone()), cx));
        self.stop_following();
        l.midi.lock().unwrap().begin_take();
        if !self.want_playing { self.toggle_play(); }
        if !self.want_playing {
            // Notes played while stopped have no place, so the take would come out empty.
            l.midi.lock().unwrap().end_take();
            self.status("Can't record MIDI: the song didn't start playing");
            cx.notify();
            return true;
        }
        self.midi_rec = Some(MidiRec { track });
        self.status("Recording MIDI: play on your controller, then Stop");
        cx.notify();
        true
    }

    /// Stop while recording MIDI: the notes and lanes played go into the track, one Undo step ("Record MIDI").
    pub(super) fn stop_midi_record(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.midi_rec.take() else { return };
        let Some(l) = self.live() else { return };
        let end = l.beat_of_frame(l.heard_frame()) * PPQ;
        if self.want_playing { self.toggle_play(); }
        let (played, dropped) = { let mut m = l.midi.lock().unwrap(); let p = m.end_take(); (p, m.take_dropped()) };
        let evs: Vec<(f64, Vec<u8>)> = played.into_iter().filter_map(|p| Some((l.beat_of_frame(p.pos?) * PPQ, p.d))).collect();
        let last = evs.iter().map(|e| e.0).fold(end, f64::max);
        let had_notes = !evs.is_empty();
        let put = self.put_midi_take(&r.track, midi::to_take(&evs, last), "Record MIDI", cx);
        // What was played is still in the ring, so a take the track wouldn't take (gone, protected) isn't lost.
        if !put && had_notes {
            self.status("Couldn't put the MIDI take on the track. It is kept: select a MIDI track and use Capture MIDI.");
        } else if put && dropped > 0 {
            self.status(format!("Recorded MIDI, but the take was too long: {dropped} messages at its end were left out."));
        }
    }

    /// Capture MIDI (Live's, Logic's Capture as Recording): the last phrase played on the MIDI track, kept without
    /// Record. Played with the song it lands where it was played; played stopped it starts on the playhead's bar.
    pub(super) fn capture_midi(&mut self, cx: &mut Context<Self>) {
        let (Some(track), Some(l), Some(doc)) = (self.midi_target(cx), self.live(), self.doc.clone()) else {
            return self.status("Select or arm a MIDI track, play something on your controller, then Capture MIDI.");
        };
        let ph: Vec<Played> = l.midi.lock().unwrap().phrase();
        if ph.is_empty() { return self.status("Nothing played to capture: play on your controller first (through the Togeda app's MIDI)."); }
        let evs: Vec<(f64, Vec<u8>)> = if ph[0].pos.is_some() {
            ph.iter().map(|p| (l.beat_of_frame(p.pos.unwrap_or(0.0)) * PPQ, p.d.clone())).collect()
        } else {
            let song = doc.read(cx).song.clone();
            let Some(map) = song.tempo.as_ref() else { return };
            let at = self.stopped_at * PPQ;
            let start = map.tick_of_bar((map.bar_at(at) + 1e-9).floor());
            midi::place_stopped(&ph, start, map.bpm_at(start) / 60.0 / 1000.0 * PPQ)
        };
        let last = evs.iter().map(|e| e.0).fold(0.0, f64::max);
        let take = midi::to_take(&evs, last + PPQ / 4.0);
        let n = take.notes.len();
        if self.put_midi_take(&track, take, "Capture MIDI", cx) {
            l.midi.lock().unwrap().clear();
            self.status(format!("Captured {n} note{}.", if n == 1 { "" } else { "s" }));
        }
    }

    /// A take into the project as one Undo step; the new (or joined) clip is selected. False when nothing was written.
    fn put_midi_take(&mut self, track: &str, take: midi::Take, name: &str, cx: &mut Context<Self>) -> bool {
        if take.notes.is_empty() && take.cc.is_empty() { self.status("Nothing was played."); return false; }
        match self.write(name, cx, |e| midi::put_take(e, track, &take, name)).flatten() {
            Some(id) => { self.sel.replace(vec![id]); self.share_sel(cx); cx.notify(); true }
            None => { self.status("Couldn't put the take on the track (it may be protected)."); false }
        }
    }
}
