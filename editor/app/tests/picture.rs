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
