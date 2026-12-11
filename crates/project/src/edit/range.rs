//! Time edits on the whole song: Insert Silence, Delete Time, and Ardour's Copy / Delete Section
//! (model.ts insertTime, deleteTime, copySongRange, deleteSongRange, rangePieces). Clips, automation points,
//! sections, time comments and take-copy ranges move with the `dt:<id>` counters, as the page does.
//! Written automation ranges (the window's `autoWr`) are settled first, as model.ts does inside these edits, so a point
//! a range hides can't move out of it and show; `has_written_auto` says when a project has any.
use super::clips::{lane_key, Work};
use super::*;
use crate::tempo::WarpMarker;
use std::collections::HashSet;

fn num_of(v: &LoroValue) -> f64 { match v { LoroValue::I64(i) => *i as f64, LoroValue::Double(d) => *d, _ => 0.0 } }

/// An automation point read in the middle of an edit: its lane ref, tick (with its counter), value and sub.
#[derive(Clone, Debug)]
pub struct RangePoint { pub lane: String, pub tick: f64, pub v: f64, pub sub: f64 }

impl Editor {
    /// True when the project holds written automation ranges (`autoWr`): the page settles them before a time edit.
    pub fn has_written_auto(&self) -> bool { self.doc.get_map("autoWr").keys().next().is_some() }

    /// Moves something (a clip, a point, a marker, a comment) `ticks` later through its counter.
    pub(crate) fn shift_by(&mut self, id: &str, ticks: f64) {
        if ticks == 0.0 { return; }
        let before = self.shift_of(id);
        self.doc.get_counter(format!("dt:{id}").as_str()).increment(ticks).unwrap();
        if let Some(m) = self.shifts.borrow_mut().as_mut() { m.insert(id.to_string(), before + ticks); }
    }

    /// The comments on a time: their ids, stored start and track.
    pub(super) fn time_comments(&self) -> Vec<(String, f64, Option<String>)> {
        let Some(doc) = &self.comments else { return vec![] };
        let map = doc.get_map("comments");
        let mut out = vec![];
        for id in map.keys() {
            let Some(v) = getv(&map, &id) else { continue };
            let LoroValue::Map(m) = v else { continue };
            let Some(LoroValue::Map(a)) = m.get("anchor").cloned() else { continue };
            if !matches!(a.get("k"), Some(LoroValue::String(k)) if k.as_str() == "time") { continue; }
            let s = match a.get("s") { Some(v @ (LoroValue::I64(_) | LoroValue::Double(_))) => num_of(v), _ => continue };
            let track = match a.get("track") { Some(LoroValue::String(t)) => Some(t.to_string()), _ => None };
            out.push((id.to_string(), s, track));
        }
        out
    }
    /// model.placeComments: puts time comments at these ticks (Conform). Doesn't commit.
    pub fn place_comments(&mut self, moves: &[(String, f64)]) {
        let all = self.time_comments();
        for (id, tick) in moves {
            if let Some((_, s, _)) = all.iter().find(|c| &c.0 == id) {
                let now = s + self.shift_of(id);
                self.shift_by(id, js_round(*tick).max(0.0) - now);
            }
        }
    }
    pub(super) fn shift_comments(&mut self, at: &dyn Fn(f64) -> f64, tracks: Option<&[String]>) {
        for (id, s, track) in self.time_comments() {
            if let Some(ts) = tracks { if !track.as_ref().is_some_and(|t| ts.contains(t)) { continue; } }
            let now = s + self.shift_of(&id);
            self.shift_by(&id, js_round(at(now)).max(0.0) - now);
        }
    }
    fn shift_comps(&mut self, at: &dyn Fn(f64) -> f64, tracks: Option<&[String]>) {
        let song = self.song();
        for t in &song.tracks {
            if t.comps.is_empty() || tracks.is_some_and(|ts| !ts.contains(&t.id)) { continue; }
            let Some(n) = self.node(&t.id) else { continue };
            let d = self.data(n);
            for c in &t.comps {
                let (s, e) = (js_round(at(c.s)).max(0.0), js_round(at(c.e)).max(0.0));
                if s == c.s && e == c.e { continue; }
                if e <= s { let _ = d.delete(&format!("cmp:{}", c.id)); }
                else { d.insert(&format!("cmp:{}", c.id), lobj(vec![("s", lnum(s)), ("e", lnum(e)), ("lane", LoroValue::from(c.lane.as_str())), ("at", lnum(c.at))])).unwrap(); }
            }
        }
    }
    fn auto_points(&self) -> Vec<(String, String, f64, f64, f64)> {
        let pts = self.doc.get_map("autoPts");
        let mut out = vec![];
        for id in pts.keys() {
            let Some(LoroValue::List(l)) = getv(&pts, &id) else { continue };
            let (Some(r), Some(t), Some(v)) = (l.first(), l.get(1), l.get(2)) else { continue };
            let LoroValue::String(r) = r else { continue };
            let sub = l.get(3).map_or(0.0, num_of);
            out.push((id.to_string(), r.to_string(), num_of(t) + self.shift_of(&id), num_of(v), sub));
        }
        out
    }

