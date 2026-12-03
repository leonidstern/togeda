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
