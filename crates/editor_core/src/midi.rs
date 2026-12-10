//! MIDI from controllers (web/src/arrange/midiRecord.ts (deleted with the web editor); Leo 2026-11-28, pick 1): what a controller plays reaches
//! the editor through the Togeda app (`midi`, with how long ago each message came in). It is kept for Capture MIDI
//! (Live's Cmd+Shift+C: the last phrase of the last 10 minutes becomes a MIDI clip without Record) and, while a
//! take records, for the take. Nothing here draws or talks to the app: ring, phrase finding, turning messages into
//! notes and lanes, and writing a take into the project.
use project::edit::notes2::NoteEdit;
use project::edit::Editor;
use project::PPQ;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;
use std::time::Instant;

/// A message as the app got it: `at` is the editor's clock in ms ([`now_ms`]) less its age; `pos` is where the
/// song's playhead was then (the engine's frames), or None when the song was stopped; `d` is the bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Played { pub at: f64, pub pos: Option<f64>, pub d: Vec<u8> }

/// A note in ticks on the song.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeNote { pub p: i64, pub t: f64, pub d: f64, pub v: i64 }

/// What was played, as notes and controller lanes (`pb`, `at`-less: pitch bend and control changes 0-119), with the
/// first and last tick it touches.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Take { pub notes: Vec<TakeNote>, pub cc: BTreeMap<String, Vec<(f64, f64)>>, pub s: f64, pub e: f64 }

const KEEP_MS: f64 = 10.0 * 60_000.0;
const KEEP_MAX: usize = 50_000;
/// A take keeps this many messages at most (the ring's size); the rest are counted and left out.
const TAKE_MAX: usize = KEEP_MAX;
const GAP_MS: f64 = 10_000.0;

/// Milliseconds on a clock that only goes forward (shared by every caller in the process).
pub fn now_ms() -> f64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn is_on(d: &[u8]) -> bool { d.first().is_some_and(|b| b & 0xf0 == 0x90) && d.get(2).copied().unwrap_or(0) > 0 }
fn is_off(d: &[u8]) -> bool {
    let k = d.first().map_or(0, |b| b & 0xf0);
    k == 0x80 || (k == 0x90 && d.get(2).copied().unwrap_or(0) == 0)
}

/// Everything played lately (10 minutes at most), plus the take being recorded while Record runs.
#[derive(Default)]
pub struct MidiIn {
    buf: Vec<Played>,
    take: Option<Vec<Played>>,
    /// Messages the take left out because it was full (kept until the next take begins).
    dropped: usize,
    /// Messages from the controllers not yet seen by MIDI Map (port, bytes), oldest first.
    pending: Vec<(String, Vec<u8>)>,
    /// The controls MIDI Map has mapped (or all of them in Map mode): they move things, they are not played.
    mapped: Vec<crate::midimap::Src>,
    map_on: bool,
    /// Ports a controller file drives (surface): their messages move things and are never played or recorded.
    surfaces: Vec<String>,
    /// Notes played (not taken by MIDI Map) and still held: their release is played even when the filter changed meanwhile.
    held: std::collections::HashSet<(String, u8, u8)>,
    /// When each port last sent anything (`now_ms`): the MIDI menu's activity dots.
    seen: std::collections::HashMap<String, f64>,
}
/// A port sent something this recently (ms): its dot is lit.
pub const LIT_MS: f64 = 400.0;
const PENDING_MAX: usize = 4096;