    /// Insert Silence: `len` ticks of nothing at tick `s` in the whole song. One commit.
    pub fn insert_time(&mut self, s: f64, len: f64) {
        let len = js_round(len);
        if len <= 0.0 { return; }
        self.settle_auto_all();
        let song = self.song();
        for c in &song.clips {
            let (c0, c1) = (c.span.s, c.span.s + length_ticks(&song, c));
            if c0 >= s { self.shift_by(&c.id, len); continue; }
            if c1 <= s { continue; }
            let head = ticks_to_src(&song, c, s - c0, c.span.o);
            if let Some(m) = self.clip(&c.id) { m.insert("span", self.stored(&c.id, &Span { n: head, ..c.span.clone() })).unwrap(); }
            let right = self.add_clip(NewClip { track: c.span.t.clone(), tick: s + len, blob: c.blob.clone(), frames: c.span.n - head, name: c.name.clone(), offset: c.span.o + head, lane: c.lane.clone(), ch: c.ch }, false);
            self.copy_sound(&right, c, false);
            self.cut_fades(&c.id, &right, c, head, head);
        }
        for (id, _, tick, _, _) in self.auto_points() { if tick >= s { self.shift_by(&id, len); } }
        for m in &song.markers { if m.tick >= s { self.shift_by(&m.id, len); } }
        self.shift_comments(&|t| if t >= s { t + len } else { t }, None);
        self.shift_comps(&|t| if t >= s { t + len } else { t }, None);
        self.shift_tempo_map(&song, s, None, len);
        self.commit();
    }

