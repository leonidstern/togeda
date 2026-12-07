//! Spec tests for docs/specs/editor.md "TEMPO: Tempo and meter" (EDT-TEMPO-1..8). No window, no sound, no sleeps:
//! the tempo map, the typed-value parsers, the tempo track's numbers, and the Editor's tempo and signature writes with
//! fixed ids and clock.
//!
//! Not testable headless (they live in GPUI pointer and drawing code in crates/app): the tempo row's mouse gestures
//! (click a square to grab it, drag it, double-click to add a change, Shift for a tenth), how the line and the squares
//! are drawn, and the signature strip's click-to-edit popover. The numbers they use are tested here.
/// A lane's height for the geometry checks (Main's row).
const H: f32 = 64.0;
use editor_core::tempo_track::{dragged, fmt_bpm, nearest, parse_bpm, parse_sig, range, shown, y_of, bpm_at_y};
use loro::LoroDoc;
use project::edit::auto::AutoPut;
use project::edit::{map_of, Editor, Env, NewClip, TempoPut};
use project::tempo::{ticks_per_bar, SigChange, TempoMap, TempoPoint, MAX_BPM, MIN_BPM, PPQ};
use project::types::Song;

const R: f64 = 48000.0;
const BAR: f64 = 4.0 * PPQ;

fn pt(id: &str, tick: f64, bpm: f64, ramp: bool) -> TempoPoint { TempoPoint { id: id.into(), tick, bpm, ramp } }
fn sig(id: &str, bar: f64, n: u32, d: u32) -> SigChange { SigChange { id: id.into(), bar, n, d } }
fn open() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000))
}
fn secs(s: &Song, tick: f64) -> f64 { map_of(s).frame_at(tick) / R }
fn marker_tick(s: &Song, id: &str) -> f64 { s.markers.iter().find(|m| m.id == id).unwrap().tick }
fn clip_tick(s: &Song, id: &str) -> f64 { s.clips.iter().find(|c| c.id == id).unwrap().span.s }

// EDT-TEMPO-1
#[test]
fn tempo_1_a_step_jumps_to_the_new_tempo_at_its_bar() {
    let m = TempoMap::new(120.0, &[pt("a", 2.0 * BAR, 90.0, false)], R, (4, 4), &[]);
    assert_eq!(m.bpm_at(2.0 * BAR - 1.0), 120.0);
    assert_eq!(m.bpm_at(2.0 * BAR), 90.0, "the step is in force from its own tick");
    assert_eq!(m.bpm_at(50.0 * BAR), 90.0, "and stays");
    // bar 1 lasts 2 s at 120, the bar after the step lasts 4 * 60 / 90 s.
    assert!((m.frame_at(3.0 * BAR) / R - (4.0 + 4.0 * 60.0 / 90.0)).abs() < 1e-9);
}

// EDT-TEMPO-1
#[test]
fn tempo_1_a_ramp_glides_linearly_from_the_change_before() {
    let m = TempoMap::new(100.0, &[pt("a", BAR, 160.0, true)], R, (4, 4), &[]);
    assert_eq!(m.bpm_at(0.0), 100.0, "the ramp starts at the tempo before it");
    assert!((m.bpm_at(BAR / 4.0) - 115.0).abs() < 1e-9);
    assert!((m.bpm_at(BAR / 2.0) - 130.0).abs() < 1e-9);
    assert!((m.bpm_at(3.0 * BAR / 4.0) - 145.0).abs() < 1e-9);
    assert_eq!(m.bpm_at(BAR), 160.0, "it arrives at its own tick");
    assert_eq!(m.bpm_at(2.0 * BAR), 160.0, "then holds");
}

// EDT-TEMPO-1
#[test]
fn tempo_1_a_ramp_after_a_ramp_starts_from_where_the_last_one_ended() {
    let m = TempoMap::new(100.0, &[pt("a", BAR, 140.0, true), pt("b", 2.0 * BAR, 80.0, true)], R, (4, 4), &[]);
    assert_eq!(m.bpm_at(BAR), 140.0);
    assert!((m.bpm_at(1.5 * BAR) - 110.0).abs() < 1e-9);
    assert_eq!(m.bpm_at(2.0 * BAR), 80.0);
}

