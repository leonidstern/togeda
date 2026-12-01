//! Session View writes (web/src/arrange/session.ts `Session`): scenes are the root MovableList `scenes` with their
//! names in the root map `sceneData`; a Session clip is a clip of kind "session" whose span names a track and a
//! scene (`{t, sc, o, n}`). Each call is one commit, so one undo step inside a `tx`. Not here yet: Scenes from
//! Sections and Session clips to the timeline (`fromSections`, `toArrangement`), `settle` (CD-35).
use super::*;
use crate::tempo::{ticks_per_bar, PPQ};
use loro::{LoroMovableList, LoroValue};

pub const LAUNCH_Q: [&str; 9] = ["none", "1/16", "1/8", "1/4", "1/2", "1", "2", "4", "8"];
/// What the launch quantize menu shows for each value.
pub fn launch_q_label(v: &str) -> &'static str {
    match v {
        "none" => "None", "1/16" => "1/16", "1/8" => "1/8", "1/4" => "1/4", "1/2" => "1/2",
        "1" => "1 Bar", "2" => "2 Bars", "4" => "4 Bars", "8" => "8 Bars", "global" => "Global", _ => "1 Bar",
    }
}
const NAME_MAX: usize = 64;
fn cut(s: &str) -> String { s.chars().take(NAME_MAX).collect() }
fn sspan(t: &str, sc: &str, o: f64, n: f64) -> LoroValue {
    lobj(vec![("t", LoroValue::from(t)), ("sc", LoroValue::from(sc)), ("o", lnum(o)), ("n", lnum(n))])
}

/// An audio clip for a slot.
#[derive(Clone, Debug)]
pub struct NewSlotClip {
    pub track: String, pub scene: String, pub blob: Option<String>, pub frames: f64, pub name: String, pub offset: f64,
    pub ch: Option<i64>, pub gain_db: f64, pub len: Option<f64>, pub r#loop: bool, pub lq: String,
    pub warp: Option<Warp>, pub wb: Option<f64>, pub wm: Vec<crate::tempo::WarpMarker>,
}
impl NewSlotClip {
    pub fn audio(track: &str, scene: &str, blob: &str, frames: f64, name: &str) -> NewSlotClip {
        NewSlotClip { track: track.into(), scene: scene.into(), blob: Some(blob.into()), frames, name: name.into(), offset: 0.0,
            ch: None, gain_db: 0.0, len: None, r#loop: true, lq: "global".into(), warp: None, wb: None, wm: vec![] }
    }
}
/// A Session clip's settings from its Clip View.
#[derive(Default, Clone, Debug)]
pub struct SlotFields { pub r#loop: Option<bool>, pub len: Option<f64>, pub lq: Option<String>, pub name: Option<String> }

impl Editor {
    fn scene_list(&self) -> LoroMovableList { self.doc.get_movable_list("scenes") }
    fn slot_clip(&self, id: &str) -> Option<SessionClip> { self.song().session.clips.iter().find(|c| c.id == id).cloned() }
    fn slot_at(&self, track: &str, scene: &str) -> Option<SessionClip> {
        let s = self.song();
        let id = s.session.slots.get(&format!("{track}/{scene}"))?;
        s.session.clips.iter().find(|c| &c.id == id).cloned()
    }
    /// True when a clip of this kind (MIDI or audio) may sit on `track`.
    pub fn slot_fits(&self, midi: bool, track: &str) -> bool {
        let s = self.song();
        find_track(&s, track).is_some_and(|t| t.midi == midi && (t.kind == "audio" || t.kind == "return") && !t.group && !t.vca)
    }

    /// A loop length for `frames` of unwarped audio at the song's tempo: whole bars, or beats under most of a bar.
    pub fn loop_length(&self, frames: f64, warp_bpm: Option<f64>) -> f64 {
        let s = self.song();
        let bpm = warp_bpm.unwrap_or(s.bpm);
        let t = frames / (60.0 / bpm / PPQ * s.rate);
        let bar = ticks_per_bar(s.sig.0, s.sig.1);
        let beat = PPQ * 4.0 / s.sig.1 as f64;
        if t >= bar * 0.75 { (t / bar).round().max(1.0) * bar } else { (t / beat).round().max(1.0) * beat }
    }

    // ---------- scenes ----------

