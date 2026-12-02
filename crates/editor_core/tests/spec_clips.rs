//! Tests of docs/specs/editor.md, CLIP: clips. One behavior per test, titled by the spec id.
//! Fixture: 120 BPM, 48 kHz, so one beat is 24000 frames and 960 ticks.
use editor_core::edit::EditDoc;
use project::edit::clips::NewClip;
use project::edit::{length_ticks, Env};
use project::types::{Clip, Song};
use project::PPQ;

const BEAT: f64 = 24000.0;

fn doc() -> (tempfile::TempDir, EditDoc) {
    let dir = tempfile::tempdir().unwrap();
    let f = editor_core::fixture::make_project(dir.path(), "Spec").unwrap();
    (dir, EditDoc::open_with(&f.togeda, "t", Env::fixed(1.7e12)).unwrap())
}
fn blob(d: &EditDoc) -> String { d.song().clips.iter().find_map(|c| c.blob.clone()).unwrap() }
/// A new audio track; the 16-beat file is known to the song so trims stop at its ends.
fn track(d: &mut EditDoc, name: &str) -> String {
    let b = blob(d);
    d.ed.tx("Setup", |e| { e.add_file(&b, "Spec file", 16.0 * BEAT, None, true); e.add_track(name, None, None) })
}
/// A clip of `beats` at beat `at`, taking the file from beat `from`.
fn add(d: &mut EditDoc, t: &str, at: f64, beats: f64, from: f64) -> String {
    let b = blob(d);
    d.ed.tx("Setup", |e| e.add_clip(NewClip { track: t.into(), tick: at * PPQ, blob: Some(b), frames: beats * BEAT, name: "c".into(), offset: from * BEAT, lane: None, ch: None }, true))
}
fn get(d: &EditDoc, id: &str) -> Clip { (**d.song().clips.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no clip {id}"))).clone() }
fn live(s: &Song, t: &str) -> Vec<Clip> { let mut v: Vec<Clip> = s.clips.iter().filter(|c| c.span.t == t).map(|c| (**c).clone()).collect(); v.sort_by(|a, b| a.span.s.total_cmp(&b.span.s)); v }
fn end(d: &EditDoc, id: &str) -> f64 { let s = d.song(); let c = get(d, id); c.span.s + length_ticks(&s, &c) }
fn beats(ticks: f64) -> f64 { ticks / PPQ }

// EDT-CLIP-1
#[test]
fn clip_1_moving_keeps_length_and_audio_and_straight_to_another_track_keeps_the_time() {
    let (_x, mut d) = doc();
    let (a, b) = (track(&mut d, "A"), track(&mut d, "B"));
    let id = add(&mut d, &a, 4.0, 4.0, 2.0);
    let before = get(&d, &id);
    d.move_clips(&[id.clone()], 0.0, 1, false);
    let c = get(&d, &id);
    assert_eq!((c.span.t.as_str(), c.span.s), (b.as_str(), before.span.s), "track changed, time kept");
    assert_eq!((c.span.o, c.span.n), (before.span.o, before.span.n));
    d.move_clips(&[id.clone()], 3.0, 0, false);
    let c = get(&d, &id);
    assert_eq!(beats(c.span.s), 7.0);
    assert_eq!((c.span.o, c.span.n), (before.span.o, before.span.n), "audio and length kept");
}

// EDT-CLIP-1
#[test]
fn clip_1_an_audio_clip_does_not_move_onto_a_midi_track() {
    let (_x, mut d) = doc();
    let t = d.song().tracks.iter().position(|t| t.name == "Bass").unwrap();
    assert_eq!(d.song().tracks[t + 1].name, "Lead", "fixture: Lead is the MIDI track under Bass");
    let id = d.song().clips.iter().find(|c| c.name == "Bass 1").unwrap().id.clone();
    let before = get(&d, &id);
    d.move_clips(&[id.clone()], 0.0, 1, false);
    assert_eq!(get(&d, &id).span.t, before.span.t, "stays on its own track");
}

// EDT-CLIP-1
#[test]
fn clip_1_a_clip_never_moves_before_the_start() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 2.0, 2.0, 0.0);
    d.move_clips(&[id.clone()], -10.0, 0, false);
    assert_eq!(get(&d, &id).span.s, 0.0);
}

