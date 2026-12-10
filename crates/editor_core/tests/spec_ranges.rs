//! Spec tests for SEL (selection and ranges), docs/specs/editor.md. Headless: a project built in memory with fixed ids.
//! Not testable here (pointer and drawing code in crates/app): SEL-1's lit look, SEL-2's shift-click hit test,
//! SEL-10 (a click on the tracks sets the insert line and never moves the playhead).
use editor_core::clip_edit::{grow_range, shift_insert, shift_range};
use editor_core::ranges::{clips_in, cut, duplicate_range, tracks_between, Clipboard, Insert, TimeRange};
use editor_core::selhist::{History, Pick};
use loro::LoroDoc;
use project::edit::auto::AutoPut;
use project::edit::{Editor, Env, NewClip};

const BAR: f64 = 3840.0; // ticks
const F: f64 = 25.0; // frames in a tick at 120 BPM, 48 kHz

fn fresh() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}
fn clip(ed: &mut Editor, track: &str, at: f64, len: f64, name: &str) -> String {
    ed.add_clip(NewClip::audio(track, at, "h", len * F, name), true)
}
/// (start, end) of every arrangement clip on `track`, in time order.
fn spans(ed: &Editor, track: &str) -> Vec<(f64, f64)> {
    let mut v: Vec<_> = ed.song().clips.iter().filter(|c| c.span.t == track).map(|c| (c.span.s, c.end_tick)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}
fn near(a: (f64, f64), b: (f64, f64)) -> bool { (a.0 - b.0).abs() < 2.0 && (a.1 - b.1).abs() < 2.0 }
fn rows(ts: &[&str]) -> Vec<String> { ts.iter().map(|s| s.to_string()).collect() }

// EDT-SEL-1
#[test]
fn sel_1_a_range_lights_clips_and_empty_space_alike() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    let c = clip(&mut ed, &a, 0.0, BAR, "one");
    let song = ed.song();
    let over_clip = TimeRange { s: 960.0, e: 1920.0, tracks: vec![a.clone()] };
    let over_empty = TimeRange { s: 960.0, e: 1920.0, tracks: vec![b.clone()] };
    let both = TimeRange { s: 960.0, e: 1920.0, tracks: vec![a.clone(), b.clone()] };
    assert_eq!(clips_in(&song, &over_clip), vec![c.clone()]);
    assert!(clips_in(&song, &over_empty).is_empty(), "empty space is still a range: it just holds no clip");
    assert_eq!(clips_in(&song, &both), vec![c]);
    let past = TimeRange { s: BAR, e: 2.0 * BAR, tracks: vec![a] };
    assert!(clips_in(&song, &past).is_empty(), "a clip that ends at the range's start is not touched");
}

// EDT-SEL-2
#[test]
fn sel_2_shift_click_takes_in_the_tracks_between_in_either_direction() {
    let r = rows(&["a", "b", "c", "d"]);
    assert_eq!(tracks_between(&r, 0, 2), rows(&["a", "b", "c"]));
    assert_eq!(tracks_between(&r, 3, 1), rows(&["b", "c", "d"]));
    assert_eq!(tracks_between(&r, 1, 1), rows(&["b"]));
}

// EDT-SEL-2
#[test]
fn sel_2_a_range_grows_by_a_track_up_or_down_and_stops_at_the_ends() {
    let r = rows(&["a", "b", "c"]);
    let sel = TimeRange { s: 0.0, e: 10.0, tracks: rows(&["b"]) };
    assert_eq!(grow_range(&sel, &r, 1).unwrap().tracks, rows(&["b", "c"]));
    assert_eq!(grow_range(&sel, &r, -1).unwrap().tracks, rows(&["a", "b"]));
    let all = TimeRange { tracks: r.clone(), ..sel };
    assert!(grow_range(&all, &r, 1).is_none() && grow_range(&all, &r, -1).is_none());
}

