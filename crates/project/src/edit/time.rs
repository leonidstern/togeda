//! Sections (markers), tempo and signature edits (model.ts addMarker, setMarker, setTempo, editTempo, editSigs).
use super::*;
use loro::LoroValue;

#[derive(Default, Clone)]
pub struct TempoPut { pub id: Option<String>, pub tick: Option<f64>, pub bpm: Option<f64>, pub ramp: Option<bool> }

fn js_num(f: f64) -> String { format!("{f}") }
/// TempoMap.sig(): a short text that changes whenever the map does.
pub fn map_text(m: &TempoMap) -> String {
    format!("{}|{}|{}/{}|{}", js_num(m.bpm0),
        m.points.iter().map(|p| format!("{}:{}{}", js_num(p.tick), js_num(p.bpm), if p.ramp { "r" } else { "" })).collect::<Vec<_>>().join(","),
        m.sig0.0, m.sig0.1, m.sigs.iter().map(|s| format!("{}:{}/{}", js_num(s.bar), s.n, s.d)).collect::<Vec<_>>().join(","))
}
/// model.ts mapHash: FNV-1a over the text's UTF-16 units, base 36.
pub fn map_hash(m: &TempoMap) -> String {
    let mut h: u32 = 0x811c9dc5;
    for u in map_text(m).encode_utf16() { h = (h ^ u as u32).wrapping_mul(0x01000193); }
    let mut n = h as u64;
    if n == 0 { return "0".into(); }
    let mut s = vec![];
    while n > 0 { s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]); n /= 36; }
    s.reverse();
    String::from_utf8(s).unwrap()
}

impl Editor {
    pub fn put_marker(&mut self, id: &str, tick: f64, name: &str) -> LoroMap {
        let m = self.doc.get_map("markers").insert_container(id, LoroMap::new()).unwrap();
        m.insert("tick", lnum(tick - self.shift_of(id))).unwrap();
        m.insert("name", name).unwrap();
        m
    }
    pub fn add_marker(&mut self, tick: f64, name: &str) -> String {
        let id = self.new_id();
        let tick = js_round(tick);
        let song = self.song();
        let split = song.sections.iter().find(|x| tick >= x.start && tick < x.end.unwrap_or(f64::INFINITY));
        let keys: Vec<String> = if split.is_some_and(|s| s.key == "all") { vec![id.clone(), "start".into()] } else { vec![id.clone()] };
        self.put_marker(&id, tick, name);
        if let Some(sp) = split {
            for t in &song.tracks {
                let lane = if t.lanes.is_empty() { None } else { t.comp.get(&sp.key) };
                if let (Some(lane), Some(n)) = (lane, self.node(&t.id)) { for k in &keys { self.data(n).insert(&format!("comp:{k}"), lane.as_str()).unwrap(); } }
            }
        }
        self.commit();
        id
    }
    /// Locks sections to their time, or back to their bars.
    pub fn set_marker_lock(&mut self, ids: &[String], lock: bool) {
        let song = self.song();
        for id in ids {
            match self.doc.get_map("markers").get(id) {
                Some(ValueOrContainer::Container(Container::Map(v))) => { v.insert("lock", lock).unwrap(); }
                _ => if let Some(m) = song.markers.iter().find(|x| &x.id == id) { let v = self.put_marker(id, m.tick, &m.name); v.insert("lock", lock).unwrap(); }
            }
        }
        self.commit();
    }
    /// A section's place, name or color (`color` Some(None): the standard one).
    pub fn set_marker(&mut self, id: &str, tick: Option<f64>, name: Option<&str>, color: Option<Option<f64>>) {
        let song = self.song();
        let Some(m) = song.markers.iter().find(|x| x.id == id) else { return };
        let v = match self.doc.get_map("markers").get(id) {
            Some(ValueOrContainer::Container(Container::Map(v))) => v,
            _ => self.put_marker(id, js_round(tick.unwrap_or(m.tick)), name.unwrap_or(&m.name)),
        };
        // Only the fields that changed: a rename and a move by two people both stay.
        if let Some(t) = tick { v.insert("tick", lnum(js_round(t) - self.shift_of(id))).unwrap(); }
        if let Some(n) = name { v.insert("name", n).unwrap(); }
        match color { Some(None) => v.delete("color").unwrap(), Some(Some(c)) => v.insert("color", lnum(c)).unwrap(), None => {} }
        self.commit();
    }
    pub(super) fn move_marker(&mut self, id: &str, tick: f64, name: &str) {
        match self.doc.get_map("markers").get(id) {
            Some(ValueOrContainer::Container(Container::Map(v))) => { v.insert("tick", lnum(js_round(tick) - self.shift_of(id))).unwrap(); }
            _ => { self.put_marker(id, tick, name); }
        }
    }
    pub fn delete_marker(&mut self, id: &str) { self.doc.get_map("markers").delete(id).unwrap(); self.commit(); }