// EDT-TEMPO-2
#[test]
fn tempo_2_beats_to_seconds_round_trips_across_steps_and_ramps() {
    let pts = [pt("a", BAR, 90.0, false), pt("b", 3.0 * BAR, 180.0, true), pt("c", 5.0 * BAR, 60.0, true), pt("d", 6.0 * BAR, 140.0, false)];
    let m = TempoMap::new(120.0, &pts, R, (4, 4), &[]);
    let mut t = 0.0;
    while t < 8.0 * BAR {
        let back = m.tick_at(m.frame_at(t));
        assert!((back - t).abs() < 1e-6, "tick {t} came back as {back}");
        t += 101.3;
    }
    let mut f = 0.0;
    while f < 20.0 * R {
        assert!((m.frame_at(m.tick_at(f)) - f).abs() < 1e-3, "frame {f}");
        f += 1234.5;
    }
}

// EDT-TEMPO-2
#[test]
fn tempo_2_the_steepest_ramp_still_reads_back_and_never_runs_backwards() {
    let m = TempoMap::new(MIN_BPM, &[pt("a", 4.0 * BAR, MAX_BPM, true), pt("b", 8.0 * BAR, MIN_BPM, true)], R, (4, 4), &[]);
    let (mut t, mut last) = (0.0, -1.0);
    while t < 10.0 * BAR {
        let f = m.frame_at(t);
        assert!(f.is_finite() && f > last, "time only goes forward at tick {t}");
        assert!((m.tick_at(f) - t).abs() < 1e-5, "round trip at {t}: {}", m.tick_at(f));
        last = f;
        t += 53.7;
    }
}

// EDT-TEMPO-2
#[test]
fn tempo_2_before_the_first_bar_the_start_tempo_runs_backwards_and_reads_back() {
    let m = TempoMap::new(120.0, &[pt("a", BAR, 60.0, true)], R, (4, 4), &[]);
    let f = m.frame_at(-PPQ);
    assert!((f + 0.5 * R).abs() < 1e-6, "one beat of pre-roll at 120 is half a second before zero: {f}");
    assert!((m.tick_at(f) + PPQ).abs() < 1e-6);
    assert!((m.bar_at(-BAR) + 1.0).abs() < 1e-12, "a bar before bar 1 is bar -1");
    assert_eq!(m.tick_of_bar(-1.0), -BAR);
}

// EDT-TEMPO-2
#[test]
fn tempo_2_a_ramp_of_zero_length_or_zero_change_is_a_step_without_nan() {
    // A "ramp" to the tempo it already has changes nothing.
    let flat = TempoMap::new(120.0, &[pt("a", BAR, 120.0, true)], R, (4, 4), &[]);
    let plain = TempoMap::new(120.0, &[], R, (4, 4), &[]);
    for t in [0.0, 1.0, BAR / 2.0, BAR, 3.0 * BAR] {
        assert!(flat.frame_at(t).is_finite());
        assert!((flat.frame_at(t) - plain.frame_at(t)).abs() < 1e-6, "tick {t}");
        assert!((flat.tick_at(flat.frame_at(t)) - t).abs() < 1e-6);
    }
    // Two changes on the same tick: the later one wins and the span between them is never zero-length.
    let two = TempoMap::new(120.0, &[pt("a", BAR, 60.0, true), pt("b", BAR, 90.0, false)], R, (4, 4), &[]);
    assert_eq!(two.points.len(), 1);
    assert_eq!(two.bpm_at(BAR), 90.0);
    assert!(two.frame_at(2.0 * BAR).is_finite());
}

// EDT-TEMPO-1
#[test]
fn tempo_1_a_change_at_or_before_bar_one_or_out_of_range_is_not_in_the_map() {
    let pts = [pt("zero", 0.0, 90.0, false), pt("neg", -480.0, 80.0, false), pt("slow", BAR, 5.0, false), pt("fast", 2.0 * BAR, 5000.0, false)];
    let m = TempoMap::new(120.0, &pts, R, (4, 4), &[]);
    assert!(m.steady(), "none of them counts");
    assert_eq!(m.bpm_at(0.0), 120.0);
    assert_eq!(m.bpm_at(10.0 * BAR), 120.0);
}