// EDT-CLIP-2
#[test]
fn clip_2_option_drag_copies_and_the_original_stays() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 2.0, 0.0);
    let new = d.move_clips(&[id.clone()], 4.0, 0, true);
    assert_eq!(new.len(), 1);
    assert_ne!(new[0], id);
    assert_eq!(beats(get(&d, &id).span.s), 0.0);
    let c = get(&d, &new[0]);
    assert_eq!((beats(c.span.s), c.span.n), (4.0, 2.0 * BEAT));
}

// EDT-CLIP-2
#[test]
fn clip_2_a_locked_clip_can_still_be_copied_but_not_moved() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 2.0, 0.0);
    d.ed.tx("Lock", |e| e.set_clip_look(&[id.clone()], None, None, Some(true)));
    d.move_clips(&[id.clone()], 4.0, 0, false);
    assert_eq!(get(&d, &id).span.s, 0.0, "a plain move is refused");
    let new = d.move_clips(&[id.clone()], 4.0, 0, true);
    assert_eq!(new.len(), 1, "the copy works");
    assert_eq!(beats(get(&d, &new[0]).span.s), 4.0);
}

// EDT-CLIP-3
#[test]
fn clip_3_trimming_the_start_keeps_the_end_and_the_audio_where_it_is_heard() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 4.0);
    let (e0, o0) = (end(&d, &id), get(&d, &id).span.o);
    assert!(d.trim(&id, true, 5.0));
    let c = get(&d, &id);
    assert_eq!(beats(c.span.s), 5.0);
    assert_eq!(end(&d, &id), e0, "end unchanged");
    assert_eq!(c.span.o, o0 + BEAT, "the sound at beat 5 is still the file's beat 5");
}

// EDT-CLIP-3
#[test]
fn clip_3_trimming_the_end_changes_only_the_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 4.0);
    let before = get(&d, &id);
    assert!(d.trim(&id, false, 7.0));
    let c = get(&d, &id);
    assert_eq!((c.span.s, c.span.o), (before.span.s, before.span.o));
    assert_eq!(beats(end(&d, &id)), 7.0);
}

// EDT-CLIP-3
#[test]
fn clip_3_a_start_cannot_be_trimmed_before_the_files_first_sample() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 1.0); // 1 beat of the file lies before the clip
    assert!(d.trim(&id, true, 0.0));
    let c = get(&d, &id);
    assert_eq!(c.span.o, 0.0, "stops at the file's start");
    assert_eq!(beats(c.span.s), 3.0, "only the 1 beat the file had");
}

// EDT-CLIP-3
#[test]
fn clip_3_an_end_cannot_be_trimmed_past_the_files_last_sample() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 4.0, 10.0); // the file has 16 beats: 2 left after the clip
    d.trim(&id, false, 100.0);
    let c = get(&d, &id);
    assert_eq!(c.span.o + c.span.n, 16.0 * BEAT);
}

// EDT-CLIP-4
#[test]
fn clip_4_rolling_edit_gives_one_clip_exactly_what_the_other_loses() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 4.0, 0.0);
    let y = add(&mut d, &a, 4.0, 4.0, 8.0);
    let (len_x, len_y) = (length_ticks(&d.song(), &get(&d, &x)), length_ticks(&d.song(), &get(&d, &y)));
    assert!(d.roll(&y, true, 5.0));
    let (cx, cy) = (get(&d, &x), get(&d, &y));
    assert_eq!(end(&d, &x), cy.span.s, "no gap, no overlap");
    assert_eq!(beats(cy.span.s), 5.0);
    assert_eq!(length_ticks(&d.song(), &cx) - len_x, PPQ);
    assert_eq!(len_y - length_ticks(&d.song(), &cy), PPQ);
    assert_eq!(cy.span.o, 8.0 * BEAT + BEAT, "the right clip's sound stayed in place");
}

