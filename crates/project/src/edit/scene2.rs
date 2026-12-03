//! Session View: a MIDI clip in a slot, and Session clips onto the timeline (session.ts `addMidiClip`,
//! `toArrangement`). Scenes from Sections is built from these in the CLI.
use super::*;
use crate::tempo::PPQ;
use loro::{LoroMap, LoroValue};

const NOTES_PER_CLIP_MAX: usize = 20_000;

/// The notes a MIDI clip plays in source ticks [a, b) with its loop repeated, each starting inside and cut to b
/// (session.ts notesInRange over model.ts notesIn).
pub fn notes_in_range(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64) -> Vec<Note> {
    let mut out: Vec<Note> = vec![];
    match ml {
        None => out.extend(notes.iter().filter(|n| n.t < b && n.t + n.d > a).cloned()),
        Some((ls, ll)) => {
            if ll <= 0.0 { return out; }
            let in_loop: Vec<&Note> = notes.iter().filter(|n| n.t >= ls && n.t < ls + ll).collect();
            let mut k = ((a - ls) / ll).floor() - 1.0;
            while ls + k * ll < b {
                for n in &in_loop {
                    let t = n.t + k * ll;
                    let d = n.d.min(ls + ll - n.t);
                    if t < b && t + d > a && t >= 0.0 { out.push(Note { t, d, ..(*n).clone() }); }
                }
                k += 1.0;
            }
        }
    }
    out.into_iter().filter(|n| n.t >= a && n.t < b).map(|n| Note { d: n.d.min(b - n.t), ..n }).collect()
}

fn sspan(t: &str, sc: &str, o: f64, n: f64) -> LoroValue {
    lobj(vec![("t", LoroValue::from(t)), ("sc", LoroValue::from(sc)), ("o", lnum(o)), ("n", lnum(n))])
}

impl Editor {
    /// Source frames per tick of a MIDI clip (model.ts midiFramesPerTick: a steady 120 BPM source).
    pub fn midi_frames_per_tick(&self) -> f64 { (60.0 / 120.0 / PPQ) * self.song().rate }