    /// Tempo and signature changes after an edit point move with the time (Pro Tools): later music keeps its tempo.
    /// `len` is the ticks put in at `s` (positive) or taken out of `[s, e)` (negative, with `e`). A change inside a
    /// deleted range goes; the last one of them stays at `s` when none sits at `e`, so the tempo there is kept.
    fn shift_tempo_map(&mut self, song: &Song, s: f64, e: Option<f64>, len: f64) {
        let map = map_of(song);
        let from = e.unwrap_or(s);
        let tm = self.doc.get_map("tempo");
        let at_e = map.points.iter().any(|p| p.tick == from);
        let last_in = e.and_then(|_| map.points.iter().filter(|p| p.tick >= s && p.tick < from).last().map(|p| p.id.clone()));
        // A deletion from the very start can't leave a point at tick 0: the project's tempo becomes the one in force at `e`.
        let from_start = e.is_some() && s < 1.0;
        // A ramp across the edit: ramps are stored as the point they end on, so keeping the music's tempo takes a
        // point at `s` that ends the ramp before the cut, then a step 1 tick later to the tempo the music had 1 tick
        // after `e`, from which the rest of the ramp runs on with its own slope. Exact except for that one tick.
        let n_s = map.points.iter().find(|p| p.tick >= s);
        let n_e = map.points.iter().find(|p| p.tick >= from);
        let ramped = !from_start && (n_s.is_some_and(|p| p.ramp) || (e.is_some() && n_e.is_some_and(|p| p.ramp)));
        let insert_ramped = e.is_none() && (n_s.is_some_and(|p| p.ramp) || map.points.iter().find(|p| p.tick > s).is_some_and(|p| p.ramp));
        if ramped || insert_ramped {
            let (t_s, t_e) = (map.bpm_at(s), map.bpm_at(from + 1.0));
            let put = |tm: &loro::LoroMap, id: String, tick: f64, bpm: f64, ramp: bool| { tm.insert(&id, llist(vec![lnum(tick), lnum(js_round(bpm * 100.0) / 100.0), LoroValue::I64(ramp as i64)])).unwrap(); };
            let flag_s = n_s.is_some_and(|p| p.ramp);
            for p in &map.points {
                let at_s = p.tick == s;
                if p.tick >= s && (p.tick < from || (p.tick == from && e.is_some()) || (e.is_none() && at_s)) { let _ = tm.delete(&p.id); }
                else if p.tick >= from { tm.insert(&p.id, llist(vec![lnum(p.tick + len), lnum(p.bpm), LoroValue::I64(p.ramp as i64)])).unwrap(); }
            }
            if flag_s { let id = self.new_id(); put(&tm, id, s, t_s, true); }
            else if e.is_none() { let id = self.new_id(); put(&tm, id, s, t_s, false); }
            let step = if e.is_some() { s + 1.0 } else { s + len };
            let crowded = map.points.iter().any(|p| p.tick > from && p.tick + len <= step);
            if !crowded { let id = self.new_id(); put(&tm, id, step, if e.is_some() { t_e } else { t_s }, false); }
        } else {
        for p in &map.points {
            let v = |tick: f64| llist(vec![lnum(tick), lnum(p.bpm), LoroValue::I64(p.ramp as i64)]);
            if p.tick >= from {
                if from_start && p.tick == from { let _ = tm.delete(&p.id); } else { tm.insert(&p.id, v(p.tick + len)).unwrap(); }
            }
            else if e.is_some() && p.tick >= s {
                if !from_start && !at_e && last_in.as_deref() == Some(p.id.as_str()) { tm.insert(&p.id, v(s)).unwrap(); } else { let _ = tm.delete(&p.id); }
            }
        }
        }
        if from_start { self.doc.get_map("meta").insert("bpm", lnum(map.bpm_at(from))).unwrap(); }
        // Bars moved: the bars the meter map holds between the edit's ends (an insert sits in one meter).
        let nb = match e { Some(e) => js_round(-(map.bar_at(e) - map.bar_at(s))), None => js_round(len / map.ticks_per_bar_at(s)) };
        let sm = self.doc.get_map("sigs");
        let at_e = map.sigs.iter().any(|x| map.tick_of_bar(x.bar) == from);
        let last_in = e.and_then(|_| map.sigs.iter().filter(|x| { let t = map.tick_of_bar(x.bar); t >= s && t < from }).last().map(|x| x.id.clone()));
        for x in &map.sigs {
            let t = map.tick_of_bar(x.bar);
            let v = |bar: f64| llist(vec![lnum(bar.max(1.0)), lnum(x.n as f64), LoroValue::I64(x.d as i64)]);
            if t >= from {
                if from_start && t == from { let _ = sm.delete(&x.id); } else { sm.insert(&x.id, v(x.bar + nb)).unwrap(); }
            }
            else if e.is_some() && t >= s {
                if !from_start && !at_e && last_in.as_deref() == Some(x.id.as_str()) { sm.insert(&x.id, v(map.bar_at(s).ceil())).unwrap(); } else { let _ = sm.delete(&x.id); }
            }
        }
        if from_start {
            let sg = map.sig_starts().into_iter().filter(|g| g.1 <= from).last().map_or(map.sig0, |g| (g.2, g.3));
            self.doc.get_map("meta").insert("sig", llist(vec![lnum(sg.0 as f64), LoroValue::I64(sg.1 as i64)])).unwrap();
        }
    }