// EDT-CLIP-4
#[test]
fn clip_4_rolling_edit_is_one_undo_step() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 4.0, 0.0);
    let y = add(&mut d, &a, 4.0, 4.0, 8.0);
    let (bx, by) = (get(&d, &x).span, get(&d, &y).span);
    d.roll(&y, true, 5.0);
    d.undo().unwrap();
    assert_eq!((get(&d, &x).span, get(&d, &y).span), (bx, by));
}

// EDT-CLIP-5
#[test]
fn clip_5_split_makes_two_clips_that_meet_and_play_the_same_audio() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 2.0);
    let before = get(&d, &id);
    let right = d.split(&[id.clone()], 6.0);
    assert_eq!(right.len(), 1);
    let (l, r) = (get(&d, &id), get(&d, &right[0]));
    assert_eq!(end(&d, &id), r.span.s, "they meet");
    assert_eq!(beats(r.span.s), 6.0);
    assert_eq!((l.span.s, l.span.o), (before.span.s, before.span.o));
    assert_eq!(l.span.n + r.span.n, before.span.n, "no audio lost or added");
    assert_eq!(r.span.o, l.span.o + l.span.n, "the right clip carries on where the left stops");
}

// EDT-CLIP-5
#[test]
fn clip_5_a_split_at_or_outside_an_edge_changes_nothing() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 2.0);
    let n = d.song().clips.len();
    for at in [4.0, 8.0, 2.0, 12.0] {
        assert!(d.split(&[id.clone()], at).is_empty(), "at {at}");
    }
    assert_eq!(d.song().clips.len(), n);
    assert_eq!(get(&d, &id).span.n, 4.0 * BEAT);
}

// EDT-CLIP-5
#[test]
fn clip_5_split_with_nothing_picked_cuts_every_clip_under_the_line() {
    let (_x, mut d) = doc();
    let (a, b) = (track(&mut d, "A"), track(&mut d, "B"));
    add(&mut d, &a, 0.0, 8.0, 0.0);
    add(&mut d, &b, 2.0, 4.0, 0.0);
    let n = d.song().clips.len();
    let r = d.split(&[], 3.0);
    assert!(r.len() >= 2, "{r:?}");
    assert_eq!(d.song().clips.len(), n + r.len());
}

// EDT-CLIP-6
#[test]
fn clip_6_duplicate_puts_the_copy_right_after_end_to_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 3.0, 0.0);
    let new = d.ed.tx("Duplicate", |e| e.duplicate(&[id.clone()]));
    assert_eq!(new.len(), 1);
    assert_eq!(get(&d, &new[0]).span.s, end(&d, &id));
    assert_eq!(get(&d, &new[0]).span.n, get(&d, &id).span.n);
}

// EDT-CLIP-6
#[test]
fn clip_6_duplicate_of_a_group_keeps_the_spacing() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 2.0, 0.0);
    let y = add(&mut d, &a, 3.0, 1.0, 0.0); // a 1 beat gap, the group is 4 beats long
    let new = d.ed.tx("Duplicate", |e| e.duplicate(&[x.clone(), y.clone()]));
    assert_eq!(new.len(), 2);
    let mut starts: Vec<f64> = new.iter().map(|i| beats(get(&d, i).span.s)).collect();
    starts.sort_by(f64::total_cmp);
    assert_eq!(starts, vec![4.0, 7.0], "same spacing, right after the group's end");
}

