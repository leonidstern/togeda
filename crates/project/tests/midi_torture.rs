//! Torture tests for MIDI (Leo 2026-11-28, "write some torture tests and run them headless"): random edits by the
//! thousand against the editor's rules, two people's edits merging, aliases, and big clips against the clock. The
//! checks of web/scripts/midi-torture-test.mjs (deleted with the web editor), on the Rust editor the app and `togeda` use (web removal step 5).
//! `TORTURE_SEED` and `TORTURE_ROUNDS` rerun a failure (it says its seed).

use std::time::Instant;

use loro::{ExportMode, LoroDoc};
use serde_json::{json, Value};
use togeda_project::edit::notes2::NoteEdit;
use togeda_project::edit::{played_in, Editor, Env};
use togeda_project::tempo::PPQ;
use togeda_project::types::Song;

const BAR: f64 = 4.0 * PPQ;
const NOTES_PER_CLIP_MAX: usize = 20_000;

/// mulberry32, as the TypeScript test: a failure says its seed and reruns the same.
struct Rng(u32);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 { lo + (self.f() * (hi - lo + 1) as f64).floor() as i64 }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> T { xs[(self.f() * xs.len() as f64) as usize].clone() }
    fn chance(&mut self, p: f64) -> bool { self.f() < p }
}

fn env_num(k: &str, d: u64) -> u64 { std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d) }

fn editor(user: &str, peer: u64) -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, user, Env::fixed_from(1_700_000_000_000.0, peer * 1_000_000))
}

fn midi_clips(s: &Song) -> Vec<&togeda_project::types::Clip> { s.clips.iter().filter(|c| c.notes.is_some()).map(|c| c.as_ref()).collect() }

/// Every rule a note must keep, whatever was done to it.
fn bad_notes(s: &Song) -> Vec<String> {
    let mut out = vec![];
    for c in midi_clips(s) {
        let ns = c.notes.as_ref().unwrap();
        for n in ns {
            let rp = n.op.as_ref().and_then(|o| o.get("rp")).and_then(Value::as_f64);
            let why = if !(0..=127).contains(&n.p) { "pitch" } else if !n.t.is_finite() || n.t < 0.0 { "start" } else if !(n.d >= 1.0) { "length" }
                else if !(1..=127).contains(&n.v) { "velocity" } else if n.c.is_some_and(|c| !(0.0..1.0).contains(&c)) { "chance" }
                else if n.r.is_some_and(|r| !(0.0..=126.0).contains(&r)) { "range" } else if rp.is_some_and(|r| !(2.0..=16.0).contains(&r)) { "repeats" } else { "" };
            if !why.is_empty() { out.push(format!("{}/{} {why} {n:?}", c.id, n.id)); }
        }
        if ns.len() > NOTES_PER_CLIP_MAX { out.push(format!("{} has {} notes", c.id, ns.len())); }
    }
    out
}

fn sig(c: Option<&togeda_project::types::Clip>) -> String {
    let mut v: Vec<String> = c.and_then(|c| c.notes.as_ref()).map(|ns| ns.iter().map(|n| json!([n.id, n.p, n.t, n.d, n.v, n.c.unwrap_or(1.0), n.op]).to_string()).collect()).unwrap_or_default();
    v.sort();
    v.join(",")
}

/// Linked aliases must hold the same notes and loop.
fn alias_drift(s: &Song) -> Vec<String> {
    let mut groups: std::collections::BTreeMap<String, Vec<&togeda_project::types::Clip>> = Default::default();
    for c in midi_clips(s) { if let Some(a) = &c.alias { groups.entry(a.clone()).or_default().push(c); } }
    let mut out = vec![];
    for (g, cs) in groups {
        for c in &cs[1..] {
            if sig(Some(c)) != sig(Some(cs[0])) { out.push(format!("{g}: {} and {} differ in notes", cs[0].id, c.id)); }
            if c.ml != cs[0].ml { out.push(format!("{g}: {} and {} differ in loop", cs[0].id, c.id)); }
        }
    }
    out
}

fn put(p: i64, t: f64, d: f64, v: i64) -> NoteEdit { NoteEdit { p: p as f64, t, d, v: v as f64, ..Default::default() } }

