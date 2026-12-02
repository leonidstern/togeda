//! Sound options (model.ts setSlotOffers, setClipOffers, setOfferAudio; web/src/arrange/offers.ts): other sounds an
//! agent offered for one place, kept as a list value on a clip (`offers`, `offerOn`) or on a plug-in slot (`offers`,
//! `padOn`). The offers are the checked JSON the reader gives.
use super::*;

/// What a clip plays once one of its offered sounds is put in (offers.ts `clipAudioFor`).
#[derive(Clone, Debug)]
pub struct OfferAudio {
    pub id: String, pub blob: String, pub o: f64, pub n: f64, pub wb: Option<f64>, pub ch: Option<i64>,
    pub wm: Vec<(f64, f64)>, pub gain_db: f64,
}

impl Editor {
    /// The sounds offered for a slot (and a kit's pads); None takes them all off. No commit.
    pub fn set_slot_offers(&mut self, track: &str, key: &str, list: Option<&[Value]>) -> bool {
        if self.shut(track) { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        match list {
            Some(l) if !l.is_empty() => { m.insert("offers", llist(l.iter().map(lv).collect())).unwrap(); }
            _ => { m.delete("offers").unwrap(); m.delete("padOn").unwrap(); }
        }
        self.touch();
        true
    }
    /// The audio offered for a clip, the original first; None takes them off.
    pub fn set_clip_offers(&mut self, clip: &str, list: Option<&[Value]>) -> bool {
        if self.free(&[clip.to_string()]).is_empty() { return false; }
        let Some(m) = self.clip(clip) else { return false };
        match list {
            Some(l) if !l.is_empty() => { m.insert("offers", llist(l.iter().map(lv).collect())).unwrap(); }
            _ => { m.delete("offers").unwrap(); m.delete("offerOn").unwrap(); }
        }
        self.commit();
        true
    }
    /// A clip plays one of its offered sounds: its file, where in it, tempo, channel, markers and gain; its place,
    /// length on the timeline, fades and name stay. No commit.
    pub fn set_offer_audio(&mut self, clip: &str, f: &OfferAudio) {
        if self.free(&[clip.to_string()]).is_empty() { return; }
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == clip).cloned() else { return };
        let Some(m) = self.clip(clip) else { return };
        if self.shut(&c.span.t) { return; }
        self.keep_takes(&[clip.to_string()]);
        m.insert("blob", f.blob.as_str()).unwrap();
        match f.ch { None => { m.delete("ch").unwrap(); } Some(ch) => { m.insert("ch", LoroValue::I64(ch)).unwrap(); } }
        if let Some(wb) = f.wb { m.insert("wb", lnum(wb)).unwrap(); }
        let keep: Vec<String> = f.wm.iter().map(|w| format!("wm:{}", w.0)).collect();
        for k in m.keys().map(|k| k.to_string()).collect::<Vec<_>>() { if k.starts_with("wm:") && !keep.contains(&k) { m.delete(&k).unwrap(); } }
        for (k, w) in keep.iter().zip(&f.wm) { m.insert(k, lnum(w.1)).unwrap(); }
        m.insert("gainDb", lnum(f.gain_db)).unwrap();
        let span = Span { o: js_round(f.o).max(0.0), n: js_round(f.n).max(1.0), ..c.span.clone() };
        m.insert("span", self.stored(clip, &span)).unwrap();
        m.insert("offerOn", f.id.as_str()).unwrap();
        self.touch();
    }
}

impl Editor {
    /// A slot's preset reference and its Before surfing (model.ts `setSurfed`). `reference` None takes the preset
    /// line off; `was`: Keep leaves what is there, Clear removes it, Set writes it. The reference's base keeps no
    /// parameter lists (`info` null), as the page wrote it. No commit.
    pub fn set_surfed(&mut self, track: &str, key: &str, reference: Option<&Value>, was: Was<'_>) -> bool {
        if self.shut(track) { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        match reference {
            Some(r) => {
                let mut r = r.clone();
                if let Some(slots) = r.pointer_mut("/base/slots").and_then(Value::as_array_mut) {
                    for s in slots { if let Some(o) = s.as_object_mut() { o.insert("info".into(), Value::Null); } }
                }
                m.insert("preset", lv(&r)).unwrap();
            }
            None => { if m.get("preset").is_some() { m.delete("preset").unwrap(); } }
        }
        match was {
            Was::Keep => {}
            Was::Clear => { if m.get("was").is_some() { m.delete("was").unwrap(); } }
            Was::Set(w) => { m.insert("was", lv(w)).unwrap(); }
        }
        self.touch();
        true
    }
    /// A kit's pad muted or soloed (model.ts `setPadSwitch`), for everyone. False when nothing changes.
    pub fn set_pad_switch(&mut self, track: &str, key: &str, pad: i64, solo: bool, on: bool) -> bool {
        if self.shut(track) { return false; }
        let Some(d) = self.fx_node(track) else { return false };
        let Some(m) = Self::fx_map(&d, key) else { return false };
        let Some(slot) = Self::chain(&d).into_iter().find(|s| s.key == key) else { return false };
        let Some(pads) = slot.pads else { return false };
        let mut now: Vec<i64> = if solo { pads.solo } else { pads.mute };
        if on == now.contains(&pad) { return false; }
        if on { now.push(pad); } else { now.retain(|p| *p != pad); }
        now.sort_unstable();
        m.insert(if solo { "padSolo" } else { "padMute" }, llist(now.into_iter().map(LoroValue::I64).collect())).unwrap();
        self.commit();
        true
    }
    /// Which offered sound a kit's pad plays (model.ts `setPadOn`); None puts the pad back. No commit.
    pub fn set_pad_on(&mut self, track: &str, key: &str, pad: i64, id: Option<&str>) {
        let Some(d) = self.fx_node(track) else { return };
        let Some(m) = Self::fx_map(&d, key) else { return };
        let mut on = Self::chain(&d).into_iter().find(|s| s.key == key).and_then(|s| s.pad_on).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        match id { Some(i) => { on.insert(pad.to_string(), Value::String(i.into())); } None => { on.remove(&pad.to_string()); } }
        m.insert("padOn", lv(&Value::Object(on))).unwrap();
        self.touch();
    }
    /// The gain a kit's pad was made with (`kitFrom`'s 5th value), so Update Kit keeps a level set on the card. No commit.
    pub fn set_kit_from_gain(&mut self, track: &str, pad: i64, db: f64) {
        let Some(mut from) = self.song().tracks.iter().find(|t| t.id == track).map(|t| t.kit_from.clone()) else { return };
        let Some(k) = from.iter_mut().find(|k| k.get("key").and_then(Value::as_i64) == Some(pad)) else { return };
        k["gainDb"] = Value::from(db);
        self.set_kit_from(track, &from);
    }
    /// A kit's sources (`kitFrom`, as the reader gives them: key, track, tick, frames, gainDb, name, hash). No commit.
    pub fn set_kit_from(&mut self, track: &str, from: &[Value]) {
        let Some(node) = self.fx_node(track) else { return };
        let list: Vec<LoroValue> = from.iter().map(|k| {
            let g = |n: &str| k.get(n).cloned().unwrap_or(Value::Null);
            lv(&Value::Array(vec![g("key"), g("track"), g("tick"), g("frames"), g("gainDb"), g("name"), g("hash")]))
        }).collect();
        node.insert("kitFrom", llist(list)).unwrap();
        self.touch();
    }
}

/// What a surf does to a slot's Before surfing.
#[derive(Clone, Copy, Debug)]
pub enum Was<'a> { Keep, Clear, Set(&'a Value) }
