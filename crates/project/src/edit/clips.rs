//! Clips and take lanes (model.ts addClip, placeClips, setSpan, split, duplicate, softDelete, fades, takes).
use super::*;
use loro::LoroValue;
use std::collections::{HashMap, HashSet};

pub struct NewClip { pub track: String, pub tick: f64, pub blob: Option<String>, pub frames: f64, pub name: String, pub offset: f64, pub lane: Option<String>, pub ch: Option<i64> }
impl NewClip {
    pub fn audio(track: &str, tick: f64, blob: &str, frames: f64, name: &str) -> NewClip {
        NewClip { track: track.into(), tick, blob: Some(blob.into()), frames, name: name.into(), offset: 0.0, lane: None, ch: None }
    }
}
/// One pass of a recorded take: where it goes (tick), where it starts in the take and how long it is (frames), and
/// whether it went all the way round the loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakePass { pub tick: f64, pub offset: f64, pub frames: f64, pub whole: bool }
#[derive(Clone)]
pub struct Move { pub id: String, pub span: Span, /// `Some(None)` takes it off its lane.
    pub lane: Option<Option<String>> }
#[derive(Default, Clone)]
pub struct ClipFields { pub gain_db: Option<f64>, pub name: Option<String>, pub fades: Option<Value>, pub gp: Option<Vec<(f64, f64)>> }

/// The clips by id, in creation order, for an edit that writes many (model.ts workingClips + indexWork).
/// Built per edit, so it copies no id and lists a lane only when an edit asks for it.
pub(super) struct Work<'a> {
    clips: Vec<Option<std::sync::Arc<Clip>>>,
    /// The song's clips by id (borrowed), and the ones the edit added.
    at: HashMap<&'a str, usize>,
    added: HashMap<String, usize>,
    /// Lanes asked for since `index`, and the ids `index` left out. The first lane asked for is found alone (a
    /// move touches one); a second one lists every lane in the same pass (`all`), so a many-lane edit scans once.
    lanes: HashMap<String, Vec<usize>>,
    left_out: HashSet<String>,
    all: bool,
}
pub(super) fn lane_key(track: &str, lane: &Option<String>) -> String { match lane { Some(l) if !l.is_empty() => format!("{track}/{l}"), _ => track.to_string() } }
impl<'a> Work<'a> {
    /// Shares the song's clips: only the ones an edit sets are new.
    pub(super) fn new(clips: &'a [std::sync::Arc<Clip>]) -> Work<'a> {
        let mut w = Work { clips: Vec::with_capacity(clips.len()), at: HashMap::with_capacity(clips.len()), added: HashMap::new(), lanes: HashMap::new(), left_out: HashSet::new(), all: false };
        for c in clips { w.at.insert(c.id.as_str(), w.clips.len()); w.clips.push(Some(c.clone())); }
        w
    }
    fn idx(&self, id: &str) -> Option<usize> { self.at.get(id).or_else(|| self.added.get(id)).copied() }
    pub(super) fn set(&mut self, c: Clip) {
        let c = std::sync::Arc::new(c);
        match self.idx(&c.id) { Some(i) => self.clips[i] = Some(c), None => { self.added.insert(c.id.clone(), self.clips.len()); self.clips.push(Some(c)); } }
    }
    pub(super) fn get(&self, id: &str) -> Option<&Clip> { self.idx(id).and_then(|i| self.clips[i].as_deref()) }
    pub(super) fn delete(&mut self, id: &str) { if let Some(i) = self.idx(id) { self.clips[i] = None; } }
    /// Lanes as they are from now on, leaving out `keep`; pieces split off later are appended.
    pub(super) fn index(&mut self, keep: &HashSet<String>) {
        self.lanes.clear();
        self.all = false;
        self.left_out = keep.clone();
    }
    /// The clips in one lane (their places in `clips`), in creation order. `clear_span` checks each one again.
    fn lane(&mut self, track: &str, lane: &Option<String>) -> &mut Vec<usize> {
        let key = lane_key(track, lane);
        if !self.all && !self.lanes.contains_key(&key) {
            let left_out = &self.left_out;
            fn live<'c>(c: &'c Option<std::sync::Arc<Clip>>, left_out: &HashSet<String>) -> Option<&'c Clip> { c.as_deref().filter(|c| !left_out.contains(&c.id)) }
            if self.lanes.is_empty() {
                let same = |c: &Clip| c.span.t == track && c.lane.as_deref().filter(|l| !l.is_empty()) == lane.as_deref().filter(|l| !l.is_empty());
                let one = self.clips.iter().enumerate().filter(|(_, c)| live(c, left_out).is_some_and(|c| same(c))).map(|(i, _)| i).collect();
                self.lanes.insert(key.clone(), one);
            } else {
                // Lanes listed before keep their lists: they hold pieces split off since.
                let mut rest: HashMap<String, Vec<usize>> = HashMap::new();
                for (i, c) in self.clips.iter().enumerate() {
                    let Some(c) = live(c, left_out) else { continue };
                    let k = lane_key(&c.span.t, &c.lane);
                    if !self.lanes.contains_key(&k) { rest.entry(k).or_default().push(i); }
                }
                self.lanes.extend(rest);
                self.all = true;
            }
        }
        self.lanes.entry(key).or_default()
    }
}

