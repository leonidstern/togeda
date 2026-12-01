//! model.ts editNotes as the agents' tools call it (keeps ids, keeps a note's lock, chance, range and operators when an
//! edit doesn't give them, writes every Clip Alias), linkAliases / unlinkAliases, setClipCC and setScale.
use super::*;

/// A note to put: `id` None is a new note; `c`, `r`, `off`, `op` None keep what the note had.
#[derive(Clone, Default, Debug)]
pub struct NoteEdit {
    pub id: Option<String>, pub p: f64, pub t: f64, pub d: f64, pub v: f64,
    pub lk: Option<bool>, pub c: Option<Option<f64>>, pub r: Option<Option<f64>>, pub off: Option<bool>, pub op: Option<Option<Value>>,
}
impl NoteEdit {
    /// A note as it is (every value given), for tools that return whole notes.
    pub fn of(n: &Note) -> NoteEdit {
        NoteEdit { id: Some(n.id.clone()), p: n.p as f64, t: n.t, d: n.d, v: n.v as f64, lk: Some(n.lk), c: Some(n.c), r: Some(n.r), off: Some(n.off), op: Some(n.op.clone()) }
    }
}

/// What `edit_notes_full` did: the ids put (None when the clip can't change) and how many locked notes it left.
pub struct NotesDone { pub ids: Option<Vec<String>>, pub locked: usize }

const NOTES_PER_CLIP_MAX: usize = 20_000;

impl Editor {
    /// model.ts aliasLead: the smallest id of the clip's alias group.
    pub fn alias_lead(&self, clip: &str) -> String {
        let song = self.song();
        let Some(a) = song.clips.iter().find(|c| c.id == clip).and_then(|c| c.alias.clone()) else { return clip.to_string() };
        song.clips.iter().filter(|x| x.alias.as_ref() == Some(&a) && x.id.as_str() < clip).map(|x| x.id.clone()).min().unwrap_or_else(|| clip.to_string())
    }
    /// model.ts aliasesOf.
    pub fn aliases_of(&self, clip: &str) -> Vec<String> {
        let song = self.song();
        let Some(a) = song.clips.iter().find(|c| c.id == clip).and_then(|c| c.alias.clone()) else { return vec![] };
        song.clips.iter().filter(|x| x.id != clip && x.alias.as_ref() == Some(&a)).map(|x| x.id.clone()).collect()
    }

    /// model.ts editNotes(clip, {put, remove}, commit, agent ? "agent" : "person").
    pub fn edit_notes_full(&mut self, clip: &str, put: &[NoteEdit], remove: &[String], commit: bool, agent: bool) -> NotesDone {
        let mut clip = clip.to_string();
        let song = self.song();
        if let Some(c) = song.clips.iter().find(|c| c.id == clip).filter(|c| c.alias.is_some()) {
            if agent && c.nl { return NotesDone { ids: None, locked: c.notes.as_ref().map_or(0, |n| n.len()).max(1) }; }
            clip = self.alias_lead(&clip);
        }
        let Some(c) = song.clips.iter().find(|c| c.id == clip).cloned() else { return NotesDone { ids: None, locked: 0 } };
        let Some(m) = self.clip(&clip) else { return NotesDone { ids: None, locked: 0 } };
        let Some(notes) = c.notes.clone() else { return NotesDone { ids: None, locked: 0 } };
        if self.free(&[clip.clone()]).is_empty() || !find_track(&song, &c.span.t).is_some_and(|t| t.midi) { return NotesDone { ids: None, locked: 0 }; }
        if agent && c.nl { return NotesDone { ids: None, locked: notes.len().max(1) }; }
        let peers: Vec<String> = if c.alias.is_some() {
            self.aliases_of(&clip).into_iter().filter(|x| { let t = song.clips.iter().find(|y| y.id == *x).map(|y| y.span.t.clone()).unwrap_or_default(); !self.shut(&t) }).collect()
        } else { vec![] };
        drop(song);
        let had: std::collections::HashMap<String, Note> = notes.iter().map(|n| (n.id.clone(), n.clone())).collect();
        let mut locked = 0usize;
        let mut held = |id: Option<&str>| -> bool { let h = agent && id.is_some_and(|id| had.get(id).is_some_and(|n| n.lk)); if h { locked += 1; } h };
        for id in remove { if m.get(&format!("n:{id}")).is_some() && !held(Some(id)) { m.delete(&format!("n:{id}")).unwrap(); } }
        let mut ids = vec![];
        let mut count = notes.len();
        for n in put {
            if held(n.id.as_deref()) { continue; }
            let id = n.id.clone().unwrap_or_else(|| self.new_id());
            let Some(mut note) = crate::read::read_note(&id, &serde_json::json!([n.p, n.t.max(0.0), n.d, n.v])) else { continue };
            if m.get(&format!("n:{id}")).is_none() { count += 1; if count > NOTES_PER_CLIP_MAX { break; } }
            let was = had.get(&id);
            note.lk = n.lk.unwrap_or_else(|| was.is_some_and(|w| w.lk));
            note.c = match &n.c { Some(c) => *c, None => was.and_then(|w| w.c) };
            note.r = match &n.r { Some(r) => *r, None => was.and_then(|w| w.r) };
            note.off = n.off.unwrap_or_else(|| was.is_some_and(|w| w.off));
            note.op = match &n.op { Some(o) => o.clone(), None => was.and_then(|w| w.op.clone()) };
            m.insert(&format!("n:{id}"), clips::note_value(&note)).unwrap();
            ids.push(id);
        }
        if !peers.is_empty() {
            let written: Vec<(String, LoroValue)> = ids.iter().filter_map(|id| { let k = format!("n:{id}"); match m.get(&k) { Some(ValueOrContainer::Value(v)) => Some((k, v)), _ => None } }).collect();
            let removed: Vec<String> = remove.iter().map(|id| format!("n:{id}")).filter(|k| m.get(k).is_none()).collect();
            for p in &peers {
                let Some(pm) = self.clip(p) else { continue };
                for k in &removed { if pm.get(k).is_some() { pm.delete(k).unwrap(); } }
                for (k, v) in &written { pm.insert(k, v.clone()).unwrap(); }
            }
        }
        self.touch();
        if commit { self.commit(); }
        NotesDone { ids: Some(ids), locked }
    }

