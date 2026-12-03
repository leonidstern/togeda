//! Session View writes (web/src/arrange/session.ts `Session`): scenes are the root MovableList `scenes` with their
//! names in the root map `sceneData`; a Session clip is a clip of kind "session" whose span names a track and a
//! scene (`{t, sc, o, n}`). Each call is one commit, so one undo step inside a `tx`. Two people filling one slot: `settle_slots` (CD-35).
use super::*;
use crate::tempo::{ticks_per_bar, PPQ};
use loro::{LoroMovableList, LoroValue};
use std::collections::HashSet;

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
    pub(super) fn slot_at(&self, track: &str, scene: &str) -> Option<SessionClip> {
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
    /// My clips that lost their slot to an earlier one (two people filled it at once, CD-35) move to the next free
    /// slot below on the same track, in a new scene at the end when none is free. Only the author moves a clip, so it
    /// happens once. Undo skips it (origin `found`). True when something moved.
    pub fn settle_slots(&mut self) -> bool {
        let s = self.song();
        if s.session.scenes.is_empty() { return false; }
        let mut order: Vec<String> = s.session.scenes.iter().map(|x| x.id.clone()).collect();
        let losers: Vec<SessionClip> = s.session.clips.iter()
            .filter(|c| c.by == self.user && order.contains(&c.scene) && s.session.slots.get(&format!("{}/{}", c.track, c.scene)) != Some(&c.id))
            .cloned().collect();
        if losers.is_empty() { return false; }
        let mut taken: HashSet<String> = s.session.slots.keys().cloned().collect();
        self.quiet("found", |e| {
            for c in &losers {
                let from = order.iter().position(|x| *x == c.scene).unwrap_or(0) + 1;
                let target = match order[from..].iter().find(|sc| !taken.contains(&format!("{}/{}", c.track, sc))) {
                    Some(t) => t.clone(),
                    None => { let t = e.add_scene("", None, false); order.push(t.clone()); t }
                };
                taken.insert(format!("{}/{}", c.track, target));
                if let Some(m) = e.clip(&c.id) { m.insert("span", sspan(&c.track, &target, c.o, c.n)).unwrap(); }
            }
        });
        true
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

    fn slot_raw(&mut self, track: &str, scene: &str, frames: f64, name: &str, blob: Option<&str>, offset: f64, gain_db: f64) -> String {
        let id = self.new_id();
        let m = self.doc.get_map("clips").insert_container(&id, LoroMap::new()).unwrap();
        m.insert("kind", "session").unwrap();
        m.insert("span", sspan(track, scene, offset, frames)).unwrap();
        m.insert("name", cut(name).as_str()).unwrap();
        match blob { Some(b) => m.insert("blob", b).unwrap(), None => m.insert("blob", LoroValue::Null).unwrap() }
        m.insert("gainDb", lnum(gain_db)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        let ct = self.next_slot_ct();
        m.insert("ct", lnum(ct)).unwrap();
        m.insert("deleted", LoroValue::Null).unwrap();
        id
    }
    /// An audio clip in a slot of an audio track (never a MIDI track). Returns its id, or None when refused.
    pub fn add_slot_clip(&mut self, c: NewSlotClip, commit: bool) -> Option<String> {
        if self.shut(&c.track) || !self.slot_fits(false, &c.track) { return None; }
        let id = self.slot_raw(&c.track, &c.scene, c.frames, &c.name, c.blob.as_deref(), c.offset, c.gain_db);
        let m = self.clip(&id)?;
        if let Some(ch) = c.ch { m.insert("ch", LoroValue::I64(ch)).unwrap(); }
        if !c.r#loop { m.insert("loop", false).unwrap(); }
        if let Some(w) = &c.warp { m.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
        if let Some(wb) = c.wb.filter(|b| *b != 0.0) { m.insert("wb", lnum(wb)).unwrap(); }
        for w in &c.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        if c.lq != "global" && LAUNCH_Q.contains(&c.lq.as_str()) { m.insert("lq", c.lq.as_str()).unwrap(); }
        let warped = c.warp.as_ref().is_some_and(|w| w.on).then_some(c.wb).flatten();
        let len = c.len.filter(|l| *l > 0.0).unwrap_or_else(|| self.loop_length(c.frames, warped));
        m.insert("len", lnum(js_round(len))).unwrap();
        if commit { self.commit(); }
        Some(id)
    }
    /// A copy of Session clip `c` in another slot, as it is (audio, or MIDI with its notes and loop).
    pub(super) fn copy_slot(&mut self, c: &SessionClip, track: &str, scene: &str) -> Option<String> {
        if !self.slot_fits(c.midi, track) { return None; }
        let id = self.slot_raw(track, scene, c.n, &c.name, c.blob.as_deref(), c.o, c.gain_db);
        let m = self.clip(&id)?;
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
    /// Files dropped on a slot (sessionActions.ts placeItems): each goes into the slot, then the slots below on the
    /// same track (Live), adding scenes as needed; a clip already there is replaced. `items`: (hash, frames, name).
    /// The files join Project Audio. Returns the new clips (none on a MIDI or protected track).
    pub fn place_files(&mut self, track: &str, scene: Option<&str>, items: &[(String, f64, String)]) -> Vec<String> {
        let mut out = vec![];
        if items.is_empty() || self.shut(track) || !self.slot_fits(false, track) { return out; }
        let mut order: Vec<String> = self.song().session.scenes.iter().map(|s| s.id.clone()).collect();
        let mut at = scene.and_then(|s| order.iter().position(|x| x == s)).unwrap_or(order.len());
        for (hash, frames, name) in items {
            if *frames <= 0.0 { continue; }
            self.add_file(hash, name, *frames, None, false);
            let sc = match order.get(at) { Some(s) => s.clone(), None => { let id = self.add_scene("", Some(order.len()), false); order.push(id.clone()); id } };
            if let Some(t) = self.slot_at(track, &sc) { self.delete_slot_clips(&[t.id], false); }
            if let Some(id) = self.add_slot_clip(NewSlotClip::audio(track, &sc, hash, *frames, name), false) { out.push(id); }
            at += 1;
        }
        self.commit();
        out
    }
    /// Duplicate to Slot Below (sessionActions.ts duplicateDown): a copy in the next scene's slot, adding a scene at
    /// the end when the clip is in the last one. Returns the copy.
    pub fn duplicate_slot_down(&mut self, id: &str) -> Option<String> {
        let c = self.slot_clip(id)?;
        let order: Vec<String> = self.song().session.scenes.iter().map(|s| s.id.clone()).collect();
        let i = order.iter().position(|s| *s == c.scene)?;
        let next = match order.get(i + 1) { Some(s) => s.clone(), None => self.add_scene("", Some(order.len()), false) };
        self.place_slot(id, &c.track, &next, true)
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

    // ---------- scenes from the timeline, clips to it ----------

    /// A MIDI clip in a slot of a MIDI track, with whole notes (chance, ops and locks kept). Returns its id.
    fn add_midi_slot(&mut self, track: &str, scene: &str, ticks: f64, name: &str, notes: &[Note], len: f64) -> Option<String> {
        if self.shut(track) || !self.slot_fits(true, track) || !(ticks > 0.0) { return None; }
        let fpt = midi_fpt(self.song().rate);
        let id = self.slot_raw(track, scene, (ticks * fpt).round().max(1.0), name, None, 0.0, 0.0);
        let m = self.clip(&id)?;
        m.insert("midi", true).unwrap();
        m.insert("warp", llist(vec![LoroValue::Bool(true), LoroValue::from("repitch"), LoroValue::I64(0), LoroValue::Bool(false)])).unwrap();
        m.insert("wb", LoroValue::I64(120)).unwrap();
        for n in notes.iter().take(NOTES_MAX) { let nid = self.new_id(); m.insert(&format!("n:{nid}"), super::clips::note_value(n)).unwrap(); }
        m.insert("len", lnum(js_round(len))).unwrap();
        Some(id)
    }

    /// Scenes from Sections (session.ts fromSections): a scene per section, named after it, with each track's clip
    /// that plays longest there (the comp's take on a track with takes; MIDI clips with the notes heard there) cut to
    /// the section; the loop is the section's length. Returns how many scenes it made. One commit.
    pub fn scenes_from_sections(&mut self) -> usize {
        let song = self.song();
        let end = song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max);
        let mut made = 0;
        for sec in &song.sections {
            let (s0, e0) = (sec.start, sec.end.unwrap_or(f64::INFINITY).min(end));
            if e0 <= s0 { continue; }
            let name = if sec.key == "all" { "Whole Project" } else { sec.name.as_str() };
            let scene = self.add_scene(name, None, false);
            made += 1;
            for t in &song.tracks {
                if !holds_clips(Some(t)) { continue; }
                // What plays on this track in the section: the comp's pieces with takes, else its own clips.
                let parts: Vec<(&Clip, f64, f64)> = if t.lanes.is_empty() {
                    song.clips.iter().filter(|c| c.span.t == t.id && c.lane.as_deref().is_none_or(str::is_empty))
                        .map(|c| (&**c, s0.max(c.span.s), e0.min(c.end_tick))).collect()
                } else {
                    // A plan piece with lane "" plays no take (model.ts compPieces matches lanes exactly).
                    let mut v: Vec<(&Clip, f64, f64)> = Self::comp_plan(&song, t).into_iter().flat_map(|(ps, pe, lane)| {
                        song.clips.iter().filter(move |c| c.span.t == t.id && c.lane.as_deref() == Some(lane.as_str()))
                            .map(move |c| (&**c, ps.max(c.span.s).max(s0), pe.min(c.end_tick).min(e0)))
                    }).collect();
                    v.sort_by(|a, b| a.1.total_cmp(&b.1));
                    v
                };
                // The longest; on a tie the first (a stable sort in the page).
                let mut best: Option<(&Clip, f64, f64)> = None;
                for &p in parts.iter().filter(|p| p.2 > p.1) { if best.is_none_or(|b| p.2 - p.1 > b.2 - b.1) { best = Some(p); } }
                let Some((c, bs, be)) = best else { continue };
                if let Some(ns) = &c.notes {
                    if !t.midi { continue; }
                    let fpt = midi_fpt(song.rate);
                    let a = bs - c.span.s + c.span.o / fpt;
                    let b = a + (be - bs);
                    let notes: Vec<Note> = notes_in(ns, c.ml, a, b).into_iter().filter(|n| n.t >= a && n.t < b)
                        .map(|n| Note { t: n.t - a + (bs - s0), d: n.d.min(b - n.t), ..n }).collect();
                    let nm = if c.name.is_empty() { t.name.clone() } else { c.name.clone() };
                    self.add_midi_slot(&t.id, &scene, e0 - s0, &nm, &notes, e0 - s0);
                    continue;
                }
                if t.midi { continue; }
                // Spans are source frames: a warped clip's ticks map through its own tempo.
                let o = c.span.o + ticks_to_src(&song, c, bs - c.span.s, c.span.o);
                let n = ticks_to_src(&song, c, be - bs, o).min(c.span.o + c.span.n - o);
                if n <= 0.0 { continue; }
                self.add_slot_clip(NewSlotClip {
                    track: t.id.clone(), scene: scene.clone(), blob: c.blob.clone(), frames: n,
                    name: if c.name.is_empty() { t.name.clone() } else { c.name.clone() }, offset: o, ch: c.ch, gain_db: c.gain_db,
                    len: Some(e0 - s0), r#loop: true, lq: "global".into(), warp: c.warp.clone(), wb: c.wb, wm: c.wm.clone(),
                }, false);
            }
        }
        if made > 0 { self.commit(); }
        made
    }

    /// A scene's clips in track order (session.ts sceneClips).
    pub fn scene_clips(&self, scene: &str) -> Vec<String> {
        let s = self.song();
        let mut out: Vec<(usize, String)> = s.session.clips.iter().filter(|c| c.scene == scene && s.session.slots.get(&format!("{}/{}", c.track, c.scene)) == Some(&c.id))
            .filter_map(|c| s.tracks.iter().position(|t| t.id == c.track).map(|i| (i, c.id.clone()))).collect();
        out.sort();
        out.into_iter().map(|(_, id)| id).collect()
    }

    /// Session clips onto the timeline at `tick` (session.ts toArrangement, Bitwig's drag from the launcher): each on
    /// `track` or its own, one loop long (audio shorter than its loop stays as long as its audio), sounding the same
    /// (gain, warp, notes). What lay under them goes, as Paste does. Returns the new clips' ids. One commit.
    pub fn to_arrangement(&mut self, clips: &[(String, Option<String>)], tick: f64) -> Vec<String> {
        let song = self.song();
        let tick = tick.max(0.0).round();
        let mut made = vec![];
        for (id, track) in clips {
            let Some(c) = song.session.clips.iter().find(|c| &c.id == id) else { continue };
            let fits = |t: &str| find_track(&song, t).is_some_and(|tr| holds_clips(Some(tr)) && tr.midi == c.midi);
            let t = match track { Some(t) if fits(t) => t.clone(), _ => c.track.clone() };
            if !fits(&t) || self.shut(&t) { continue; }
            let len = c.len.max(1.0);
            if c.midi {
                let fpt = midi_fpt(song.rate);
                let a = c.o / fpt;
                let notes: Vec<Note> = notes_in(c.notes.as_deref().unwrap_or(&[]), c.ml, a, a + len).into_iter().filter(|n| n.t >= a && n.t < a + len)
                    .map(|n| Note { t: n.t - a, d: n.d.min(a + len - n.t), ..n }).collect();
                let Some(out) = self.add_midi_clip(&t, tick, len, Some(&c.name), &[], None, false) else { continue };
                let Some(m) = self.clip(&out) else { continue };
                // Written here: chance, velocity range, ops and locks go along.
                for n in notes.iter().take(NOTES_MAX) { let nid = self.new_id(); m.insert(&format!("n:{nid}"), super::clips::note_value(n)).unwrap(); }
                made.push(out);
                continue;
            }
            let frames = c.n.min(slot_ticks_to_src(&song, c, len)).max(1.0);
            let out = self.add_clip(NewClip { track: t.clone(), tick, blob: c.blob.clone(), frames, name: c.name.clone(), offset: c.o, lane: None, ch: c.ch }, false);
            let Some(m) = self.clip(&out) else { continue };
            m.insert("gainDb", lnum(c.gain_db)).unwrap();
            if let Some(w) = &c.warp { m.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
            if let Some(wb) = c.wb.filter(|b| *b != 0.0) { m.insert("wb", lnum(wb)).unwrap(); }
            for w in &c.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
            made.push(out);
        }
        if !made.is_empty() { self.touch(); self.clear_under_clips(&made); }
        self.commit();
        made
    }
}

const NOTES_MAX: usize = 20_000;
/// Source frames `ticks` of a Session clip last from its offset: through its warp markers, else at the song's first
/// tempo (a Session clip has no place on the timeline; model.ts ticksToSrc with no span start).
fn slot_ticks_to_src(s: &Song, c: &SessionClip, ticks: f64) -> f64 {
    let warped = c.warp.as_ref().is_some_and(|w| w.on) && c.wb.is_some_and(|b| b != 0.0);
    if warped { let w = crate::tempo::WarpMap::new(&c.wm, c.wb.unwrap(), s.rate); return js_round(w.frame(w.beat(c.o) + ticks / PPQ) - c.o); }
    js_round(ticks * 60.0 / map_of(s).bpm_at(0.0) / PPQ * s.rate)
}
/// Source frames per tick of a MIDI clip (its steady 120 BPM source).
fn midi_fpt(rate: f64) -> f64 { 60.0 / 120.0 / PPQ * rate }

/// A clip's notes in source ticks [a, b), its loop (`ml`) repeated (model.ts notesIn, without the pass).
pub fn notes_in(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64) -> Vec<Note> { notes_in_max(notes, ml, a, b, usize::MAX) }

/// `notes_in`, stopping at `max` notes (drawing keeps a budget; playback takes them all).
pub fn notes_in_max(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64, max: usize) -> Vec<Note> {
    notes_in_pass_max(notes, ml, a, b, max).into_iter().map(|x| x.0).collect()
}

/// model.ts notesIn: the same, each note with the loop pass it belongs to (0 without a loop).
pub fn notes_in_pass(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64) -> Vec<(Note, usize)> { notes_in_pass_max(notes, ml, a, b, usize::MAX) }

fn notes_in_pass_max(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64, max: usize) -> Vec<(Note, usize)> {
    let Some((ls, ll)) = ml else { return notes.iter().filter(|n| n.t < b && n.t + n.d > a).take(max).map(|n| (n.clone(), 0)).collect() };
    let mut out = vec![];
    if ll <= 0.0 { return out; }
    let inside: Vec<&Note> = notes.iter().filter(|n| n.t >= ls && n.t < ls + ll).collect();
    if inside.is_empty() { return out; }
    let mut k = ((a - ls) / ll).floor() - 1.0;
    // A project file can hold a tiny loop over a long clip: at most 65,536 passes (a 16th over 1,024 bars is 16,384).
    // Counted apart from k: past 2^53 a float k stops moving.
    let mut passes = 0;
    while ls + k * ll < b && passes < 65_536 && out.len() < max {
        for n in &inside {
            let (t, d) = (n.t + k * ll, n.d.min(ls + ll - n.t));
            if t < b && t + d > a && t >= 0.0 && out.len() < max { out.push((Note { t, d, ..(*n).clone() }, k.max(0.0) as usize)); }
        }
        k += 1.0;
        passes += 1;
    }
    out
}

/// model.ts playedIn: the notes heard in [a, b), loop repeated and note ops applied (repeats, first/later,
/// recurrence). One copy for the engine's snapshot and the CLI.
pub fn played_in(notes: &[Note], ml: Option<(f64, f64)>, a: f64, b: f64) -> Vec<Note> {
    use serde_json::Value;
    let mut out = vec![];
    for (n, pass) in notes_in_pass(notes, ml, a, b) {
        let op = n.op.as_ref();
        let oc = op.and_then(|o| o.get("oc")).and_then(Value::as_str);
        if oc == Some("first") && pass > 0 { continue; }
        if oc == Some("later") && pass == 0 { continue; }
        if let Some(rec) = op.and_then(|o| o.get("rec")).and_then(Value::as_array) {
            // Read as numbers: the note's read keeps them as floats (2.0), which as_i64 refuses.
            let int = |v: Option<&Value>| v.and_then(Value::as_f64).map(|x| x as i64);
            let (k, bits) = (int(rec.first()).unwrap_or(1).max(1), int(rec.get(1)).unwrap_or(0));
            if (bits >> (pass as i64 % k)) & 1 == 0 { continue; }
        }
        let rp = op.and_then(|o| o.get("rp")).and_then(Value::as_f64).unwrap_or(0.0);
        if rp < 2.0 { out.push(n); continue; }
        let k = rp as i64;
        let e = 2f64.powf(-op.and_then(|o| o.get("rc")).and_then(Value::as_f64).unwrap_or(0.0));
        let at = |i: i64| n.t + js_round(n.d * (i as f64 / k as f64).powf(e));
        for i in 0..k {
            let (t, d) = (at(i), (at(i + 1) - at(i)).max(1.0));
            if t < b && t + d > a { out.push(Note { id: format!("{}~{i}", n.id), t, d, ..n.clone() }); }
        }
    }
    out
}