// EDT-SEL-1
#[test]
fn sel_1_a_range_moves_to_the_track_below_with_its_time_and_stops_at_the_end() {
    let r = rows(&["a", "b", "c"]);
    let sel = TimeRange { s: 5.0, e: 9.0, tracks: rows(&["a", "b"]) };
    let down = shift_range(&sel, &r, 1).unwrap();
    assert_eq!((down.s, down.e, down.tracks.clone()), (5.0, 9.0, rows(&["b", "c"])));
    assert!(shift_range(&down, &r, 1).is_none(), "nothing below c");
    assert!(shift_range(&sel, &r, -1).is_none(), "nothing above a");
    let line = Insert { tick: 100.0, track: "b".into() };
    assert_eq!(shift_insert(&line, &r, -1), Some(Insert { tick: 100.0, track: "a".into() }));
    assert!(shift_insert(&Insert { tick: 0.0, track: "c".into() }, &r, 1).is_none());
}

// EDT-SEL-3
#[test]
fn sel_3_delete_on_a_range_cuts_clips_at_its_edges_and_leaves_the_audio_outside() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    clip(&mut ed, &a, 0.0, BAR, "a");
    clip(&mut ed, &b, 0.0, BAR, "b");
    ed.clear_range(&[a.clone()], 960.0, 1920.0);
    let got = spans(&ed, &a);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(near(got[0], (0.0, 960.0)) && near(got[1], (1920.0, BAR)), "{got:?}");
    assert!(near(spans(&ed, &b)[0], (0.0, BAR)), "another track is untouched");
}

// EDT-SEL-3
#[test]
fn sel_3_delete_over_empty_space_changes_nothing() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    clip(&mut ed, &a, 0.0, 960.0, "a");
    ed.clear_range(&[a.clone()], 1920.0, 2880.0);
    assert_eq!(spans(&ed, &a).len(), 1);
    assert!(near(spans(&ed, &a)[0], (0.0, 960.0)));
}

// EDT-SEL-3
#[test]
fn sel_3_cut_takes_the_range_to_the_clipboard_and_out_of_the_track() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    clip(&mut ed, &a, 0.0, BAR, "a");
    let r = rows(&[a.as_str()]);
    let range = TimeRange { s: 960.0, e: 1920.0, tracks: r.clone() };
    let cb = cut(&mut ed, &r, Some(&range), &[]);
    assert_eq!((cb.items.len(), cb.len), (1, 960.0));
    assert_eq!(spans(&ed, &a).len(), 2);
    assert!(clips_in(&ed.song(), &range).is_empty(), "nothing is left under the range");
}

// EDT-SEL-4
#[test]
fn sel_4_copy_and_paste_keep_lengths_and_gaps() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let r = rows(&[a.as_str()]);
    clip(&mut ed, &a, 0.0, 480.0, "x"); // gap of 480 between
    clip(&mut ed, &a, 960.0, 960.0, "y");
    let range = TimeRange { s: 0.0, e: 1920.0, tracks: r.clone() };
    let cb = Clipboard::of_range(&ed, &r, &range);
    assert_eq!((cb.items.len(), cb.len), (2, 1920.0));
    let far = 4.0 * BAR;
    cb.paste(&mut ed, &r, far, 0);
    let got: Vec<_> = spans(&ed, &a).into_iter().filter(|s| s.0 >= far).collect();
    assert_eq!(got.len(), 2);
    assert!(near(got[0], (far, far + 480.0)) && near(got[1], (far + 960.0, far + 1920.0)), "{got:?}");
}

// EDT-SEL-4
#[test]
fn sel_4_a_two_track_copy_pastes_down_from_the_track_the_paste_starts_on() {
    let mut ed = fresh();
    let (a, b, c) = (ed.add_track("A", None, None), ed.add_track("B", None, None), ed.add_track("C", None, None));
    let r = rows(&[a.as_str(), b.as_str(), c.as_str()]);
    clip(&mut ed, &a, 0.0, 960.0, "a");
    clip(&mut ed, &b, 0.0, 960.0, "b");
    let cb = Clipboard::of_range(&ed, &r, &TimeRange { s: 0.0, e: 960.0, tracks: rows(&[a.as_str(), b.as_str()]) });
    cb.paste(&mut ed, &r, BAR, 1);
    assert!(near(spans(&ed, &b)[1], (BAR, BAR + 960.0)), "first row lands on B");
    assert!(near(spans(&ed, &c)[0], (BAR, BAR + 960.0)), "second row lands on C");
    assert_eq!(spans(&ed, &a).len(), 1);
}