    /// Delete Time: takes ticks [s, e) out of the whole song. Audio in it goes from every track and take lane;
    /// clips, automation points, sections and time comments after it move up. One commit.
    pub fn delete_time(&mut self, s: f64, e: f64) {
        let len = js_round(e - s);
        if len <= 0.0 { return; }
        self.settle_auto_all();
        let song = self.song();
        let mut work = Work::new(&song.clips);
        work.index(&HashSet::new());
        let mut lanes: Vec<(String, Option<String>)> = vec![];
        let mut seen: HashSet<String> = HashSet::new();
        for c in &song.clips { if seen.insert(lane_key(&c.span.t, &c.lane)) { lanes.push((c.span.t.clone(), c.lane.clone())); } }
        for (t, lane) in &lanes { self.clear_span(&song, t, lane, s, e, &HashSet::new(), &mut work); }
        for c in Editor::work_values(&work) { if c.span.s >= e { self.shift_by(&c.id, -len); } }
        for (id, _, tick, _, _) in self.auto_points() {
            if tick < s { continue; }
            if tick < e { let _ = self.doc.get_map("autoPts").delete(&id); } else { self.shift_by(&id, -len); }
        }
        // Sections inside go; the last of them (whose music now follows the cut) moves to the cut, unless one starts
        // at either end already: never two at one place.
        let edge = song.markers.iter().any(|m| m.tick == s || m.tick == e);
        let last_in = song.markers.iter().filter(|m| m.tick > s && m.tick < e).max_by(|a, b| a.tick.total_cmp(&b.tick)).map(|m| m.id.clone());
        for m in &song.markers {
            if m.tick >= e { self.shift_by(&m.id, -len); }
            else if m.tick > s {
                if !edge && last_in.as_deref() == Some(m.id.as_str()) { self.move_marker(&m.id, s, &m.name); } else { let _ = self.doc.get_map("markers").delete(&m.id); }
            }
        }
        let f = |t: f64| if t >= e { t - len } else if t > s { s } else { t };
        self.shift_comments(&f, None);
        self.shift_comps(&f, None);
        self.shift_tempo_map(&song, s, Some(e), -len);
        self.commit();
    }

    /// Pro Tools' Shuffle delete on a range: ticks [s, e) come out of `tracks` only (their take lanes too) and
    /// their later clips move up. Other tracks, automation and sections stay. One commit.
    pub fn delete_time_on(&mut self, tracks: &[String], s: f64, e: f64) {
        let tracks = tracks.to_vec();
        let len = js_round(e - s);
        if len <= 0.0 || tracks.is_empty() { return; }
        let song = self.song();
        let mut work = Work::new(&song.clips);
        work.index(&HashSet::new());
        let mut lanes: Vec<(String, Option<String>)> = vec![];
        let mut seen: HashSet<String> = HashSet::new();
        for c in &song.clips { if tracks.contains(&c.span.t) && seen.insert(lane_key(&c.span.t, &c.lane)) { lanes.push((c.span.t.clone(), c.lane.clone())); } }
        for (t, lane) in &lanes { self.clear_span(&song, t, lane, s, e, &HashSet::new(), &mut work); }
        for c in Editor::work_values(&work) { if tracks.contains(&c.span.t) && c.span.s >= e { self.shift_by(&c.id, -len); } }
        let f = |t: f64| if t >= e { t - len } else if t > s { s } else { t };
        self.shift_comments(&f, Some(&tracks));
        self.shift_comps(&f, Some(&tracks));
        self.commit();
    }

    /// Insert Silence on `tracks` only: their clips from s on move `len` later, a clip across s is split. One commit.
    pub fn insert_time_on(&mut self, tracks: &[String], s: f64, len: f64) {
        let tracks = tracks.to_vec();
        let len = js_round(len);
        if len <= 0.0 || tracks.is_empty() { return; }
        let song = self.song();
        for c in &song.clips {
            if !tracks.contains(&c.span.t) { continue; }
            let (c0, c1) = (c.span.s, c.span.s + length_ticks(&song, c));
            if c0 >= s { self.shift_by(&c.id, len); continue; }
            if c1 <= s { continue; }
            let head = ticks_to_src(&song, c, s - c0, c.span.o);
            if let Some(m) = self.clip(&c.id) { m.insert("span", self.stored(&c.id, &Span { n: head, ..c.span.clone() })).unwrap(); }
            let right = self.add_clip(NewClip { track: c.span.t.clone(), tick: s + len, blob: c.blob.clone(), frames: c.span.n - head, name: c.name.clone(), offset: c.span.o + head, lane: c.lane.clone(), ch: c.ch }, false);
            self.copy_sound(&right, c, false);
            self.cut_fades(&c.id, &right, c, head, head);
        }
        self.shift_comments(&|t| if t >= s { t + len } else { t }, Some(&tracks));
        self.shift_comps(&|t| if t >= s { t + len } else { t }, Some(&tracks));
        self.commit();
    }

