//! Delete Time and the tempo and meter maps: what follows a deleted range keeps its tempo and meter.
use std::path::Path;
use togeda_project::edit::{Editor, Env};
use togeda_project::tempo::{PPQ, TempoPoint};

fn open() -> Editor {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/demo.togeda");
    Editor::open(&p, "u1", Env::fixed_from(1_700_000_000_000.0, 1000)).unwrap()
}
const BAR: f64 = PPQ * 4.0;

#[test]
fn deleting_time_from_the_start_makes_the_tempo_at_its_end_the_starting_tempo() {
    let mut ed = open();
    ed.set_tempo(120.0, 0.0);
    ed.edit_tempo(&[togeda_project::edit::TempoPut { tick: Some(2.0 * BAR), bpm: Some(140.0), ..Default::default() }], &[]).unwrap();
    ed.delete_time(0.0, 5.0 * BAR);
    let s = ed.song();
    assert_eq!(s.bpm, 140.0);
    assert!(s.tempo.as_ref().unwrap().points.iter().all(|p: &TempoPoint| p.tick > 0.0));
    assert_eq!(s.tempo.as_ref().unwrap().bpm_at(0.0), 140.0);
}

#[test]
fn deleting_time_from_the_start_keeps_a_tempo_point_exactly_at_its_end() {
    let mut ed = open();
    ed.set_tempo(120.0, 0.0);
    ed.edit_tempo(&[togeda_project::edit::TempoPut { tick: Some(2.0 * BAR), bpm: Some(140.0), ..Default::default() }], &[]).unwrap();
    ed.delete_time(0.0, 2.0 * BAR);
    assert_eq!(ed.song().bpm, 140.0);
}

#[test]
fn signatures_after_a_deleted_range_move_by_the_bars_the_meter_map_held() {
    let mut ed = open();
    ed.set_sig(4, 4);
    // 4/4 from bar 1, 3/4 from the 5th bar, 4/4 again from the 9th (bars counted from 0 in the map).
    ed.edit_sigs(&[(None, 4.0, 3.0, 4), (None, 8.0, 4.0, 4)], &[]);
    ed.delete_time(2.0 * BAR, 2.0 * BAR + 2.0 * BAR + 2.0 * 0.75 * BAR + 0.0 * BAR); // 2 bars of 4/4 and 2 of 3/4 = 4 bars
    let s = ed.song();
    let m = s.tempo.as_ref().unwrap();
    let starts: Vec<(f64, u32, u32)> = m.sig_starts().into_iter().map(|g| (g.0, g.2, g.3)).collect();
    assert_eq!(starts, vec![(0.0, 4, 4), (2.0, 3, 4), (4.0, 4, 4)]);
}

#[test]
fn deleting_time_from_the_start_makes_the_meter_at_its_end_the_starting_meter() {
    let mut ed = open();
    ed.set_sig(4, 4);
    ed.edit_sigs(&[(None, 2.0, 3.0, 4)], &[]);
    ed.delete_time(0.0, 3.0 * BAR - 0.0);
    let s = ed.song();
    assert_eq!(s.sig, (3, 4));
}

fn ramp_song() -> Editor {
    let mut ed = open();
    ed.set_tempo(120.0, 0.0);
    ed.edit_tempo(&[togeda_project::edit::TempoPut { tick: Some(8.0 * BAR), bpm: Some(240.0), ramp: Some(true), ..Default::default() }], &[]).unwrap();
    ed
}
fn bpm(ed: &Editor, t: f64) -> f64 { ed.song().tempo.as_ref().unwrap().bpm_at(t) }

#[test]
fn deleting_time_inside_a_ramp_keeps_the_tempo_of_every_kept_beat() {
    let mut ed = ramp_song();
    let before: Vec<f64> = (0..=8).map(|b| bpm(&ed, b as f64 * BAR)).collect();
    ed.delete_time(2.0 * BAR, 4.0 * BAR);
    for b in [0.0, 1.0, 2.0 - 0.01] { assert!((bpm(&ed, b * BAR) - bpm_before(&before, b)).abs() < 0.5, "before the cut, bar {b}"); }
    for b in 4..=8 { let now = bpm(&ed, (b - 2) as f64 * BAR + 2.0); assert!((now - before[b]).abs() < 0.5, "bar {b}: {now} vs {}", before[b]); }
}
fn bpm_before(v: &[f64], b: f64) -> f64 { 120.0 + (v[8] - 120.0) * b / 8.0 }