impl MidiIn {
    pub fn add(&mut self, p: Played) {
        if let Some(t) = &mut self.take {
            if p.pos.is_some() { if t.len() < TAKE_MAX { t.push(p.clone()); } else { self.dropped += 1; } }
        }
        let old = p.at - KEEP_MS;
        self.buf.push(p);
        let drop = self.buf.iter().take_while(|b| b.at < old).count().max(self.buf.len().saturating_sub(KEEP_MAX));
        if drop > 0 { self.buf.drain(..drop); }
    }
    /// A message from `port`: kept for MIDI Map to read, and for playing unless it is a mapped control's.
    pub fn add_from(&mut self, port: &str, p: Played) {
        self.seen.insert(port.to_string(), now_ms());
        if self.pending.len() < PENDING_MAX { self.pending.push((port.to_string(), p.d.clone())); }
        let key0 = (port.to_string(), p.d.first().map_or(0, |b| b & 0x0f), p.d.get(1).copied().unwrap_or(0));
        if self.surfaces.iter().any(|s| s == port) && !(is_off(&p.d) && self.held.contains(&key0)) { return; }
        let moves_something = self.map_on || crate::midimap::decode(&p.d).is_some_and(|m| self.mapped.iter().any(|s| s.same(port, m.kind, m.ch, m.n) || (m.kind == crate::midimap::Kind::Cc && s.hi && s.kind == m.kind && s.port == port && s.ch == m.ch && s.n + 32 == m.n)));
        let key = (port.to_string(), p.d.first().map_or(0, |b| b & 0x0f), p.d.get(1).copied().unwrap_or(0));
        // A note-off of a note that was played goes through even if Map mode began (or the control got mapped) while it was held.
        let release = is_off(&p.d) && p.d.len() > 1 && self.held.remove(&key);
        if !moves_something || release {
            if is_on(&p.d) { self.held.insert(key); }
            self.add(p);
        }
    }
    /// What came in since last asked, for MIDI Map.
    /// The ports that sent something in the last `LIT_MS`, sorted.
    pub fn lit(&self) -> Vec<String> {
        let now = now_ms();
        let mut v: Vec<String> = self.seen.iter().filter(|(_, t)| now - **t < LIT_MS).map(|(p, _)| p.clone()).collect();
        v.sort();
        v
    }
    pub fn take_pending(&mut self) -> Vec<(String, Vec<u8>)> { std::mem::take(&mut self.pending) }
    /// MIDI Map tells which controls it uses now, and whether Map mode is on (then nothing is played).
    /// The ports controller files drive now.
    pub fn set_surfaces(&mut self, ports: Vec<String>) { self.surfaces = ports; }
    pub fn set_mapped(&mut self, srcs: Vec<crate::midimap::Src>, map_on: bool) { self.mapped = srcs; self.map_on = map_on; }
    pub fn clear(&mut self) { self.buf.clear(); }
    pub fn len(&self) -> usize { self.buf.len() }
    pub fn is_empty(&self) -> bool { self.buf.is_empty() }
    /// Record starts: what is played with the song playing is kept apart for the take.
    pub fn begin_take(&mut self) { self.take = Some(vec![]); self.dropped = 0; }
    /// Messages the last (or running) take had no room for.
    pub fn take_dropped(&self) -> usize { self.dropped }
    pub fn recording(&self) -> bool { self.take.is_some() }
    /// Record ends: the take's messages.
    pub fn end_take(&mut self) -> Vec<Played> { self.take.take().unwrap_or_default() }

    /// The last phrase: back from the newest message while each is within 10 s of the next and was played the same
    /// way (all with the song playing, or all stopped). Starts on a note on, so a phrase never begins mid-note.
    pub fn phrase(&self) -> Vec<Played> {
        let b = &self.buf;
        let Some(last) = b.last() else { return vec![] };
        let playing = last.pos.is_some();
        let mut i = b.len() - 1;
        while i > 0 && b[i - 1].at > b[i].at - GAP_MS && b[i - 1].pos.is_some() == playing { i -= 1; }
        while i < b.len() && !is_on(&b[i].d) { i += 1; }
        b[i..].to_vec()
    }
}