// EDT-SEL-5
#[test]
fn sel_5_paste_to_fill_repeats_the_copy_and_cuts_the_last_one_at_the_ranges_end() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let r = rows(&[a.as_str()]);
    clip(&mut ed, &a, 0.0, 960.0, "x");
    let cb = Clipboard::of_range(&ed, &r, &TimeRange { s: 0.0, e: 960.0, tracks: r.clone() });
    let target = TimeRange { s: 2.0 * BAR, e: 2.0 * BAR + 2400.0, tracks: r.clone() };
    let made = cb.paste_fill(&mut ed, &r, &target);
    assert_eq!(made.len(), 3, "960 + 960 + 480");
    let got: Vec<_> = spans(&ed, &a).into_iter().filter(|s| s.0 >= target.s).collect();
    assert!(near(got[0], (target.s, target.s + 960.0)));
    assert!(near(got[1], (target.s + 960.0, target.s + 1920.0)));
    assert!(near(got[2], (target.s + 1920.0, target.e)), "{got:?}");
}

// EDT-SEL-5
#[test]
fn sel_5_a_range_shorter_than_the_copy_gets_one_clip_cut_at_the_range_end() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let r = rows(&[a.as_str()]);
    clip(&mut ed, &a, 0.0, 1920.0, "x");
    let cb = Clipboard::of_range(&ed, &r, &TimeRange { s: 0.0, e: 1920.0, tracks: r.clone() });
    let target = TimeRange { s: 3.0 * BAR, e: 3.0 * BAR + 480.0, tracks: r.clone() };
    assert_eq!(cb.paste_fill(&mut ed, &r, &target).len(), 1);
    assert!(near(*spans(&ed, &a).last().unwrap(), (target.s, target.e)));
}

// EDT-SEL-6
#[test]
fn sel_6_duplicate_puts_a_copy_right_after_the_range_and_the_range_moves_onto_it() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let r = rows(&[a.as_str()]);
    clip(&mut ed, &a, 0.0, 1920.0, "x");
    let range = TimeRange { s: 480.0, e: 1440.0, tracks: r.clone() };
    let (next, made) = duplicate_range(&mut ed, &r, &range).unwrap();
    assert_eq!((next.s, next.e, next.tracks.clone()), (1440.0, 2400.0, r.clone()));
    assert_eq!(made.len(), 1);
    let copy = ed.song().clips.iter().find(|c| c.id == made[0]).unwrap().clone();
    assert!((copy.span.s - 1440.0).abs() < 1.0 && (copy.end_tick - 2400.0).abs() < 2.0, "{} {}", copy.span.s, copy.end_tick);
}

// EDT-SEL-7
#[test]
fn sel_7_close_gap_takes_the_time_from_those_tracks_only() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    for t in [&a, &b] { clip(&mut ed, t, 0.0, 960.0, "head"); clip(&mut ed, t, 2.0 * BAR, 960.0, "tail"); }
    // Shift+Delete: the range's audio goes, then the time closes.
    ed.clear_range(&[a.clone()], 960.0, BAR);
    ed.delete_time_on(&[a.clone()], 960.0, BAR);
    let tail = 2.0 * BAR;
    let moved = spans(&ed, &a);
    assert!(near(moved[1], (tail - (BAR - 960.0), tail - (BAR - 960.0) + 960.0)), "{moved:?}");
    assert!(near(spans(&ed, &b)[1], (tail, tail + 960.0)), "B did not move");
}