    /// model.ts linkAliases (no commit).
    pub fn link_aliases(&mut self, ids: &[String]) {
        let song = self.song();
        let picked: Vec<Clip> = ids.iter().filter_map(|id| song.clips.iter().find(|c| c.id == *id)).filter(|c| c.notes.is_some()).map(|c| (**c).clone()).collect::<Vec<_>>()
            .into_iter().filter(|c| !self.shut(&c.span.t)).collect();
        if picked.len() < 2 { return; }
        let groups: std::collections::HashSet<String> = picked.iter().filter_map(|c| c.alias.clone()).collect();
        let mut list = picked.clone();
        for c in song.clips.iter() { if c.alias.as_ref().is_some_and(|a| groups.contains(a)) && !picked.iter().any(|p| p.id == c.id) && !self.shut(&c.span.t) { list.push((**c).clone()); } }
        drop(song);
        let group = picked.iter().find_map(|c| c.alias.clone()).unwrap_or_else(|| self.new_id());
        let first = picked[0].clone();
        let lead = first.alias.as_ref() == Some(&group);
        for c in &list {
            let m = self.clip(&c.id).unwrap();
            if c.alias.as_ref() != Some(&group) { m.insert("alias", group.as_str()).unwrap(); }
            if c.id == first.id || (lead && c.alias.as_ref() == Some(&group)) { continue; }
            for n in c.notes.as_ref().unwrap() { let _ = m.delete(&format!("n:{}", n.id)); }
            for n in first.notes.as_ref().unwrap() { m.insert(&format!("n:{}", n.id), clips::note_value(n)).unwrap(); }
            match first.ml { Some((a, b)) => { m.insert("ml", llist(vec![lnum(a), lnum(b)])).unwrap(); } None => if m.get("ml").is_some() { m.delete("ml").unwrap(); } }
        }
        self.touch();
    }
    /// model.ts unlinkAliases (no commit): each keeps the notes it played.
    pub fn unlink_aliases(&mut self, ids: &[String]) {
        for id in ids {
            let song = self.song();
            let Some(shown) = song.clips.iter().find(|c| c.id == *id).cloned() else { continue };
            drop(song);
            let Some(m) = self.clip(id) else { continue };
            let Some(notes) = &shown.notes else { continue };
            if m.get("alias").is_none() { continue; }
            let want: std::collections::HashSet<String> = notes.iter().map(|n| n.id.clone()).collect();
            for k in m.keys().map(|k| k.to_string()).collect::<Vec<_>>() { if let Some(n) = k.strip_prefix("n:") { if !want.contains(n) { m.delete(&k).unwrap(); } } }
            for n in notes { m.insert(&format!("n:{}", n.id), clips::note_value(n)).unwrap(); }
            match shown.ml { Some((a, b)) => { m.insert("ml", llist(vec![lnum(a), lnum(b)])).unwrap(); } None => if m.get("ml").is_some() { m.delete("ml").unwrap(); } }
            m.delete("alias").unwrap();
            self.touch();
        }
    }