// EDT-CLIP-8
#[test]
fn clip_8_loop_corner_repeats_end_to_end_and_cuts_the_last_one_short() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 2.0, 0.0);
    let reps = d.loop_clip(&id, 5.0);
    assert_eq!(reps.len(), 2);
    let (r1, r2) = (get(&d, &reps[0]), get(&d, &reps[1]));
    assert_eq!((beats(r1.span.s), r1.span.n), (2.0, 2.0 * BEAT));
    assert_eq!((beats(r2.span.s), r2.span.n), (4.0, 1.0 * BEAT), "cut at the drop point");
    assert_eq!(beats(end(&d, &reps[1])), 5.0);
}

// EDT-CLIP-8
#[test]
fn clip_8_dragging_back_removes_the_repeats() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 2.0, 0.0);
    d.loop_clip(&id, 8.0);
    assert_eq!(live(&d.song(), &a).len(), 4);
    d.loop_clip(&id, 4.0);
    assert_eq!(live(&d.song(), &a).len(), 2, "one repeat left");
    d.loop_clip(&id, 2.0);
    assert_eq!(live(&d.song(), &a).len(), 1, "back at the clip's own end: none");
}

// EDT-CLIP-8
#[test]
fn clip_8_repeat_places_are_pure_and_the_pointer_end_never_goes_before_the_clips_end() {
    use editor_core::clip_edit::{repeat_end, repeat_places};
    assert_eq!(repeat_places(0.0, 2.0, 5.0), vec![(2.0, 2.0), (4.0, 1.0)]);
    assert!(repeat_places(0.0, 2.0, 1.0).is_empty());
    assert_eq!(repeat_end(0.0, 2.0, -5.0, Some(1.0)), 2.0);
}

// EDT-CLIP-9
#[test]
fn clip_9_a_locked_clip_cannot_be_moved_nudged_or_trimmed() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 4.0);
    d.ed.tx("Lock", |e| e.set_clip_look(&[id.clone()], None, None, Some(true)));
    let before = get(&d, &id).span;
    d.move_clips(&[id.clone()], 1.0, 0, false);
    assert!(!d.trim(&id, true, 5.0));
    assert!(!d.trim(&id, false, 6.0));
    assert_eq!(get(&d, &id).span, before);
}

// EDT-CLIP-9
#[test]
fn clip_9_the_editor_says_how_many_locked_clips_stayed() {
    use editor_core::clipverbs::{locked_words, movable};
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let (x, y) = (add(&mut d, &a, 0.0, 1.0, 0.0), add(&mut d, &a, 2.0, 1.0, 0.0));
    d.ed.tx("Lock", |e| e.set_clip_look(&[x.clone()], None, None, Some(true)));
    let (ok, n) = movable(&d.song(), &[x, y.clone()]);
    assert_eq!((ok, n), (vec![y], 1));
    assert!(locked_words(1).contains("1 locked clip stayed"));
    assert!(locked_words(2).contains("2 locked clips stayed"));
}

// EDT-CLIP-10
#[test]
fn clip_10_trim_end_to_next_clip_meets_the_neighbor_as_far_as_the_audio_reaches() {
    use editor_core::clipverbs::trim_to_neighbor;
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 2.0, 0.0);
    let _y = add(&mut d, &a, 4.0, 2.0, 0.0);
    let song = d.song();
    let cx = get(&d, &x);
    let (moves, short) = trim_to_neighbor(&song, &[&cx], true);
    assert_eq!((moves.len(), short), (1, 0));
    assert_eq!(moves[0].1.n, 4.0 * BEAT, "reaches the neighbor's start");
    // A file that ends too soon: the clip reaches only as far as the audio goes.
    let z = add(&mut d, &a, 8.0, 2.0, 12.0); // file ends at beat 16 of the file: 2 beats left after it
    let _w = add(&mut d, &a, 16.0, 1.0, 0.0);
    let song = d.song();
    let cz = get(&d, &z);
    let (moves, short) = trim_to_neighbor(&song, &[&cz], true);
    assert_eq!(short, 1, "ran out of audio");
    assert_eq!(moves.first().map(|m| m.1.o + m.1.n), Some(16.0 * BEAT), "to the file's last sample");
}