// EDT-TEMPO-1
#[test]
fn tempo_1_typing_a_tempo_at_the_very_start_changes_the_project_tempo() {
    let mut ed = open();
    ed.set_tempo(90.0, 0.0);
    let s = ed.song();
    assert_eq!(s.bpm, 90.0);
    assert!(map_of(&s).steady(), "no change point is made at tick 0");
    // A change put at tick 0 is moved to the first tick, never before bar 1.
    ed.edit_tempo(&[TempoPut { tick: Some(0.0), bpm: Some(100.0), ..Default::default() }], &[]).unwrap();
    let s = ed.song();
    assert_eq!(map_of(&s).points.len(), 1);
    assert_eq!(map_of(&s).points[0].tick, 1.0);
    assert_eq!(map_of(&s).bpm_at(0.0), 90.0, "the start tempo is untouched");
}

// EDT-TEMPO-1
#[test]
fn tempo_1_a_tempo_put_in_a_project_is_rounded_to_a_hundredth_and_clamped() {
    let mut ed = open();
    let ids = ed.edit_tempo(&[TempoPut { tick: Some(BAR), bpm: Some(87.456), ramp: Some(true), ..Default::default() }], &[]).unwrap();
    let p = map_of(&ed.song()).points.iter().find(|p| p.id == ids[0]).cloned().unwrap();
    assert_eq!((p.bpm, p.ramp), (87.46, true));
    ed.edit_tempo(&[TempoPut { id: Some(ids[0].clone()), bpm: Some(5000.0), ..Default::default() }], &[]).unwrap();
    assert_eq!(map_of(&ed.song()).points[0].bpm, MAX_BPM);
    ed.set_tempo(1.0, 0.0);
    assert_eq!(ed.song().bpm, MIN_BPM, "Editor::set_tempo clamps (typed text is refused first by parse_bpm)");
    assert!(ed.edit_tempo(&[TempoPut { bpm: Some(100.0), ..Default::default() }], &[]).is_err(), "a new change needs a tick");
}

// EDT-TEMPO-1
#[test]
fn tempo_1_set_tempo_after_a_change_edits_that_change_not_the_project_tempo() {
    let mut ed = open();
    ed.edit_tempo(&[TempoPut { tick: Some(4.0 * BAR), bpm: Some(90.0), ..Default::default() }], &[]).unwrap();
    ed.set_tempo(100.0, 6.0 * BAR);
    let s = ed.song();
    assert_eq!(s.bpm, 120.0);
    assert_eq!(map_of(&s).points[0].bpm, 100.0);
    ed.set_tempo(110.0, 0.0);
    assert_eq!(ed.song().bpm, 110.0, "before the change, the start tempo");
    assert_eq!(map_of(&ed.song()).points[0].bpm, 100.0);
}

// EDT-TEMPO-3
#[test]
fn tempo_3_a_7_8_bar_has_three_and_a_half_beats() {
    assert_eq!(ticks_per_bar(7, 8), 3.5 * PPQ);
    assert_eq!(ticks_per_bar(4, 4), 4.0 * PPQ);
    assert_eq!(ticks_per_bar(6, 8), 3.0 * PPQ);
    assert_eq!(ticks_per_bar(5, 4), 5.0 * PPQ);
    assert_eq!(ticks_per_bar(1, 1), 4.0 * PPQ);
    assert_eq!(ticks_per_bar(32, 32), 4.0 * PPQ);
    let m = TempoMap::new(120.0, &[], R, (7, 8), &[]);
    assert_eq!(m.tick_of_bar(2.0), 7.0 * PPQ, "two 7/8 bars");
    assert_eq!(m.beat_ticks_at(0.0), PPQ / 2.0, "the beat is an eighth");
}