// EDT-SEL-7
#[test]
fn sel_7_close_gap_leaves_sections_where_they_are() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    clip(&mut ed, &a, 2.0 * BAR, 960.0, "tail");
    let m = ed.add_marker(3.0 * BAR, "Chorus");
    ed.delete_time_on(&[a.clone()], 0.0, BAR);
    assert_eq!(ed.song().markers.iter().find(|x| x.id == m).unwrap().tick, 3.0 * BAR);
}

// EDT-SEL-8
#[test]
fn sel_8_delete_time_moves_clips_automation_and_sections_after_it_on_every_track() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    for t in [&a, &b] { clip(&mut ed, t, 2.0 * BAR, 960.0, "later"); }
    let m = ed.add_marker(3.0 * BAR, "Chorus");
    assert!(ed.edit_auto(&a, "vol", &[], &[AutoPut { id: None, tick: 2.0 * BAR, v: -6.0, sub: None }]));
    ed.delete_time(0.0, BAR);
    for t in [&a, &b] { assert!(near(spans(&ed, t)[0], (BAR, BAR + 960.0)), "{t}"); }
    assert_eq!(ed.song().markers.iter().find(|x| x.id == m).unwrap().tick, 2.0 * BAR);
    let lane = ed.song().auto_lanes.iter().find(|l| l.node == a).unwrap().clone();
    assert_eq!(lane.pts[0].tick, BAR);
}

// EDT-SEL-8
#[test]
fn sel_8_delete_time_cuts_a_clip_across_it_on_every_track() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    clip(&mut ed, &a, 0.0, 2.0 * BAR, "long");
    ed.delete_time(960.0, 1920.0);
    let got = spans(&ed, &a);
    let total: f64 = got.iter().map(|s| s.1 - s.0).sum();
    assert!((total - (2.0 * BAR - 960.0)).abs() < 3.0, "{got:?}");
    assert!(got.windows(2).all(|w| (w[0].1 - w[1].0).abs() < 2.0), "no hole is left: {got:?}");
}

// EDT-SEL-8
#[test]
fn sel_8_insert_silence_does_the_opposite_and_splits_a_clip_across_it() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    clip(&mut ed, &a, 0.0, 1920.0, "across");
    clip(&mut ed, &b, 2.0 * BAR, 960.0, "later");
    let m = ed.add_marker(BAR, "Verse");
    ed.insert_time(960.0, 960.0);
    let got = spans(&ed, &a);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(near(got[0], (0.0, 960.0)) && near(got[1], (1920.0, 2880.0)), "{got:?}");
    assert!(near(spans(&ed, &b)[0], (2.0 * BAR + 960.0, 2.0 * BAR + 1920.0)));
    assert_eq!(ed.song().markers.iter().find(|x| x.id == m).unwrap().tick, BAR + 960.0);
}

// EDT-SEL-8
#[test]
fn sel_8_delete_time_is_one_undo_step_that_puts_everything_back() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    let b = ed.add_track("B", None, None);
    clip(&mut ed, &a, 2.0 * BAR, 960.0, "a");
    clip(&mut ed, &b, 0.0, 2.0 * BAR, "b");
    let m = ed.add_marker(3.0 * BAR, "Chorus");
    let (sa, sb) = (spans(&ed, &a), spans(&ed, &b));
    ed.tx("Delete Time", |e| e.delete_time(960.0, 1920.0));
    assert_ne!(spans(&ed, &b), sb);
    ed.undo().unwrap();
    assert_eq!((spans(&ed, &a), spans(&ed, &b)), (sa, sb), "one undo restores every track");
    assert_eq!(ed.song().markers.iter().find(|x| x.id == m).unwrap().tick, 3.0 * BAR);
}

// EDT-SEL-8
#[test]
fn sel_8_insert_silence_is_one_undo_step_and_redo_does_it_again() {
    let mut ed = fresh();
    let a = ed.add_track("A", None, None);
    clip(&mut ed, &a, 0.0, 1920.0, "a");
    let before = spans(&ed, &a);
    ed.tx("Insert Silence", |e| e.insert_time(960.0, 960.0));
    let after = spans(&ed, &a);
    ed.undo().unwrap();
    assert_eq!(spans(&ed, &a), before);
    ed.redo().unwrap();
    assert_eq!(spans(&ed, &a), after);
}