// EDT-CLIP-10
#[test]
fn clip_10_trim_start_to_previous_clip_meets_the_neighbor() {
    use editor_core::clipverbs::trim_to_neighbor;
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 2.0, 0.0);
    let y = add(&mut d, &a, 4.0, 2.0, 4.0);
    let song = d.song();
    let (moves, short) = trim_to_neighbor(&song, &[&get(&d, &y)], false);
    assert_eq!((moves.len(), short), (1, 0));
    assert_eq!(moves[0].1.s, end(&d, &x));
    assert_eq!(moves[0].1.o + moves[0].1.n, get(&d, &y).span.o + get(&d, &y).span.n, "the end stays");
}

// EDT-CLIP-11
#[test]
fn clip_11_close_gaps_makes_each_clip_reach_the_next_on_its_track() {
    use editor_core::clipverbs::close_gaps;
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let x = add(&mut d, &a, 0.0, 2.0, 0.0);
    let y = add(&mut d, &a, 4.0, 2.0, 2.0);
    let z = add(&mut d, &a, 8.0, 2.0, 4.0);
    let song = d.song();
    let picked: Vec<Clip> = [&x, &y, &z].iter().map(|i| get(&d, i)).collect();
    let refs: Vec<&Clip> = picked.iter().collect();
    let moves = close_gaps(&song, &refs);
    d.ed.tx("Close Gaps", |e| for (id, sp) in moves { e.set_span(&id, sp, false); });
    assert_eq!(end(&d, &x), get(&d, &y).span.s);
    assert_eq!(end(&d, &y), get(&d, &z).span.s);
    assert_eq!(beats(end(&d, &z)), 10.0, "the last one has no next: unchanged");
}

// EDT-CLIP-12
#[test]
fn clip_12_delete_removes_the_clips_and_undo_brings_them_back_exactly() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 2.0);
    d.ed.tx("Gain", |e| e.set_clip(&id, project::edit::clips::ClipFields { gain_db: Some(-4.5), fades: Some(serde_json::json!([480.0, 960.0, null, null])), ..Default::default() }));
    let before = get(&d, &id);
    assert_eq!(d.delete(&[id.clone()]), vec![id.clone()]);
    assert!(d.song().clips.iter().all(|c| c.id != id), "gone");
    d.undo().unwrap();
    let after = get(&d, &id);
    assert_eq!((after.span.clone(), after.gain_db, after.fades.clone()), (before.span, before.gain_db, before.fades));
    assert_eq!(after.gain_db, -4.5);
}

// EDT-CLIP-13
#[test]
fn clip_13_slip_moves_the_audio_under_the_clip_and_keeps_place_and_length() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 4.0);
    let before = get(&d, &id);
    assert!(d.slip(&[id.clone()], 1.0)); // audio 1 beat later: the clip shows what was 1 beat earlier in the file
    let c = get(&d, &id);
    assert_eq!((c.span.s, c.span.n), (before.span.s, before.span.n));
    assert_eq!(c.span.o, before.span.o - BEAT);
}

// EDT-CLIP-13
#[test]
fn clip_13_slip_stops_at_the_files_ends() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 1.0);
    d.slip(&[id.clone()], 100.0);
    assert_eq!(get(&d, &id).span.o, 0.0, "not before the first sample");
    d.slip(&[id.clone()], -100.0);
    let c = get(&d, &id);
    assert_eq!(c.span.o + c.span.n, 16.0 * BEAT, "not past the last sample");
    assert_eq!(c.span.n, 4.0 * BEAT);
}