    /// A MIDI clip in a slot of a MIDI track: `notes` in source ticks from 0, `ticks` long, looping over `len`.
    pub fn add_slot_midi(&mut self, track: &str, scene: &str, ticks: f64, name: &str, notes: &[Note], len: Option<f64>, commit: bool) -> Option<String> {
        if !self.slot_fits(true, track) || self.shut(track) || !(ticks > 0.0) { return None; }
        let fpt = self.midi_frames_per_tick();
        let frames = js_round(ticks * fpt).max(1.0);
        let id = self.new_id();
        let m = self.doc.get_map("clips").insert_container(&id, LoroMap::new()).unwrap();
        m.insert("kind", "session").unwrap();
        m.insert("span", sspan(track, scene, 0.0, frames)).unwrap();
        m.insert("name", name.chars().take(64).collect::<String>().as_str()).unwrap();
        m.insert("blob", LoroValue::Null).unwrap();
        m.insert("gainDb", LoroValue::I64(0)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        let ct = self.next_ct();
        m.insert("ct", lnum(ct)).unwrap();
        m.insert("deleted", LoroValue::Null).unwrap();
        m.insert("midi", true).unwrap();
        m.insert("warp", llist(vec![LoroValue::Bool(true), LoroValue::from("repitch"), LoroValue::I64(0), LoroValue::Bool(false)])).unwrap();
        m.insert("wb", LoroValue::I64(120)).unwrap();
        for n in notes.iter().take(NOTES_PER_CLIP_MAX) { let nid = self.new_id(); m.insert(&format!("n:{nid}"), super::clips::note_value(n)).unwrap(); }
        let l = len.filter(|l| *l > 0.0).unwrap_or_else(|| self.loop_length(frames, Some(120.0)));
        m.insert("len", lnum(js_round(l))).unwrap();
        if commit { self.commit(); }
        Some(id)
    }

    /// Session clips on the timeline (Bitwig's drag from the launcher): each on its own track at `tick`, one loop long, as
    /// an arrangement clip that sounds the same. What lay under them goes, as Paste does. One commit.
    pub fn to_arrangement_ids(&mut self, ids: &[String], tick: f64) -> Vec<String> {
        let song = self.song();
        let mut made: Vec<String> = vec![];
        for id in ids {
            let Some(c) = song.session.clips.iter().find(|x| &x.id == id).cloned() else { continue };
            let t = c.track.clone();
            if !self.slot_fits(c.midi, &t) || self.shut(&t) { continue; }
            let len = c.len.max(1.0);
            if let Some(ns) = &c.notes {
                let fpt = self.midi_frames_per_tick();
                let a = c.o / fpt;
                let notes: Vec<Note> = notes_in_range(ns, c.ml, a, a + len).into_iter().map(|n| Note { t: n.t - a, ..n }).collect();
                let Some(out) = self.add_midi_clip(&t, tick, len, Some(&c.name), &[], None, false) else { continue };
                let Some(cm) = self.clip(&out) else { continue };
                for n in notes.iter().take(NOTES_PER_CLIP_MAX) { let nid = self.new_id(); cm.insert(&format!("n:{nid}"), super::clips::note_value(n)).unwrap(); }
                made.push(out);
                continue;
            }
            let pseudo = Clip { id: c.id.clone(), span: Span { t: String::new(), s: 0.0, o: c.o, n: c.n }, name: c.name.clone(), blob: c.blob.clone(), ch: c.ch,
                gain_db: c.gain_db, fades: None, ct: 0.0, lane: None, warp: c.warp.clone(), wb: c.wb, wm: c.wm.clone(), gp: vec![], xf: None, pv: None, spot: false, tf: None,
                mute: false, lock: false, color: None, lg: None, xs: None, midi: false, notes: None, ml: None, nl: false, alias: None, cc: None, offers: None, offer_on: None,
                end_tick: 0.0, extra: Default::default() };
            let frames = js_round(ticks_to_src(&song, &pseudo, len, c.o)).min(c.n).max(1.0);
            let out = self.add_clip(NewClip { track: t.clone(), tick, blob: c.blob.clone(), frames, name: c.name.clone(), offset: c.o, lane: None, ch: c.ch }, false);
            let Some(cm) = self.clip(&out) else { continue };
            cm.insert("gainDb", lnum(c.gain_db)).unwrap();
            if let Some(w) = &c.warp { cm.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
            if let Some(wb) = c.wb.filter(|b| *b != 0.0) { cm.insert("wb", lnum(wb)).unwrap(); }
            for w in &c.wm { cm.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
            made.push(out);
        }
        if !made.is_empty() { self.commit(); self.clear_under_clips(&made); } // (the song reads only what is committed)
        self.commit();
        made
    }
}

impl Editor {
    /// An arrangement clip into a Session slot (Live: a clip dragged from the Arrangement into Session View), sounding the
    /// same: its audio, gain and warp, or its notes from where it starts, one clip long and looping. A clip already in
    /// that slot is replaced. Returns the new Session clip, None when the slot can't hold it (a MIDI clip on an audio
    /// track, a protected track). One commit.
    pub fn arrangement_to_slot(&mut self, id: &str, track: &str, scene: &str) -> Option<String> {
        let song = self.song();
        let c = song.clips.iter().find(|c| c.id == id)?.clone();
        if !self.slot_fits(c.midi, track) || self.shut(track) { return None; }
        let len = (c.end_tick - c.span.s).max(1.0).round();
        if let Some(old) = self.slot_at(track, scene) { self.delete_slot_clips(&[old.id], false); }
        let made = if c.midi {
            let a = c.span.o / self.midi_frames_per_tick();
            let notes: Vec<Note> = notes_in_range(c.notes.as_deref().unwrap_or(&[]), c.ml, a, a + len).into_iter()
                .filter(|n| n.t >= a && n.t < a + len).map(|n| Note { t: n.t - a, d: n.d.min(a + len - n.t), ..n }).collect();
            self.add_slot_midi(track, scene, len, &c.name, &notes, Some(len), false)
        } else {
            self.add_slot_clip(NewSlotClip {
                track: track.into(), scene: scene.into(), blob: c.blob.clone(), frames: c.span.n, name: c.name.clone(), offset: c.span.o,
                ch: c.ch, gain_db: c.gain_db, len: Some(len), r#loop: true, lq: "global".into(), warp: c.warp.clone(), wb: c.wb, wm: c.wm.clone(),
            }, false)
        };
        self.commit();
        made
    }
}