// EDT-SEL-9
#[test]
fn sel_9_restore_last_selection_walks_back_through_earlier_ranges_and_forward_again() {
    let range = |s: f64| Pick { clips: vec![], range: Some(TimeRange { s, e: s + 10.0, tracks: vec!["a".into()] }) };
    let mut h = History::default();
    for s in [0.0, 100.0, 200.0] { h.observe(range(s)); }
    assert_eq!(h.step(true, |_| true), Some(range(100.0)));
    assert_eq!(h.step(true, |_| true), Some(range(0.0)));
    assert_eq!(h.step(false, |_| true), Some(range(100.0)));
    assert_eq!(h.step(false, |_| true), Some(range(200.0)));
    assert_eq!(h.step(false, |_| true), None, "forward ends at the newest");
}

// EDT-SEL-9
#[test]
fn sel_9_a_new_selection_after_stepping_back_ends_the_forward_walk() {
    let mut h = History::default();
    for id in ["a", "b", "c"] { h.observe(Pick { clips: vec![id.into()], range: None }); }
    h.step(true, |_| true);
    h.observe(Pick { clips: vec!["z".into()], range: None });
    assert_eq!(h.left(false), 0);
    assert_eq!(h.step(true, |_| true).unwrap().clips, vec!["b".to_string()], "back from z goes to the one before it");
}

// Issue #840: Live's time commands on the loop brace's range (bars 2 to 3), every track.
mod loop_time {
    use super::*;
    use editor_core::ranges::{cut_time, duplicate_time, paste_time};

    /// Two tracks: A's clip across the loop (bar 1 to 3.5), B's clip after it (bar 4); a section and a volume point
    /// inside the loop, a section after it.
    fn song() -> (Editor, String, String, String, String) {
        let mut ed = fresh();
        let a = ed.add_track("A", None, None);
        let b = ed.add_track("B", None, None);
        clip(&mut ed, &a, 0.0, 2.5 * BAR, "across");
        clip(&mut ed, &b, 3.0 * BAR, BAR, "after");
        let inside = ed.add_marker(1.5 * BAR, "Chorus");
        let after = ed.add_marker(3.0 * BAR, "Outro");
        assert!(ed.edit_auto(&a, "vol", &[], &[AutoPut { id: None, tick: 1.5 * BAR, v: -6.0, sub: None }]));
        (ed, a, b, inside, after)
    }
    fn marker_ticks(ed: &Editor, name: &str) -> Vec<f64> {
        let mut v: Vec<f64> = ed.song().markers.iter().filter(|m| m.name == name).map(|m| m.tick).collect();
        v.sort_by(f64::total_cmp);
        v
    }
    fn auto_ticks(ed: &Editor, node: &str) -> Vec<f64> {
        ed.song().auto_lanes.iter().filter(|l| l.node == node).flat_map(|l| l.pts.iter().map(|p| p.tick)).collect()
    }

    #[test]
    fn duplicate_time_puts_the_loops_bars_again_after_it_on_every_track_and_moves_the_rest() {
        let (mut ed, a, b, _, _) = song();
        ed.tx("Duplicate Time", |e| duplicate_time(e, BAR, 2.0 * BAR));
        let total: f64 = spans(&ed, &a).iter().map(|s| s.1 - s.0).sum();
        assert!((total - 3.5 * BAR).abs() < 3.0, "A plays a bar longer: {:?}", spans(&ed, &a));
        assert!(spans(&ed, &a).iter().any(|s| near(*s, (2.0 * BAR, 3.0 * BAR))), "the copy sits right after the loop: {:?}", spans(&ed, &a));
        assert!(near(spans(&ed, &b)[0], (4.0 * BAR, 5.0 * BAR)), "B's later clip moves a bar: {:?}", spans(&ed, &b));
        assert_eq!(marker_ticks(&ed, "Chorus"), vec![1.5 * BAR, 2.5 * BAR], "the section inside comes along");
        assert_eq!(marker_ticks(&ed, "Outro"), vec![4.0 * BAR]);
        assert_eq!(auto_ticks(&ed, &a), vec![1.5 * BAR, 2.5 * BAR], "automation inside comes along");
    }