    /// A new scene at `at` (the end when None). Returns its id.
    pub fn add_scene(&mut self, name: &str, at: Option<usize>, commit: bool) -> String {
        let id = self.new_id();
        let l = self.scene_list();
        let at = at.unwrap_or(l.len()).min(l.len());
        l.insert(at, id.as_str()).unwrap();
        self.doc.get_map("sceneData").insert(&id, lobj(vec![("name", LoroValue::from(cut(name).as_str()))])).unwrap();
        if commit { self.commit(); }
        id
    }
    pub fn rename_scene(&mut self, id: &str, name: &str) {
        self.doc.get_map("sceneData").insert(id, lobj(vec![("name", LoroValue::from(cut(name).as_str()))])).unwrap();
        self.commit();
    }
    /// Removes scenes and the clips in them. A scene holding a clip on a protected track stays, with its clips.
    pub fn delete_scenes(&mut self, ids: &[String]) {
        let clips = self.song().session.clips.clone();
        let mut gone = vec![];
        for id in ids {
            let held = clips.iter().filter(|c| &c.scene == id).map(|c| c.track.clone()).collect::<Vec<_>>();
            if !held.iter().any(|t| self.shut(t)) { gone.push(id.clone()); }
        }
        let l = self.scene_list();
        for i in (0..l.len()).rev() {
            if let Some(ValueOrContainer::Value(LoroValue::String(s))) = l.get(i) {
                if gone.iter().any(|g| g.as_str() == s.as_str()) { l.delete(i, 1).unwrap(); }
            }
        }
        let ids: Vec<String> = clips.iter().filter(|c| gone.contains(&c.scene)).map(|c| c.id.clone()).collect();
        self.delete_slot_clips(&ids, false);
        self.commit();
    }
    pub fn move_scene(&mut self, id: &str, to: usize) {
        let l = self.scene_list();
        let from = (0..l.len()).find(|&i| matches!(l.get(i), Some(ValueOrContainer::Value(LoroValue::String(s))) if s.as_str() == id));
        let Some(from) = from else { return };
        l.mov(from, to.min(l.len().saturating_sub(1))).unwrap();
        self.commit();
    }
    pub fn set_launch_q(&mut self, v: &str) {
        if !LAUNCH_Q.contains(&v) { return; }
        self.doc.get_map("meta").insert("launchQ", v).unwrap();
        self.commit();
    }
    /// The quantize a clip launches with, in ticks (0: right away).
    pub fn quant_ticks(&self, lq: &str) -> f64 {
        let s = self.song();
        let v = if lq == "global" { s.session.launch_q.as_str() } else { lq };
        if v == "none" { return 0.0; }
        if let Some(d) = v.strip_prefix("1/") { return PPQ * 4.0 / d.parse::<f64>().unwrap_or(4.0); }
        v.parse::<f64>().unwrap_or(1.0) * ticks_per_bar(s.sig.0, s.sig.1)
    }

    // ---------- clips ----------

