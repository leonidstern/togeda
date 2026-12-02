//! Tests of docs/specs/editor.md, GRID: Snap, grid and Nudge. One behavior per test, titled by the spec id.
use editor_core::edit::{grid_step, snap};
use editor_core::grid::{Div, Grid, Nudge};

const PPB: f64 = 100.0;

fn grid(id: &str) -> Grid { Grid::default().with_id(id).unwrap() }

// EDT-GRID-1
#[test]
fn grid_1_starts_at_1_16_with_snap_on() {
    let g = Grid::default();
    assert_eq!((g.div, g.triplet, g.on), (Div::N(16), false, true));
    assert_eq!(g.step(PPB, 4.0), Some(0.25), "1/16 of a whole note is a quarter beat");
}

// EDT-GRID-2
#[test]
fn grid_2_option_1_makes_the_grid_finer_and_stops_at_1_32() {
    let g = grid("16").narrower();
    assert_eq!(g.div, Div::N(32));
    assert_eq!(g.narrower().div, Div::N(32), "never wraps");
}

// EDT-GRID-2
#[test]
fn grid_2_option_2_walks_wider_along_the_list_and_stops_at_bar() {
    let order = [Div::N(16), Div::N(8), Div::N(4), Div::N(2), Div::Bar, Div::Bar];
    let mut g = grid("16");
    for want in &order[1..] {
        g = g.wider();
        assert_eq!(g.div, *want);
    }
}

// EDT-GRID-2
#[test]
fn grid_2_option_1_from_bar_goes_to_1_4() {
    let g = Grid { div: Div::Bar, ..Grid::default() }.narrower();
    assert_eq!(g.div, Div::N(4), "the code's first stop under Bar is 1/4 (1/2 is skipped)");
}

// EDT-GRID-2
#[test]
fn grid_2_either_key_turns_snap_on() {
    let off = Grid { on: false, ..Grid::default() };
    assert!(off.narrower().on);
    assert!(off.wider().on);
}

// EDT-GRID-3
#[test]
fn grid_3_triplets_make_1_8_two_thirds_of_a_step_and_back() {
    let g = grid("8").toggle_triplet();
    assert_eq!(g.id(), "8t");
    assert!((g.step(PPB, 4.0).unwrap() - 0.5 * 2.0 / 3.0).abs() < 1e-12);
    assert_eq!(g.toggle_triplet().id(), "8");
    assert_eq!(g.toggle_triplet().step(PPB, 4.0), Some(0.5));
}

// EDT-GRID-3
#[test]
fn grid_3_triplets_from_auto_or_bar_first_go_to_a_fixed_division() {
    let auto = Grid { div: Div::Auto, ..Grid::default() }.toggle_triplet();
    assert!(matches!(auto.div, Div::N(_)) && auto.triplet);
    let bar = Grid { div: Div::Bar, ..Grid::default() }.toggle_triplet();
    assert!(matches!(bar.div, Div::N(_)) && bar.triplet);
}

// EDT-GRID-4
#[test]
fn grid_4_option_4_turns_snap_off_and_on_without_forgetting_the_grid() {
    let g = grid("8t");
    let off = g.toggle_snap();
    assert!(!off.on);
    assert_eq!(off.step(PPB, 4.0), None);
    let on = off.toggle_snap();
    assert!(on.on);
    assert_eq!(on.id(), "8t");
}

// EDT-GRID-5
#[test]
fn grid_5_with_snap_off_edits_land_within_one_tick() {
    let off = grid("4").toggle_snap();
    let step = off.snap_step(PPB, 4.0);
    assert!(step <= 1.0 / 960.0 + 1e-12, "step {step}");
    for beat in [0.1234, 3.3333, 7.777] {
        assert!((snap(beat, step) - beat).abs() <= 1.0 / 960.0, "{beat}");
    }
}