// EDT-CLIP-14
#[test]
fn clip_14_stretch_keeps_the_other_edge_turns_warp_on_and_shows_the_new_speed() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 0.0);
    let s0 = get(&d, &id).span.s;
    assert!(d.stretch(&id, false, 12.0)); // twice as long
    let c = get(&d, &id);
    assert_eq!(c.span.s, s0, "start kept");
    assert!(c.warp.as_ref().is_some_and(|w| w.on), "warped");
    assert_eq!(beats(end(&d, &id)), 12.0, "end at the drop");
    // Seg. BPM is the tempo the sound is read at: a clip made twice as long reads 8 beats from 4, so 120 -> 240.
    assert!((c.wb.unwrap() - 240.0).abs() < 1.0, "got {:?}", c.wb);
}

// EDT-CLIP-14
#[test]
fn clip_14_stretching_the_start_keeps_the_end() {
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 4.0, 4.0, 0.0);
    let e0 = end(&d, &id);
    assert!(d.stretch(&id, true, 2.0));
    assert!((end(&d, &id) - e0).abs() <= 1.0);
    assert_eq!(beats(get(&d, &id).span.s), 2.0);
}

// EDT-CLIP-15
#[test]
fn clip_15_spot_parses_bar_beat_sixteenth_and_minutes_seconds() {
    use editor_core::clip_edit::parse_spot_start;
    let (_x, d) = doc();
    let song = d.song();
    assert_eq!(parse_spot_start(&song, "17.2.3"), Some(16.0 * 4.0 * PPQ + PPQ + 2.0 * PPQ / 4.0), "bar 17, beat 2, sixteenth 3");
    assert_eq!(parse_spot_start(&song, "1.1.1"), Some(0.0));
    // 1:23.5 = 83.5 s = 167 beats at 120 BPM.
    assert_eq!(parse_spot_start(&song, "1:23.5"), Some(167.0 * PPQ));
}

// EDT-CLIP-15
#[test]
fn clip_15_spot_refuses_what_it_cannot_read() {
    use editor_core::clip_edit::parse_spot_start;
    let (_x, d) = doc();
    let song = d.song();
    for t in ["", "abc", "0.1.1", "17.2.3.4", "-1:00", "1:xx", "1..2x"] {
        assert_eq!(parse_spot_start(&song, t), None, "{t:?}");
    }
}

// EDT-CLIP-16
#[test]
fn clip_16_a_fade_handle_never_goes_past_the_other_fade() {
    use editor_core::clipprops::{fade_from_ticks, fades_of};
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 2.0, 4.0);
    d.ed.tx("Fades", |e| e.set_fades(&[(id.clone(), serde_json::json!([0.0, 0.5 * BEAT, null, null]), None, None)]));
    let song = d.song();
    let c = get(&d, &id);
    let f = fades_of(&c, None);
    let fin = fade_from_ticks(&song, &c, &f, true, 100.0 * PPQ);
    assert!(fin + f.fout <= c.span.n, "{fin} + {} over {}", f.fout, c.span.n);
    assert_eq!(fin, c.span.n - f.fout);
    let fout = fade_from_ticks(&song, &c, &fades_of(&c, None), false, 100.0 * PPQ);
    assert!(fout <= c.span.n);
}

// EDT-CLIP-16
#[test]
fn clip_16_fade_to_the_insert_line_keeps_the_two_fades_inside_the_clip() {
    use editor_core::clipprops::{fade_to, fades_of};
    let (_x, mut d) = doc();
    let a = track(&mut d, "A");
    let id = add(&mut d, &a, 0.0, 4.0, 4.0);
    d.ed.tx("Fades", |e| e.set_fades(&[(id.clone(), serde_json::json!([0.0, 3.0 * BEAT, null, null]), None, None)]));
    let song = d.song();
    let c = get(&d, &id);
    let out = fade_to(&song, &[&c], 3.0 * PPQ, true); // a fade in to beat 3 over an existing 3-beat fade out
    let (_, v) = &out[0];
    let mut k = c.clone();
    k.fades = Some(v.clone());
    let f = fades_of(&k, None);
    assert!(f.fin + f.fout <= c.span.n, "fin {} fout {} n {}", f.fin, f.fout, c.span.n);
}