    #[test]
    fn duplicate_time_is_one_undo_step() {
        let (mut ed, a, b, _, _) = song();
        let (sa, sb) = (spans(&ed, &a), spans(&ed, &b));
        ed.tx("Duplicate Time", |e| duplicate_time(e, BAR, 2.0 * BAR));
        ed.undo().unwrap();
        assert_eq!((spans(&ed, &a), spans(&ed, &b)), (sa, sb));
        assert_eq!(marker_ticks(&ed, "Chorus"), vec![1.5 * BAR]);
        assert_eq!(auto_ticks(&ed, &a), vec![1.5 * BAR]);
    }

    #[test]
    fn cut_time_takes_the_loops_bars_out_and_paste_time_puts_them_back_on_their_tracks() {
        let (mut ed, a, b, _, _) = song();
        let rs = vec![a.clone(), b.clone()];
        let before = spans(&ed, &a);
        let cb = ed.tx("Cut Time", |e| cut_time(e, &rs, BAR, 2.0 * BAR));
        assert_eq!((cb.items.len(), cb.len, cb.row0), (1, BAR, 0), "A's piece of the loop is on the clipboard");
        assert!(near(spans(&ed, &b)[0], (2.0 * BAR, 3.0 * BAR)), "later music moves up: {:?}", spans(&ed, &b));
        assert_eq!(marker_ticks(&ed, "Chorus"), vec![BAR], "the section inside goes to the cut");
        let made = ed.tx("Paste Time", |e| paste_time(e, &rs, &cb, BAR));
        assert_eq!(made.len(), 1);
        assert!(near(spans(&ed, &b)[0], (3.0 * BAR, 4.0 * BAR)), "B is back where it was: {:?}", spans(&ed, &b));
        let total: f64 = spans(&ed, &a).iter().map(|s| s.1 - s.0).sum();
        let was: f64 = before.iter().map(|s| s.1 - s.0).sum();
        assert!((total - was).abs() < 3.0 && spans(&ed, &a).iter().any(|s| near(*s, (BAR, 2.0 * BAR))), "{:?}", spans(&ed, &a));
    }

    #[test]
    fn copy_then_paste_time_at_the_loops_start_doubles_it_and_moves_the_rest() {
        let (mut ed, a, b, _, _) = song();
        let rs = vec![a.clone(), b.clone()];
        let cb = Clipboard::of_range(&ed, &rs, &TimeRange { s: BAR, e: 2.0 * BAR, tracks: rs.clone() });
        ed.tx("Paste Time", |e| paste_time(e, &rs, &cb, BAR));
        assert!(near(spans(&ed, &b)[0], (4.0 * BAR, 5.0 * BAR)), "{:?}", spans(&ed, &b));
        assert_eq!(marker_ticks(&ed, "Outro"), vec![4.0 * BAR]);
        ed.undo().unwrap();
        assert!(near(spans(&ed, &b)[0], (3.0 * BAR, 4.0 * BAR)), "one undo step");
    }

    #[test]
    fn delete_time_and_insert_silence_over_the_loop_move_every_track() {
        let (mut ed, a, b, _, _) = song();
        ed.tx("Delete Time", |e| e.delete_time(BAR, 2.0 * BAR));
        assert!(near(spans(&ed, &b)[0], (2.0 * BAR, 3.0 * BAR)));
        ed.tx("Insert Silence", |e| e.insert_time(BAR, BAR));
        assert!(near(spans(&ed, &b)[0], (3.0 * BAR, 4.0 * BAR)));
        assert_eq!(auto_ticks(&ed, &a), Vec::<f64>::new(), "the point inside the deleted time went with it");
    }
}