// EDT-GRID-5
#[test]
fn grid_5_with_snap_on_edits_land_on_the_grid() {
    let step = grid("4").snap_step(PPB, 4.0);
    assert_eq!(snap(2.4, step), 2.0);
    assert_eq!(snap(2.6, step), 3.0);
}

// EDT-GRID-6
#[test]
fn grid_6_ids_round_trip_for_every_division_triplets_bar_and_auto() {
    for id in ["16", "8t", "bar", "auto", "2", "32t"] {
        assert_eq!(grid(id).id(), id);
    }
}

// EDT-GRID-6
#[test]
fn grid_6_unknown_ids_are_refused() {
    for id in ["7", "64", "", "t", "x", "8tt", "-4"] {
        assert_eq!(Grid::default().with_id(id), None, "{id:?}");
    }
}

// EDT-GRID-6
#[test]
fn grid_6_the_saved_grid_reads_back_with_snap_state() {
    let g = Grid { on: false, ..grid("8t") };
    assert_eq!(Grid::from_json(&g.to_json()), g);
}

// EDT-GRID-7
#[test]
fn grid_7_a_clip_off_the_grid_keeps_its_distance_when_dragged() {
    use editor_core::edit::plan_move;
    // A clip at 8.1 beats, grid 1 beat, pointer moved 1.0: it should be at 9.1 (the offset kept), a move of 1.0.
    let tl = {
        let mut t = editor_core_timeline();
        t.tracks[0].clips[0].start_beats = 8.1;
        t
    };
    let (d, _) = plan_move(&tl, &[tl.tracks[0].clips[0].id.clone()], 8.1, 1.0, 0, Some(1.0));
    assert!((d - 1.0).abs() < 1e-9, "moved by {d}");
}

fn editor_core_timeline() -> project::Project {
    let dir = tempfile::tempdir().unwrap();
    let f = editor_core::fixture::make_project(dir.path(), "G").unwrap();
    editor_core::edit::EditDoc::open_with(&f.togeda, "t", project::edit::Env::fixed(1.7e12)).unwrap().timeline()
}

// EDT-GRID-8
#[test]
fn grid_8_nudge_amounts_are_the_grid_a_note_or_a_time() {
    assert_eq!(Nudge::Grid.beats(0.25, 120.0), 0.25);
    assert_eq!(Nudge::Note(16).beats(9.0, 120.0), 0.25);
    assert_eq!(Nudge::Note(32).beats(9.0, 120.0), 0.125);
    assert_eq!(Nudge::Note(64).beats(9.0, 120.0), 0.0625);
    // 10 ms at 120 BPM (2 beats a second) is 0.02 beat; 100 ms is 0.2; 1 ms is 0.002.
    assert!((Nudge::Ms(1).beats(9.0, 120.0) - 0.002).abs() < 1e-12);
    assert!((Nudge::Ms(10).beats(9.0, 120.0) - 0.02).abs() < 1e-12);
    assert!((Nudge::Ms(100).beats(9.0, 120.0) - 0.2).abs() < 1e-12);
}

// EDT-GRID-8
#[test]
fn grid_8_only_the_grid_nudge_lands_the_playhead_on_the_grid() {
    assert!(Nudge::Grid.on_grid());
    assert!(!Nudge::Note(16).on_grid() && !Nudge::Ms(10).on_grid());
}

// EDT-GRID-8
#[test]
fn grid_8_nudge_ids_round_trip_and_unknown_ones_are_refused() {
    for n in editor_core::grid::NUDGES { assert_eq!(Nudge::from_id(&n.id()), Some(n)); }
    assert_eq!(Nudge::from_id("5ms"), None);
}

// EDT-GRID-1
#[test]
fn grid_auto_follows_the_zoom_and_never_goes_under_12_px() {
    for ppb in [0.05, 1.0, 12.0, 50.0, 400.0] {
        let s = grid_step(ppb);
        assert!(s * ppb >= 12.0 || s >= 16.0, "ppb {ppb} step {s}");
    }
}
