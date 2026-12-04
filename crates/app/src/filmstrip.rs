//! The picture track's filmstrip (web video.ts thumb, canvas.ts drawPicture; Pro Tools' Frames View): small pictures
//! of the video along the timeline. A reader of its own on its own thread (never the picture window's, so a scroll
//! never holds up the frame under the playhead). Each time the strip's tiles change, the timeline says which pictures
//! it shows (`ask`, middle first) and which it may want next (a screen to each side, one zoom step in and out); the
//! reader makes what is shown first, then the rest while idle, and forgets what neither list holds any more, so after
//! a zoom it never works on the zoom before's tiles (Leo 2026-12-04, recs 1-5 on the filmstrip zoom page). A tile
//! with no picture yet borrows the nearest one already made at its place (`nearby`). Pictures come at the tile's size
//! straight from the platform when it can (`FrameSource::thumb_at`: Apple's thumbnail maker, the keyframe nearest
//! within half a tile), else a full frame is decoded and shrunk. Made pictures are kept by pixels (16 M), the least
//! recently drawn go first.
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use togeda_video::FrameSource;

/// A picture: the frame and its size in device pixels.
pub type Key = (i64, u32, u32);
/// A picture asked for, and how far (seconds) the frame shown may be from it: half a tile's span.
pub type Ask = (Key, f64);

#[derive(Default)]
struct State {
    made: HashMap<Key, (Arc<RenderImage>, u64)>,
    pixels: u64,
    /// What the strip shows, middle first, then what it may show next: the reader takes the first not made.
    shown: Vec<Ask>,
    ahead: Vec<Ask>,
    tick: u64,
    stop: bool,
    /// The picture being made now: not asked for again meanwhile.
    making: Option<Key>,
    /// How many shown pictures have been made: a reader that saw fewer draws again.
    count: u64,
    /// How many pictures were made in all (tests).
    made_all: u64,
    /// A frame the reader can't make (past the end, a decode error): asked again only after a while.
    failed: HashMap<Key, u64>,
    /// Pictures let go: the window drops them from the GPU's atlas (`take_gone`).
    gone: Vec<Arc<RenderImage>>,
}

impl State {
    fn wants(&self, k: &Key) -> bool {
        !self.made.contains_key(k) && self.making != Some(*k) && !self.failed.get(k).is_some_and(|t| self.tick - t < 2000)
    }
    /// The next picture to make: the first shown one not made, else the first of the rest.
    fn next(&self) -> Option<Ask> {
        self.shown.iter().chain(self.ahead.iter()).find(|(k, _)| self.wants(k)).copied()
    }
}

pub struct Filmstrip {
    state: Arc<(Mutex<State>, Condvar)>,
    fps: f64,
    frames: i64,
}

const KEEP_PIXELS: u64 = 16_000_000;