    /// model.ts setClipCC (points in source ticks, values 0..1; None removes the lane), every alias too.
    pub fn set_clip_cc(&mut self, clip: &str, lane: &str, pts: Option<&[(f64, f64)]>, commit: bool) {
        let ok = lane == "pb" || lane == "at" || (!lane.is_empty() && lane.len() <= 3 && lane.bytes().all(|b| b.is_ascii_digit()) && lane.parse::<u32>().is_ok_and(|n| n <= 119) && lane.parse::<u32>().map(|n| n.to_string()) == Ok(lane.to_string()));
        if !ok { return; }
        let has_alias = self.song().clips.iter().any(|c| c.id == clip && c.alias.is_some());
        let lead = if has_alias { self.alias_lead(clip) } else { clip.to_string() };
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == lead).cloned() else { return };
        drop(song);
        if c.notes.is_none() || self.clip(&lead).is_none() || self.free(&[lead.clone()]).is_empty() || !find_track(&self.song(), &c.span.t).is_some_and(|t| t.midi) { return; }
        // model.ts readCcPts: points at a tick of 0 or more, values 0..1, at most 4,096, sorted by tick; none is no lane.
        let clean: Option<Vec<(f64, f64)>> = pts.and_then(|p| {
            let mut v: Vec<(f64, f64)> = p.iter().filter(|(t, x)| t.is_finite() && x.is_finite() && *t >= 0.0).take(4000).map(|(t, x)| (*t, x.clamp(0.0, 1.0))).collect();
            v.sort_by(|a, b| crate::util::sorted_cmp(a.0, b.0));
            (!v.is_empty()).then_some(v)
        });
        let mut list = vec![lead.clone()];
        list.extend(self.aliases_of(&lead));
        for id in list {
            let Some(x) = self.clip(&id) else { continue };
            let k = format!("cc:{lane}");
            match &clean {
                Some(p) => { x.insert(&k, llist(p.iter().map(|(t, v)| llist(vec![lnum(*t), lnum(*v)])).collect())).unwrap(); }
                None => if x.get(&k).is_some() { x.delete(&k).unwrap(); },
            }
        }
        self.touch();
        if commit { self.commit(); }
    }

    /// model.ts setScale.
    pub fn set_scale(&mut self, s: Option<(i64, &str)>) {
        let meta = self.doc.get_map("meta");
        match s {
            Some((root, mode)) => { meta.insert("scale", lobj(vec![("root", LoroValue::I64(root)), ("mode", LoroValue::from(mode))])).unwrap(); }
            None => if meta.get("scale").is_some() { meta.delete("scale").unwrap(); },
        }
        self.commit();
    }

    /// A plain value in the project's meta (`scorePlan`, …): set, or None to remove it. No commit.
    pub fn set_meta(&mut self, key: &str, v: Option<&serde_json::Value>) {
        let meta = self.doc.get_map("meta");
        match v {
            Some(v) => { meta.insert(key, lv(v)).unwrap(); }
            None => if meta.get(key).is_some() { meta.delete(key).unwrap(); },
        }
        self.touch();
    }
    /// A Loro value in the project's meta as given (its map keys in the order given), or None to remove it. No commit.
    pub fn set_meta_loro(&mut self, key: &str, v: Option<LoroValue>) {
        let meta = self.doc.get_map("meta");
        match v {
            Some(v) => { meta.insert(key, v).unwrap(); }
            None => if meta.get(key).is_some() { meta.delete(key).unwrap(); },
        }
        self.touch();
    }
    /// model.ts setNotes: the project's Notes text (at most 20,000 characters). No commit.
    pub fn set_song_notes(&mut self, next: &str) {
        let t = self.doc.get_text("notes");
        if t.to_string() != next {
            let cut: String = { let u: Vec<u16> = next.encode_utf16().take(20_000).collect(); String::from_utf16_lossy(&u) };
            let _ = t.update(&cut, Default::default());
        }
        self.touch();
    }
}