// EDT-TEMPO-3
#[test]
fn tempo_3_bars_after_a_change_count_in_the_new_meter() {
    let m = TempoMap::new(120.0, &[], R, (4, 4), &[sig("s", 4.0, 7, 8)]);
    assert_eq!(m.sig_at(4.0 * BAR - 1.0), (4, 4));
    assert_eq!(m.sig_at(4.0 * BAR), (7, 8));
    assert_eq!(m.tick_of_bar(5.0), 4.0 * BAR + 3.5 * PPQ);
    assert_eq!(m.ticks_per_bar_at(4.0 * BAR + 10.0), 3.5 * PPQ);
    assert_eq!(m.ticks_per_bar_at(10.0), BAR, "bars before it keep the old meter");
    for t in [0.0, 5.0, 4.0 * BAR - 1.0, 4.0 * BAR, 4.0 * BAR + 3.5 * PPQ + 1.0, 20.0 * BAR] {
        assert!((m.tick_of_bar(m.bar_at(t)) - t).abs() < 1e-6, "bar round trip at {t}");
    }
    assert_eq!(m.bar_at(4.0 * BAR + 3.5 * PPQ), 5.0, "one 7/8 bar later is the next bar");
}

// EDT-TEMPO-3
#[test]
fn tempo_3_a_signature_change_sits_only_on_a_whole_bar_after_bar_one() {
    let sigs = [sig("half", 2.5, 3, 4), sig("zero", 0.0, 5, 4), sig("neg", -2.0, 5, 4)];
    let m = TempoMap::new(120.0, &[], R, (4, 4), &sigs);
    assert!(m.sigs.is_empty(), "fractional, zero and negative bars are dropped");
    assert_eq!(m.sig_at(100.0 * BAR), (4, 4));
    // Two on one bar: the later id wins, one change per bar.
    let m = TempoMap::new(120.0, &[], R, (4, 4), &[sig("a", 3.0, 3, 4), sig("b", 3.0, 5, 4)]);
    assert_eq!(m.sigs.len(), 1);
    assert_eq!(m.sig_at(3.0 * BAR), (5, 4));
}

// EDT-TEMPO-3
#[test]
fn tempo_3_the_editor_puts_a_change_on_a_whole_bar_and_replaces_one_on_the_same_bar() {
    let mut ed = open();
    ed.edit_sigs(&[(None, 4.0, 7.0, 8)], &[]);
    ed.edit_sigs(&[(None, 4.0, 3.0, 4)], &[]);
    ed.edit_sigs(&[(None, 8.4, 5.0, 4)], &[]);
    let s = ed.song();
    let m = map_of(&s);
    assert_eq!(m.sigs.iter().map(|x| (x.bar, x.n, x.d)).collect::<Vec<_>>(), vec![(4.0, 3, 4), (8.0, 5, 4)], "bar 8.4 landed on bar 8; bar 4 keeps only the newest");
    // The meter's beat count is clamped to 1..32.
    ed.edit_sigs(&[(None, 12.0, 99.0, 4)], &[]);
    assert_eq!(map_of(&ed.song()).sig_at(12.0 * BAR + 1.0 + 4.0 * BAR * 10.0).0, 32);
}

// EDT-TEMPO-3
#[test]
fn tempo_3_the_project_signature_is_clamped_to_1_to_32_beats() {
    let mut ed = open();
    ed.set_sig(0, 4);
    assert_eq!(map_of(&ed.song()).sig_at(0.0), (1, 4));
    ed.set_sig(7, 8);
    assert_eq!(map_of(&ed.song()).sig_at(0.0), (7, 8));
    assert_eq!(map_of(&ed.song()).ticks_per_bar_at(0.0), 3.5 * PPQ);
}

// EDT-TEMPO-4
#[test]
fn tempo_4_a_new_tempo_change_keeps_bars_clips_on_their_bar_and_time_clips_at_their_second() {
    let mut ed = open();
    let bars = ed.add_track("Drums", None, None);
    let time = ed.add_track("Dialog", None, None);
    ed.set_timebase(&[time.clone()], "time");
    let a = ed.add_clip(NewClip::audio(&bars, 8.0 * BAR, &"a".repeat(64), 48000.0, "Kick"), true);
    let b = ed.add_clip(NewClip::audio(&time, 8.0 * BAR, &"b".repeat(64), 48000.0, "Line"), true);
    let at = secs(&ed.song(), 8.0 * BAR);
    ed.edit_tempo(&[TempoPut { tick: Some(2.0 * BAR), bpm: Some(80.0), ramp: Some(true), ..Default::default() }], &[]).unwrap();
    let s = ed.song();
    assert_eq!(clip_tick(&s, &a), 8.0 * BAR, "a Bars clip stays on its bar");
    assert!((secs(&s, clip_tick(&s, &b)) - at).abs() < 0.001, "a Time clip stays at its second: {} vs {at}", secs(&s, clip_tick(&s, &b)));
    assert!(clip_tick(&s, &b) != 8.0 * BAR, "so its bar moved");
    ed.undo();
    assert_eq!(clip_tick(&ed.song(), &b), 8.0 * BAR, "one Undo puts it back");
}