impl Filmstrip {
    pub fn new(mut source: Box<dyn FrameSource>) -> Self {
        let info = source.info().clone();
        let state: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let st = state.clone();
        let fps = info.fps.max(1.0);
        let last = (info.frames() - 1).max(0);
        let _ = std::thread::Builder::new().name("filmstrip".into()).spawn(move || loop {
            let (key, tol) = {
                let (m, cv) = &*st;
                let mut s = m.lock().unwrap();
                let next = loop {
                    if s.stop { return; }
                    if let Some(n) = s.next() { break n; }
                    s = cv.wait(s).unwrap();
                };
                s.making = Some(next.0);
                next
            };
            let (frame, w, h) = key;
            let t = (frame.clamp(0, last) as f64 + 0.5) / fps;
            let made = match source.thumb_at(t, tol, w, h) {
                Some(bgra) => image::RgbaImage::from_raw(w, h, bgra).map(|img| Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(img)]))),
                None => source.frame_at(t).ok().map(|f| scaled(f, w, h)),
            };
            let (m, _) = &*st;
            let mut s = m.lock().unwrap();
            s.tick += 1;
            s.making = None;
            let tick = s.tick;
            match made {
                Some(img) => {
                    if s.shown.iter().any(|(k, _)| *k == key) { s.count += 1; }
                    s.made_all += 1;
                    s.pixels += w as u64 * h as u64;
                    s.made.insert(key, (img, tick));
                    while s.pixels > KEEP_PIXELS && s.made.len() > 1 {
                        let Some(old) = s.made.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k) else { break };
                        if let Some((img, _)) = s.made.remove(&old) { s.gone.push(img); }
                        s.pixels = s.pixels.saturating_sub(old.1 as u64 * old.2 as u64);
                    }
                }
                None => { s.failed.insert(key, tick); }
            }
        });
        Filmstrip { state, fps, frames: info.frames() }
    }

    pub fn fps(&self) -> f64 { self.fps }
    pub fn frames(&self) -> i64 { self.frames }
    /// A frame as the strip keys it (inside the video).
    pub fn key(&self, frame: i64, w: u32, h: u32) -> Key { (frame.clamp(0, (self.frames - 1).max(0)), w.max(1), h.max(1)) }

    /// What the strip shows now (middle first) and what it may show next: everything else waiting is dropped.
    pub fn ask(&self, shown: Vec<Ask>, ahead: Vec<Ask>) {
        let (m, cv) = &*self.state;
        let mut s = m.lock().unwrap();
        s.shown = shown;
        s.ahead = ahead;
        cv.notify_one();
    }
    /// The picture of a key, if made (and it counts as just drawn).
    pub fn thumb(&self, key: Key) -> Option<Arc<RenderImage>> {
        let mut s = self.state.0.lock().unwrap();
        s.tick += 1;
        let tick = s.tick;
        s.made.get_mut(&key).map(|v| { v.1 = tick; v.0.clone() })
    }
    /// The made picture of the same size nearest to `key`'s frame, at most `within` frames away: what a tile shows
    /// until its own is made (the zoom before's picture at that place).
    pub fn nearby(&self, key: Key, within: i64) -> Option<Arc<RenderImage>> {
        let s = self.state.0.lock().unwrap();
        s.made.iter().filter(|(k, _)| k.1 == key.1 && k.2 == key.2 && (k.0 - key.0).abs() <= within)
            .min_by_key(|(k, _)| ((k.0 - key.0).abs(), k.0)).map(|(_, v)| v.0.clone())
    }
    /// Pictures let go since the last call, for `Window::drop_image`; all of them once the strip is closed.
    pub fn take_gone(&self) -> Vec<Arc<RenderImage>> { std::mem::take(&mut self.state.0.lock().unwrap().gone) }
    pub fn take_all(&self) -> Vec<Arc<RenderImage>> {
        let mut s = self.state.0.lock().unwrap();
        let mut all = std::mem::take(&mut s.gone);
        all.extend(s.made.drain().map(|(_, v)| v.0));
        s.pixels = 0;
        all
    }
    /// How many shown pictures have been made so far.
    pub fn made_count(&self) -> u64 { self.state.0.lock().unwrap().count }
    /// How many pictures were made in all, shown or read ahead.
    pub fn made_all(&self) -> u64 { self.state.0.lock().unwrap().made_all }
    /// Shown pictures still being made: the timeline draws again until there are none (reading ahead doesn't count).
    pub fn busy(&self) -> bool {
        let s = self.state.0.lock().unwrap();
        s.shown.iter().any(|(k, _)| !s.made.contains_key(k) && !s.failed.contains_key(k))
    }
    /// Shown tiles with no picture of their own yet.
    pub fn missing(&self) -> usize {
        let s = self.state.0.lock().unwrap();
        s.shown.iter().filter(|(k, _)| !s.made.contains_key(k)).count()
    }
}

impl Drop for Filmstrip {
    fn drop(&mut self) {
        let (m, cv) = &*self.state;
        m.lock().unwrap().stop = true;
        cv.notify_all();
    }
}

