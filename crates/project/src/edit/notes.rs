//! Note edits on a MIDI clip as the agents' commands make them (model.ts editNotes without clip aliases, setMidiLoop).
use super::*;

/// A note to put: ticks from the clip's source start.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct NotePut { pub p: f64, pub t: f64, pub d: f64, pub v: f64, pub c: Option<f64>, pub r: Option<f64>, pub op: Option<Value> }

pub const NOTES_PER_CLIP_MAX: usize = 20_000;

impl Editor {
    /// Takes notes out and puts new ones in (one commit). None when the clip can't change (not MIDI, not on a MIDI
    /// track, or locked for agents when `agent`). Returns the new ids and how many locked notes it left.
    pub fn edit_notes(&mut self, clip: &str, put: &[NotePut], remove: &[String], commit: bool, agent: bool) -> Option<(Vec<String>, usize)> {
        let song = self.song();
        let c = song.clips.iter().find(|c| c.id == clip)?;
        let notes = c.notes.as_ref()?;
        let m = self.clip(clip)?;
        if !find_track(&song, &c.span.t).is_some_and(|t| t.midi) { return None; }
        if agent && c.nl { return None; }
        let mut locked = 0usize;
        let mut held = |id: &str| -> bool { let h = agent && notes.iter().any(|n| n.id == id && n.lk); if h { locked += 1; } h };
        for id in remove { if m.get(&format!("n:{id}")).is_some() && !held(id) { m.delete(&format!("n:{id}")).unwrap(); } }
        let mut ids = vec![];
        let mut count = notes.len();
        for n in put {
            let id = self.new_id();
            let Some(mut note) = crate::read::read_note(&id, &serde_json::json!([js_round(n.p), n.t.max(0.0), n.d, n.v])) else { continue };
            count += 1;
            if count > NOTES_PER_CLIP_MAX { break; }
            note.lk = false; note.off = false;
            note.c = n.c; note.r = n.r; note.op = n.op.clone();
            m.insert(&format!("n:{id}"), clips::note_value(&note)).unwrap();
            ids.push(id);
        }
        if commit { self.commit(); }
        Some((ids, locked))
    }
    /// Lock for Agents on a MIDI clip (model.ts lockClipNotes): agents leave its notes alone; people still edit them.
    pub fn lock_clip_notes(&mut self, clip: &str, on: bool, commit: bool) {
        let Some(m) = self.clip(clip) else { return };
        if !is_true(&m, "midi") { return; }
        if on { m.insert("nl", true).unwrap(); } else if m.get("nl").is_some() { m.delete("nl").unwrap(); }
        if commit { self.commit(); }
    }
    /// A MIDI clip's loop `[start, length]` in source ticks (None clears it); every Clip Alias of the clip loops alike.
    pub fn set_midi_loop(&mut self, clip: &str, lp: Option<(f64, f64)>, commit: bool) {
        let Some(m) = self.clip(clip) else { return };
        if !is_true(&m, "midi") { return; }
        for id in std::iter::once(clip.to_string()).chain(self.aliases_of(clip)) {
            let Some(m) = self.clip(&id) else { continue };
            match lp {
                Some((a, b)) if b > 0.0 => m.insert("ml", llist(vec![lnum(a.max(0.0)), lnum(b)])).unwrap(),
                _ => if m.get("ml").is_some() { m.delete("ml").unwrap() },
            }
        }
        if commit { self.commit(); }
    }
    /// An audio clip's loop `[start, length]` in source frames (Live's Loop on an audio clip; None clears it): the clip
    /// plays to the loop's end, then the loop again until its own end, so its right edge can go past the file's end.
    pub fn set_audio_loop(&mut self, clip: &str, lp: Option<(f64, f64)>, commit: bool) {
        let Some(m) = self.clip(clip) else { return };
        if is_true(&m, "midi") { return; }
        match lp {
            Some((a, n)) if n >= 1.0 => m.insert("ml", llist(vec![lnum(a.max(0.0).round()), lnum(n.round())])).unwrap(),
            _ => if m.get("ml").is_some() { m.delete("ml").unwrap() },
        }
        if commit { self.commit(); }
    }
}
