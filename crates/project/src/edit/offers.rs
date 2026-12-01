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
