//! Track timebase and locked sections (Leo 2026-10-28; was web/scripts/timebase-test.mjs): a tempo change keeps clips,
//! automation and locked sections on Time tracks at their time; Bars tracks and other sections keep their bar. With a
//! picture, audio tracks and sections default to Time.
use togeda_project::edit::auto::AutoPut;
use togeda_project::edit::{map_of, Editor, Env, NewClip};
use togeda_project::tempo::PPQ;
use togeda_project::types::Song;

const BAR: f64 = 4.0 * PPQ;

fn secs(s: &Song, tick: f64) -> f64 { map_of(s).frame_at(tick) / 48000.0 }
fn frame(s: &Song, id: &str) -> f64 {
    let c = s.clips.iter().find(|c| c.id == id).unwrap();
    match &c.tf { Some((t, f, _)) if *t == c.span.s => *f, _ => map_of(s).frame_at(c.span.s).round() }
}
fn tick(s: &Song, id: &str) -> f64 { s.clips.iter().find(|c| c.id == id).unwrap().span.s }
fn marker(s: &Song, id: &str) -> (f64, bool) { let m = s.markers.iter().find(|m| m.id == id).unwrap(); (m.tick, m.time) }
fn auto_tick(s: &Song, node: &str) -> f64 { s.auto_lanes.iter().find(|l| l.node == node && l.target == "vol").unwrap().pts[0].tick }
fn timebase(s: &Song, id: &str) -> String { s.tracks.iter().find(|t| t.id == id).unwrap().timebase.clone() }

#[test]
fn a_tempo_change_keeps_time_tracks_and_locked_sections_at_their_time() {
    let mut ed = Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000));
    let bars = ed.add_track("Drums", None, None);
    let time = ed.add_track("Dialog", None, None);
    let a = ed.add_clip(NewClip::audio(&bars, 8.0 * BAR, &"a".repeat(64), 48000.0, "Kick"), true);
    let b = ed.add_clip(NewClip::audio(&time, 8.0 * BAR, &"b".repeat(64), 48000.0, "Line"), true);
    assert_eq!(timebase(&ed.song(), &time), "bars", "tracks are Bars without a picture");
    ed.set_timebase(&[time.clone()], "time");
    assert_eq!(timebase(&ed.song(), &time), "time");
    let pt = |t| AutoPut { id: None, tick: t, v: -6.0, sub: None };
    ed.edit_auto(&time, "vol", &[], &[pt(8.0 * BAR)]);
    ed.edit_auto(&bars, "vol", &[], &[pt(8.0 * BAR)]);
    let s1 = ed.add_marker(8.0 * BAR, "Verse");
    let s2 = ed.add_marker(16.0 * BAR, "Hit");
    ed.set_marker_lock(&[s2.clone()], true);
    let s = ed.song();
    assert!(!marker(&s, &s1).1 && marker(&s, &s2).1, "sections are unlocked by default, a locked one is locked");
    let (before_b, before_s2) = (secs(&s, 8.0 * BAR), secs(&s, 16.0 * BAR));

    ed.set_tempo(100.0, 0.0);
    let s = ed.song();
    assert_eq!(tick(&s, &a), 8.0 * BAR, "a Bars clip keeps its bar");
    assert_eq!(frame(&s, &b), before_b * 48000.0, "a Time clip keeps its time, to the frame");
    assert!((secs(&s, tick(&s, &b)) - before_b).abs() < 0.0006, "its tick is the nearest to that time");
    assert!((secs(&s, auto_tick(&s, &time)) - before_b).abs() < 0.001, "a Time track's automation keeps its time: {}", secs(&s, auto_tick(&s, &time)));
    assert_eq!(auto_tick(&s, &bars), 8.0 * BAR, "a Bars track's automation keeps its bar");
    assert_eq!(marker(&s, &s1).0, 8.0 * BAR, "an unlocked section keeps its bar");
    assert!((secs(&s, marker(&s, &s2).0) - before_s2).abs() < 0.001, "a locked section keeps its time");
    ed.undo();
    let s = ed.song();
    assert!(s.bpm == 120.0 && tick(&s, &b) == 8.0 * BAR && marker(&s, &s2).0 == 16.0 * BAR && auto_tick(&s, &time) == 8.0 * BAR, "one undo puts it all back");

    // Many changes back and forth don't creep.
    for i in 0..50 { ed.set_tempo(60.0 + ((i * 37) % 140) as f64 + 0.37, 0.0); }
    ed.set_tempo(97.13, 0.0);
    assert_eq!(frame(&ed.song(), &b), before_b * 48000.0, "50 tempo changes later a Time clip is still on its frame");
    ed.set_tempo(120.0, 0.0);
    let s = ed.song();
    assert_eq!(tick(&s, &b), 8.0 * BAR, "back at 120 it is on its tick again");
    assert!((secs(&s, marker(&s, &s2).0) - before_s2).abs() < 0.0006);

    // With a picture: audio tracks and sections default to Time; a choice still wins.
    ed.set_meta("video", Some(&serde_json::json!({ "id": "v1", "name": "Ep1.mp4", "size": 1, "dur": 60, "w": 1280, "h": 720, "tc": 0, "by": "anna" })));
    let new = ed.add_track("New", None, None);
    let s = ed.song();
    assert_eq!(timebase(&s, &new), "time", "with a picture, a track nobody set is Time");
    assert!(marker(&s, &s1).1, "with a picture, sections are locked by default");
    ed.set_timebase(&[bars.clone()], "bars");
    assert_eq!(timebase(&ed.song(), &bars), "bars");
    ed.set_marker_lock(&[s1.clone()], false);
    assert!(!marker(&ed.song(), &s1).1);

    // A collaborator reads the same.
    let ben = Editor::new(loro::LoroDoc::new(), None, "ben", Env::fixed_from(1_700_000_000_000.0, 2000));
    ben.doc.import(&ed.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
    let s = ben.song();
    assert!(timebase(&s, &time) == "time" && timebase(&s, &bars) == "bars" && marker(&s, &s2).1 && !marker(&s, &s1).1);
}
