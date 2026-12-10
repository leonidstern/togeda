//! Timeline fixes (bug hunt 2026-12-03): the arrangement timeline's clip edits. Each test failed while its bug was there.
//! Fixture: 120 BPM, 48 kHz, so one beat is 24000 frames and 960 ticks.
use editor_core::edit::EditDoc;
use project::edit::clips::NewClip;
use project::edit::{length_ticks, Env};
use project::types::{Clip, Song};
use project::PPQ;

const BEAT: f64 = 24000.0;

fn doc() -> (tempfile::TempDir, EditDoc) {
    let dir = tempfile::tempdir().unwrap();
    let f = editor_core::fixture::make_project(dir.path(), "Hunt").unwrap();
    (dir, EditDoc::open_with(&f.togeda, "t", Env::fixed(1.7e12)).unwrap())
}
fn blob(d: &EditDoc) -> String { d.song().clips.iter().find_map(|c| c.blob.clone()).unwrap() }
fn track(d: &mut EditDoc, name: &str) -> String {
    let b = blob(d);
    d.ed.tx("Setup", |e| { e.add_file(&b, "Spec file", 16.0 * BEAT, None, true); e.add_track(name, None, None) })
}
fn add(d: &mut EditDoc, t: &str, at: f64, beats: f64, from: f64) -> String {
    let b = blob(d);
    d.ed.tx("Setup", |e| e.add_clip(NewClip { track: t.into(), tick: at * PPQ, blob: Some(b), frames: beats * BEAT, name: "c".into(), offset: from * BEAT, lane: None, ch: None }, true))
}
fn get(d: &EditDoc, id: &str) -> Clip { (**d.song().clips.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no clip {id}"))).clone() }
fn live(s: &Song, t: &str) -> Vec<Clip> { let mut v: Vec<Clip> = s.clips.iter().filter(|c| c.span.t == t).map(|c| (**c).clone()).collect(); v.sort_by(|a, b| a.span.s.total_cmp(&b.span.s)); v }
fn end(d: &EditDoc, id: &str) -> f64 { let s = d.song(); let c = get(d, id); c.span.s + length_ticks(&s, &c) }
fn beats(ticks: f64) -> f64 { ticks / PPQ }
fn fades(c: &Clip) -> (f64, f64) {
    let f = editor_core::clipprops::fades_of(c, Some(16.0 * BEAT));
    (f.fin, f.fout)
}

// Split (Cmd+E) must leave the audio sounding as before (EDT-CLIP-5): a long fade-out the person drew at the clip's
// end stays at that end, on the right-hand piece, and the left piece doesn't fade out at the cut.
#[test]
fn split_keeps_a_drawn_fade_out_at_the_clips_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 8.0, 0.0);
    d.ed.tx("Fades", |e| e.set_fades(&[(id.clone(), serde_json::json!([0.0, 2.0 * BEAT, "lin", "lin"]), None, None)]));
    let right = d.split(&[id.clone()], 4.0);
    assert_eq!(right.len(), 1);
    let (l, r) = (get(&d, &id), get(&d, &right[0]));
    assert_eq!(fades(&r).1, 2.0 * BEAT, "the 2-beat fade-out stays at the end of the audio (right piece)");
    assert!(fades(&l).1 < 0.1 * BEAT, "the left piece doesn't fade out 2 beats before the cut: {:?}", fades(&l));
}

// The same for Insert Silence across a clip (Pro Tools keeps the fade-out on the piece after the silence).
#[test]
fn insert_silence_keeps_a_drawn_fade_out_at_the_clips_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 8.0, 0.0);
    d.ed.tx("Fades", |e| e.set_fades(&[(id.clone(), serde_json::json!([0.0, 2.0 * BEAT, "lin", "lin"]), None, None)]));
    d.ed.tx("Insert Silence", |e| e.insert_time(4.0 * PPQ, 4.0 * PPQ));
    let v = live(&d.song(), &a);
    assert_eq!(v.len(), 2);
    assert_eq!(fades(&v[1]).1, 2.0 * BEAT, "the fade-out stays at the audio's end");
    assert!(fades(&v[0]).1 < 0.1 * BEAT, "no 2-beat fade-out before the silence: {:?}", fades(&v[0]));
}