    // ---------- tempo and signature ----------

    /// The time signature (n beats of 1/d). Clips keep their times; bars follow.
    pub fn set_sig(&mut self, n: u32, d: u32) {
        if self.shut("tempo") { return; }
        self.doc.get_map("meta").insert("sig", llist(vec![lnum((n as f64).round().clamp(1.0, 32.0)), LoroValue::I64(d as i64)])).unwrap();
        self.commit();
    }
    /// The tempo at tick `at`: the tempo point in force there, or the project's tempo before the first.
    pub fn set_tempo(&mut self, bpm: f64, at: f64) {
        if self.shut("tempo") { return; }
        let next = bpm.clamp(crate::tempo::MIN_BPM, crate::tempo::MAX_BPM);
        let song = self.song();
        let p = map_of(&song).points.iter().filter(|x| x.tick <= at).last().cloned();
        if let Some(p) = p { let _ = self.edit_tempo(&[TempoPut { id: Some(p.id), bpm: Some(next), ..Default::default() }], &[]); return; }
        if next == song.bpm { return; }
        self.retempo(|e| { e.doc.get_map("meta").insert("bpm", lnum(next)).unwrap(); });
    }
    /// Adds, moves or changes tempo points and removes others, keeping what keeps its time there. Returns the new ids.
    pub fn edit_tempo(&mut self, put: &[TempoPut], remove: &[String]) -> Result<Vec<String>> {
        if self.shut("tempo") { return Ok(vec![]); }
        let song = self.song();
        let map = map_of(&song).clone();
        for e in put { if e.id.is_none() && !e.tick.is_some_and(f64::is_finite) { return Err(anyhow!("A new tempo point needs a tick.")); } }
        let mut made = vec![];
        self.retempo(|ed| {
            let tm = ed.doc.get_map("tempo");
            for id in remove { tm.delete(id).unwrap(); }
            for e in put {
                let was = e.id.as_ref().and_then(|id| map.points.iter().find(|p| &p.id == id));
                if e.id.is_some() && was.is_none() { continue; }
                let tick = js_round(e.tick.or(was.map(|w| w.tick)).unwrap()).max(1.0);
                let bpm = e.bpm.or(was.map(|w| w.bpm)).unwrap_or_else(|| map.bpm_at(tick)).clamp(crate::tempo::MIN_BPM, crate::tempo::MAX_BPM);
                let id = e.id.clone().unwrap_or_else(|| ed.new_id());
                let ramp = e.ramp.or(was.map(|w| w.ramp)).unwrap_or(false);
                tm.insert(&id, llist(vec![lnum(tick), lnum(js_round(bpm * 100.0) / 100.0), LoroValue::I64(ramp as i64)])).unwrap();
                if e.id.is_none() { made.push(id); }
            }
        });
        Ok(made)
    }
    /// Time signature changes: put (id?, bar, n, d), remove ids.
    pub fn edit_sigs(&mut self, put: &[(Option<String>, f64, f64, u32)], remove: &[String]) {
        if self.shut("tempo") { return; }
        let sm = self.doc.get_map("sigs");
        for id in remove { sm.delete(id).unwrap(); }
        for (id, bar, n, d) in put {
            // One change per bar: a new one on a bar that has one replaces it.
            self.touch();
            let song = self.song();
            if let Some(same) = map_of(&song).sigs.iter().find(|x| x.bar == *bar && Some(&x.id) != id.as_ref()) { sm.delete(&same.id).unwrap(); }
            let key = id.clone().unwrap_or_else(|| self.new_id());
            sm.insert(&key, llist(vec![lnum(js_round(*bar).max(1.0)), lnum(js_round(*n).clamp(1.0, 32.0)), LoroValue::I64(*d as i64)])).unwrap();
        }
        self.commit();
    }
    /// Runs a tempo edit, then moves what keeps its time to the same time under the new map. Commits.
    fn retempo(&mut self, edit: impl FnOnce(&mut Editor)) {
        // Nothing pending before the edit: the read after it takes only the roots a tempo edit writes.
        let clean = self.doc.get_pending_txn_len() == 0;
        let old = map_of(&self.song()).clone();
        edit(self);
        self.touch();
        let next = map_of(&self.song_after(clean.then_some(&["meta", "tempo"]))).clone();
        if map_text(&next) != map_text(&old) { self.keep_times(&old, &next); }
        self.commit();
    }
    /// After a tempo change: moves what keeps its time (Time tracks' clips, take copies and automation, spotted clips,
    /// locked sections, and comments on a Time track or, with a picture, all of them; model.ts keepTimes).
    fn keep_times(&mut self, old: &TempoMap, next: &TempoMap) {
        let song = self.song();
        let to = |t: f64| js_round(next.tick_at(old.frame_at(t))).max(0.0);
        let (hash, old_hash) = (map_hash(next), map_hash(old));
        let guide = song.picture.guide.clone();
        let timed: std::collections::HashSet<String> = song.tracks.iter().filter(|t| t.timebase == "time" || Some(&t.id) == guide.as_ref()).map(|t| t.id.clone()).collect();
        for c in &song.clips {
            if !c.spot && !timed.contains(&c.span.t) { continue; }
            let f = match &c.tf { Some((s, f, h)) if *s == c.span.s && *h == old_hash => *f, _ => js_round(old.frame_at(c.span.s)) };
            let s = js_round(next.tick_at(f)).max(0.0);
            if let Some(m) = self.clip(&c.id) {
                m.insert("span", self.stored(&c.id, &Span { s, ..c.span.clone() })).unwrap();
                m.insert("tf", llist(vec![lnum(s), lnum(f.max(0.0)), LoroValue::from(hash.as_str())])).unwrap();
            }
        }
        for t in &song.tracks {
            if !timed.contains(&t.id) { continue; }
            let Some(n) = self.node(&t.id) else { continue };
            for c in &t.comps {
                self.data(n).insert(&format!("cmp:{}", c.id), lobj(vec![("s", lnum(to(c.s))), ("e", lnum(to(c.e))), ("lane", LoroValue::from(c.lane.as_str())), ("at", lnum(c.at))])).unwrap();
            }
        }
        // Written ranges are settled against the old timeline first: moved points must not land inside a range that
        // never covered them.
        if !timed.is_empty() {
            self.settle_auto_all();
            let pts = self.doc.get_map("autoPts");
            for id in pts.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
                let Some(ValueOrContainer::Value(LoroValue::List(p))) = pts.get(&id) else { continue };
                let (Some(LoroValue::String(lane)), Some(at)) = (p.first(), p.get(1).and_then(|x| match x { LoroValue::I64(i) => Some(*i as f64), LoroValue::Double(d) => Some(*d), _ => None })) else { continue };
                if !lane.rfind('/').is_some_and(|i| timed.contains(&lane[..i])) { continue; }
                let d = self.shift_of(&id);
                let mut v: Vec<LoroValue> = p.iter().cloned().collect();
                v[1] = lnum(to(at + d) - d);
                if v.len() < 4 { v.resize(4, lnum(0.0)); }
                pts.insert(&id, llist(v)).unwrap();
            }
        }
        for m in &song.markers { if m.time { self.move_marker(&m.id, to(m.tick), &m.name); } }
        if song.picture.video.is_some() { self.shift_comments(&to, None); }
        else { let ts: Vec<String> = timed.into_iter().collect(); self.shift_comments(&to, Some(&ts)); }
    }
}
