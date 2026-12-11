//! The picture model against the fake source, no window: the frame on screen follows the project clock (with the
//! picture's offset), the ring decodes off this thread, and the timecode text follows the file's start and drop frame.
use gpui_timeline::picture::PictureModel;
use std::time::{Duration, Instant};
use togeda_video::{Frame, FakeSource, fake};

fn read(look: &gpui_timeline::picture::Look, w: u32, h: u32) -> Option<i64> {
    let image = look.image.as_ref()?;
    let mut rgba = image.as_bytes(0)?.to_vec();
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2)); // GPUI's BGRA back to RGBA
    fake::read_number(&Frame { index: 0, width: w, height: h, rgba })
}

fn settle(m: &PictureModel, t: f64, playing: bool) -> gpui_timeline::picture::Look {
    let t0 = Instant::now();
    loop {
        let l = m.at(t, playing);
        if l.exact {
            return l;
        }
        assert!(t0.elapsed() < Duration::from_secs(5), "decoder never caught up at {t}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_frame_follows_the_clock() {
    let src = FakeSource::new(320, 180, 25.0, 1500).with_start(25 * 3600, false);
    let probe = src.probe();
    // The picture starts 10 s into the project.
    let m = PictureModel::new(Box::new(src), 10.0);
    for secs in [10.0, 10.04, 12.0, 30.0, 11.0, 69.9] {
        let l = settle(&m, secs, false);
        let want = ((secs - 10.0) * 25.0 + 1e-6).floor() as i64;
        assert_eq!(l.index, want, "at {secs}");
        assert_eq!(read(&l, 320, 180), Some(want), "pixels at {secs}");
        assert_eq!(l.timecode, m.info().timecode(want));
    }
    // Before the picture starts the first frame holds; its timecode is the file's start.
    let l = settle(&m, 3.0, false);
    assert_eq!((l.index, l.timecode.as_str()), (0, "01:00:00:00"));
    // Playing through 2 s: while a frame shows, the decoder fetches the next one on its own thread (nobody asks for it
    // yet), so each frame is exact the moment it is due. Waited on that, not on the clock: a busy machine makes the
    // decoder slower, never the order wrong.
    let at = |i: i64| 20.0 + i as f64 * 0.04;
    let index = |i: i64| m.info().index_at(at(i) - m.offset);
    settle(&m, at(0), true);
    for i in 0..50 {
        let l = m.at(at(i), true);
        assert!(l.exact && l.index == index(i), "frame {} wasn't ready when due", index(i));
        let t0 = Instant::now();
        while !m.cached().contains(&index(i + 1)) {
            assert!(t0.elapsed() < Duration::from_secs(5), "frame {} never decoded ahead", index(i + 1));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(index(50) - index(0), 50, "the walk covers 50 frames");
    let p = probe.lock().unwrap();
    assert!(p.threads.iter().all(|t| *t != std::thread::current().id()));
}

fn demo() -> project::edit::Editor {
    project::edit::Editor::new(loro::LoroDoc::new(), None, "me", project::edit::Env::fixed_from(1_700_000_000_000.0, 1000))
}

/// An empty project at a steady 120 BPM with its picture starting 2 s in.
fn song_at_120(ed: &project::edit::Editor) -> project::types::Song {
    let mut song = (*ed.song()).clone();
    song.tempo = None;
    song.bpm = 120.0;
    song.picture.at = 2.0;
    song
}

#[test]
fn the_picture_is_found_in_its_folder_and_pins_land_on_their_frames() {
    use gpui_timeline::picture_mount::{find_picture, pins_of};
    use project::types::Thread;
    use togeda_video::FrameSource;
    let tmp = tempfile::tempdir().unwrap();
    assert!(find_picture(tmp.path(), None).is_none());
    std::fs::create_dir_all(tmp.path().join("Picture")).unwrap();
    std::fs::write(tmp.path().join("Picture/notes.txt"), b"x").unwrap();
    std::fs::write(tmp.path().join("Picture/film.mov"), b"x").unwrap();
    std::fs::write(tmp.path().join("Picture/other.mp4"), b"x").unwrap();
    assert!(find_picture(tmp.path(), Some("film.mov")).unwrap().ends_with("film.mov"), "the project's own video wins");
    assert!(find_picture(tmp.path(), None).is_some());

    let info = FakeSource::new(320, 180, 25.0, 1500).info().clone();
    let thread = |id: &str, author: &str, tick: f64, resolved: bool, piece: serde_json::Value| -> Thread {
        Thread {
            id: id.into(), author: author.into(), at: 0.0, body: "x".into(),
            anchor: serde_json::json!({ "k": "time", "s": tick, "e": null, "piece": piece }),
            mentions: vec![], voice: None, orig: None, reactions: None,
            resolved: resolved.then(|| serde_json::json!(1)), edited_at: None, progress: None, suggest: false, heard: None, images: vec![],
            replies: vec![], extra: Default::default(),
        }
    };
    // 120 BPM: a beat is 0.5 s, so beat 8 is 4 s; the picture starts 2 s in, so 2 s into the picture, frame 50 at 25 fps.
    let t = vec![
        thread("plain", "me", 8.0 * 960.0, false, serde_json::json!({ "k": "clip" })),
        thread("a", "me", 8.0 * 960.0, false, serde_json::json!({ "k": "spot", "x": 0.25, "y": 0.75, "w": 0.1, "h": 0.2 })),
        thread("done", "me", 8.0 * 960.0, true, serde_json::json!({ "k": "spot", "x": 0.5, "y": 0.5, "w": 0, "h": 0 })),
        thread("hers", "anna", 9.0 * 960.0, false, serde_json::json!({ "k": "spot", "x": 0.5, "y": 0.5, "w": 0, "h": 0 })),
    ];
    let ed = demo();
    let pins = pins_of(&song_at_120(&ed), &t, &info, 2.0, "me");
    assert_eq!(pins.len(), 2, "a resolved comment and one with no spot make no pin");
    let a = &pins[0];
    assert_eq!((a.id.as_str(), a.n, a.frame, a.mine), ("a", 2, 50, true), "numbered as in the Chat, every thread counted");
    assert_eq!((a.spot.x, a.spot.y, a.spot.w, a.spot.h), (0.25, 0.75, 0.1, 0.2));
    assert_eq!((pins[1].frame, pins[1].mine), (62, false), "someone else's pin can't be moved here");
}

#[test]
fn a_new_pin_is_a_comment_on_the_frame_and_only_its_author_moves_it() {
    use gpui_timeline::picture::Spot;
    use gpui_timeline::picture_mount::{pin_anchor, pins_of, spot_json};
    let mut ed = demo();
    let id = ed.add_comment(&pin_anchor(7680.4, Spot { x: 0.123456, y: 0.5, w: 0.0, h: 0.0 }), "Boom in shot", &[], None).unwrap();
    let th = ed.threads().into_iter().find(|t| t.id == id).unwrap();
    let a = &th.anchor;
    let f = |v: &serde_json::Value| v.as_f64();
    assert_eq!((a["k"].as_str(), f(&a["s"]), a["e"].is_null(), a["track"].is_null()), (Some("time"), Some(7680.0), true, true));
    let p = &a["piece"];
    assert_eq!((p["k"].as_str(), f(&p["x"]), f(&p["y"]), f(&p["w"])), (Some("spot"), Some(0.1235), Some(0.5), Some(0.0)), "parts of the frame, as the web rounds them");
    let to = spot_json(Spot { x: 0.4, y: 0.3, w: 0.2, h: 0.1 });
    assert!(ed.move_spot(&id, &to));
    let th = ed.threads().into_iter().find(|t| t.id == id).unwrap();
    assert_eq!((th.anchor["piece"]["x"].as_f64(), th.anchor["piece"]["w"].as_f64(), th.anchor["s"].as_f64()), (Some(0.4), Some(0.2), Some(7680.0)), "the time stays");
    let info = FakeSource::new(320, 180, 25.0, 1500).info().clone();
    use togeda_video::FrameSource;
    assert!(pins_of(&song_at_120(&ed), &ed.threads(), &info, 2.0, "me").iter().any(|p| p.id == id && p.mine));
    // Someone else can't move it, and a comment that isn't a pin doesn't take a spot.
    ed.user = "anna".into();
    assert!(!ed.move_spot(&id, &spot_json(Spot { x: 0.9, y: 0.9, w: 0.0, h: 0.0 })));
    let plain = ed.add_comment(&serde_json::json!({ "k": "song" }), "x", &[], None).unwrap();
    assert!(!ed.move_spot(&plain, &to));
}

#[test]
fn new_and_moved_spots_stay_on_the_frame() {
    use gpui_timeline::picture::{Spot, moved_spot, new_spot};
    assert_eq!(new_spot(0.2, 0.3, 0.9, 0.9, false), Spot { x: 0.2, y: 0.3, w: 0.0, h: 0.0 }, "a click is a point");
    let b = new_spot(0.6, 0.5, 0.2, 1.4, true);
    assert_eq!((b.x, b.y, b.h), (0.2, 0.5, 0.5));
    assert!((b.w - 0.4).abs() < 1e-6, "a drag either way is the box between, cut at the frame's edge");
    let m = moved_spot(Spot { x: 0.7, y: 0.1, w: 0.2, h: 0.2 }, 0.5, -0.5);
    assert_eq!((m.x, m.y), (0.8, 0.0));
}

#[test]
fn cut_marks_are_stops_for_option_shift_period() {
    use gpui_timeline::picture_mount::{beat_of_secs, cut_secs, next_stop, secs_of_beat, stops};
    let ed = demo();
    let mut song = song_at_120(&ed);
    song.picture.cuts = vec![1.5, 4.0];
    assert_eq!(cut_secs(&song), vec![3.5, 6.0]);
    let s = stops(&song, Some(10.0), 25.0);
    assert_eq!(s, vec![2.0, 3.5, 6.0, 11.96], "first frame, the cuts, the last frame");
    assert_eq!(next_stop(&s, 3.5, true), Some(6.0), "from a cut, the next one");
    assert_eq!(next_stop(&s, 3.5, false), Some(2.0));
    assert_eq!(next_stop(&s, 0.0, false), None);
    assert_eq!(next_stop(&s, 12.0, true), None);
    assert_eq!((secs_of_beat(&song, 8.0), beat_of_secs(&song, 4.0)), (4.0, 8.0));
}

/// Black frames with one white one (the leader's 2 flash) at `flash`.
struct Leader { info: togeda_video::Info, flash: i64 }
impl togeda_video::FrameSource for Leader {
    fn open(_: &std::path::Path) -> togeda_video::Result<Self> { unreachable!() }
    fn info(&self) -> &togeda_video::Info { &self.info }
    fn seek(&mut self, _: f64) -> togeda_video::Result<()> { Ok(()) }
    fn frame_at(&mut self, t: f64) -> togeda_video::Result<Frame> {
        let index = self.info.index_at(t);
        let v = if index == self.flash { 255 } else { 0 };
        Ok(Frame { index, width: 64, height: 36, rgba: [v, v, v, 255].repeat(64 * 36) })
    }
}

#[test]
fn the_2_pop_is_checked_against_the_flash() {
    use gpui_timeline::picture_mount::check_pop;
    let info = togeda_video::Info { width: 64, height: 36, duration: 20.0, fps: 24.0, drop_frame: false, start_frame: 86400 - 8 * 24 };
    // The flash on frame 144 (00:59:58:00), the pop on it, two frames late, and nowhere near a flash.
    let mut src = Leader { info, flash: 144 };
    let at = |f: f64| f / 24.0;
    let r = check_pop(&mut src, at(144.0));
    assert!(r.ok, "{}", r.text);
    assert_eq!(r.text, "2-pop in sync with the picture's flash");
    let r = check_pop(&mut src, at(146.0));
    assert_eq!((r.ok, r.text.as_str()), (false, "2-pop 2 frames late: the flash is at 00:59:58:00"));
    let r = check_pop(&mut src, at(143.0));
    assert_eq!(r.text, "2-pop 1 frame early: the flash is at 00:59:58:00");
    let r = check_pop(&mut src, at(20.0));
    assert!(r.text.starts_with("No flash in the picture near the 2-pop"), "{}", r.text);
}

#[test]
fn the_burn_in_reads_the_projects_picture_timecode() {
    // Leo 2026-12-05, D4 on the picture track page: a file with no timecode of its own (00:00:00:00) in a project whose
    // picture starts at 01:00:00:00 burns in 01:00:…, as the toolbar reads; with no project timecode, the file's own.
    use gpui_timeline::picture::burn_in;
    let info = togeda_video::Info { width: 64, height: 36, duration: 20.0, fps: 24.0, drop_frame: false, start_frame: 0 };
    let r24 = project::timecode::Rate { fps: 24.0, df: false };
    assert_eq!(burn_in(&info, 0, Some((86400.0, r24))), "01:00:00:00");
    assert_eq!(burn_in(&info, 25, Some((86400.0, r24))), "01:00:01:01");
    assert_eq!(burn_in(&info, 25, None), "00:00:01:01");
}