    fn slot_raw(&mut self, track: &str, scene: &str, frames: f64, name: &str, blob: Option<&str>, offset: f64) -> String {
        let id = self.new_id();
        let m = self.doc.get_map("clips").insert_container(&id, LoroMap::new()).unwrap();
        m.insert("kind", "session").unwrap();
        m.insert("span", sspan(track, scene, offset, frames)).unwrap();
        m.insert("name", cut(name).as_str()).unwrap();
        match blob { Some(b) => m.insert("blob", b).unwrap(), None => m.insert("blob", LoroValue::Null).unwrap() }
        m.insert("gainDb", LoroValue::I64(0)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        let ct = self.next_ct();
        m.insert("ct", lnum(ct)).unwrap();
        m.insert("deleted", LoroValue::Null).unwrap();
        id
    }
    /// An audio clip in a slot of an audio track (never a MIDI track). Returns its id, or None when refused.
    pub fn add_slot_clip(&mut self, c: NewSlotClip, commit: bool) -> Option<String> {
        if self.shut(&c.track) || !self.slot_fits(false, &c.track) { return None; }
        let id = self.slot_raw(&c.track, &c.scene, c.frames, &c.name, c.blob.as_deref(), c.offset);
        let m = self.clip(&id)?;
        if let Some(ch) = c.ch { m.insert("ch", LoroValue::I64(ch)).unwrap(); }
        if !c.r#loop { m.insert("loop", false).unwrap(); }
        if let Some(w) = &c.warp { m.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
        if let Some(wb) = c.wb.filter(|b| *b != 0.0) { m.insert("wb", lnum(wb)).unwrap(); }
        for w in &c.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        if c.lq != "global" && LAUNCH_Q.contains(&c.lq.as_str()) { m.insert("lq", c.lq.as_str()).unwrap(); }
        m.insert("gainDb", lnum(c.gain_db)).unwrap();
        let warped = c.warp.as_ref().is_some_and(|w| w.on).then_some(c.wb).flatten();
        let len = c.len.filter(|l| *l > 0.0).unwrap_or_else(|| self.loop_length(c.frames, warped));
        m.insert("len", lnum(js_round(len))).unwrap();
        if commit { self.commit(); }
        Some(id)
    }
    /// A copy of Session clip `c` in another slot, as it is (audio, or MIDI with its notes and loop).
    fn copy_slot(&mut self, c: &SessionClip, track: &str, scene: &str) -> Option<String> {
        if !self.slot_fits(c.midi, track) { return None; }
        let id = self.slot_raw(track, scene, c.n, &c.name, c.blob.as_deref(), c.o);
        let m = self.clip(&id)?;
        m.insert("gainDb", lnum(c.gain_db)).unwrap();
        if let Some(ch) = c.ch { m.insert("ch", LoroValue::I64(ch)).unwrap(); }
        if !c.r#loop { m.insert("loop", false).unwrap(); }
        if c.lq != "global" { m.insert("lq", c.lq.as_str()).unwrap(); }
        if let Some(w) = &c.warp { m.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
        if let Some(wb) = c.wb.filter(|b| *b != 0.0) { m.insert("wb", lnum(wb)).unwrap(); }
        for w in &c.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        if c.midi {
            m.insert("midi", true).unwrap();
            for n in c.notes.iter().flatten() { let nid = self.new_id(); m.insert(&format!("n:{nid}"), super::clips::note_value(n)).unwrap(); }
            if let Some((a, b)) = c.ml { m.insert("ml", llist(vec![lnum(a), lnum(b)])).unwrap(); }
        }
        m.insert("len", lnum(js_round(c.len))).unwrap();
        Some(id)
    }
    /// Moves a clip to another slot, or copies it there. A clip already in that slot swaps places with a moved one
    /// (Leo 2026-10-28) and is replaced by a copy. Returns the clip now in the target slot.
    pub fn place_slot(&mut self, id: &str, track: &str, scene: &str, copy: bool) -> Option<String> {
        let c = self.slot_clip(id)?;
        if c.track == track && c.scene == scene { return None; }
        let there = self.slot_at(track, scene);
        if !self.slot_fits(c.midi, track) || self.shut(track) || (!copy && self.shut(&c.track)) { return None; }
        if let Some(t) = &there { if self.shut(&t.track) { return None; } }
        if let Some(t) = &there {
            if copy || !self.slot_fits(t.midi, &c.track) { self.delete_slot_clips(&[t.id.clone()], false); } else if let Some(m) = self.clip(&t.id) {
                m.insert("span", sspan(&c.track, &c.scene, t.o, t.n)).unwrap();
                m.insert("by", self.user.as_str()).unwrap();
            }
        }
        let out = if copy {
            match self.copy_slot(&c, track, scene) { Some(x) => x, None => { self.commit(); return None; } }
        } else {
            let m = self.clip(id)?;
            m.insert("span", sspan(track, scene, c.o, c.n)).unwrap();
            m.insert("by", self.user.as_str()).unwrap();
            id.to_string()
        };
        self.commit();
        Some(out)
    }
    /// Soft deletes (CD-24); clips on protected tracks stay.
    pub fn delete_slot_clips(&mut self, ids: &[String], commit: bool) {
        let clips = self.song().session.clips.clone();
        let now = self.now();
        for id in ids {
            let Some(c) = clips.iter().find(|c| &c.id == id) else { continue };
            if self.shut(&c.track) { continue; }
            if let Some(m) = self.clip(id) { m.insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(now))])).unwrap(); }
        }
        if commit { self.commit(); }
    }
    /// Loop, loop length (ticks), launch quantize and name, from the Clip View.
    pub fn set_slot_clip(&mut self, id: &str, f: SlotFields) {
        let Some(c) = self.slot_clip(id) else { return };
        if self.shut(&c.track) { return; }
        let Some(m) = self.clip(id) else { return };
        if let Some(l) = f.r#loop { m.insert("loop", l).unwrap(); }
        if let Some(len) = f.len.filter(|l| *l > 0.0) { m.insert("len", lnum(js_round(len))).unwrap(); }
        if let Some(q) = f.lq.filter(|q| q == "global" || LAUNCH_Q.contains(&q.as_str())) { m.insert("lq", q.as_str()).unwrap(); }
        if let Some(n) = f.name { m.insert("name", cut(&n).as_str()).unwrap(); }
        self.commit();
    }
}