#[test]
fn deleting_time_inside_a_short_ramp_keeps_the_slope_after_the_cut() {
    let mut ed = open();
    ed.set_tempo(120.0, 0.0);
    ed.edit_tempo(&[
        togeda_project::edit::TempoPut { tick: Some(98.0), bpm: Some(120.0), ..Default::default() },
        togeda_project::edit::TempoPut { tick: Some(106.0), bpm: Some(240.0), ramp: Some(true), ..Default::default() },
    ], &[]).unwrap();
    let before: Vec<f64> = (103..=106).map(|t| bpm(&ed, t as f64)).collect();
    ed.delete_time(100.0, 102.0);
    for (i, t) in (103..=106).enumerate() { let now = bpm(&ed, t as f64 - 2.0); assert!((now - before[i]).abs() < 0.01, "tick {t}: {now} vs {}", before[i]); }
}

#[test]
fn inserting_silence_inside_a_ramp_holds_the_tempo_and_the_music_after_keeps_its_own() {
    let mut ed = ramp_song();
    let before: Vec<f64> = (0..=8).map(|b| bpm(&ed, b as f64 * BAR)).collect();
    ed.insert_time(2.0 * BAR, 2.0 * BAR);
    for b in [0usize, 1, 2] { assert!((bpm(&ed, b as f64 * BAR) - before[b]).abs() < 0.5, "before the point, bar {b}"); }
    assert!((bpm(&ed, 3.0 * BAR) - before[2]).abs() < 0.5, "held through the silence");
    for b in 2..=8 { let now = bpm(&ed, (b + 2) as f64 * BAR + 2.0); assert!((now - before[b]).abs() < 0.5, "bar {b}: {now} vs {}", before[b]); }
}

#[test]
fn delete_and_insert_time_refuse_while_the_tempo_track_is_protected() {
    let mut ed = ramp_song();
    ed.set_protected(&["tempo".to_string()], true, "Anna");
    let was = ed.song().tempo.as_ref().unwrap().points.clone();
    ed.delete_time(2.0 * BAR, 4.0 * BAR);
    assert_eq!(ed.song().tempo.as_ref().unwrap().points, was);
    ed.insert_time(2.0 * BAR, 2.0 * BAR);
    assert_eq!(ed.song().tempo.as_ref().unwrap().points, was);
    ed.set_protected(&["tempo".to_string()], false, "Anna");
    ed.delete_time(2.0 * BAR, 4.0 * BAR);
    assert_ne!(ed.song().tempo.as_ref().unwrap().points, was);
}

#[test]
fn section_copies_and_deletes_refuse_while_the_tempo_track_is_protected() {
    let mut ed = ramp_song();
    ed.set_protected(&["tempo".to_string()], true, "Anna");
    let was = ed.song().tempo.as_ref().unwrap().points.clone();
    let mk = ed.add_marker(2.0 * BAR, "Verse");
    let m = ed.song().markers.iter().find(|m| m.id == mk).unwrap().clone();
    let n = ed.song().markers.len();
    assert!(ed.copy_song_range(2.0 * BAR, 4.0 * BAR, 4.0 * BAR, Some(&m)).is_none(), "a copy with its marker returns the new marker's id only when it happens");
    assert_eq!(ed.song().markers.len(), n, "no copied section");
    ed.delete_song_range(Some(&mk), 2.0 * BAR, 4.0 * BAR);
    let s = ed.song();
    assert_eq!(s.tempo.as_ref().unwrap().points, was);
    assert!(s.markers.iter().any(|m| m.id == mk), "the section stays");
}

fn sig_bar(ed: &Editor) -> f64 { ed.song().tempo.as_ref().unwrap().sigs[0].bar }

#[test]
fn a_meter_change_after_a_half_bar_range_lands_on_the_nearest_bar_line() {
    let mut ed = open();
    ed.set_sig(4, 4);
    ed.edit_sigs(&[(None, 4.0, 3.0, 4)], &[]);
    ed.delete_time(BAR, 1.5 * BAR);
    assert_eq!(sig_bar(&ed), 4.0, "half a bar out: the meter change stays on its bar");
    ed.delete_time(BAR, 2.5 * BAR);
    assert_eq!(sig_bar(&ed), 3.0, "a bar and a half out rounds to one bar");
    let mut ed = open();
    ed.set_sig(4, 4);
    ed.edit_sigs(&[(None, 4.0, 3.0, 4)], &[]);
    ed.insert_time(BAR, 0.5 * BAR);
    assert_eq!(sig_bar(&ed), 5.0, "half a bar in rounds up to a bar");
}
