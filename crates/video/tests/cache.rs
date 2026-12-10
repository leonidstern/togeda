use std::time::{Duration, Instant};
use togeda_video::{FakeSource, FrameCache, FrameSource, fake};

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !f() {
        assert!(t0.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn frame_at_follows_the_position() {
    let mut s = FakeSource::new(320, 180, 24.0, 480);
    for t in [0.0, 0.0416, 0.0417, 1.0, 10.5, 19.99, 25.0] {
        let f = s.frame_at(t).unwrap();
        assert_eq!(f.index, s.info().index_at(t));
        assert_eq!(fake::read_number(&f), Some(f.index), "pixels show their own number at t={t}");
    }
    assert_eq!(s.info().index_at(25.0), 479, "past the end shows the last frame");
    assert_eq!(s.info().index_at(-1.0), 0);
}

#[test]
fn cache_decodes_the_wanted_frame_then_ahead_off_this_thread() {
    let src = FakeSource::new(320, 180, 24.0, 480).with_delay(Duration::from_millis(20));
    let probe = src.probe();
    let cache = FrameCache::new(Box::new(src), 16, 5);

    // Nothing decoded yet: want() answers at once with nothing, it does not wait for the 20 ms decoder.
    let t0 = Instant::now();
    assert!(cache.want(2.0, true).is_none());
    assert!(t0.elapsed() < Duration::from_millis(10), "want() blocked for {:?}", t0.elapsed());

    let idx = cache.info().index_at(2.0);
    wait_for("the wanted frame and 5 ahead", || (idx..=idx + 5).all(|i| cache.cached().contains(&i)));
    let shown = cache.want(2.0, true).unwrap();
    assert!(shown.exact);
    assert_eq!(shown.index, idx);
    assert_eq!(fake::read_number(&shown.value), Some(idx));

    // Playing on: the next frames are already there, so each want() is exact without waiting.
    for i in 1..=5 {
        let s = cache.want(2.0 + i as f64 / 24.0, true).unwrap();
        assert!(s.exact && s.index == idx + i, "frame {} not ready", idx + i);
    }

    let p = probe.lock().unwrap();
    assert!(!p.threads.is_empty() && p.threads.iter().all(|t| *t != std::thread::current().id()), "decoded on the caller's thread");
    assert_eq!(p.decoded[0], idx, "the wanted frame comes before the ones ahead");
}

#[test]
fn a_jump_shows_the_nearest_frame_then_sharpens() {
    let cache = FrameCache::new(Box::new(FakeSource::new(160, 90, 24.0, 2400).with_delay(Duration::from_millis(10))), 16, 4);
    cache.want(1.0, false);
    wait_for("first frames", || cache.cached().len() >= 5);
    // Far away: the old frames stand in (not exact) until the new one lands.
    let s = cache.want(60.0, false).unwrap();
    assert!(!s.exact);
    let want = cache.info().index_at(60.0);
    wait_for("the jump target", || cache.want(60.0, false).is_some_and(|s| s.exact));
    assert_eq!(cache.want(60.0, false).unwrap().index, want);
}

#[test]
fn the_ring_stays_small_and_leans_ahead() {
    let cache = FrameCache::new(Box::new(FakeSource::new(160, 90, 24.0, 2400)), 12, 4);
    for i in 0..200 {
        cache.want(i as f64 / 24.0, true);
        if i % 10 == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cache.cached().len() <= 12);
    }
    // The frames ahead are decoded after the wanted one: wait for them too (the test raced the decoder thread).
    wait_for("ring to settle", || cache.want(199.0 / 24.0, true).is_some_and(|s| s.exact) && cache.cached().contains(&203));
    let c = cache.cached();
    assert!(c.contains(&199) && c.contains(&203), "{c:?}");
}

#[test]
fn backwards_decodes_backwards() {
    let cache = FrameCache::new(Box::new(FakeSource::new(160, 90, 24.0, 2400)), 16, 4);
    cache.want(10.0, false);
    wait_for("start", || cache.want(10.0, false).is_some_and(|s| s.exact));
    cache.want(9.5, false); // a step back
    let idx = cache.info().index_at(9.5);
    wait_for("frames before", || (idx - 4..=idx).all(|i| cache.cached().contains(&i)));
}

#[test]
fn start_timecode_and_drop_frame_label_the_frames() {
    // 01:00:00;00 at 29.97 drop frame is frame 107892.
    let s = FakeSource::new(64, 36, 30000.0 / 1001.0, 5000).with_start(107892, true);
    let info = s.info().clone();
    assert_eq!(info.timecode(0), "01:00:00;00");
    assert_eq!(info.timecode(1800), "01:01:00;02", "minute 1 skips labels 00 and 01 after 01:00:59;29");
    assert_eq!(info.timecode(1799), "01:00:59;29");
}

#[test]
fn a_decoder_behind_while_playing_decodes_on_instead_of_starting_over() {
    // A 60 fps picture whose decoder is slower than the clock (a busy Mac): the wanted frame moves several frames
    // between decodes. Each hop forward must decode on from where the source is; a seek there makes a real decoder
    // start over from the keyframe, which made it slower still until the picture was 71 frames behind.
    let src = FakeSource::new(160, 90, 60.0, 2400).with_delay(Duration::from_millis(5));
    let probe = src.probe();
    let cache = FrameCache::new(Box::new(src), 24, 6);
    let info = cache.info().clone();
    for step in 0..20 {
        let idx = 600 + step * 9; // nine frames of the clock between two looks
        let t = info.time_of(idx) + 0.25 / info.fps;
        cache.want(t, true);
        wait_for("the wanted frame", || cache.want(t, true).is_some_and(|s| s.exact));
    }
    assert_eq!(probe.lock().unwrap().seeks.len(), 1, "only the first frame starts the source; the hops decode on");

    // Going back and a long jump forward still start the source over at the wanted frame.
    for idx in [500, 1200] {
        let t = info.time_of(idx) + 0.25 / info.fps;
        cache.want(t, false);
        wait_for("the frame after a jump", || cache.want(t, false).is_some_and(|s| s.exact));
        assert!(probe.lock().unwrap().seeks.iter().any(|s| info.index_at(*s) == idx), "no seek to frame {idx}");
    }
}
