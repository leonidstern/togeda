//! Piano roll and MIDI clip fixes (2026-12-03 bug hunt): each test failed before its fix.
use editor_core::roll::layout::Geom;
use editor_core::roll::ops::*;
use loro::LoroDoc;
use project::edit::{Editor, Env};
use project::types::Note;
use project::PPQ;

const BAR: f64 = 4.0 * PPQ;
const STEP: f64 = PPQ / 4.0;

fn note(id: &str, p: i64, t: f64, d: f64) -> Note { Note { id: id.into(), p, t, d, v: 100, lk: false, c: None, r: None, off: false, op: None } }
fn geom() -> Geom { Geom { w: 1200.0, h: 400.0, row: 10.0, v0: 0.0, ppt: 0.25, list: (0..=127u8).rev().collect(), top: 127 - 72, lane_h: 52.0, lanes: 1, shift: 0.0, keys: 0.0 } }
fn open() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000))
}
fn notes_of(ed: &Editor, id: &str) -> Vec<Note> { ed.song().clips.iter().find(|c| c.id == id).unwrap().notes.clone().unwrap() }
fn ml_of(ed: &Editor, id: &str) -> Option<(f64, f64)> { ed.song().clips.iter().find(|c| c.id == id).unwrap().ml }

/// Two linked (alias) MIDI clips on one track: (lead, follower), the lead having the smaller id.
fn linked(ed: &mut Editor) -> (String, String) {
    let t = ed.add_midi_track("Keys", None, None);
    let a = ed.add_midi_clip(&t, 0.0, BAR, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
    let b = ed.add_midi_clip(&t, 4.0 * BAR, BAR, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
    ed.link_aliases(&[a.clone(), b.clone()]);
    ed.commit();
    let lead = ed.notes_lead(&b);
    let other = if lead == a { b } else { a };
    (lead, other)
}

// Dragging the left edge of a note shorter than one grid step near the clip's start panics: `resize_start` calls
// `f64::clamp(0.0, end - step)` with a max below the min.
#[test]
fn resizing_the_start_of_a_short_note_at_the_clips_start_does_not_panic() {
    let g = geom();
    let hat = note("h", 42, 0.0, 120.0); // a 1/32 hat on the downbeat, the grid at 1/16
    let r = std::panic::catch_unwind(|| resize_start(std::slice::from_ref(&hat), &hat, 60.0, &g, STEP, BAR, false));
    assert!(r.is_ok(), "dragging a short note's start edge crashed the app");
    let r = r.unwrap();
    assert_eq!(r[0].t + r[0].d, 120.0, "the end stays where it was (EDT-ROLL-3)");
}

// A note edited in the roll on a Clip Alias is written only into the group's lead (`Editor::write_notes`), not into
// every linked clip as the agents' `edit_notes_full` does. Deleting (or unlinking) the lead then makes another clip the
// lead, and the group plays that clip's stale notes: the edit is lost.
#[test]
fn a_roll_edit_on_an_alias_survives_deleting_the_first_clip_of_the_group() {
    let mut ed = open();
    let (lead, other) = linked(&mut ed);
    // In the roll, on the second clip: add a note (the roll's write path).
    ed.write_notes(&other, &[note("", 67, PPQ, PPQ)], &[], true).unwrap();
    assert!(notes_of(&ed, &other).iter().any(|n| n.p == 67), "shown in the alias right away");
    // Delete the first clip of the group.
    ed.soft_delete(std::slice::from_ref(&lead));
    assert!(notes_of(&ed, &other).iter().any(|n| n.p == 67), "the note drawn in the roll went when the other linked clip was deleted");
}

#[test]
fn a_roll_edit_on_an_alias_survives_unlinking_the_first_clip() {
    let mut ed = open();
    let t = ed.add_midi_track("Keys", None, None);
    let a = ed.add_midi_clip(&t, 0.0, BAR, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
    let b = ed.add_midi_clip(&t, 4.0 * BAR, BAR, None, &[], None, true).unwrap();
    let c = ed.add_midi_clip(&t, 8.0 * BAR, BAR, None, &[], None, true).unwrap();
    ed.link_aliases(&[a.clone(), b.clone(), c.clone()]);
    ed.commit();
    let lead = ed.notes_lead(&c);
    let rest: Vec<String> = [a, b, c].into_iter().filter(|x| *x != lead).collect();
    ed.write_notes(&rest[1], &[note("", 67, PPQ, PPQ)], &[], true).unwrap();
    // Unlink the lead: the other two stay linked to each other and should keep playing what they played.
    ed.unlink_aliases(std::slice::from_ref(&lead));
    ed.commit();
    assert!(notes_of(&ed, &rest[0]).iter().any(|n| n.p == 67), "the remaining aliases lost the roll's edit");
}

// The roll's Loop button and Loop fields write `ml` only on the clip shown (`set_midi_loop`), but the reader makes every
// alias play its lead's loop: on any linked clip but the first, Loop does nothing (CLAUDE.md: "editNotes and
// setMidiLoop write every linked clip").
#[test]
fn loop_on_a_linked_clip_that_is_not_the_first_loops_the_group() {
    let mut ed = open();
    let (lead, other) = linked(&mut ed);
    assert_eq!(ml_of(&ed, &other), None);
    ed.set_midi_loop(&other, Some((0.0, PPQ)), true);
    assert_eq!(ml_of(&ed, &other), Some((0.0, PPQ)), "Loop Clip on the second linked clip did nothing");
    assert_eq!(ml_of(&ed, &lead), Some((0.0, PPQ)), "and every linked clip loops alike");
}

// A MIDI take recorded (or captured) over the second clip of an alias group goes into that clip with
// `Editor::edit_notes`, which writes only that clip's own map; the reader plays every alias with its lead's notes,
// so the recorded notes never show or play.
#[test]
fn a_midi_take_recorded_over_a_linked_clip_is_kept() {
    use editor_core::midi::{put_take, Take, TakeNote};
    let mut ed = open();
    let (_lead, other) = linked(&mut ed);
    let c = ed.song().clips.iter().find(|c| c.id == other).unwrap().clone();
    let track = c.span.t.clone();
    let at = c.span.s + PPQ;
    let take = Take { notes: vec![TakeNote { p: 72, t: at, d: PPQ, v: 90 }], cc: Default::default(), s: at, e: at + PPQ };
    assert_eq!(put_take(&mut ed, &track, &take, "MIDI"), Some(other.clone()), "the take goes into the clip it falls inside");
    assert!(notes_of(&ed, &other).iter().any(|n| n.p == 72), "the recorded note is gone from the linked clip");
}

// EDT-ROLL-3 "Resizing the start keeps the end": with two notes selected, dragging the longer one's start edge past
// the shorter one's end pushes the shorter note's end later (its start moves by the full amount, then its length is
// held at a step). Live and Logic stop each note's start a step before its own end.
#[test]
fn resizing_the_start_of_several_notes_keeps_every_notes_end() {
    let g = geom();
    let long = note("a", 60, PPQ, PPQ); // beat 2, a beat long: ends at 1920
    let short = note("b", 64, PPQ, STEP); // beat 2, a 16th long: ends at 1200
    let r = resize_start(&[long.clone(), short.clone()], &long, 1680.0, &g, STEP, BAR, false);
    assert_eq!(r[0].t + r[0].d, 1920.0, "the grabbed note's end stays");
    assert_eq!(r[1].t + r[1].d, 1200.0, "the shorter note's end moved later");
}
