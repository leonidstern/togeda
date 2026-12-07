//! The tempo map (project::tempo::TempoMap, ENG-26; was web/scripts/tempo-map-test.mjs): frames and ticks through
//! steps and ramps, both ways; bar 500 under 100 random tempo points matches a fine-stepped reference within one
//! frame; signature changes keep bars whole.
use togeda_project::tempo::{SigChange, TempoMap, TempoPoint, PPQ};

const R: f64 = 48000.0;
const BAR: f64 = 4.0 * PPQ;

fn pt(id: &str, tick: f64, bpm: f64, ramp: bool) -> TempoPoint { TempoPoint { id: id.into(), tick, bpm, ramp } }

#[test]
fn one_tempo_and_a_step_follow_the_plain_formula() {
    let one = TempoMap::new(120.0, &[], R, (4, 4), &[]);
    assert!((one.frame_at(BAR) - 2.0 * R).abs() < 1e-6);
    assert!((one.tick_at(2.0 * R) - BAR).abs() < 1e-6);
    let step = TempoMap::new(120.0, &[pt("a", BAR, 60.0, false)], R, (4, 4), &[]);
    assert!((step.frame_at(2.0 * BAR) - 6.0 * R).abs() < 1e-6, "the bar after a step runs at the new tempo");
    assert_eq!((step.bpm_at(BAR - 1.0), step.bpm_at(BAR)), (120.0, 60.0));
}

#[test]
fn a_ramp_lasts_the_integral_of_one_over_tempo_and_reads_back() {
    let ramp = TempoMap::new(120.0, &[pt("a", BAR, 60.0, true)], R, (4, 4), &[]);
    let want = (60.0 / PPQ) * ((60.0f64 / 120.0).ln() / (-60.0 / BAR));
    assert!((ramp.frame_at(BAR) / R - want).abs() < 1e-9, "{} vs {want}", ramp.frame_at(BAR) / R);
    assert!((ramp.bpm_at(BAR / 2.0) - 90.0).abs() < 1e-9);
    let mut t = 0.0;
    while t < 3.0 * BAR {
        assert!((ramp.tick_at(ramp.frame_at(t)) - t).abs() < 1e-6, "tick {t}");
        t += 37.3;
    }
}

#[test]
fn bar_500_under_100_random_points_matches_a_fine_reference_within_a_frame() {
    let mut seed: u64 = 7;
    let mut rnd = || { seed = seed * 16807 % 2147483647; seed as f64 / 2147483647.0 };
    let pts: Vec<_> = (0..100).map(|i| { let tick = (rnd() * 499.0 * BAR).round() + 1.0; let bpm = 40.0 + rnd() * 200.0; let ramp = rnd() < 0.5; pt(&format!("p{i}"), tick, bpm, ramp) }).collect();
    let map = TempoMap::new(97.0, &pts, R, (4, 4), &[]);
    let (end, dt) = (500.0 * BAR, 1.0 / 16.0);
    let (mut sec, mut comp, mut t) = (0.0f64, 0.0f64, 0.0f64);
    while t < end {
        let y = 60.0 / (PPQ * map.bpm_at(t + dt / 2.0)) * dt - comp; // midpoint rule, Kahan sum
        let s2 = sec + y;
        comp = s2 - sec - y;
        sec = s2;
        t += dt;
    }
    assert!((map.frame_at(end) - sec * R).abs() < 1.0, "{} vs {}", map.frame_at(end), sec * R);
    let (mut t, mut last) = (0.0, -1.0);
    while t < end {
        assert!((map.tick_at(map.frame_at(t)) - t).abs() < 1e-4, "round trip at {t}");
        let f = map.frame_at(t);
        assert!(f > last, "frames only go forward");
        last = f;
        t += 997.7;
    }
}

#[test]
fn signature_changes_keep_bars_whole() {
    let sigs = [SigChange { id: "s".into(), bar: 2.0, n: 3, d: 4 }, SigChange { id: "t".into(), bar: 5.0, n: 7, d: 8 }];
    let sm = TempoMap::new(120.0, &[], R, (4, 4), &sigs);
    assert_eq!(sm.tick_of_bar(2.0), 2.0 * BAR);
    assert_eq!(sm.tick_of_bar(5.0), 2.0 * BAR + 9.0 * PPQ, "three 3/4 bars");
    assert_eq!(sm.tick_of_bar(6.0), 2.0 * BAR + 9.0 * PPQ + 3.5 * PPQ, "a 7/8 bar");
    assert!((sm.tick_of_bar(sm.bar_at(12345.0)) - 12345.0).abs() < 1e-6);
    assert_eq!(sm.beat_ticks_at(sm.tick_of_bar(5.0)), PPQ / 2.0, "beats in 7/8 are eighths");
    assert_eq!(sm.sig_at(2.0 * BAR + 3.0 * PPQ + PPQ + 10.0), (3, 4));
    assert_eq!(sm.bar_at(2.0 * BAR + 3.0 * PPQ + PPQ + 10.0).floor(), 3.0);
}

/// Rec 8 (Leo 2026-12-05, "do recs"): a tempo change while playing is spliced in a moment past the playhead. Every
/// frame before the splice keeps its tick (nothing heard or being rendered moves, so the engine needs no relocate),
/// the tempo past it is the new map's, and a ramp the splice lands in keeps ramping on both sides.
#[test]
fn a_spliced_map_keeps_every_frame_before_the_splice_and_plays_the_new_tempo_after() {
    for (old, next) in [
        (TempoMap::new(120.0, &[], R, (4, 4), &[]), TempoMap::new(97.5, &[], R, (4, 4), &[])),
        (TempoMap::new(120.0, &[pt("a", 2.0 * BAR, 80.0, true)], R, (4, 4), &[]), TempoMap::new(120.0, &[pt("a", 2.0 * BAR, 140.0, true)], R, (4, 4), &[])),
        (TempoMap::new(100.0, &[pt("a", BAR, 150.0, false), pt("b", 4.0 * BAR, 90.0, true)], R, (4, 4), &[]), TempoMap::new(100.0, &[pt("a", BAR, 133.0, false), pt("b", 4.0 * BAR, 90.0, true)], R, (4, 4), &[])),
    ] {
        let at = 1.37 * BAR;
        let s = old.spliced(&next, at);
        let mut t = 0.0;
        while t <= at.round() {
            assert!((s.frame_at(t) - old.frame_at(t)).abs() < 1e-6, "tick {t}: {} vs {}", s.frame_at(t), old.frame_at(t));
            t += 11.0;
        }
        for t in [at.round() + 2.0, 1.9 * BAR, 3.0 * BAR, 5.5 * BAR] {
            assert!((s.bpm_at(t) - next.bpm_at(t)).abs() < 1e-6, "tempo at {t}: {} vs {}", s.bpm_at(t), next.bpm_at(t));
        }
        // Each step's splice builds on the last: frames stay put however many steps a drag sends.
        let again = s.spliced(&old, at + 0.2 * BAR);
        assert!((again.frame_at(at + 0.1 * BAR) - s.frame_at(at + 0.1 * BAR)).abs() < 1e-6);
    }
}
