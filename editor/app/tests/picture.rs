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
    // Playing through 2 s: every frame arrives exact by the time it is due, decoded off this thread.
    let mut late = 0;
    for i in 0..50 {
        std::thread::sleep(Duration::from_millis(40));
        if !m.at(20.0 + i as f64 * 0.04, true).exact {
            late += 1;
        }
    }
    assert!(late <= 2, "{late} of 50 frames were late");
    let p = probe.lock().unwrap();
    assert!(p.threads.iter().all(|t| *t != std::thread::current().id()));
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
    let thread = |id: &str, tick: f64, resolved: bool, piece: serde_json::Value| -> Thread {
        Thread {
            id: id.into(), author: "a".into(), at: 0.0, body: "x".into(),
            anchor: serde_json::json!({ "k": "time", "s": tick, "e": null, "piece": piece }),
            mentions: vec![], voice: None, orig: None, reactions: None,
            resolved: resolved.then(|| serde_json::json!(1)), edited_at: None, progress: None, suggest: false, heard: None,
            replies: vec![], extra: Default::default(),
        }
    };
    // 120 BPM: a beat is 0.5 s, so beat 8 is 4 s; the picture starts 2 s in, so 2 s into the picture, frame 50 at 25 fps.
    let t = vec![
        thread("a", 8.0 * 960.0, false, serde_json::json!({ "k": "spot", "x": 0.25, "y": 0.75, "w": 0, "h": 0 })),
        thread("done", 8.0 * 960.0, true, serde_json::json!({ "k": "spot", "x": 0.5, "y": 0.5, "w": 0, "h": 0 })),
        thread("plain", 8.0 * 960.0, false, serde_json::json!({ "k": "clip" })),
    ];
    let pins = pins_of(&t, &info, 120.0, 2.0);
    assert_eq!(pins.len(), 1, "a resolved comment and one with no spot make no pin");
    assert_eq!((pins[0].id.as_str(), pins[0].frame, pins[0].x, pins[0].y), ("a", 50, 0.25, 0.75));
}