/// Messages at ticks → notes and controller lanes. A note still held at the end ends at `end`; a note off with no
/// note on is left out. Control changes 0-119 and pitch bend become lanes (values 0..1).
pub fn to_take(evs: &[(f64, Vec<u8>)], end: f64) -> Take {
    let mut notes: Vec<TakeNote> = vec![];
    let mut cc: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    let mut held: HashMap<u8, (f64, u8)> = HashMap::new();
    let mut sorted: Vec<&(f64, Vec<u8>)> = evs.iter().collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let note = |p: u8, t: f64, v: u8, at: f64| TakeNote { p: p as i64, t, d: (at - t).round().max(1.0), v: v as i64 };
    for (tick, d) in sorted.into_iter().map(|e| (e.0, &e.1)) {
        // A data byte over 127 is no MIDI (the app's parser never sends one; a tool on the loopback socket might): left out.
        if d.iter().skip(1).any(|b| *b > 127) { continue; }
        let tick = tick.max(0.0); // a message from before the song's start (a pre-roll) lands on it
        let k = d.first().map_or(0, |b| b & 0xf0);
        if is_on(d) {
            if let Some((t, v)) = held.get(&d[1]).copied() { notes.push(note(d[1], t, v, tick)); } // the same key again: the last one ends
            held.insert(d[1], (tick, d[2]));
        } else if is_off(d) && d.len() > 1 {
            if let Some((t, v)) = held.remove(&d[1]) { notes.push(note(d[1], t, v, tick)); }
        } else if k == 0xb0 && d.len() > 2 && d[1] <= 119 {
            cc.entry(d[1].to_string()).or_default().push((tick, d[2] as f64 / 127.0));
        } else if k == 0xe0 && d.len() > 2 {
            cc.entry("pb".into()).or_default().push((tick, (((d[2] as u32) << 7) | d[1] as u32) as f64 / 16383.0));
        }
    }
    for (p, (t, v)) in held { notes.push(note(p, t, v, end)); }
    notes.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.p.cmp(&b.p)));
    for n in &mut notes { n.t = n.t.round().max(0.0); }
    let ticks: Vec<f64> = notes.iter().flat_map(|n| [n.t, n.t + n.d]).chain(cc.values().flatten().map(|p| p.0)).collect();
    let (s, e) = (ticks.iter().copied().fold(f64::INFINITY, f64::min), ticks.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    Take { notes, cc, s: if ticks.is_empty() { 0.0 } else { s }, e: if ticks.is_empty() { 0.0 } else { e } }
}

/// Played while stopped: milliseconds from the phrase's first message → ticks from `start` at `ticks_per_ms`.
pub fn place_stopped(ph: &[Played], start: f64, ticks_per_ms: f64) -> Vec<(f64, Vec<u8>)> {
    let Some(t0) = ph.first().map(|p| p.at) else { return vec![] };
    ph.iter().map(|p| (start + (p.at - t0) * ticks_per_ms, p.d.clone())).collect()
}

/// The MIDI track a controller plays: the armed one, else the selected one when it is a MIDI track and nothing is armed.
pub fn target(song: &project::Song, armed: Option<&str>, selected: Option<&str>) -> Option<String> {
    let ok = |id: &str| song.tracks.iter().find(|t| t.id == id).filter(|t| t.midi && project::edit::holds_clips(Some(t))).map(|t| t.id.clone());
    match armed {
        Some(a) => ok(a),
        None => selected.and_then(ok),
    }
}