    /// The audio of the arrangement's clips (not take lanes) on `tracks` between ticks s and e, as clips cut to fit.
    pub fn range_pieces(&self, tracks: &[String], s: f64, e: f64) -> Vec<Clip> { self.pieces_in(tracks, s, e, false) }
    /// The same, with the take lanes' clips (each keeps its lane) when `takes`.
    fn pieces_in(&self, tracks: &[String], s: f64, e: f64, takes: bool) -> Vec<Clip> {
        let song = self.song();
        let mut out = vec![];
        for c in &song.clips {
            if (!takes && c.lane.as_deref().is_some_and(|l| !l.is_empty())) || !tracks.contains(&c.span.t) { continue; }
            let (c0, c1) = (c.span.s, c.span.s + length_ticks(&song, c));
            let (a, b) = (s.max(c0), e.min(c1));
            if b <= a { continue; }
            let off = if a > c0 { ticks_to_src(&song, c, a - c0, c.span.o) } else { 0.0 };
            let end = if b < c1 { ticks_to_src(&song, c, b - c0, c.span.o) } else { c.span.n };
            let n = end - off;
            if n <= 0.0 { continue; }
            let fades = match &c.fades {
                Some(Value::Array(f)) if a == c0 || b == c1 => {
                    let g = |i: usize| f.get(i).and_then(Value::as_f64).unwrap_or(0.0);
                    Some(serde_json::json!([if a == c0 { g(0).min(n) } else { 0.0 }, if b == c1 { g(1).min(n) } else { 0.0 }, f.get(2).cloned().unwrap_or(Value::Null), f.get(3).cloned().unwrap_or(Value::Null)]))
                }
                _ => None,
            };
            out.push(Clip { span: Span { t: c.span.t.clone(), s: a, o: c.span.o + off, n }, fades, xf: if a == c0 { c.xf } else { None }, ..Clip::clone(&c) });
        }
        out
    }

    /// Copy Section: the song between s and e, every track's clips and automation, put in at `to`; what was from
    /// `to` on moves later. The marker, when given, comes along under the same name. Returns the new marker's id.
    pub fn copy_song_range(&mut self, s: f64, e: f64, to: f64, marker: Option<&Marker>) -> Option<String> {
        self.copy_range(s, e, to, marker, false)
    }
    /// Copy Section, with the take lanes' clips too when `takes` (Conform moves a shot's takes with it).
    pub(super) fn copy_range(&mut self, s: f64, e: f64, to: f64, marker: Option<&Marker>, takes: bool) -> Option<String> {
        let len = js_round(e - s);
        if len <= 0.0 { return None; }
        self.settle_auto_all();
        let tracks: Vec<String> = self.song().tracks.iter().map(|t| t.id.clone()).collect();
        let pieces = self.pieces_in(&tracks, s, s + len, takes);
        let auto: Vec<RangePoint> = self.auto_points().into_iter().filter(|(_, _, t, _, _)| *t >= s && *t < s + len).map(|(_, r, t, v, sub)| RangePoint { lane: r, tick: t, v, sub }).collect();
        self.insert_time(to, len);
        if !pieces.is_empty() { self.paste_pieces_in(pieces.into_iter().map(|c| { let sp = Span { s: c.span.s - s + to, ..c.span.clone() }; (c, sp) }).collect(), takes); }
        for p in &auto {
            let nid = self.new_id();
            let at = js_round(p.tick - s + to) - self.shift_of(&nid);
            self.doc.get_map("autoPts").insert(&nid, llist(vec![LoroValue::from(p.lane.as_str()), lnum(at), lnum(p.v), lnum(p.sub)])).unwrap();
        }
        let id = marker.map(|m| self.marker_copy(m, to));
        self.commit();
        id
    }
    /// A copy of section `m` at `to`: its name, color, lock, note and agent lock. Doesn't commit.
    fn marker_copy(&mut self, m: &Marker, to: f64) -> String {
        let mid = self.add_marker(to, &m.name);
        if let Some(ValueOrContainer::Container(Container::Map(v))) = self.doc.get_map("markers").get(&mid) {
            if let Some(c) = m.color { v.insert("color", lnum(c)).unwrap(); }
            if m.time { v.insert("lock", true).unwrap(); }
            if let Some(a) = &m.about { v.insert("about", a.as_str()).unwrap(); }
            if m.no_agent { v.insert("noAgent", true).unwrap(); }
        }
        mid
    }