impl Editor {
    pub fn add_clip(&mut self, c: NewClip, commit: bool) -> String {
        let id = self.new_id();
        let m = self.doc.get_map("clips").insert_container(&id, LoroMap::new()).unwrap();
        m.insert("kind", "audio").unwrap();
        m.insert("span", span_value(&Span { t: c.track.clone(), s: js_round(c.tick), o: c.offset, n: c.frames })).unwrap();
        m.insert("name", c.name.as_str()).unwrap();
        match &c.blob { Some(b) => m.insert("blob", b.as_str()).unwrap(), None => m.insert("blob", LoroValue::Null).unwrap() }
        if let Some(ch) = c.ch { m.insert("ch", LoroValue::I64(ch)).unwrap(); }
        if let Some(l) = c.lane.as_deref().filter(|l| !l.is_empty()) { m.insert("lane", l).unwrap(); }
        m.insert("gainDb", LoroValue::I64(0)).unwrap();
        let ct = self.next_ct();
        m.insert("ct", lnum(ct)).unwrap();
        m.insert("deleted", LoroValue::Null).unwrap();
        if commit { self.commit(); }
        id
    }

    /// A copy or a cut piece keeps how the clip sounds: gain, fades, warp and its markers.
    pub(crate) fn copy_sound(&mut self, id: &str, src: &Clip, with_fades: bool) {
        let Some(m) = self.clip(id) else { return };
        m.insert("gainDb", lnum(src.gain_db)).unwrap();
        if !src.gp.is_empty() { m.insert("gp", llist(src.gp.iter().map(|(a, b)| llist(vec![lnum(*a), lnum(*b)])).collect())).unwrap(); }
        if let Some(pv) = &src.pv { m.insert("pv", lv(pv)).unwrap(); }
        let fades = if with_fades { src.fades.as_ref() } else { None };
        if let Some(f) = fades {
            m.insert("fades", lv(f)).unwrap();
            if let Some(xf) = src.xf { m.insert("xf", lnum(xf)).unwrap(); if let Some(xs) = &src.xs { m.insert("xs", super::xfade::xs_value(xs)).unwrap(); } }
        }
        if let Some(w) = &src.warp { m.insert("warp", llist(vec![LoroValue::Bool(w.on), LoroValue::from(w.mode.as_str()), lnum(w.transpose), LoroValue::Bool(w.formants)])).unwrap(); }
        if let Some(wb) = src.wb { if wb != 0.0 { m.insert("wb", lnum(wb)).unwrap(); } }
        for w in &src.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        if src.spot { m.insert("spot", true).unwrap(); }
        if src.mute { m.insert("mute", true).unwrap(); }
        if let Some(c) = src.color { m.insert("color", LoroValue::I64(c)).unwrap(); }
        if let Some(notes) = &src.notes {
            m.insert("midi", true).unwrap();
            for n in notes { m.insert(&format!("n:{}", n.id), note_value(n)).unwrap(); }
            if let Some((a, b)) = src.ml { m.insert("ml", llist(vec![lnum(a), lnum(b)])).unwrap(); }
            if src.nl { m.insert("nl", true).unwrap(); }
            if let Some(a) = &src.alias { m.insert("alias", a.as_str()).unwrap(); }
            for (lane, pts) in src.cc.iter().flatten() { m.insert(&format!("cc:{lane}"), llist(pts.iter().map(|(a, b)| llist(vec![lnum(*a), lnum(*b)])).collect())).unwrap(); }
        }
    }

    /// A clip cut in two (`left` keeps its first `head` source frames, `right` starts `tail` frames in): a drawn
    /// fade-in stays on the left piece and a drawn fade-out on the right one, neither fades at the cut, so it sounds
    /// as before (EDT-CLIP-5). Returns the right piece's fades.
    pub(crate) fn cut_fades(&mut self, left: &str, right: &str, src: &Clip, head: f64, tail: f64) -> Option<Value> {
        let Some(Value::Array(a)) = &src.fades else { return None };
        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
        let shape = |i: usize| a.get(i).filter(|v| !v.is_null()).cloned().unwrap_or_else(|| "lin".into()); // a shape is never null
        let l = serde_json::json!([n(0).min(head), 0.0, shape(2), "lin"]);
        let r = serde_json::json!([0.0, n(1).min(src.span.n - tail), "lin", shape(3)]);
        if let Some(m) = self.clip(left) { m.insert("fades", lv(&l)).unwrap(); }
        if let Some(m) = self.clip(right) { m.insert("fades", lv(&r)).unwrap(); }
        Some(r)
    }

    /// An empty MIDI clip on a MIDI track (or one with notes `[p, t, d, v]`).
    pub fn add_midi_clip(&mut self, track: &str, tick: f64, ticks: f64, name: Option<&str>, notes: &[(i64, f64, f64, i64)], lane: Option<&str>, commit: bool) -> Option<String> {
        let song = self.song();
        let t = find_track(&song, track);
        if !t.is_some_and(|t| t.midi) || !holds_clips(t) || !(ticks > 0.0) { return None; }
        let fpt = (60.0 / 120.0 / PPQ) * song.rate;
        let id = self.add_clip(NewClip { track: track.into(), tick, blob: None, frames: js_round(ticks * fpt), name: name.unwrap_or("MIDI").into(), offset: 0.0, lane: lane.map(str::to_string), ch: None }, false);
        let m = self.clip(&id)?;
        m.insert("midi", true).unwrap();
        m.insert("warp", llist(vec![LoroValue::Bool(true), LoroValue::from("repitch"), LoroValue::I64(0), LoroValue::Bool(false)])).unwrap();
        m.insert("wb", LoroValue::I64(120)).unwrap();
        for (p, t, d, v) in notes.iter().take(20_000) {
            let nid = self.new_id();
            if let Some(n) = crate::read::read_note(&nid, &serde_json::json!([p, t, d, v])) {
                m.insert(&format!("n:{}", n.id), llist(vec![LoroValue::I64(n.p), lnum(n.t), lnum(n.d), LoroValue::I64(n.v)])).unwrap();
            }
        }
        if commit { self.commit(); }
        Some(id)
    }

    // ---------- takes ----------