/// A take into the project (the caller wraps it in one Undo step): into the MIDI clip it falls inside (merged with
/// its notes and its lanes), else a new clip over its whole bars named `name`. Returns the clip's id, or None when
/// nothing was played or the track is no MIDI track that takes clips.
pub fn put_take(e: &mut Editor, track: &str, take: &Take, name: &str) -> Option<String> {
    if take.notes.is_empty() && take.cc.is_empty() { return None; }
    let song = e.song();
    let tr = song.tracks.iter().find(|t| t.id == track)?;
    if !tr.midi || !project::edit::holds_clips(Some(tr)) { return None; }
    let map = project::edit::map_of(&song);
    let bar0 = map.tick_of_bar((map.bar_at(take.s) + 1e-9).floor());
    let end = take.e.max(take.s + 1.0);
    let host = song.clips.iter().find(|c| c.span.t == track && c.notes.is_some() && c.span.s <= take.s && c.end_tick >= end).cloned();
    let id = if let Some(c) = host {
        let fpt = 60.0 / 120.0 / PPQ * song.rate;
        let src = |t: f64| t - c.span.s + c.span.o / fpt;
        let put: Vec<NoteEdit> = take.notes.iter().map(|n| NoteEdit { p: n.p as f64, t: src(n.t).round(), d: n.d, v: n.v as f64, ..Default::default() }).collect();
        e.edit_notes_full(&c.id, &put, &[], true, false).ids?;
        let (a, b) = (src(take.s), src(end));
        for (lane, pts) in &take.cc {
            let mut all: Vec<(f64, f64)> = c.cc.as_ref().and_then(|m| m.get(lane)).map(|w| w.iter().copied().filter(|p| p.0 < a || p.0 > b).collect()).unwrap_or_default();
            all.extend(pts.iter().map(|p| (src(p.0), p.1)));
            all.sort_by(|x, y| x.0.total_cmp(&y.0));
            e.set_clip_cc(&c.id, lane, Some(&all), false);
        }
        c.id.clone()
    } else {
        let mut stop = bar0;
        while stop < end { stop += map.ticks_per_bar_at(stop); }
        let notes: Vec<(i64, f64, f64, i64)> = take.notes.iter().map(|n| (n.p, n.t - bar0, n.d, n.v)).collect();
        let id = e.add_midi_clip(track, bar0, stop - bar0, Some(name), &notes, None, true)?;
        for (lane, pts) in &take.cc {
            let v: Vec<(f64, f64)> = pts.iter().map(|p| (p.0 - bar0, p.1)).collect();
            e.set_clip_cc(&id, lane, Some(&v), false);
        }
        id
    };
    e.commit();
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::LoroDoc;
    use project::edit::Env;

    fn on(at: f64, pos: Option<f64>, k: u8, v: u8) -> Played { Played { at, pos, d: vec![0x90, k, v] } }
    fn off(at: f64, pos: Option<f64>, k: u8) -> Played { Played { at, pos, d: vec![0x80, k, 0] } }

    #[test]
    fn a_note_played_before_map_mode_still_gets_its_release() {
        let mut m = MidiIn::default();
        m.begin_take();
        m.add_from("kb", on(0.0, Some(1.0), 60, 90));
        m.set_mapped(vec![], true); // Map mode begins while the key is held
        m.add_from("kb", on(10.0, Some(2.0), 62, 90)); // a new press is the map's, not played
        m.add_from("kb", off(20.0, Some(3.0), 62));
        m.add_from("kb", off(30.0, Some(4.0), 60));
        let t = m.end_take();
        assert_eq!(t.iter().map(|p| (p.d[0], p.d[1])).collect::<Vec<_>>(), [(0x90, 60), (0x80, 60)], "the held note ends; the Map-mode press left no stray release");
        let (notes, _) = (to_take(&t.iter().map(|p| (p.at, p.d.clone())).collect::<Vec<_>>(), 1000.0).notes, ());
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].d, 30.0, "not stretched to the take's end");
    }

    #[test]
    fn phrase_is_the_last_run_within_ten_seconds() {
        let mut m = MidiIn::default();
        for p in [on(0.0, None, 60, 90), off(100.0, None, 60), on(30_000.0, None, 62, 90), off(30_200.0, None, 62), on(31_000.0, None, 64, 80), off(31_400.0, None, 64)] { m.add(p); }
        let ph = m.phrase();
        assert_eq!(ph.iter().map(|p| p.d[1]).collect::<Vec<_>>(), [62, 62, 64, 64], "the first note is 30 s back: another phrase");
    }

    #[test]
    fn phrase_starts_on_a_note_on_and_keeps_played_alike() {
        let mut m = MidiIn::default();
        for p in [on(0.0, Some(1.0), 60, 90), off(500.0, Some(2.0), 60), on(1000.0, None, 61, 90), off(1200.0, None, 61)] { m.add(p); }
        assert_eq!(m.phrase().len(), 2, "stopped now: the ones played with the song playing are another phrase");
        let mut m = MidiIn::default();
        for p in [off(0.0, None, 60), on(10.0, None, 61, 90), off(20.0, None, 61)] { m.add(p); }
        assert_eq!(m.phrase()[0].d, vec![0x90, 61, 90], "a note off with no note on is left out");
        assert!(MidiIn::default().phrase().is_empty());
    }

    #[test]
    fn a_take_is_capped_and_counts_what_it_left_out() {
        let mut m = MidiIn::default();
        m.begin_take();
        for i in 0..TAKE_MAX + 7 { m.add(on(i as f64, Some(i as f64), 60, 90)); }
        assert_eq!(m.take_dropped(), 7);
        assert_eq!(m.end_take().len(), TAKE_MAX);
        assert_eq!(m.take_dropped(), 7, "still known after Stop");
        m.begin_take();
        assert_eq!(m.take_dropped(), 0);
    }

    #[test]
    fn the_buffer_keeps_ten_minutes() {
        let mut m = MidiIn::default();
        m.add(on(0.0, None, 60, 90));
        m.add(on(KEEP_MS + 1.0, None, 61, 90));
        assert_eq!(m.len(), 1);
        m.clear();
        assert!(m.is_empty());
    }

    #[test]
    fn a_take_collects_only_what_played_with_the_song() {
        let mut m = MidiIn::default();
        m.add(on(0.0, Some(1.0), 60, 90));
        m.begin_take();
        m.add(on(10.0, None, 61, 90));
        m.add(on(20.0, Some(5.0), 62, 90));
        assert!(m.recording());
        let t = m.end_take();
        assert_eq!(t.len(), 1);
        assert!(!m.recording());
    }

    #[test]
    fn notes_and_lanes_from_messages() {
        let evs = vec![
            (0.0, vec![0x90, 60, 100]), (480.0, vec![0x80, 60, 0]),
            (480.0, vec![0x90, 64, 64]), (960.0, vec![0x90, 64, 0]), // a note on with velocity 0 is an off
            (100.0, vec![0xb0, 1, 127]), (200.0, vec![0xe0, 0, 64]),
            (300.0, vec![0x80, 70, 0]), // no note on: left out
            (1000.0, vec![0x90, 67, 80]), // held to the end
        ];
        let t = to_take(&evs, 1500.0);
        assert_eq!(t.notes, vec![
            TakeNote { p: 60, t: 0.0, d: 480.0, v: 100 }, TakeNote { p: 64, t: 480.0, d: 480.0, v: 64 }, TakeNote { p: 67, t: 1000.0, d: 500.0, v: 80 },
        ]);
        assert_eq!(t.cc["1"], vec![(100.0, 1.0)]);
        assert!((t.cc["pb"][0].1 - 8192.0 / 16383.0).abs() < 1e-9);
        assert_eq!((t.s, t.e), (0.0, 1500.0));
        assert_eq!(to_take(&[], 10.0), Take::default());
    }

    #[test]
    fn controllers_play_the_armed_midi_track_else_the_selected_one() {
        let mut ed = fresh();
        let (k, d) = (ed.add_midi_track("Keys", None, None), ed.add_track("Drums", None, None));
        let song = ed.song();
        assert_eq!(target(&song, Some(&k), Some(&d)), Some(k.clone()));
        assert_eq!(target(&song, None, Some(&k)), Some(k.clone()));
        assert_eq!(target(&song, Some(&d), Some(&k)), None, "an armed audio track keeps the controllers off the selected MIDI one");
        assert_eq!(target(&song, None, Some(&d)), None);
    }

    #[test]
    fn stopped_phrases_start_on_the_bar() {
        let ph = vec![on(5000.0, None, 60, 90), off(5500.0, None, 60)];
        let evs = place_stopped(&ph, 3840.0, 2.0);
        assert_eq!(evs.iter().map(|e| e.0).collect::<Vec<_>>(), [3840.0, 4840.0]);
    }

    fn fresh() -> Editor {
        let doc = LoroDoc::new();
        doc.set_peer_id(1).unwrap();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
    }

    #[test]
    fn a_take_makes_a_clip_on_whole_bars_and_then_joins_it() {
        let mut ed = fresh();
        let tr = ed.add_midi_track("Keys", None, None);
        let take = to_take(&[(4000.0, vec![0x90, 60, 100]), (4500.0, vec![0x80, 60, 0]), (4200.0, vec![0xb0, 1, 127])], 5000.0);
        let id = put_take(&mut ed, &tr, &take, "Capture MIDI").unwrap();
        let song = ed.song();
        let c = song.clips.iter().find(|c| c.id == id).unwrap();
        // 120 BPM in 4/4: a bar is 3840 ticks, so a take at 4000 starts on bar 2 and fits in it.
        assert_eq!((c.span.s, c.end_tick), (3840.0, 7680.0));
        let n = c.notes.as_ref().unwrap();
        assert_eq!((n.len(), n[0].p, n[0].t, n[0].d), (1, 60, 160.0, 500.0));
        assert_eq!(c.cc.as_ref().unwrap()["1"], vec![(360.0, 1.0)]);
        // A second take inside the clip joins it.
        let more = to_take(&[(5000.0, vec![0x90, 62, 90]), (5400.0, vec![0x80, 62, 0])], 5400.0);
        assert_eq!(put_take(&mut ed, &tr, &more, "Capture MIDI").as_deref(), Some(id.as_str()));
        let song = ed.song();
        assert_eq!(song.clips.iter().filter(|c| c.notes.is_some()).count(), 1);
        assert_eq!(song.clips.iter().find(|c| c.id == id).unwrap().notes.as_ref().unwrap().len(), 2);
        // Nothing played, or an audio track: nothing written.
        assert!(put_take(&mut ed, &tr, &Take::default(), "x").is_none());
        let a = ed.add_track("Drums", None, None);
        assert!(put_take(&mut ed, &a, &take, "x").is_none());
    }

    #[test]
    fn mapped_controls_move_things_and_are_not_played() {
        use crate::midimap::{Kind, Src};
        let mut m = MidiIn::default();
        m.set_mapped(vec![Src { port: "K".into(), kind: Kind::Cc, ch: 0, n: 7, hi: false }], false);
        m.add_from("K", Played { at: 1.0, pos: None, d: vec![0xb0, 7, 64] });
        m.add_from("K", Played { at: 2.0, pos: None, d: vec![0x90, 60, 90] });
        assert_eq!(m.len(), 1, "only the unmapped note is kept for playing");
        assert_eq!(m.take_pending().len(), 2, "MIDI Map sees both");
        assert!(m.take_pending().is_empty());
        m.set_mapped(vec![], true);
        m.add_from("K", Played { at: 3.0, pos: None, d: vec![0x90, 61, 90] });
        assert_eq!(m.len(), 1, "in Map mode nothing is played");
    }

    #[test]
    fn a_controller_files_port_is_never_played() {
        let mut m = MidiIn::default();
        m.add_from("o11", Played { at: 1.0, pos: None, d: vec![0x9e, 36, 100] });
        m.set_surfaces(vec!["o11".into()]);
        m.add_from("o11", Played { at: 2.0, pos: None, d: vec![0x9e, 37, 100] });
        m.add_from("o11", Played { at: 3.0, pos: None, d: vec![0x8e, 36, 0] });
        m.add_from("Keys", Played { at: 4.0, pos: None, d: vec![0x90, 60, 90] });
        assert_eq!(m.len(), 3, "the note held from before lets go; the surface's own key isn't played");
        assert_eq!(m.take_pending().len(), 4, "the surface sees them all");
    }
}