    /// Live's Duplicate Time: the song between s and e again right after it, on every track: clips (take lanes too),
    /// automation and the
    /// sections that start inside; what was from `e` on (comments on a time too) moves later by the range's length.
    /// One commit.
    pub fn duplicate_time(&mut self, s: f64, e: f64) {
        let (s, e) = (js_round(s), js_round(e));
        if e - s <= 0.0 { return; }
        let inside: Vec<Marker> = self.song().markers.iter().filter(|m| m.tick >= s && m.tick < e).cloned().collect();
        // Take lanes too, so a comp playing across the loop plays its take in the copy as well.
        self.copy_range(s, e, e, None, true);
        for m in &inside { self.marker_copy(m, m.tick - s + e); }
        self.commit();
    }

    /// Delete Section: the marker and its time from the whole song. One commit.
    pub fn delete_song_range(&mut self, marker: Option<&str>, s: f64, e: f64) {
        if js_round(e - s) <= 0.0 { return; }
        if let Some(id) = marker { let _ = self.doc.get_map("markers").delete(id); self.touch(); }
        self.delete_time(s, e);
    }
}

/// model.ts tidyGainPts: sorted by frame, one per frame, rounded (frames whole, dB to 0.1), at most 1000.
pub fn tidy_gain_pts(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut sorted = pts.to_vec();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f64, f64)> = vec![];
    for (f, db) in sorted {
        let p = (js_round(f).max(0.0), js_round(db.clamp(-96.0, 48.0) * 10.0) / 10.0);
        match out.last_mut() { Some(l) if l.0 == p.0 => *l = p, _ => out.push(p) }
    }
    out.truncate(1000);
    out
}

/// `String.prototype.localeCompare` for the characters ids are made of: punctuation, then digits, then letters
/// (case-blind first, lowercase before uppercase on a tie).
pub fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(c: char) -> (u8, u32) {
        match c {
            '_' => (0, 0), '-' => (0, 1), '@' => (0, 2),
            c if c.is_ascii_digit() => (1, c as u32),
            c if c.is_alphabetic() => (2, c.to_lowercase().next().unwrap() as u32),
            c => (0, 10 + c as u32),
        }
    }
    let primary = a.chars().map(key).cmp(b.chars().map(key));
    if primary != std::cmp::Ordering::Equal { return primary; }
    // Tertiary: lowercase before uppercase.
    for (x, y) in a.chars().zip(b.chars()) {
        if x != y { return if x.is_lowercase() { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater }; }
    }
    std::cmp::Ordering::Equal
}