#[test]
fn thousands_of_random_edits_keep_every_note_in_its_rules() {
    let seed = env_num("TORTURE_SEED", 20261128) as u32;
    let rounds = env_num("TORTURE_ROUNDS", 1500);
    let mut r = Rng(seed);
    let mut m = editor("a", 1);
    let tracks = [m.add_midi_track("Bass", None, None), m.add_midi_track("Keys", None, None), m.add_midi_track("Drums", None, None)];
    for t in &tracks { m.add_midi_clip(t, 0.0, 2.0 * BAR, None, &[], None, true).unwrap(); }
    let mut fail = None;
    for i in 0..rounds {
        let s = m.song();
        let cs = midi_clips(&s);
        let c = (*r.pick(&cs)).clone();
        let ns = c.notes.clone().unwrap_or_default();
        let total: usize = cs.iter().map(|x| x.notes.as_ref().map_or(0, |n| n.len())).sum();
        let act = r.int(0, 12);
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match act {
            0..=2 => { // a few notes, some off the clip, some odd
                let k = r.int(1, 12);
                let p: Vec<NoteEdit> = (0..k).map(|_| {
                    let huge = if r.chance(0.02) { 1e9 } else { 2.0 * BAR };
                    let d = r.pick(&[0.0, 1.0, -5.0, PPQ / 4.0, 5.0 * BAR, huge]);
                    let mut e = put(r.int(-20, 150), r.int(-PPQ as i64, 3 * BAR as i64) as f64, d, r.int(-10, 200));
                    e.c = r.pick(&[None, Some(Some(0.0)), Some(Some(0.5)), Some(Some(1.0)), Some(Some(2.0)), Some(Some(-1.0))]);
                    e.r = r.pick(&[None, Some(Some(0.0)), Some(Some(40.0)), Some(Some(500.0))]);
                    e
                }).collect();
                let agent = r.chance(0.3);
                m.edit_notes_full(&c.id, &p, &[], true, agent);
            }
            3 => { // move, change or remove existing notes
                if ns.is_empty() { return; }
                let some: Vec<&togeda_project::types::Note> = ns.iter().filter(|_| r.chance(0.3)).collect();
                let moved: Vec<NoteEdit> = some.into_iter().map(|n| {
                    let mut e = NoteEdit::of(n);
                    e.p += r.int(-3, 3) as f64; e.t += r.int(-PPQ as i64, PPQ as i64) as f64; e.v += r.int(-30, 30) as f64;
                    e
                }).collect();
                let gone: Vec<String> = ns.iter().filter(|_| r.chance(0.1)).map(|n| n.id.clone()).collect();
                m.edit_notes_full(&c.id, &moved, &gone, true, false);
            }
            4 => { // operators
                let some: Vec<&togeda_project::types::Note> = ns.iter().filter(|_| r.chance(0.4)).collect();
                let p: Vec<NoteEdit> = some.into_iter().map(|n| {
                    let mut e = NoteEdit::of(n);
                    let which = r.int(0, 3);
                    e.op = Some(match which {
                        0 => None,
                        1 => Some(json!({ "rp": r.int(-3, 40), "rc": r.pick(&[-5.0, 0.0, 0.6, 5.0]) })),
                        2 => Some(json!({ "oc": r.pick(&["first", "later"]) })),
                        _ => Some(json!({ "rec": [r.int(0, 20), r.int(-1, 70000)] })),
                    });
                    e
                }).collect();
                m.edit_notes_full(&c.id, &p, &[], true, false);
            }
            5 => {
                let lp = if r.chance(0.3) { None } else { Some((r.int(-PPQ as i64, BAR as i64) as f64, r.pick(&[0.0, 1.0, PPQ / 4.0, BAR, 10.0 * BAR, -BAR]))) };
                m.set_midi_loop(&c.id, lp, true);
            }
            // Copies stop at 40 clips or 60,000 notes in all, as in the TypeScript test (Loro's history grows with each).
            6 => if cs.len() < 40 && total < 60_000 { m.duplicate(&[c.id.clone()]); m.doc.commit(); },
            7 => { let other = r.pick(&cs).id.clone(); m.link_aliases(&[c.id.clone(), other]); m.doc.commit(); }
            8 => { m.unlink_aliases(&[c.id.clone()]); m.doc.commit(); }
            9 => { // lock and unlock some notes for agents
                let on = r.chance(0.5);
                let p: Vec<NoteEdit> = ns.iter().filter(|_| r.chance(0.2)).map(|n| NoteEdit { lk: Some(on), ..NoteEdit::of(n) }).collect();
                m.edit_notes_full(&c.id, &p, &[], true, false);
            }
            10 => m.lock_clip_notes(&c.id, r.chance(0.3), true),
            11 => if total < 60_000 { // split a clip (aliases and notes go with both halves)
                let len = (c.end_tick - c.span.s).round().max(2.0) as i64;
                let at = c.span.s + r.int(1, (len - 1).max(1)) as f64;
                m.split(&[c.id.clone()], at);
                m.doc.commit();
            },
            _ => if r.chance(0.05) && cs.len() > 3 { m.soft_delete(&[c.id.clone()]); m.doc.commit(); },
        }));
        if run.is_err() { fail = Some(format!("seed {seed} round {i} action {act} on {} panicked", c.id)); break; }
        if i % 250 == 0 || i + 1 == rounds {
            let s = m.song();
            let bad: Vec<String> = bad_notes(&s).into_iter().chain(alias_drift(&s)).take(4).collect();
            if !bad.is_empty() { fail = Some(format!("seed {seed} round {i}: {}", bad.join("; "))); break; }
        }
    }
    assert!(fail.is_none(), "{}", fail.unwrap());
    let s = m.song();
    assert!(bad_notes(&s).is_empty(), "every note keeps its rules: {:?}", &bad_notes(&s)[..bad_notes(&s).len().min(3)]);
    assert!(alias_drift(&s).is_empty(), "linked aliases still hold the same notes and loop: {:?}", alias_drift(&s));

    // What plays: nothing outside the window asked for, all over the clip and loop.
    for c in midi_clips(&s) {
        for k in 0..20 {
            let a = k as f64 * BAR - PPQ;
            let b = a + r.int(1, 3 * BAR as i64) as f64;
            for n in played_in(c.notes.as_ref().unwrap(), c.ml, a, b) {
                assert!(n.t < b && n.t + n.d > a && n.d >= 1.0, "seed {seed}: {} [{a},{b}) gave {n:?}", c.id);
            }
        }
    }

    // The doc reads back the same after a save and load.
    let again = LoroDoc::new();
    again.import(&m.doc.export(ExportMode::Snapshot).unwrap()).unwrap();
    let m2 = Editor::new(again, None, "b", Env::fixed(1_700_000_000_000.0));
    let s2 = m2.song();
    for c in midi_clips(&s) {
        let c2 = s2.clips.iter().find(|x| x.id == c.id).map(|x| x.as_ref());
        assert_eq!(sig(Some(c)), sig(c2), "a snapshot of the tortured project reads back the same ({})", c.id);
        assert_eq!(c.alias, c2.and_then(|x| x.alias.clone()), "…aliases too ({})", c.id);
    }
}