// Nudge (the arrows) moves the selected clips together: when the first one can't go further left, the group must
// keep its spacing (Pro Tools stops the whole selection), not squash the first clip onto the others.
#[test]
fn nudging_a_group_left_at_the_start_keeps_its_spacing() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.5, 1.0, 0.0);
    let y = add(&mut d, &a, 4.0, 1.0, 0.0);
    let gap = get(&d, &y).span.s - get(&d, &x).span.s;
    d.move_clips(&[x.clone(), y.clone()], -1.0, 0, false); // one nudge of a beat to the left
    let now = get(&d, &y).span.s - get(&d, &x).span.s;
    assert_eq!(beats(now), beats(gap), "spacing between the nudged clips changed: x at {}, y at {}", beats(get(&d, &x).span.s), beats(get(&d, &y).span.s));
}

// Duplicate (Cmd+D) puts the copy right after the clip, end to end (EDT-CLIP-6), also for a clip whose length isn't
// whole beats (an unwarped one-shot): no gap.
#[test]
fn duplicate_of_a_clip_with_a_fractional_length_leaves_no_gap() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 1.5, 0.0);
    let new = d.ed.tx("Duplicate", |e| e.duplicate(&[id.clone()]));
    assert_eq!(beats(get(&d, &new[0]).span.s), beats(end(&d, &id)), "copy starts where the clip ends");
}

// Delete on selected time inside a clip (EDT-SEL-3: "audio outside is untouched"): the piece after the gap keeps the
// clip's drawn fade-out at its end, and the piece before doesn't get it at the gap.
#[test]
fn delete_on_a_range_inside_a_clip_keeps_the_fade_out_at_the_clips_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 8.0, 0.0);
    d.ed.tx("Fades", |e| e.set_fades(&[(id.clone(), serde_json::json!([0.0, 2.0 * BEAT, "lin", "lin"]), None, None)]));
    d.ed.tx("Delete", |e| e.clear_range(&[a.clone()], 2.0 * PPQ, 3.0 * PPQ));
    let v = live(&d.song(), &a);
    assert_eq!(v.len(), 2);
    assert_eq!(fades(&v[1]).1, 2.0 * BEAT, "the fade-out stays at the audio's end");
    assert!(fades(&v[0]).1 < 0.1 * BEAT, "no 2-beat fade-out before the gap: {:?}", fades(&v[0]));
}

fn fresh() -> project::edit::Editor {
    let doc = loro::LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    project::edit::Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}
const BAR: f64 = 3840.0;
fn markers(ed: &project::edit::Editor) -> Vec<(f64, String)> {
    let mut v: Vec<(f64, String)> = ed.song().markers.iter().map(|m| (m.tick, m.name.clone())).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

// Delete Time (EDT-SEL-8) over a section that starts inside the range when another section starts exactly at the
// range's end: the inner one is moved to the cut and the one at the end slides onto the cut too, so two sections
// start at the same place (a zero-length section pill, jump keys 1-9 off by one).
#[test]
fn delete_time_never_leaves_two_sections_at_the_cut() {
    let mut ed = fresh();
    ed.add_marker(0.0, "Intro");
    ed.add_marker(1.5 * BAR, "Build");
    ed.add_marker(2.0 * BAR, "Chorus");
    ed.delete_time(BAR, 2.0 * BAR);
    let at_cut: Vec<_> = markers(&ed).into_iter().filter(|m| m.0 == BAR).collect();
    assert_eq!(at_cut.len(), 1, "one section at the cut, got {:?}", markers(&ed));
    assert_eq!(at_cut[0].1, "Chorus", "the section whose music now plays there");
}

// The same cut with two sections inside it: the music now at the cut is the later one's ("B"), as the tempo map keeps
// the last change inside a deleted range (shift_tempo_map `last_in`); the section names the wrong music otherwise.
#[test]
fn delete_time_keeps_the_section_whose_music_follows_the_cut() {
    let mut ed = fresh();
    ed.add_marker(0.0, "Intro");
    ed.add_marker(1.25 * BAR, "A");
    ed.add_marker(1.5 * BAR, "B");
    ed.delete_time(BAR, 2.0 * BAR);
    assert_eq!(markers(&ed), vec![(0.0, "Intro".to_string()), (BAR, "B".to_string())]);
}
