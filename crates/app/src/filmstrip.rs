//! The picture track's filmstrip (web video.ts thumb, canvas.ts drawPicture; Pro Tools' Frames View): small pictures
//! of the video along the timeline. A reader of its own on its own thread (never the picture window's, so a scroll
//! never holds up the frame under the playhead): the timeline asks for a frame at a tile's size in device pixels, gets
//! it if it was made, else None and the request goes in the queue. Made pictures are kept by pixels (16 M), the least
//! recently drawn go first. Requests are read in frame order, so a strip reads forward through the file.
use gpui::RenderImage;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex};
use togeda_video::FrameSource;

type Key = (i64, u32, u32);

#[derive(Default)]
struct State {
    made: HashMap<Key, (Arc<RenderImage>, u64)>,
    pixels: u64,
    wanted: BTreeSet<Key>,
    tick: u64,
    stop: bool,
    /// The picture being made now (taken from `wanted`, not yet in `made`): not asked for again meanwhile.
    making: Option<Key>,
    /// How many pictures have been made: a reader that saw fewer draws again.
    count: u64,
    /// A frame the reader can't make (past the end, a decode error): asked again only after a while.
    failed: HashMap<Key, u64>,
    /// Pictures let go: the window drops them from the GPU's atlas (`take_gone`).
    gone: Vec<Arc<RenderImage>>,
}

pub struct Filmstrip {
    state: Arc<(Mutex<State>, Condvar)>,
    fps: f64,
    frames: i64,
}

const KEEP_PIXELS: u64 = 16_000_000;
/// At most this many requests wait; older ones (scrolled past) go.
const QUEUE: usize = 96;

impl Filmstrip {
    pub fn new(mut source: Box<dyn FrameSource>) -> Self {
        let info = source.info().clone();
        let state: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let st = state.clone();
        let fps = info.fps.max(1.0);
        let _ = std::thread::Builder::new().name("filmstrip".into()).spawn(move || loop {
            let key = {
                let (m, cv) = &*st;
                let mut s = m.lock().unwrap();
                while s.wanted.is_empty() && !s.stop { s = cv.wait(s).unwrap(); }
                if s.stop { return; }
                let key = s.wanted.pop_first().unwrap();
                s.making = Some(key);
                key
            };
            let (frame, w, h) = key;
            let made = source.frame_at((frame as f64 + 0.5) / fps).ok().map(|f| scaled(f, w, h));
            let (m, _) = &*st;
            let mut s = m.lock().unwrap();
            s.tick += 1;
            s.making = None;
            let tick = s.tick;
            match made {
                Some(img) => {
                    s.count += 1;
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

    /// The picture of `frame` at `w` x `h` device pixels, or None while it is made (then it is asked for).
    pub fn thumb(&self, frame: i64, w: u32, h: u32) -> Option<Arc<RenderImage>> {
        let key = (frame.clamp(0, (self.frames - 1).max(0)), w.max(1), h.max(1));
        let (m, cv) = &*self.state;
        let mut s = m.lock().unwrap();
        s.tick += 1;
        let tick = s.tick;
        if let Some(v) = s.made.get_mut(&key) { v.1 = tick; return Some(v.0.clone()); }
        if s.failed.get(&key).is_some_and(|t| tick - t < 2000) { return None; }
        if s.making == Some(key) { return None; }
        s.wanted.insert(key);
        while s.wanted.len() > QUEUE { let k = *s.wanted.iter().next_back().unwrap(); s.wanted.remove(&k); }
        cv.notify_one();
        None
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
    /// Pictures still being made: the timeline draws again until there are none.
    /// How many pictures have been made so far.
    pub fn made_count(&self) -> u64 { self.state.0.lock().unwrap().count }
    pub fn busy(&self) -> bool { let s = self.state.0.lock().unwrap(); !s.wanted.is_empty() || s.making.is_some() }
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

    #[test]
    fn frames_come_later_and_stay() {
        let s = Filmstrip::new(Box::new(togeda_video::FakeSource::new(64, 36, 24.0, 48)));
        assert!(s.thumb(10, 32, 18).is_none());
        let t0 = std::time::Instant::now();
        while s.busy() && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(5)); }
        let img = s.thumb(10, 32, 18).expect("made");
        assert_eq!((img.size(0).width.0, img.size(0).height.0), (32, 18));
        // Past the end: the last frame.
        let _ = s.thumb(500, 32, 18);
        while s.busy() && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(5)); }
        assert!(s.thumb(47, 32, 18).is_some());
    }
}