/// A frame scaled to `w` x `h` (the picture's shape is the tile's) as the GPU takes it (BGRA).
fn scaled(f: togeda_video::Frame, w: u32, h: u32) -> Arc<RenderImage> {
    let src = image::RgbaImage::from_raw(f.width, f.height, f.rgba).unwrap_or_else(|| image::RgbaImage::new(1, 1));
    let mut out = image::imageops::resize(&src, w, h, image::imageops::FilterType::Triangle);
    for p in out.pixels_mut() { p.0.swap(0, 2); }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(out)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decoder that takes 5 ms a frame, as a real one takes tens: asks made a moment apart land before it's done.
    struct Slow(togeda_video::FakeSource);
    impl FrameSource for Slow {
        fn open(_: &std::path::Path) -> togeda_video::Result<Self> { unreachable!() }
        fn info(&self) -> &togeda_video::Info { self.0.info() }
        fn seek(&mut self, t: f64) -> togeda_video::Result<()> { self.0.seek(t) }
        fn frame_at(&mut self, t: f64) -> togeda_video::Result<togeda_video::Frame> {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.0.frame_at(t)
        }
    }

    fn settle(s: &Filmstrip) {
        let t0 = std::time::Instant::now();
        while s.busy() && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(5)); }
    }

    #[test]
    fn frames_come_later_and_stay() {
        let s = Filmstrip::new(Box::new(togeda_video::FakeSource::new(64, 36, 24.0, 48)));
        let k = s.key(10, 32, 18);
        assert!(s.thumb(k).is_none());
        s.ask(vec![(k, 0.0)], vec![]);
        settle(&s);
        let img = s.thumb(k).expect("made");
        assert_eq!((img.size(0).width.0, img.size(0).height.0), (32, 18));
        // Past the end: the last frame.
        assert_eq!(s.key(500, 32, 18), (47, 32, 18));
    }

    #[test]
    fn a_new_ask_drops_the_tiles_no_longer_shown() {
        let s = Filmstrip::new(Box::new(Slow(togeda_video::FakeSource::new(64, 36, 24.0, 2000))));
        // A zoom asks for 40 tiles, the next one for 4 others at once: the 40 are forgotten, not made first.
        s.ask((0..40).map(|i| (s.key(i * 40, 32, 18), 0.0)).collect(), vec![]);
        let now: Vec<Ask> = (0..4).map(|i| (s.key(1001 + i, 32, 18), 0.0)).collect();
        s.ask(now.clone(), vec![]);
        settle(&s);
        assert!(now.iter().all(|(k, _)| s.thumb(*k).is_some()));
        assert!(s.made_all() <= 6, "at most the picture being made when the zoom came, and the 4 shown: {}", s.made_all());
    }

    #[test]
    fn shown_tiles_come_before_reading_ahead_and_ahead_follows_when_idle() {
        let s = Filmstrip::new(Box::new(Slow(togeda_video::FakeSource::new(64, 36, 24.0, 2000))));
        let ahead: Vec<Ask> = (0..8).map(|i| (s.key(i, 32, 18), 0.0)).collect();
        s.ask(vec![(s.key(900, 32, 18), 0.0)], ahead.clone());
        settle(&s);
        assert!(s.thumb(s.key(900, 32, 18)).is_some());
        assert!(s.made_all() <= 2, "the shown tile came first: {} made", s.made_all());
        let t0 = std::time::Instant::now();
        while s.made_all() < 9 && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(5)); }
        assert!(ahead.iter().all(|(k, _)| s.thumb(*k).is_some()), "read ahead once the shown ones are made");
    }

    #[test]
    fn a_tile_borrows_the_nearest_made_picture_of_its_size() {
        let s = Filmstrip::new(Box::new(togeda_video::FakeSource::new(64, 36, 24.0, 200)));
        s.ask(vec![(s.key(100, 32, 18), 0.0), (s.key(40, 16, 9), 0.0)], vec![]);
        settle(&s);
        assert!(s.nearby(s.key(110, 32, 18), 12).is_some(), "the picture 10 frames away stands in");
        assert!(s.nearby(s.key(130, 32, 18), 12).is_none(), "too far: grey");
        assert!(s.nearby(s.key(42, 32, 18), 12).is_none(), "another size isn't borrowed");
    }
}