#[test]
fn two_people_editing_linked_aliases_at_once_end_up_the_same() {
    let seed = env_num("TORTURE_SEED", 20261128) as u32 + 1;
    let mut r = Rng(seed);
    for trial in 0..30 {
        let mut a = editor("a", 1);
        let t = a.add_midi_track("Keys", None, None);
        let first: Vec<(i64, f64, f64, i64)> = (0..8).map(|i| (60 + i, i as f64 * PPQ / 2.0, PPQ / 2.0, 100)).collect();
        let c1 = a.add_midi_clip(&t, 0.0, BAR, None, &first, None, true).unwrap();
        let c2 = a.add_midi_clip(&t, 2.0 * BAR, BAR, None, &[], None, true).unwrap();
        a.link_aliases(&[c1.clone(), c2.clone()]);
        a.doc.commit();
        let bdoc = LoroDoc::new();
        bdoc.set_peer_id(2).unwrap();
        bdoc.import(&a.doc.export(ExportMode::Snapshot).unwrap()).unwrap();
        let mut b = Editor::new(bdoc, None, "b", Env::fixed_from(1_700_000_000_000.0, 2_000_000));
        // Each edits for a while without hearing the other: either alias, same notes or different ones.
        for _ in 0..30 {
            for m in [&mut a, &mut b] {
                let id = if r.chance(0.5) { c1.clone() } else { c2.clone() };
                let ns = m.song().clips.iter().find(|c| c.id == id).and_then(|c| c.notes.clone()).unwrap_or_default();
                match r.int(0, 3) {
                    0 if !ns.is_empty() => { let n = r.pick(&ns); let mut e = NoteEdit::of(&n); e.v = r.int(1, 127) as f64; e.p = r.int(40, 90) as f64; m.edit_notes_full(&id, &[e], &[], true, false); }
                    1 => { m.edit_notes_full(&id, &[put(r.int(40, 90), r.int(0, BAR as i64 - 1) as f64, PPQ / 4.0, 90)], &[], true, false); }
                    2 if !ns.is_empty() => { let n = r.pick(&ns); m.edit_notes_full(&id, &[], &[n.id], true, false); }
                    _ => { let lp = if r.chance(0.5) { None } else { Some((0.0, r.pick(&[PPQ, 2.0 * PPQ, BAR]))) }; m.set_midi_loop(&id, lp, true); }
                }
            }
        }
        // Merge both ways, in either order.
        let ua = a.doc.export(ExportMode::all_updates()).unwrap();
        let ub = b.doc.export(ExportMode::all_updates()).unwrap();
        if r.chance(0.5) { a.doc.import(&ub).unwrap(); b.doc.import(&ua).unwrap(); } else { b.doc.import(&ua).unwrap(); a.doc.import(&ub).unwrap(); }
        let (ma, mb) = (Editor::new(a.doc.clone(), None, "a", Env::fixed(0.0)), Editor::new(b.doc.clone(), None, "b", Env::fixed(0.0)));
        let (sa, sb) = (ma.song(), mb.song());
        let clip = |s: &Song, id: &str| s.clips.iter().find(|c| c.id == id).map(|c| c.as_ref().clone());
        assert_eq!(sig(clip(&sa, &c1).as_ref()), sig(clip(&sb, &c1).as_ref()), "trial {trial} (seed {seed}): the two people see different notes after merging");
        assert!(bad_notes(&sa).is_empty(), "trial {trial}: {:?}", bad_notes(&sa));
        assert!(alias_drift(&sa).is_empty(), "trial {trial}: {:?}", alias_drift(&sa));
    }
}

