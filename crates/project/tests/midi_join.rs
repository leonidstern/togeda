//! Consolidate on a MIDI track (#839, Live's Cmd+J): the MIDI clips in a span become one clip, notes where they
//! played, gaps empty, a loop's repeats written out, controller lanes kept, one Undo step.
use loro::LoroDoc;
use togeda_project::edit::{Editor, Env};
use togeda_project::types::Clip;

const PPQ: f64 = 960.0;
const BAR: f64 = 4.0 * PPQ;

fn open() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "a", Env::fixed_from(1_700_000_000_000.0, 1000))
}
fn on(ed: &Editor, track: &str) -> Vec<Clip> {
    let mut v: Vec<Clip> = ed.song().clips.iter().filter(|c| c.span.t == track && c.lane.is_none()).map(|c| (**c).clone()).collect();
    v.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
    v
}
/// The clip's notes as (pitch, timeline tick, length, velocity), in time order.
fn heard(c: &Clip) -> Vec<(i64, f64, f64, i64)> {
    let mut v: Vec<_> = c.notes.as_ref().unwrap().iter().map(|n| (n.p, c.span.s + n.t, n.d, n.v)).collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    v
}

#[test]
fn two_midi_clips_join_into_one_with_their_notes_and_the_gap_between() {
    let mut m = open();
    let t = m.add_midi_track("Keys", None, None);
    let a = m.add_midi_clip(&t, 0.0, BAR, Some("Verse"), &[(60, 0.0, PPQ, 100), (64, PPQ, PPQ, 90)], None, true).unwrap();
    m.set_clip_look(&[a.clone()], None, Some(Some(4)), None);
    let b = m.add_midi_clip(&t, 2.0 * BAR, BAR, Some("Hook"), &[(67, 0.0, 2.0 * PPQ, 80)], None, true).unwrap();
    m.set_clip_cc(&b, "1", Some(&[(0.0, 0.2), (BAR, 0.8)]), true);
    let before = on(&m, &t).len();
    assert_eq!(before, 2);

    let id = m.tx("Consolidate", |e| { let id = e.join_midi(&t, 0.0, 3.0 * BAR); e.commit(); id }).expect("a clip");
    let clips = on(&m, &t);
    assert_eq!(clips.len(), 1, "one clip left on the track");
    let c = &clips[0];
    assert_eq!(c.id, id);
    assert!(c.midi && c.notes.is_some());
    assert_eq!((c.span.s, c.end_tick), (0.0, 3.0 * BAR), "it spans the selection, gap included");
    assert_eq!(heard(c), vec![(60, 0.0, PPQ, 100), (64, PPQ, PPQ, 90), (67, 2.0 * BAR, 2.0 * PPQ, 80)], "notes stay where they played");
    assert_eq!((c.name.as_str(), c.color), ("Verse", Some(4)), "named and colored as the first clip, as in Live");
    let cc = &c.cc.as_ref().unwrap()["1"];
    assert_eq!(cc.first(), Some(&(2.0 * BAR, 0.2)), "the lane starts where its clip did: {cc:?}");
    assert_eq!(cc.last(), Some(&(3.0 * BAR, 0.8)));

    m.undo();
    let back = on(&m, &t);
    assert_eq!(back.iter().map(|c| c.id.clone()).collect::<Vec<_>>(), vec![a, b], "one Undo brings both clips back");
}

#[test]
fn a_loop_is_written_out_and_an_edge_keeps_only_what_sounded() {
    let mut m = open();
    let t = m.add_midi_track("Bass", None, None);
    // A one-beat loop over a bar: four notes heard.
    let a = m.add_midi_clip(&t, 0.0, BAR, None, &[(36, 0.0, PPQ / 2.0, 100)], None, true).unwrap();
    m.set_midi_loop(&a, Some((0.0, PPQ)), true);
    // A long note in a later clip, cut by the selection's end.
    m.add_midi_clip(&t, BAR, BAR, None, &[(40, 0.0, BAR, 90)], None, true).unwrap();
    m.tx("Consolidate", |e| { e.join_midi(&t, 0.0, BAR + PPQ); e.commit(); });
    let clips = on(&m, &t);
    let c = &clips[0];
    assert!(c.ml.is_none(), "the new clip doesn't loop");
    let starts: Vec<f64> = heard(c).iter().filter(|n| n.0 == 36).map(|n| n.1).collect();
    assert_eq!(starts, vec![0.0, PPQ, 2.0 * PPQ, 3.0 * PPQ], "each repeat is its own note");
    assert!(heard(c).contains(&(40, BAR, PPQ, 90)), "the note past the selection ends with it: {:?}", heard(c));
    // What was after the selection stays as its own clip.
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[1].span.s, BAR + PPQ);
}

#[test]
fn an_audio_track_or_empty_span_joins_nothing() {
    let mut m = open();
    let t = m.add_midi_track("Keys", None, None);
    let audio = m.add_track("Audio 1", None, None);
    assert!(m.join_midi(&audio, 0.0, BAR).is_none());
    assert!(m.join_midi(&t, 0.0, BAR).is_none(), "no MIDI clip there");
}
