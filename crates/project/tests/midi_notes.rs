//! MIDI tracks, clips and notes in the model (midi-notes-test.mjs): clips that follow the tempo, note edits by id, a
//! split, the loop's repeats, two people's note edits merging, values an edit doesn't give staying, locks for agents,
//! note operators, Clip Aliases, and MIDI and audio kept apart. The tools on notes are in crates/cli/src/midi.rs.
use loro::LoroDoc;
use togeda_project::edit::notes2::NoteEdit;
use togeda_project::edit::{played_in, notes_in, Editor, Env, Move, NewClip};
use togeda_project::types::{Clip, Note};

const PPQ: f64 = 960.0;
const BAR: f64 = 4.0 * PPQ;

fn open(name: &str, peer: u64) -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, name, Env::fixed_from(1_700_000_000_000.0, peer * 1000))
}
fn sync(a: &Editor, b: &Editor) {
    a.doc.import(&b.doc.export(loro::ExportMode::updates(&a.doc.oplog_vv())).unwrap()).unwrap();
    b.doc.import(&a.doc.export(loro::ExportMode::updates(&b.doc.oplog_vv())).unwrap()).unwrap();
    a.remote_changed();
    b.remote_changed();
}
fn clip(ed: &Editor, id: &str) -> Clip { (*ed.song().clips.iter().find(|c| c.id == id).unwrap().clone()).clone() }
fn notes(ed: &Editor, id: &str) -> Vec<Note> { clip(ed, id).notes.unwrap() }
fn new(p: i64, t: f64, d: f64, v: i64) -> NoteEdit { NoteEdit { p: p as f64, t, d, v: v as f64, ..Default::default() } }
fn edit(n: &Note) -> NoteEdit { NoteEdit { id: Some(n.id.clone()), p: n.p as f64, t: n.t, d: n.d, v: n.v as f64, ..Default::default() } }

#[test]
fn midi_clips_and_their_notes() {
    let mut m = open("a", 1);
    let t = m.add_midi_track("Bass", None, None);
    let tr = m.song().tracks.iter().find(|x| x.id == t).cloned().unwrap();
    assert!(tr.midi && tr.kind == "audio", "a MIDI track is an audio track marked midi");
    let audio = m.add_track("Audio 1", None, None);
    assert!(m.add_midi_clip(&audio, 0.0, BAR, None, &[], None, true).is_none(), "an audio track takes no MIDI clip");
    let id = m.add_midi_clip(&t, BAR, 2.0 * BAR, None, &[(60, 0.0, PPQ, 100), (64, PPQ, PPQ, 90)], None, true).unwrap();
    let c = clip(&m, &id);
    assert!(c.notes.as_ref().unwrap().len() == 2 && c.blob.is_none());
    assert_eq!(c.end_tick - c.span.s, 2.0 * BAR, "it lasts its bars");
    m.set_tempo(90.0, 0.0);
    let c = clip(&m, &id);
    assert!((c.end_tick - c.span.s - 2.0 * BAR).abs() < 1.0, "…and still 2 bars at 90 BPM: {}", c.end_tick - c.span.s);
    m.set_tempo(120.0, 0.0);

    let added = m.edit_notes_full(&id, &[new(67, 2.0 * PPQ, PPQ / 2.0, 110)], &[], true, false).ids.unwrap()[0].clone();
    assert!(notes(&m, &id).iter().any(|n| n.id == added && n.p == 67), "a new note gets its own id");
    let first = notes(&m, &id).into_iter().find(|n| n.p == 60).unwrap();
    m.edit_notes_full(&id, &[NoteEdit { p: 62.0, ..edit(&first) }], &[], true, false);
    let ns = notes(&m, &id);
    assert!(ns.iter().find(|n| n.id == first.id).unwrap().p == 62 && ns.len() == 3, "changed in place");
    m.edit_notes_full(&id, &[], &[added.clone()], true, false);
    assert!(!notes(&m, &id).iter().any(|n| n.id == added));
    let bad = m.edit_notes_full(&id, &[new(200, 0.0, 10.0, 100), new(60, 0.0, 0.0, 100)], &[], true, false);
    assert_eq!(bad.ids.map(|x| x.len()), Some(0), "bad notes are left out");

    // A split in the middle: each piece keeps the notes and plays its part.
    m.split(&[id.clone()], 2.0 * BAR);
    let s = m.song();
    let mut pieces: Vec<&Clip> = s.clips.iter().filter(|c| c.span.t == t).map(|c| &**c).collect();
    pieces.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
    assert_eq!(pieces.len(), 2);
    assert!(pieces.iter().all(|p| p.notes.as_ref().unwrap().len() == 2));
    let fpt = 60.0 / 120.0 / PPQ * 48000.0;
    let heard = |p: &Clip| { let o = p.span.o / fpt; notes_in(p.notes.as_ref().unwrap(), p.ml, o, o + p.span.n / fpt).iter().map(|n| n.p).collect::<Vec<_>>() };
    assert_eq!(heard(pieces[0]), [62, 64]);
    assert!(heard(pieces[1]).is_empty());
}