// EDT-TEMPO-4
#[test]
fn tempo_4_a_time_tracks_automation_keeps_its_second_when_the_tempo_changes() {
    let mut ed = open();
    let time = ed.add_track("Dialog", None, None);
    ed.set_timebase(&[time.clone()], "time");
    ed.edit_auto(&time, "vol", &[], &[AutoPut { id: None, tick: 8.0 * BAR, v: -6.0, sub: None }]);
    let at = secs(&ed.song(), 8.0 * BAR);
    ed.set_tempo(70.0, 0.0);
    let s = ed.song();
    let p = s.auto_lanes.iter().find(|l| l.node == time && l.target == "vol").unwrap().pts[0].tick;
    assert!((secs(&s, p) - at).abs() < 0.001);
}

// EDT-TEMPO-5
#[test]
fn tempo_5_a_tempo_shows_without_decimals_when_whole_and_two_at_most_otherwise() {
    assert_eq!(fmt_bpm(120.0), "120");
    assert_eq!(fmt_bpm(120.004), "120", "rounding noise never shows as 120.00");
    assert_eq!(fmt_bpm(87.5), "87.5");
    assert_eq!(fmt_bpm(87.456), "87.46");
    assert_eq!(fmt_bpm(MIN_BPM), "20");
    assert_eq!(fmt_bpm(MAX_BPM), "999");
}

// EDT-TEMPO-6
#[test]
fn tempo_6_a_typed_tempo_takes_whole_and_decimal_numbers() {
    assert_eq!(parse_bpm("120"), Ok(120.0));
    assert_eq!(parse_bpm("87.5"), Ok(87.5));
    assert_eq!(parse_bpm("  96 "), Ok(96.0));
    assert_eq!(parse_bpm("87,5"), Ok(87.5), "a comma is a point");
    assert_eq!(parse_bpm("20"), Ok(20.0));
    assert_eq!(parse_bpm("999"), Ok(999.0));
}

// EDT-TEMPO-6
#[test]
fn tempo_6_a_typed_tempo_that_is_nonsense_zero_or_negative_is_refused() {
    for bad in ["", "abc", "12abc", "0", "-5", "-120", "NaN", "inf", "-inf", "19.99", "999.5", "1e9", "120 bpm"] {
        assert!(parse_bpm(bad).is_err(), "{bad:?} must be refused");
    }
}

// EDT-TEMPO-6
#[test]
fn tempo_6_a_typed_meter_takes_7_8_and_refuses_what_cannot_be_a_meter() {
    assert_eq!(parse_sig("7/8"), Ok((7, 8)));
    assert_eq!(parse_sig(" 4 / 4 "), Ok((4, 4)));
    assert_eq!(parse_sig("32/32"), Ok((32, 32)));
    assert_eq!(parse_sig("1/1"), Ok((1, 1)));
    for bad in ["0/4", "7/0", "7/5", "33/4", "4/64", "4/3", "4", "", "/4", "7/", "a/b", "-4/4", "4.5/4", "4/4/4"] {
        assert!(parse_sig(bad).is_err(), "{bad:?} must be refused");
    }
}

// EDT-TEMPO-7
#[test]
fn tempo_7_the_tempo_track_shows_once_the_project_has_a_change_unless_the_person_chose() {
    assert!(!shown(None, false), "a plain project has no row");
    assert!(shown(None, true), "a change makes it show");
    assert!(!shown(Some(false), true), "hiding it sticks");
    assert!(shown(Some(true), false), "so does showing it");
    // What counts as a change: a tempo point or a signature change makes the map non-steady / non-empty.
    let steady = TempoMap::new(120.0, &[], R, (4, 4), &[]);
    assert!(steady.steady() && steady.sigs.is_empty());
    let with_point = TempoMap::new(120.0, &[pt("a", BAR, 100.0, false)], R, (4, 4), &[]);
    assert!(!with_point.steady());
}