    /// Which lane plays where on a track with takes, in time order (model.ts compPlan).
    pub(crate) fn comp_plan(song: &Song, t: &Track) -> Vec<(f64, f64, String)> {
        if t.lanes.is_empty() { return vec![]; }
        let mut plan: Vec<(f64, f64, String)> = vec![(0.0, f64::INFINITY, t.lanes[0].id.clone())];
        let ids: HashSet<&str> = t.lanes.iter().map(|l| l.id.as_str()).collect();
        let over = |plan: &mut Vec<(f64, f64, String)>, s: f64, e: f64, lane: &str| {
            if !(e > s) || (!lane.is_empty() && !ids.contains(lane)) { return; }
            let mut next = vec![];
            for p in plan.iter() {
                if p.1 <= s || p.0 >= e { next.push(p.clone()); continue; }
                if p.0 < s { next.push((p.0, s, p.2.clone())); }
                if p.1 > e { next.push((e, p.1, p.2.clone())); }
            }
            next.push((s.max(0.0), e, lane.to_string()));
            next.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            *plan = next;
        };
        for sec in &song.sections { if let Some(l) = t.comp.get(&sec.key) { over(&mut plan, sec.start, sec.end.unwrap_or(f64::INFINITY), l); } }
        for c in &t.comps { over(&mut plan, c.s, c.e, &c.lane); }
        let mut out: Vec<(f64, f64, String)> = vec![];
        for p in plan {
            if let Some(l) = out.last_mut() { if l.2 == p.2 && l.1 == p.0 { l.1 = p.1; continue; } }
            out.push(p);
        }
        out
    }
    /// What a track with take lanes plays (model.ts compPieces): the parts of each lane's clips where that lane plays,
    /// cut at sections, in time order: (clip, from tick, to tick). `audition` plays one lane throughout.
    pub fn comp_pieces<'a>(song: &'a Song, t: &Track, audition: Option<&str>) -> Vec<(&'a Clip, f64, f64)> {
        if t.lanes.is_empty() { return vec![]; }
        let plan = match audition { Some(l) => vec![(0.0, f64::INFINITY, l.to_string())], None => Self::comp_plan(song, t) };
        let mut out: Vec<(&Clip, f64, f64)> = vec![];
        for (ps, pe, lane) in &plan {
            for c in song.clips.iter().filter(|c| c.span.t == t.id && c.lane.as_deref() == Some(lane.as_str())) {
                let (s0, e0) = (c.span.s.max(*ps), (c.span.s + length_ticks(song, c)).min(*pe));
                if !(e0 > s0) { continue; }
                for sec in &song.sections {
                    let (s, e) = (s0.max(sec.start), e0.min(sec.end.unwrap_or(f64::INFINITY)));
                    if e > s { out.push((&**c, s, e)); }
                }
            }
        }
        out.sort_by(|a, b| a.1.total_cmp(&b.1)); // stable, as the TS sort
        out
    }
    /// Before a take changes: where the comp plays `lane` between s and e, that audio becomes the track's own clips.
    fn keep_comp(&mut self, track: &str, lane: &str, s: f64, e: f64) -> Vec<(f64, f64)> {
        let song = self.song();
        let (Some(t), Some(node)) = (find_track(&song, track), self.node(track)) else { return vec![] };
        if !(e > s) { return vec![]; }
        let used: Vec<(f64, f64)> = Self::comp_plan(&song, t).into_iter().filter(|p| p.2 == lane && p.1 > s && p.0 < e).map(|p| (p.0.max(s), p.1.min(e))).collect();
        let kept = self.copy_used(&song, track, lane, &used);
        let d = self.data(node);
        for u in kept {
            let at = self.comp_at(&d);
            let id = self.new_id();
            d.insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(js_round(u.0))), ("e", lnum(js_round(u.1))), ("lane", LoroValue::from("")), ("at", lnum(at))])).unwrap();
        }
        used
    }
    fn copy_used(&mut self, song: &Rc<Song>, track: &str, lane: &str, used: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut kept = vec![];
        for u in used {
            for c in song.clips.iter().filter(|c| c.span.t == track && c.lane.as_deref() == Some(lane)) {
                let c0 = c.span.s;
                if !(c0 <= u.1 && c0 + length_ticks(song, c) >= u.0) { continue; }
                let (a, b) = (c0.max(u.0), (c0 + length_ticks(song, c)).min(u.1));
                if !(b > a) { continue; }
                let from = ticks_to_src(song, c, a - c0, c.span.o);
                let to = ticks_to_src(song, c, b - c0, c.span.o);
                let id = self.add_clip(NewClip { track: track.into(), tick: a, blob: c.blob.clone(), frames: to - from, name: c.name.clone(), offset: c.span.o + from, lane: None, ch: c.ch }, false);
                self.copy_sound(&id, c, a == c0 && b == c0 + length_ticks(song, c));
                kept.push((a, b));
            }
        }
        kept
    }
    /// Before these clips change: the takes among them keep the comp as it sounds.
    pub(crate) fn keep_takes(&mut self, ids: &[String]) {
        for id in ids {
            // Only a clip on a take lane needs the song read.
            let on_lane = self.clip(id).is_some_and(|m| matches!(getv(&m, "lane"), Some(LoroValue::String(s)) if !s.is_empty()));
            if !on_lane { continue; }
            let song = self.song();
            if let Some(c) = song.clips.iter().find(|c| &c.id == id) {
                if let Some(l) = c.lane.clone() { let end = c.end_tick; self.keep_comp(&c.span.t.clone(), &l, c.span.s, end); }
            }
        }
    }
    pub fn add_lane(&mut self, track: &str, name: &str, by: &str, src: &str, commit: bool) -> String {
        let node = self.node(track);
        let id = self.new_id();
        let Some(node) = node else { return id };
        // Its place after the track's lanes, read from the track's own data: the song read back can lack a track or
        // lanes added in the same step (the Demo Song adds its Vocals and three takes before one commit), and every
        // take then got place 0 and showed in the order of its random id.
        let d = self.data(node);
        let n = d.keys().filter(|k| k.starts_with("lane:")).filter_map(|k| match getv(&d, &k) {
            Some(LoroValue::Map(m)) => match m.get("n") { Some(LoroValue::Double(v)) => Some(*v), Some(LoroValue::I64(v)) => Some(*v as f64), _ => None },
            _ => None,
        }).fold(0.0f64, |a, v| a.max(v + 1.0));
        d.insert(&format!("lane:{id}"), lobj(vec![("name", LoroValue::from(name)), ("by", LoroValue::from(by)), ("src", LoroValue::from(src)), ("n", lnum(n))])).unwrap();
        if commit { self.commit(); }
        id
    }
    /// A recorded take (main.tsx stopRecording): a new lane per pass with its piece of `blob` (one pass, or each pass
    /// round a loop), and the newest whole pass copied to Main, so it plays (Pro Tools' loop record). Offsets and
    /// lengths are in `blob`'s frames at the song's rate. The lanes made, in order.
    pub fn add_takes(&mut self, track: &str, blob: &str, name: &str, by: &str, src: &str, passes: &[TakePass], commit: bool) -> Vec<String> {
        let song = self.song();
        let Some(t) = find_track(&song, track) else { return vec![] };
        if passes.is_empty() || t.midi { return vec![]; }
        let (n, tname) = (t.lanes.len() + 1, t.name.clone());
        let main = passes.iter().rposition(|p| p.whole).unwrap_or(passes.len() - 1);
        let mut lanes = vec![];
        for (i, p) in passes.iter().enumerate() {
            let many = passes.len() > 1;
            let lane = self.add_lane(track, &format!("Take {}", n + i), by, &if many { format!("{src}, loop pass {}", i + 1) } else { src.to_string() }, false);
            let clip = self.add_clip(NewClip { lane: Some(lane.clone()), offset: p.offset, ..NewClip::audio(track, p.tick, blob, p.frames, &if many { format!("{tname} take {}", n + i) } else { name.to_string() }) }, false);
            if i == main {
                self.touch(); // the read below sees the lane and clip just written
                let end = self.song().clips.iter().find(|c| c.id == clip).map(|c| c.end_tick);
                if let Some(end) = end { self.copy_to_main(track, p.tick, end, &lane, false); }
            }
            lanes.push(lane);
        }
        if commit { self.commit(); }
        lanes
    }
    /// The track's own clips play everywhere, over every take lane (an imported track whose takes came with it: the
    /// other DAW played the comp it had made).
    pub fn comp_main_everywhere(&mut self, track: &str) {
        let Some(node) = self.node(track) else { return };
        let d = self.data(node);
        let at = self.comp_at(&d);
        let id = self.new_id();
        d.insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(0.0)), ("e", lnum(1e15)), ("lane", LoroValue::from("")), ("at", lnum(at))])).unwrap();
    }
    /// Pro Tools' Copy Selection to Target Playlist.
    pub fn copy_to_main(&mut self, track: &str, s: f64, e: f64, lane: &str, commit: bool) {
        let song = self.song();
        let (Some(node), Some(t)) = (self.node(track), find_track(&song, track)) else { return };
        if !(e > s) { return; }
        let d = self.data(node);
        for c in &t.comps { if c.s >= s && c.e <= e { d.delete(&format!("cmp:{}", c.id)).unwrap(); } }
        let at = self.comp_at(&d);
        let id = self.new_id();
        d.insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(js_round(s).max(0.0))), ("e", lnum(js_round(e))), ("lane", LoroValue::from(lane)), ("at", lnum(at))])).unwrap();
        if !lane.is_empty() {
            let mut work = Work::new(&song.clips);
            work.index(&HashSet::new());
            self.clear_span(&song, track, &None, s, e, &HashSet::new(), &mut work);
        }
        if commit { self.commit(); }
    }
    /// Delete on a take lane's selection (model.ts clearTake): that take's audio between s and e goes; where the comp
    /// played it there, the track keeps its own copy, so it sounds the same. Returns the kept ranges.
    pub fn clear_take(&mut self, track: &str, lane: &str, s: f64, e: f64, commit: bool) -> Vec<(f64, f64)> {
        let song = self.song();
        let (Some(t), Some(node)) = (find_track(&song, track), self.node(track)) else { return vec![] };
        if !(e > s) { return vec![]; }
        let used: Vec<(f64, f64)> = Self::comp_plan(&song, t).into_iter().filter(|p| p.2 == lane && p.1 > s && p.0 < e).map(|p| (p.0.max(s), p.1.min(e))).collect();
        let kept = self.copy_used(&song, track, lane, &used);
        let d = self.data(node);
        for u in &kept { // no take placed here later plays on top of the kept copy
            let at = self.comp_at(&d);
            let id = self.new_id();
            d.insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(js_round(u.0))), ("e", lnum(js_round(u.1))), ("lane", LoroValue::from("")), ("at", lnum(at))])).unwrap();
        }
        let song = self.song();
        let mut work = Work::new(&song.clips);
        work.index(&HashSet::new());
        self.clear_span(&song, track, &Some(lane.to_string()), s, e, &HashSet::new(), &mut work);
        if commit { self.commit(); }
        kept
    }
    /// A new copy's time: after every copy the track has, so two in the same millisecond keep their order (model.ts compAt).
    fn comp_at(&mut self, d: &LoroMap) -> f64 {
        let mut at = self.now();
        for k in d.keys().filter(|k| k.starts_with("cmp:")) {
            if let Some(LoroValue::Map(m)) = getv(d, &k) { let v = match m.get("at") { Some(LoroValue::Double(v)) => *v, Some(LoroValue::I64(v)) => *v as f64, _ => continue }; if v >= at { at = v + 1.0; } }
        }
        at
    }
    /// No take plays between s and e: what the track has of its own plays alone.
    pub fn silence_takes(&mut self, track: &str, s: f64, e: f64) {
        let song = self.song();
        let Some(node) = self.node(track) else { return };
        if find_track(&song, track).is_some_and(|t| !t.lanes.is_empty()) && e > s {
            let dd = self.data(node);
            let at = self.comp_at(&dd);
            let id = self.new_id();
            self.data(node).insert(&format!("cmp:{id}"), lobj(vec![("s", lnum(js_round(s))), ("e", lnum(js_round(e))), ("lane", LoroValue::from("")), ("at", lnum(at))])).unwrap();
        }
    }

    // ---------- placing ----------

    pub fn fits_at(song: &Song, clip: &str, track: &str, copy: bool) -> bool {
        match song.clips.iter().find(|c| c.id == clip) { None => true, Some(c) => (!copy && c.span.t == track) || fits_track(c, find_track(song, track)) }
    }
    /// The moves `place_clips` would take: onto a track the clip fits. In order, so
    /// the ids `place_clips` returns line up with them (a copy's new ids included).
    pub fn accepted_moves(&mut self, moves: Vec<Move>, copy: bool) -> Vec<Move> {
        let song = self.song();
        let mut ok = vec![];
        for m in moves {
            if Self::fits_at(&song, &m.id, &m.span.t, copy) { ok.push(m); }
        }
        ok
    }
    /// Moves clips (or copies them with `copy`), clearing what lies under them in their lanes. Returns the ids placed.
    pub fn place_clips(&mut self, moves: Vec<Move>, copy: bool) -> Vec<String> { self.place_clips_with(moves, copy, &HashSet::new()) }
    /// `place_clips` where the clips in `also` (selected, not moving) are never cut by what is placed, as the moving ones aren't.
    pub fn place_clips_with(&mut self, moves: Vec<Move>, copy: bool, also: &HashSet<String>) -> Vec<String> {
        let ok = self.accepted_moves(moves, copy);
        if !copy { let ids: Vec<String> = ok.iter().map(|m| m.id.clone()).collect(); self.keep_takes(&ids); }
        let song = self.song(); // keep_takes may have added clips
        let mut work = Work::new(&song.clips);
        let moving: HashSet<String> = ok.iter().map(|m| m.id.clone()).collect();
        let mut placed = vec![];
        for mv in &ok {
            let Some(src) = work.get(&mv.id).cloned() else { continue };
            let lane = match &mv.lane { Some(l) => l.clone(), None => src.lane.clone() };
            if copy {
                let id = self.add_clip(NewClip { track: mv.span.t.clone(), tick: mv.span.s, blob: src.blob.clone(), frames: mv.span.n, name: src.name.clone(), offset: mv.span.o, lane: lane.clone(), ch: src.ch }, false);
                self.copy_sound(&id, &src, true);
                work.set(Clip { id: id.clone(), lane, span: mv.span.clone(), lg: None, ..src });
                placed.push(id);
            } else {
                let m = self.clip(&mv.id).unwrap();
                m.insert("span", self.stored(&mv.id, &mv.span)).unwrap();
                if lane != src.lane { match &lane { Some(l) if !l.is_empty() => m.insert("lane", l.as_str()).unwrap(), _ => m.delete("lane").unwrap() } }
                let ct = self.next_ct();
                m.insert("ct", lnum(ct)).unwrap(); // the dropped clip plays on top
                let leaves = src.lg.as_ref().is_some_and(|g| !moving.contains(g));
                if leaves { m.delete("lg").unwrap(); }
                let mut n = Clip { lane, span: mv.span.clone(), ..src };
                if leaves { n.lg = None; }
                work.set(n);
                placed.push(mv.id.clone());
            }
        }
        let mut keep: HashSet<String> = placed.iter().cloned().collect();
        keep.extend(also.iter().cloned());
        work.index(&keep);
        for id in &placed {
            if let Some(top) = work.get(id).cloned() { self.clear_span(&song, &top.span.t, &top.lane, top.span.s, top.span.s + length_ticks(&song, &top), &keep, &mut work); }
        }
        self.commit();
        placed
    }

    /// What lies under these clips in their lanes is trimmed, split or removed (model.ts clearUnderClips).
    pub fn clear_under_clips(&mut self, ids: &[String]) {
        let keep: HashSet<String> = ids.iter().cloned().collect();
        self.clear_under_keep(ids, &keep);
    }
    /// `clear_under_clips` for `ids`, leaving every clip in `keep` alone (model.ts clearUnder(id, keep)).
    pub(crate) fn clear_under_keep(&mut self, ids: &[String], keep: &HashSet<String>) {
        let song = self.song();
        let mut work = Work::new(&song.clips);
        work.index(keep);
        for id in ids {
            if let Some(top) = work.get(id).cloned() { self.clear_span(&song, &top.span.t, &top.lane, top.span.s, top.span.s + length_ticks(&song, &top), keep, &mut work); }
        }
    }

    /// Trims, splits or removes the clips in one lane of a track between ticks s0 and s1.
    pub(super) fn clear_span(&mut self, song: &Rc<Song>, track: &str, lane: &Option<String>, s0: f64, s1: f64, keep: &HashSet<String>, work: &mut Work<'_>) {
        let list: Vec<usize> = work.lane(track, lane).clone();
        let at = self.now();
        for i in list {
            let Some(c) = work.clips[i].clone() else { continue };
            if keep.contains(&c.id) || c.span.t != track || c.lane != *lane { continue; }
            let c0 = c.span.s;
            let c1 = c0 + length_ticks(song, &c);
            if c1 <= s0 || c0 >= s1 { continue; }
            let m = self.clip(&c.id).unwrap();
            let span = |this: &mut Editor, work: &mut Work, to: Span| { m.insert("span", this.stored(&c.id, &to)).unwrap(); work.set(Clip { span: to, ..Clip::clone(&c) }); };
            if c0 >= s0 && c1 <= s1 {
                m.insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))])).unwrap();
                work.delete(&c.id);
            } else if c0 < s0 && c1 > s1 { // the new clip lands in the middle: split
                let head = ticks_to_src(song, &c, s0 - c0, c.span.o);
                let tail_off = ticks_to_src(song, &c, s1 - c0, c.span.o);
                span(self, work, Span { n: head, ..c.span.clone() });
                let tail = self.add_clip(NewClip { track: c.span.t.clone(), tick: s1, blob: c.blob.clone(), frames: c.span.n - tail_off, name: c.name.clone(), offset: c.span.o + tail_off, lane: c.lane.clone(), ch: c.ch }, false);
                self.copy_sound(&tail, &c, false);
                let fades = self.cut_fades(&c.id, &tail, &c, head, tail_off);
                let piece = Clip { id: tail.clone(), span: Span { t: c.span.t.clone(), s: s1, o: c.span.o + tail_off, n: c.span.n - tail_off }, fades, xf: None, xs: None, lg: None, ..Clip::clone(&c) };
                work.set(piece);
                let idx = work.idx(&tail).unwrap();
                work.lane(track, lane).push(idx);
            } else if c0 < s0 { // overlaps the start: trim the end
                span(self, work, Span { n: ticks_to_src(song, &c, s0 - c0, c.span.o), ..c.span.clone() });
            } else { // overlaps the end: trim the start
                let cut = ticks_to_src(song, &c, s1 - c0, c.span.o);
                span(self, work, Span { s: s1, o: c.span.o + cut, n: c.span.n - cut, t: c.span.t.clone() });
            }
        }
    }

    /// Clips as they are now, in creation order (model.ts workingClips values), for range edits.
    pub(super) fn work_values(work: &Work<'_>) -> Vec<std::sync::Arc<Clip>> { work.clips.iter().flatten().cloned().collect() }

    /// Pieces as new clips at their spans, what lay under them cleared, one commit (model.ts pasteClips).
    pub(crate) fn paste_pieces(&mut self, items: Vec<(Clip, Span)>) -> Vec<String> { self.paste_pieces_in(items, false) }
    /// The same; with `keep_lanes` a take lane's clip goes back into its lane, else everything lands in the arrangement.
    pub(crate) fn paste_pieces_in(&mut self, items: Vec<(Clip, Span)>, keep_lanes: bool) -> Vec<String> {
        let song = self.song();
        let items: Vec<(Clip, Span)> = items.into_iter().filter(|(c, sp)| fits_track(c, find_track(&song, &sp.t))).collect();
        let mut work = Work::new(&song.clips);
        let mut placed = vec![];
        for (c, span) in items {
            let lane = if keep_lanes { c.lane.clone().filter(|l| !l.is_empty()) } else { None };
            let id = self.add_clip(NewClip { track: span.t.clone(), tick: span.s, blob: c.blob.clone(), frames: span.n, name: c.name.clone(), offset: span.o, lane: lane.clone(), ch: c.ch }, false);
            self.copy_sound(&id, &c, true);
            work.set(Clip { id: id.clone(), span: span.clone(), lane, lg: None, ..c });
            placed.push(id);
        }
        let keep: HashSet<String> = placed.iter().cloned().collect();
        work.index(&keep);
        for id in &placed {
            if let Some(top) = work.get(id).cloned() { self.clear_span(&song, &top.span.t, &top.lane, top.span.s, top.span.s + length_ticks(&song, &top), &keep, &mut work); }
        }
        self.commit();
        placed
    }

    pub fn set_span(&mut self, id: &str, span: Span, commit: bool) {
        let song = self.song();
        if let Some(c) = song.clips.iter().find(|c| c.id == id) {
            if span.t != c.span.t && !fits_track(c, find_track(&song, &span.t)) { return; } // MIDI and audio stay apart
        }
        self.keep_takes(&[id.to_string()]);
        if let Some(m) = self.clip(id) { m.insert("span", self.stored(id, &span)).unwrap(); }
        if commit { self.commit(); }
    }
    pub fn set_clip(&mut self, id: &str, f: ClipFields) {
        if f.gain_db.is_some() || f.fades.is_some() || f.gp.is_some() { self.keep_takes(&[id.to_string()]); } // a take's sound changes
        let Some(m) = self.clip(id) else { return };
        if let Some(x) = f.gain_db { m.insert("gainDb", lnum(x)).unwrap(); }
        if let Some(x) = f.name { m.insert("name", x).unwrap(); }
        if let Some(x) = f.fades { m.insert("fades", lv(&x)).unwrap(); }
        if let Some(x) = f.gp { m.insert("gp", llist(x.iter().map(|(a, b)| llist(vec![lnum(*a), lnum(*b)])).collect())).unwrap(); }
        self.commit();
    }
    /// Clips onto another file of the same recording (Render with Plug-in, model.ts setClipAudio): `blob` plays, the
    /// source offset, gain points and warp markers move by `shift` frames, `pv` (the clip's versions) is kept or
    /// taken off, `ch` is the channel it plays (None: both).
    pub fn set_clip_audio(&mut self, ids: &[String], blob: &str, shift: f64, pv: Option<&Value>, ch: Option<i64>) {
        let song = self.song();
        for id in ids {
            let Some(c) = song.clips.iter().find(|c| &c.id == id) else { continue };
            let Some(m) = self.clip(&id) else { continue };
            m.insert("blob", blob).unwrap();
            match ch { Some(x) => m.insert("ch", LoroValue::I64(x)).unwrap(), None => { let _ = m.delete("ch"); } }
            if shift != 0.0 {
                let span = Span { o: (c.span.o + shift).max(0.0), ..c.span.clone() };
                m.insert("span", self.stored(&id, &span)).unwrap();
                if !c.gp.is_empty() {
                    m.insert("gp", llist(c.gp.iter().map(|(f, db)| llist(vec![lnum((f + shift).max(0.0)), lnum(*db)])).collect())).unwrap();
                }
                for w in &c.wm { let _ = m.delete(&format!("wm:{}", w.f)); }
                for w in &c.wm { m.insert(&format!("wm:{}", w.f + shift), lnum(w.b)).unwrap(); }
            }
            match pv { Some(v) => m.insert("pv", lv(v)).unwrap(), None => { let _ = m.delete("pv"); } }
        }
        self.commit();
    }
    /// Clip Mute, color and Lock on several clips. `color`: Some(None) is the track's again.
    pub fn set_clip_look(&mut self, ids: &[String], mute: Option<bool>, color: Option<Option<i64>>, lock: Option<bool>) {
        for id in ids {
            let Some(m) = self.clip(&id) else { continue };
            if let Some(x) = mute { if x { m.insert("mute", true).unwrap(); } else if m.get("mute").is_some() { m.delete("mute").unwrap(); } }
            if let Some(x) = lock { if x { m.insert("lock", true).unwrap(); } else if m.get("lock").is_some() { m.delete("lock").unwrap(); } }
            if let Some(x) = color { match x { None => if m.get("color").is_some() { m.delete("color").unwrap() }, Some(c) => m.insert("color", LoroValue::I64(c)).unwrap() } }
        }
        self.commit();
    }
    /// Spot to Original Time Stamp: the clips keep their time when the tempo changes (an AAF's clips are placed in time).
    pub fn set_clip_spot(&mut self, ids: &[String], spot: bool) {
        for id in ids {
            let Some(m) = self.clip(&id) else { continue };
            if spot { m.insert("spot", true).unwrap(); } else if m.get("spot").is_some() { m.delete("spot").unwrap(); }
        }
        self.commit();
    }
    /// Fades and crossfades on several clips: (id, fades [in, out, shapeIn, shapeOut], xf, xs).
    pub fn set_fades(&mut self, edits: &[(String, Value, Option<f64>, Option<Option<String>>)]) {
        let ids: Vec<String> = edits.iter().map(|e| e.0.clone()).collect();
        self.keep_takes(&ids);
        for (id, fades, xf, xs) in edits {
            let Some(m) = self.clip(id) else { continue };
            m.insert("fades", lv(fades)).unwrap();
            match xf { None => m.delete("xf").unwrap(), Some(x) => m.insert("xf", lnum(x.max(0.0).round())).unwrap() }
            // xs None (not given) leaves it; Some(None) clears it.
            if xf.is_none() || matches!(xs, Some(None)) { m.delete("xs").unwrap(); } else if let Some(Some(x)) = xs { m.insert("xs", super::xfade::xs_value(x)).unwrap(); }
        }
        if !edits.is_empty() { self.commit(); }
    }
    /// Cmd+E: splits the clips at `tick`. Returns the new right-hand clips.
    pub fn split(&mut self, ids: &[String], tick: f64) -> Vec<String> {
        let ids = ids.to_vec();
        let pick: HashSet<&String> = ids.iter().collect();
        let song = self.song();
        let mut out = vec![];
        for c in &song.clips {
            if !pick.contains(&c.id) { continue; }
            let at = js_round(tick);
            if at <= c.span.s || at >= c.span.s + length_ticks(&song, c) { continue; }
            let head = ticks_to_src(&song, c, at - c.span.s, c.span.o);
            if head <= 0.0 || head >= c.span.n { continue; } // a cut a tick from an edge can round to the clip's very end
            self.clip(&c.id).unwrap().insert("span", self.stored(&c.id, &Span { n: head, ..c.span.clone() })).unwrap();
            let right = self.add_clip(NewClip { track: c.span.t.clone(), tick: at, blob: c.blob.clone(), frames: c.span.n - head, name: c.name.clone(), offset: c.span.o + head, lane: c.lane.clone(), ch: c.ch }, false);
            self.copy_sound(&right, c, false);
            self.cut_fades(&c.id, &right, c, head, head);
            out.push(right);
        }
        if !out.is_empty() { self.commit(); }
        out
    }
    /// Colors the parts of clips on `tracks` inside [s, e), splitting at the edges. Locked clips and take lanes stay untouched.
    pub fn color_range(&mut self, tracks: &[String], s: f64, e: f64, color: Option<i64>) -> Vec<String> {
        let (s, e) = (js_round(s), js_round(e));
        if !(e > s) || tracks.is_empty() { return vec![]; }
        let on: HashSet<&str> = tracks.iter().map(String::as_str).collect();
        let ok = |c: &Clip| !c.lock && c.lane.as_deref().is_none_or(str::is_empty) && on.contains(c.span.t.as_str());
        let mut ids = vec![];
        {
            let song = self.song();
            for c in &song.clips {
                if ok(c) && c.span.s < e && c.span.s + length_ticks(&song, c) > s { ids.push(c.id.clone()); }
            }
        }
        if ids.is_empty() { return vec![]; }
        let right = self.split(&ids, s);
        let all: Vec<String> = ids.into_iter().chain(right).collect();
        self.split(&all, e);
        let mut inside = vec![];
        {
            let song = self.song();
            for c in &song.clips {
                if ok(c) && c.span.s >= s && c.span.s < e && c.span.s + length_ticks(&song, c) <= e + 0.5 { inside.push(c.id.clone()); }
            }
        }
        if !inside.is_empty() { self.set_clip_look(&inside, None, Some(color), None); }
        inside
    }
    /// Cmd+D: copies right after the selection.
    pub fn duplicate(&mut self, ids: &[String]) -> Vec<String> {
        let ids = ids.to_vec();
        let pick: HashSet<&String> = ids.iter().collect();
        let song = self.song();
        let sel: Vec<&Clip> = song.clips.iter().map(|c| &**c).filter(|c| pick.contains(&c.id)).collect();
        if sel.is_empty() { return vec![]; }
        let start = sel.iter().fold(f64::INFINITY, |a, c| a.min(c.span.s));
        let end = sel.iter().fold(f64::NEG_INFINITY, |a, c| a.max(c.span.s + length_ticks(&song, c)));
        let shift = end - start; // end to end, also for a length that isn't whole beats (EDT-CLIP-6)
        self.place_clips(sel.iter().map(|c| Move { id: c.id.clone(), span: Span { s: c.span.s + shift, ..c.span.clone() }, lane: None }).collect(), true)
    }
    /// A copy of a clip at `span` with its sound, over whatever is there (no trims).
    pub fn copy_clip(&mut self, clip: &str, span: Span) -> Option<String> {
        let song = self.song();
        let c = song.clips.iter().find(|c| c.id == clip)?;
        if !Self::fits_at(&song, clip, &span.t, true) { return None; }
        let id = self.add_clip(NewClip { track: span.t.clone(), tick: span.s, blob: c.blob.clone(), frames: span.n, name: c.name.clone(), offset: span.o, lane: None, ch: c.ch }, false);
        self.copy_sound(&id, c, true);
        self.commit();
        Some(id)
    }
    /// Returns the clips that went.
    pub fn soft_delete(&mut self, ids: &[String]) -> Vec<String> {
        let ids = ids.to_vec();
        self.keep_takes(&ids);
        let at = self.now();
        for id in &ids { if let Some(m) = self.clip(id) { m.insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))])).unwrap(); } }
        self.commit();
        ids
    }
    /// Lists an imported file for everyone.
    pub fn add_file(&mut self, hash: &str, name: &str, frames: f64, folder: Option<&str>, commit: bool) {
        let song = self.song();
        let old = song.files.iter().find(|f| f.hash == hash);
        if old.is_some_and(|o| !o.deleted) && (folder.is_none() || old.unwrap().folder.as_deref() == folder) { return; }
        let live = old.filter(|o| !o.deleted);
        let at = self.now();
        let f = match (folder, live) { (Some(f), _) => LoroValue::from(f), (None, Some(o)) => o.folder.as_deref().map_or(LoroValue::Null, LoroValue::from), _ => LoroValue::Null };
        self.doc.get_map("files").insert(hash, lobj(vec![
            ("name", LoroValue::from(live.map_or(name, |o| o.name.as_str()))), ("frames", lnum(frames.round().max(0.0))), ("folder", f),
            ("by", LoroValue::from(self.user.as_str())), ("at", lnum(at)),
        ])).unwrap();
        if commit { self.commit(); }
    }
    /// A file's BWF time stamp in seconds (Spot to Original Time Stamp; model.ts setFileStamp).
    pub fn set_file_stamp(&mut self, hash: &str, stamp: f64, commit: bool) {
        let song = self.song();
        let Some(f) = song.files.iter().find(|x| x.hash == hash) else { return };
        if f.stamp == Some(stamp) { return; }
        let mut p = vec![("name", LoroValue::from(f.name.as_str())), ("frames", lnum(f.frames)), ("folder", f.folder.as_deref().map_or(LoroValue::Null, LoroValue::from)),
            ("by", LoroValue::from(f.by.as_str())), ("at", lnum(f.at)), ("stamp", lnum(stamp.max(0.0)))];
        if f.deleted { p.push(("deleted", LoroValue::Bool(true))); }
        self.doc.get_map("files").insert(hash, lobj(p)).unwrap();
        if commit { self.commit(); }
    }
    /// Takes files out of the list for everyone.
    pub fn delete_files(&mut self, hashes: &[String]) {
        let song = self.song();
        for h in hashes {
            if let Some(f) = song.files.iter().find(|x| &x.hash == h) {
                let mut p = vec![("name", LoroValue::from(f.name.as_str())), ("frames", lnum(f.frames)), ("folder", f.folder.as_deref().map_or(LoroValue::Null, LoroValue::from)), ("by", LoroValue::from(f.by.as_str())), ("at", lnum(f.at))];
                if let Some(s) = f.stamp { p.push(("stamp", lnum(s))); }
                p.push(("deleted", LoroValue::Bool(true)));
                self.doc.get_map("files").insert(h, lobj(p)).unwrap();
            }
        }
        self.commit();
    }
}

/// model.ts noteValue.
pub fn note_value(n: &Note) -> LoroValue {
    let c = n.c.filter(|c| *c < 1.0);
    let r = n.r.filter(|r| *r != 0.0);
    let base = |lk: bool| vec![LoroValue::I64(n.p), lnum(n.t), lnum(n.d), LoroValue::I64(n.v), LoroValue::I64(lk as i64)];
    let tail = |mut v: Vec<LoroValue>| { v.push(lnum(c.unwrap_or(1.0))); v.push(lnum(r.unwrap_or(0.0))); v };
    if let Some(op) = n.op.as_ref().filter(|o| o.as_object().is_some_and(|m| !m.is_empty())) {
        let mut v = tail(base(n.lk));
        v.push(LoroValue::I64(n.off as i64));
        v.push(lv(op));
        return llist(v);
    }
    if n.off { let mut v = tail(base(n.lk)); v.push(LoroValue::I64(1)); return llist(v); }
    if c.is_some() || r.is_some() { return llist(tail(base(n.lk))); }
    if n.lk { return llist(base(true)); }
    llist(vec![LoroValue::I64(n.p), lnum(n.t), lnum(n.d), LoroValue::I64(n.v)])
}