#[test]
fn a_full_clip_keeps_its_cap_and_its_speed() {
    let mut m = editor("a", 1);
    let t = m.add_midi_track("Keys", None, None);
    let id = m.add_midi_clip(&t, 0.0, 64.0 * BAR, None, &[], None, true).unwrap();
    let many: Vec<NoteEdit> = (0..NOTES_PER_CLIP_MAX + 500).map(|i| put(36 + (i % 60) as i64, (i % 4096) as f64 * PPQ / 16.0, PPQ / 8.0, 90)).collect();
    let t0 = Instant::now();
    m.edit_notes_full(&id, &many, &[], true, false);
    let took = t0.elapsed().as_millis();
    let s = m.song();
    let notes = s.clips.iter().find(|c| c.id == id).unwrap().notes.clone().unwrap();
    assert_eq!(notes.len(), NOTES_PER_CLIP_MAX, "the per-clip cap holds: {} notes asked", NOTES_PER_CLIP_MAX + 500);
    assert!(took < 3000, "writing {NOTES_PER_CLIP_MAX} notes in one edit takes under 3 s ({took} ms)");
    // Reading what plays, a 16th at a time over 64 bars of a full clip.
    let t1 = Instant::now();
    let mut n = 0;
    let mut a = 0.0;
    while a < 64.0 * BAR { n += played_in(&notes, None, a, a + PPQ / 4.0).len(); a += PPQ / 4.0; }
    assert!(n > 0 && t1.elapsed().as_millis() < 4000, "reading what plays a 16th at a time takes under 4 s ({} ms)", t1.elapsed().as_millis());
    // A 1-tick loop answers a bar's notes without hanging.
    let t2 = Instant::now();
    let _ = played_in(&notes, Some((0.0, 1.0)), 0.0, BAR);
    assert!(t2.elapsed().as_millis() < 2000, "a 1-tick loop answers a bar without hanging ({} ms)", t2.elapsed().as_millis());
}