// EDT-TEMPO-8
#[test]
fn tempo_8_a_locked_section_stays_at_its_time_and_an_unlocked_one_at_its_bar() {
    let mut ed = open();
    let free = ed.add_marker(8.0 * BAR, "Verse");
    let locked = ed.add_marker(16.0 * BAR, "Hit");
    ed.set_marker_lock(&[locked.clone()], true);
    let at = secs(&ed.song(), 16.0 * BAR);
    ed.edit_tempo(&[TempoPut { tick: Some(BAR), bpm: Some(150.0), ..Default::default() }], &[]).unwrap();
    let s = ed.song();
    assert_eq!(marker_tick(&s, &free), 8.0 * BAR);
    assert!((secs(&s, marker_tick(&s, &locked)) - at).abs() < 0.001, "the locked section moved {at} -> {}", secs(&s, marker_tick(&s, &locked)));
    let moved = marker_tick(&s, &locked);
    ed.set_marker_lock(&[locked.clone()], false);
    ed.set_tempo(60.0, 2.0 * BAR);
    assert_eq!(marker_tick(&ed.song(), &locked), moved, "once unlocked it keeps its bar");
}

// EDT-TEMPO-8
#[test]
fn tempo_8_fifty_tempo_changes_do_not_make_a_locked_section_drift() {
    let mut ed = open();
    let locked = ed.add_marker(16.0 * BAR, "Hit");
    ed.set_marker_lock(&[locked.clone()], true);
    let at = secs(&ed.song(), 16.0 * BAR);
    for i in 0..50 { ed.set_tempo(60.0 + ((i * 37) % 140) as f64 + 0.37, 0.0); }
    let now = secs(&ed.song(), marker_tick(&ed.song(), &locked));
    assert!((now - at).abs() < 0.001, "drifted {} s", now - at);
}

// EDT-TEMPO-1
#[test]
fn tempo_1_a_dragged_change_never_crosses_its_neighbours_and_never_panics_when_they_touch() {
    // Neighbours one tick apart: the result is still a tick between or at the clamp, never a panic.
    let (t, b) = dragged(50.0, 100.0, 101.0, 120.0, 0.0, 38.0, (100.0, 138.0), false);
    assert_eq!(t, 101.0);
    assert_eq!(b, 120.0);
    let (t, _) = dragged(5000.0, 0.0, 900.0, 120.0, 0.0, 38.0, (100.0, 138.0), false);
    assert_eq!(t, 899.0, "one tick before the next change");
    // The tempo is held to the allowed range at both ends.
    assert_eq!(dragged(500.0, 0.0, 900.0, 990.0, 500.0, 38.0, (100.0, 138.0), false).1, MAX_BPM);
    assert_eq!(dragged(500.0, 0.0, 900.0, 25.0, -500.0, 38.0, (100.0, 138.0), false).1, MIN_BPM);
}

// EDT-TEMPO-7
#[test]
fn tempo_7_the_tempo_line_maps_a_tempo_to_a_height_and_back_inside_the_row() {
    let r = range([90.0, 150.0]);
    assert!(r.0 < 90.0 && r.1 > 150.0, "room above and below");
    for bpm in [90.0, 120.0, 150.0] {
        let y = y_of(bpm, r, 0.0, H);
        assert!(y > 0.0 && y < H, "{bpm} is drawn inside the row at {y}");
        assert!((bpm_at_y(y, r, 0.0, H) - bpm).abs() < 1e-3);
    }
    assert!(y_of(150.0, r, 0.0, H) < y_of(90.0, r, 0.0, H), "faster is higher");
    let lo = range([20.0]);
    assert!(lo.0 >= MIN_BPM, "the range never goes under the lowest tempo");
    let hi = range([999.0]);
    assert!(hi.1 <= MAX_BPM);
    assert_eq!(range(std::iter::empty()), (100.0, 140.0), "an empty project");
    assert_eq!(nearest(std::iter::empty(), 0.0, 0.0), None);
}