impl Editor {
    /// Pro Tools' Heal Separation: joins clips that are pieces of the same recording lying end to end (same file, the
    /// second starting where the first stops, same gain and warp). Returns the clips left (none when nothing joined).
    pub fn heal(&mut self, ids: &[String]) -> Vec<String> {
        let ids = ids.to_vec();
        let song = self.song();
        let mut sel: Vec<Clip> = song.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| Clip::clone(c)).collect();
        sel.sort_by(|a, b| {
            let (ka, kb) = (format!("{}{}", a.span.t, a.lane.clone().unwrap_or_default()), format!("{}{}", b.span.t, b.lane.clone().unwrap_or_default()));
            locale_cmp(&ka, &kb).then(a.span.s.partial_cmp(&b.span.s).unwrap_or(std::cmp::Ordering::Equal))
        });
        let user = self.user.clone();
        let (mut out, mut joined, mut i) = (vec![], 0, 0);
        while i < sel.len() {
            let mut a = sel[i].clone();
            out.push(a.id.clone());
            while i + 1 < sel.len() {
                let b = &sel[i + 1];
                let end = a.span.s + length_ticks(&song, &a);
                let warp_eq = match (&a.warp, &b.warp) { (None, None) => true, (Some(x), Some(y)) => x.on == y.on && x.mode == y.mode && x.transpose == y.transpose && x.formants == y.formants, _ => false };
                let fits = b.span.t == a.span.t && b.lane == a.lane && b.blob == a.blob && b.ch == a.ch && b.gain_db == a.gain_db && warp_eq && b.wb == a.wb
                    && (b.span.s - end).abs() <= 1.0 && (b.span.o - (a.span.o + a.span.n)).abs() <= 1.0;
                if !fits { break; }
                let Some(m) = self.clip(&a.id) else { break };
                let cut = a.span.o + a.span.n;
                if !a.gp.is_empty() || !b.gp.is_empty() {
                    let mut pts: Vec<(f64, f64)> = a.gp.iter().filter(|p| p.0 < cut).copied().collect();
                    pts.extend(b.gp.iter().filter(|p| p.0 >= cut).copied());
                    a.gp = tidy_gain_pts(&pts);
                    m.insert("gp", llist(a.gp.iter().map(|(x, y)| llist(vec![lnum(*x), lnum(*y)])).collect())).unwrap();
                }
                a.span = Span { n: b.span.o + b.span.n - a.span.o, ..a.span.clone() };
                m.insert("span", self.stored(&a.id, &a.span)).unwrap();
                if a.fades.is_some() || b.fades.is_some() {
                    let pick = |c: &Clip, k: usize, d: Value| c.fades.as_ref().and_then(|f| f.get(k)).cloned().unwrap_or(d);
                    let f = Value::Array(vec![pick(&a, 0, Value::from(0)), pick(b, 1, Value::from(0)), pick(&a, 2, Value::from("lin")), pick(b, 3, Value::from("lin"))]);
                    m.insert("fades", lv(&f)).unwrap();
                    a.fades = Some(f);
                }
                for w in &b.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
                // (the working copy keeps the markers now stored, so a third piece's join measures with them)
                let keys: Vec<(String, f64)> = a.wm.iter().filter(|w| !b.wm.iter().any(|x| x.f == w.f)).chain(b.wm.iter()).map(|w| (format!("wm:{}", w.f), w.b)).collect();
                a.wm = crate::tempo::read_markers(keys.iter().map(|(k, v)| (k.as_str(), *v)));
                if let Some(bm) = self.clip(&b.id) { bm.insert("deleted", lobj(vec![("by", LoroValue::from(user.as_str())), ("at", lnum(self.now()))])).unwrap(); }
                joined += 1;
                i += 1;
            }
            i += 1;
        }
        if joined > 0 { self.commit(); }
        if joined > 0 { out } else { vec![] }
    }

    /// Reverse: the clip plays `blob`, its audio backwards, from frame `o` for as long as before. Fades swap ends, the
    /// gain line and warp markers come mirrored, a crossfade into it is dropped. One commit.
    pub fn reverse_clip(&mut self, id: &str, blob: &str, o: f64, gp: &[(f64, f64)], wm: &[WarpMarker]) {
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == id) else { return };
        let Some(m) = self.clip(id) else { return };
        m.insert("blob", blob).unwrap();
        let _ = m.delete("ch");
        let _ = m.delete("pv");
        m.insert("span", self.stored(id, &Span { o, ..c.span.clone() })).unwrap();
        if let Some(Value::Array(f)) = &c.fades { if f.len() == 4 { m.insert("fades", lv(&Value::Array(vec![f[1].clone(), f[0].clone(), f[3].clone(), f[2].clone()]))).unwrap(); } }
        let _ = m.delete("xf");
        if !gp.is_empty() { m.insert("gp", llist(gp.iter().map(|(x, y)| llist(vec![lnum(*x), lnum(*y)])).collect())).unwrap(); } else { let _ = m.delete("gp"); }
        for w in &c.wm { let _ = m.delete(&format!("wm:{}", w.f)); }
        for w in wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        self.commit();
    }
}
