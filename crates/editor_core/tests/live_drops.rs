//! Live's drags (Leo 2026-12-02, Live feel round 2): clips dropped below the last track land on new tracks.
use editor_core::edit::EditDoc;
use editor_core::fixture;
use project::edit::Env;

fn open(dir: &std::path::Path) -> EditDoc {
    let fx = fixture::make_project(dir, "Drops").unwrap();
    EditDoc::open_with(&fx.togeda, "anna", Env::fixed_from(1_700_000_000_000.0, 1_000_000)).unwrap()
}

#[test]
fn clips_dropped_below_the_last_track_get_a_new_track() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = open(dir.path());
    let tracks = doc.song().tracks.len();
    let c = doc.song().clips.iter().find(|c| c.name == "Bass 1").unwrap().clone();
    let tl = doc.timeline();
    assert!(editor_core::edit::past_last(&tl, &[c.id.clone()], tl.tracks.len() as isize), "far down is past the last track");
    assert!(!editor_core::edit::past_last(&tl, &[c.id.clone()], 0), "on its own track it isn't");
    let r = doc.move_clips_to_new_tracks(&[c.id.clone()], 1.0, false);
    let song = doc.song();
    assert_eq!(song.tracks.len(), tracks + 1, "one new track");
    let moved = song.clips.iter().find(|x| x.id == r[0]).unwrap();
    assert_ne!(moved.span.t, c.span.t, "the clip left its track");
    assert_eq!(song.tracks.iter().filter(|t| t.kind == "audio").last().unwrap().id, moved.span.t, "the new track is the last one");
    assert_eq!(moved.span.s, c.span.s + project::PPQ, "a beat later");
    assert_eq!(doc.undo().as_deref(), Some("Move Clips to New Track"));
    assert_eq!(doc.song().tracks.len(), tracks, "one Undo takes the track back too");
}

#[test]
fn an_arrangement_clip_goes_into_a_slot_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = open(dir.path());
    let c = doc.song().clips.iter().find(|c| c.name == "Bass 1").unwrap().clone();
    let e = &mut doc.ed;
    let scene = e.add_scene("", None, true);
    let slot = e.arrangement_to_slot(&c.id, &c.span.t, &scene).expect("an audio clip on its audio track's slot");
    let s = e.song();
    let sc = s.session.clips.iter().find(|x| x.id == slot).unwrap();
    assert_eq!((sc.blob.clone(), sc.o, sc.gain_db), (c.blob.clone(), c.span.o, c.gain_db), "same audio, same place in it");
    assert_eq!(sc.len, (c.end_tick - c.span.s).round(), "one clip long");
    // Again into the same slot: Live replaces what was there.
    let again = e.arrangement_to_slot(&c.id, &c.span.t, &scene).unwrap();
    assert_eq!(e.song().session.clips.iter().filter(|x| x.track == c.span.t && x.scene == scene).map(|x| x.id.clone()).collect::<Vec<_>>(), vec![again.clone()]);
    let back = e.to_arrangement(&[(again, None)], 0.0);
    assert_eq!(back.len(), 1, "and back onto the timeline");
}

#[test]
fn a_looping_audio_clip_plays_its_loop_again_past_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = open(dir.path());
    let c = doc.song().clips.iter().find(|c| c.name == "Bass 1").unwrap().clone();
    let file = doc.song().files.iter().find(|f| Some(&f.hash) == c.blob.as_ref()).map_or(f64::INFINITY, |f| f.frames);
    // Unlooped, the end stops at the file's end.
    let far = c.end_tick / project::PPQ + 64.0;
    doc.trim(&c.id, false, far);
    let n0 = doc.song().clips.iter().find(|x| x.id == c.id).unwrap().span.n;
    assert!(c.span.o + n0 <= file + 0.5, "no further than the sound");
    // Looped, the same drag repeats it.
    let (o, n) = { let x = doc.song().clips.iter().find(|x| x.id == c.id).unwrap().clone(); (x.span.o, x.span.n) };
    doc.ed.tx("Loop Clip", |e| e.set_audio_loop(&c.id, Some((o, n)), true));
    let looped = doc.song().clips.iter().find(|x| x.id == c.id).unwrap().clone();
    assert_eq!(looped.ml, Some((o.round(), n.round())), "the loop is read back");
    doc.trim(&c.id, false, looped.end_tick / project::PPQ + (looped.end_tick - looped.span.s) / project::PPQ * 1.5);
    let long = doc.song().clips.iter().find(|x| x.id == c.id).unwrap().clone();
    assert!(long.span.n > n * 2.0, "two and a half passes long");
    // The engine gets one clip a pass: the first keeps the id, the rest start a loop later each.
    let song = doc.song();
    let tl = doc.timeline();
    let frames: std::collections::HashMap<String, f64> = song.clips.iter().filter_map(|c| c.blob.clone()).map(|h| (h, 48_000.0 * 600.0)).collect();
    let input = editor_core::session::snapshot_input(&song, &tl, song.rate as u32, &frames, |_| {});
    let expanded = snapshot::audio_loops(&input).expect("a looping clip");
    let passes: Vec<_> = expanded.clips.iter().filter(|x| x.id == c.id || x.id.starts_with(&format!("{}~", c.id))).collect();
    assert_eq!(passes.len(), 3, "2.5 passes play as 3 clips");
    assert!(passes.iter().all(|p| p.span.o == o.round()), "each from the loop's start");
    assert_eq!(passes.iter().map(|p| p.span.n).sum::<f64>(), long.span.n, "together as long as the clip");
    assert!(passes[1].frame.unwrap() > passes[0].frame.unwrap_or(0.0), "the second after the first");
    let built = snapshot::build(&input);
    assert!(built.bytes.len() > 0, "and the snapshot builds");
    let tl = doc.timeline();
    let drawn = tl.tracks.iter().flat_map(|t| t.clips.iter()).find(|x| x.id == c.id).unwrap();
    assert_eq!(drawn.repeats.len(), 2, "two seams drawn");
}