#[test]
fn the_loop_repeats_its_notes() {
    let n = |id: &str, p: i64, t: f64, d: f64| Note { id: id.into(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None };
    let ns = [n("a", 60, 0.0, PPQ / 2.0), n("b", 64, PPQ, 2.0 * PPQ), n("c", 67, 5.0 * PPQ, PPQ)];
    let got = notes_in(&ns, Some((0.0, 2.0 * PPQ)), 0.0, 8.0 * PPQ);
    assert_eq!((got.iter().filter(|x| x.id == "a").count(), got.iter().filter(|x| x.id == "b").count()), (4, 4));
    assert!(!got.iter().any(|x| x.id == "c"), "a note past the loop isn't heard");
    assert!(got.iter().filter(|x| x.id == "b").all(|x| x.d == PPQ), "a note past the loop's end is cut at it");
}

#[test]
fn two_people_edit_different_notes_at_once() {
    let mut a = open("anna", 1);
    let t = a.add_midi_track("Keys", None, None);
    let id = a.add_midi_clip(&t, 0.0, BAR, None, &[(60, 0.0, PPQ, 100), (64, PPQ, PPQ, 100)], None, true).unwrap();
    let mut b = open("ben", 2);
    sync(&a, &b);
    let ns = notes(&a, &id);
    a.edit_notes_full(&id, &[NoteEdit { v: 40.0, ..edit(&ns[0]) }], &[], true, false);
    b.edit_notes_full(&id, &[NoteEdit { p: 65.0, ..edit(&ns[1]) }], &[], true, false);
    sync(&a, &b);
    let (na, nb) = (notes(&a, &id), notes(&b, &id));
    assert_eq!(na.iter().find(|n| n.id == ns[0].id).unwrap().v, 40);
    assert_eq!(na.iter().find(|n| n.id == ns[1].id).unwrap().p, 65);
    assert_eq!(na, nb);
}

#[test]
fn values_an_edit_doesnt_give_stay() {
    let mut m = open("a", 1);
    let t = m.add_midi_track("Hats", None, None);
    let id = m.add_midi_clip(&t, 0.0, BAR, None, &[(42, 0.0, 120.0, 100)], None, true).unwrap();
    let h = notes(&m, &id)[0].clone();
    m.edit_notes_full(&id, &[NoteEdit { c: Some(Some(0.5)), r: Some(Some(30.0)), ..edit(&h) }], &[], true, false);
    let back = notes(&m, &id)[0].clone();
    assert_eq!((back.c, back.r), (Some(0.5), Some(30.0)));
    m.edit_notes_full(&id, &[NoteEdit { v: 90.0, ..edit(&back) }], &[], true, false);
    let n = notes(&m, &id)[0].clone();
    assert_eq!((n.c, n.v), (Some(0.5), 90), "chance stays through an edit that doesn't give it");
    m.edit_notes_full(&id, &[NoteEdit { off: Some(true), ..edit(&n) }], &[], true, false);
    m.edit_notes_full(&id, &[NoteEdit { v: 80.0, ..edit(&n) }], &[], true, false);
    let n = notes(&m, &id)[0].clone();
    assert!(n.off && n.v == 80, "a deactivated note stays off");
}

#[test]
fn locks_for_agents() {
    let mut m = open("a", 1);
    let t = m.add_midi_track("Keys", None, None);
    let id = m.add_midi_clip(&t, 0.0, BAR, None, &[(60, 0.0, PPQ, 100), (64, PPQ, PPQ, 100)], None, true).unwrap();
    let ns = notes(&m, &id);
    m.edit_notes_full(&id, &[NoteEdit { lk: Some(true), ..edit(&ns[0]) }], &[], true, false);
    assert!(notes(&m, &id)[0].lk, "a locked note reads back locked");
    let ids: Vec<String> = notes(&m, &id).iter().map(|n| n.id.clone()).collect();
    let done = m.edit_notes_full(&id, &[], &ids, true, true);
    assert_eq!(done.locked, 1);
    assert_eq!(notes(&m, &id).iter().map(|n| n.p).collect::<Vec<_>>(), [60], "an agent's clear leaves the locked note");
    let locked = notes(&m, &id)[0].clone();
    m.edit_notes_full(&id, &[NoteEdit { t: PPQ, ..edit(&locked) }], &[], true, true);
    assert_eq!(notes(&m, &id)[0].t, 0.0, "…and moving it does nothing");
    m.edit_notes_full(&id, &[NoteEdit { t: PPQ, ..edit(&locked) }], &[], true, false);
    let n = notes(&m, &id)[0].clone();
    assert!(n.t == PPQ && n.lk, "the person still moves it, and it stays locked");
    m.lock_clip_notes(&id, true, true);
    assert!(m.edit_notes_full(&id, &[new(62, 0.0, PPQ, 90)], &[], true, true).ids.is_none(), "a clip locked for agents refuses them");
    assert_eq!(m.edit_notes_full(&id, &[new(62, 0.0, PPQ, 90)], &[], true, false).ids.map(|x| x.len()), Some(1), "…the person still edits it");
}

#[test]
fn note_operators_play_as_written() {
    let mut m = open("a", 1);
    let t = m.add_midi_track("Hats", None, None);
    let id = m.add_midi_clip(&t, 0.0, 4.0 * BAR, None, &[(42, 0.0, PPQ, 100), (36, PPQ, PPQ, 100), (38, 2.0 * PPQ, PPQ, 60)], None, true).unwrap();
    let ns = notes(&m, &id);
    let by = |p: i64| ns.iter().find(|n| n.p == p).unwrap();
    let op = |v: serde_json::Value| Some(Some(v));
    m.edit_notes_full(&id, &[
        NoteEdit { op: op(serde_json::json!({ "rp": 4 })), ..edit(by(42)) },
        NoteEdit { op: op(serde_json::json!({ "oc": "first" })), ..edit(by(36)) },
        NoteEdit { op: op(serde_json::json!({ "rec": [2, 2] })), ..edit(by(38)) },
    ], &[], true, false);
    m.set_midi_loop(&id, Some((0.0, BAR)), true);
    let c = clip(&m, &id);
    let all = c.notes.as_ref().unwrap();
    let hits: Vec<f64> = played_in(all, c.ml, 0.0, BAR).iter().filter(|n| n.p == 42).map(|n| n.t).collect();
    assert_eq!(hits, [0.0, 240.0, 480.0, 720.0], "4 repeats inside its length");
    let passes: Vec<Vec<i64>> = (0..4).map(|i| played_in(all, c.ml, i as f64 * BAR, (i + 1) as f64 * BAR).iter().map(|n| n.p).collect()).collect();
    assert!(passes[0].contains(&36) && !passes[1].contains(&36) && !passes[3].contains(&36), "occurrence first: {passes:?}");
    assert!(!passes[0].contains(&38) && passes[1].contains(&38) && !passes[2].contains(&38) && passes[3].contains(&38), "recurrence 2: {passes:?}");
    assert_eq!(by(42).id, notes(&m, &id).iter().find(|n| n.p == 42).unwrap().id);
    assert_eq!(notes(&m, &id).iter().find(|n| n.p == 42).unwrap().op.as_ref().unwrap()["rp"].as_f64(), Some(4.0), "the op reads back");
}

#[test]
fn clip_aliases_follow_each_other() {
    let mut m = open("a", 1);
    let t = m.add_midi_track("Hats", None, None);
    let id = m.add_midi_clip(&t, 0.0, BAR, None, &[(42, 0.0, PPQ, 100), (36, PPQ, PPQ, 100)], None, true).unwrap();
    m.set_midi_loop(&id, Some((0.0, BAR)), true);
    let a = m.add_midi_clip(&t, 4.0 * BAR, BAR, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
    m.link_aliases(&[id.clone(), a.clone()]);
    m.commit();
    assert_eq!(notes(&m, &a).len(), 2, "the second clip takes the first one's notes");
    assert_eq!(clip(&m, &a).ml.map(|x| x.1), Some(BAR));
    assert!(m.aliases_of(&id).contains(&a));
    let kick = notes(&m, &a).into_iter().find(|n| n.p == 36).unwrap();
    m.edit_notes_full(&a, &[NoteEdit { v: 33.0, ..edit(&kick) }, new(50, 3.0 * PPQ, PPQ, 90)], &[], true, false);
    let first = notes(&m, &id);
    assert!(first.iter().any(|n| n.id == kick.id && n.v == 33) && first.iter().any(|n| n.p == 50), "an edit to one is an edit to the other, same ids");
    m.edit_notes_full(&id, &[], &[kick.id.clone()], true, false);
    assert!(!notes(&m, &a).iter().any(|n| n.id == kick.id), "a removed note goes from both");
    let copy = m.duplicate(&[a.clone()])[0].clone();
    m.commit();
    assert!(m.aliases_of(&id).len() == 2 && m.aliases_of(&id).contains(&copy), "a duplicate stays linked");
    m.unlink_aliases(&[a.clone()]);
    m.commit();
    m.edit_notes_full(&id, &[new(70, 0.0, PPQ, 90)], &[], true, false);
    assert!(!notes(&m, &a).iter().any(|n| n.p == 70) && !notes(&m, &a).is_empty(), "an unlinked clip keeps its notes and stops following");
    assert!(notes(&m, &copy).iter().any(|n| n.p == 70));
}

#[test]
fn midi_and_audio_stay_apart() {
    let mut m = open("a", 1);
    let midi = m.add_midi_track("Keys", None, None);
    let midi2 = m.add_midi_track("Bass", None, None);
    let audio = m.add_track("Audio 1", None, None);
    let id = m.add_midi_clip(&midi, 0.0, BAR, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
    let wav = m.add_clip(NewClip::audio(&audio, 0.0, &"a".repeat(64), 48000.0, "Vox"), true);
    let on = |m: &Editor, x: &str| clip(m, x).span.t;
    let to = |m: &Editor, x: &str, t: &str| Move { id: x.into(), span: togeda_project::types::Span { t: t.into(), ..clip(m, x).span }, lane: None };
    let mv = to(&m, &id, &audio);
    m.place_clips(vec![mv], false);
    assert_eq!(on(&m, &id), midi, "a MIDI clip moved onto an audio track stays");
    let mv = to(&m, &wav, &midi);
    m.place_clips(vec![mv], false);
    assert_eq!(on(&m, &wav), audio, "an audio clip moved onto a MIDI track stays");
    let (sp, sw) = (to(&m, &id, &audio).span, to(&m, &wav, &midi).span);
    m.set_span(&id, sp, true);
    m.set_span(&wav, sw, true);
    assert!(on(&m, &id) == midi && on(&m, &wav) == audio, "set_span keeps them apart too");
    let mv = to(&m, &id, &audio);
    assert!(m.place_clips(vec![mv], true).is_empty(), "a copy onto the other kind makes nothing");
    let mv = to(&m, &id, &midi2);
    m.place_clips(vec![mv], false);
    assert_eq!(on(&m, &id), midi2, "a MIDI clip still moves between MIDI tracks");
    let s = m.song();
    assert!(Editor::fits_at(&s, &id, &midi, false) && !Editor::fits_at(&s, &id, &audio, false) && Editor::fits_at(&s, &wav, &audio, false) && !Editor::fits_at(&s, &wav, &midi2, false));
    // A MIDI clip left on an audio track from before: its notes don't change there.
    let Some(loro::ValueOrContainer::Container(loro::Container::Map(c))) = m.doc.get_map("clips").get(&id) else { panic!() };
    let sp = clip(&m, &id).span;
    c.insert("span", loro::LoroValue::from(serde_json::json!({ "t": audio, "s": sp.s, "o": sp.o, "n": sp.n }))).unwrap();
    m.commit();
    assert!(m.edit_notes_full(&id, &[new(62, 0.0, PPQ, 90)], &[], true, false).ids.is_none() && notes(&m, &id).len() == 1);
    let mv = to(&m, &id, &midi);
    m.place_clips(vec![mv], false);
    assert_eq!(on(&m, &id), midi);
    assert_eq!(m.edit_notes_full(&id, &[new(62, 0.0, PPQ, 90)], &[], true, false).ids.map(|x| x.len()), Some(1), "back on a MIDI track its notes edit again");
}
