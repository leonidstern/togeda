//! The viewer's core against daw-bridge-headless, no window: a made-up project folder (WAVs in Audio Files) is opened
//! with the full reader, its sounds and snapshot go to the app, Play moves the position and the meters read sound.
//!
//!   DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless cargo test --release
//! Without the binary the test says SKIPPED and passes (the binary needs `Bridge::publishAppLink`, branch editor-m1-applink).

use gpui_timeline::{fixture, session};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Headless {
    child: Child,
    data: PathBuf,
    _tmp: tempfile::TempDir,
}
impl Drop for Headless {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(bin: &PathBuf) -> Headless {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(bin)
        .env("DAW_BRIDGE_DATA", &data)
        .env("DAW_BRIDGE_PORT", port.to_string())
        .env("DAW_BRIDGE_FORMATS", "test")
        .env("DAW_BRIDGE_APP_ORIGIN", "http://127.0.0.1:47801")
        .env("DAW_BRIDGE_SONGS", tmp.path().join("Music"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("starts daw-bridge-headless");
    Headless { child, data, _tmp: tmp }
}

#[test]
fn reads_the_project_without_the_app() {
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Reader").unwrap();
    // A project folder opens as well as the file itself.
    let op = session::open(&f.folder).unwrap();
    assert_eq!(op.path, f.togeda);
    assert_eq!(op.song.name, "Reader");
    assert_eq!(op.song.bpm, 120.0);
    assert_eq!(op.tl.tracks.len(), 4);
    assert_eq!(op.tl.clip_count(), 7);
    let chords = &op.tl.tracks[0];
    assert_eq!(chords.clips.len(), 2);
    assert_eq!((chords.clips[0].start_beats, chords.clips[0].len_beats), (0.0, 16.0));
    assert_eq!(chords.clips[0].hash.as_deref(), Some(f.sounds[0].1.as_str()));
    assert!(op.tl.tracks[3].midi && op.tl.tracks[3].clips[0].notes.len() == 8);
    // The full reader knows the Pad's fader, the timeline view doesn't.
    assert_eq!(op.song.tracks[1].volume_db, -6.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_a_project_folder_through_the_app() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Played").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = session::connect(&op, &app.data, 256).await.expect("connect, keep sounds, send the snapshot");

    assert_eq!(live.imported, 2, "both WAVs of Audio Files were kept");
    assert!(live.unknown_files.is_empty(), "every clip's file is known to the app: {:?}", live.unknown_files);
    assert_eq!(live.peaks.len(), 2, "peaks came back for drawing");
    assert!(live.peaks.values().all(|p| p.levels.iter().any(|l| l.data.iter().any(|&(lo, hi)| lo < -5 && hi > 5))), "the peaks hold the sine");
    assert!(live.snapshot_bytes > 200);

    // Play from the start: the position advances about as fast as the clock, the Chords track and the riff sound.
    live.play_from(0.0).unwrap();
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let (t, m) = (live.transport(), live.meters.lock().unwrap().clone());
    assert!(t.playing, "the app says it plays");
    let beats = live.beat_of_frame(t.pos);
    assert!((1.0..4.0).contains(&beats), "after 1.3 s at 120 BPM the playhead is near beat 2.6: {beats}");
    assert!(m[0] > 0.1, "Chords sounds: {m:?}");
    assert!(m[3] > 0.01, "the riff's test tone sounds: {m:?}");
    assert!(m.last().copied().unwrap_or(0.0) > 0.1, "Main sounds: {m:?}");
    live.stop().unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!live.transport().playing);
    assert!(live.errors.lock().unwrap().is_empty(), "{:?}", live.errors.lock().unwrap());

    // A Play from beat 8 (the Pad starts there, the fader at -6 dB) starts there.
    live.play_from(8.0).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (t, m) = (live.transport(), live.meters.lock().unwrap().clone());
    let beats = live.beat_of_frame(t.pos);
    assert!((8.0..10.5).contains(&beats), "playing on from beat 8: {beats}");
    assert!(m[1] > 0.05,"the Pad sounds: {m:?}");
    assert!(m[2] > 0.05, "so does the Bass: {m:?}");
    live.stop().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_reaches_the_playing_app() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Edited").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = session::connect(&op, &app.data, 256).await.unwrap();
    let mut doc = gpui_timeline::edit::EditDoc::open(&f.togeda, "u1").unwrap();

    // Delete the Bass clips while the Bass track would sound at beat 8: it goes quiet, the Pad still sounds.
    let bass: Vec<String> = doc.song().clips.iter().filter(|c| c.name.starts_with("Bass")).map(|c| c.id.clone()).collect();
    live.play_from(8.0).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(live.meters.lock().unwrap()[2] > 0.05, "Bass sounds before the edit");
    doc.delete(&bass);
    live.resend(&doc.song(), &doc.timeline()).unwrap();
    live.play_from(8.0).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    let m = live.meters.lock().unwrap().clone();
    assert!(m[2] < 0.01, "Bass is gone after the edit: {m:?}");
    assert!(m[1] > 0.05, "the Pad still sounds: {m:?}");
    assert!(live.errors.lock().unwrap().is_empty(), "{:?}", live.errors.lock().unwrap());
    live.stop().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn records_a_take_from_a_track_into_a_take_lane() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Recorded").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = std::sync::Arc::new(session::connect(&op, &app.data, 256).await.unwrap());
    let mut doc = gpui_timeline::edit::EditDoc::open(&f.togeda, "u1").unwrap();

    // A new track whose Input is the Chords track: Record takes the Chords' output.
    let chords = doc.song().tracks[0].id.clone();
    let vox = doc.ed.add_track("Vox", None, None);
    doc.ed.set_audio_from(&vox, Some(&chords));
    let song = doc.song();
    assert_eq!(gpui_timeline::record::target(&song, Some(&vox), None).as_deref(), Some(vox.as_str()));
    let src = gpui_timeline::record::source(&song, &vox).unwrap();
    let index = session::snapshot_track_ids(&song, &doc.timeline()).iter().position(|t| *t == chords).map(|i| i as i32);
    live.clone().record_start(src.clone(), index).await.expect("the app starts the take");
    live.play_from(0.0).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    live.stop().unwrap();
    let got = live.clone().record_stop("Vox take 1".into(), false, f.folder.clone()).await.expect("the take comes back");
    assert!((0.8 * 48000.0..2.0 * 48000.0).contains(&got.frames), "about 1.5 s recorded: {}", got.frames);
    assert!(got.peaks.as_ref().is_some_and(|p| p.levels.iter().any(|l| l.data.iter().any(|&(lo, hi)| lo < -5 && hi > 5))), "the take holds the Chords' sine");
    let kept = std::fs::read_dir(f.folder.join("Audio Files")).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().starts_with("Vox take 1"));
    assert!(kept, "the take is in Audio Files, where the project reads it when it opens");

    let passes = gpui_timeline::record::passes(got.start, got.frames, None, live.rate as f64);
    let tp = gpui_timeline::record::take_passes(&passes, 1.0, |fr| live.beat_of_frame(fr) * project::PPQ);
    let lanes = doc.ed.add_takes(&vox, &got.hash, "Vox take 1", "u1", &src.words(&song), &tp, true);
    let song = doc.song();
    let t = song.tracks.iter().find(|t| t.id == vox).unwrap();
    assert_eq!((lanes.len(), t.lanes[0].src.as_str()), (1, "Recorded from Chords"));
    assert_eq!(project::edit::Editor::comp_pieces(&song, t, None).len(), 1, "the take plays on the track");
    // (A Linux build answers the MIDI and hardware asks with "unsupported".)
    let errors: Vec<String> = live.errors.lock().unwrap().iter().filter(|e| !e.contains("unsupported")).cloned().collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_finds_a_files_hits_and_levels_once() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Hits").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = std::sync::Arc::new(session::connect(&op, &app.data, 256).await.unwrap());
    let hash = f.sounds[0].1.clone();
    let found = live.clone().analysis(vec![hash.clone()]).await.expect("the app analyzes the file");
    let a = found.get(&hash).expect("that file's analysis");
    assert!(!a.1.is_empty() && a.1.iter().any(|&l| l > 0.01), "levels of a sounding file");
    // Asked again, it comes from what was found (the same Arc).
    let again = live.clone().analysis(vec![hash.clone()]).await.unwrap();
    assert!(std::sync::Arc::ptr_eq(a, again.get(&hash).unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_take_over_loop_playback_makes_a_lane_per_pass() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Looped").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = std::sync::Arc::new(session::connect(&op, &app.data, 256).await.unwrap());
    let mut doc = gpui_timeline::edit::EditDoc::open(&f.togeda, "u1").unwrap();
    let chords = doc.song().tracks[0].id.clone();
    let vox = doc.ed.add_track("Vox", None, None);
    doc.ed.set_audio_from(&vox, Some(&chords));
    let song = doc.song();
    let src = gpui_timeline::record::source(&song, &vox).unwrap();
    let index = session::snapshot_track_ids(&song, &doc.timeline()).iter().position(|t| *t == chords).map(|i| i as i32);

    // A one-second loop (2 beats at 120 BPM), recorded about 2.6 times round.
    let lp = gpui_timeline::looping::Loop { on: true, s: 0.0, e: 2.0 };
    live.set_loop(lp).unwrap();
    live.clone().record_start(src.clone(), index).await.expect("the app starts the take");
    live.play_from(0.0).unwrap();
    tokio::time::sleep(Duration::from_millis(2600)).await;
    live.stop().unwrap();
    let got = live.clone().record_stop("Vox take 1".into(), false, f.folder.clone()).await.expect("the take comes back");
    let frames = (live.frame_of_beat(lp.s) as f64, live.frame_of_beat(lp.e) as f64);
    let passes = gpui_timeline::record::passes(got.start, got.frames, Some(frames), live.rate as f64);
    assert!(passes.len() >= 2, "a pass each time round: {passes:?}");
    let tp = gpui_timeline::record::take_passes(&passes, 1.0, |fr| live.beat_of_frame(fr) * project::PPQ);
    assert!(tp.iter().all(|p| p.tick < 2.0 * project::PPQ), "every pass starts inside the loop: {tp:?}");
    let lanes = doc.ed.add_takes(&vox, &got.hash, "Vox take 1", "u1", &src.words(&song), &tp, true);
    assert_eq!(lanes.len(), passes.len());
    let song = doc.song();
    let t = song.tracks.iter().find(|t| t.id == vox).unwrap();
    assert_eq!(project::edit::Editor::comp_pieces(&song, t, None).len(), 1, "the last whole pass plays");
}

/// A tempo change while a loop plays doesn't freeze the app (Leo 2026-12-02, "changed bpm and it crushed project": the
/// relocate locked the tempo map twice) and keeps playing.
#[tokio::test(flavor = "multi_thread")]
async fn a_tempo_change_while_a_loop_plays_keeps_playing() {
    let Some(bin) = std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from) else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let tmp = tempfile::tempdir().unwrap();
    let f = fixture::make_project(tmp.path(), "Tempo").unwrap();
    let op = session::open(&f.folder).unwrap();
    let live = std::sync::Arc::new(session::connect(&op, &app.data, 256).await.unwrap());
    let mut doc = gpui_timeline::edit::EditDoc::open(&f.togeda, "u1").unwrap();
    live.set_loop(gpui_timeline::looping::Loop { on: true, s: 0.0, e: 4.0 }).unwrap();
    live.play_from(0.0).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(live.transport().playing, "plays before the edit");
    doc.ed.tx("Tempo", |e| e.set_tempo(138.0, 0.0));
    let (song, tl) = ((*doc.song()).clone(), doc.timeline());
    let l = live.clone();
    // On a thread of its own, so a hang fails the test instead of holding it.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(l.resend(&song, &tl).map(|_| ())); });
    rx.recv_timeout(Duration::from_secs(5)).expect("the tempo change doesn't hang").unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(live.transport().playing, "still playing after the tempo change");
    assert!(live.heard_frame() < live.frame_of_beat(4.0) as f64, "still inside the loop");
    live.stop().unwrap();
}
