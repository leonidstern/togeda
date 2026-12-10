//! A small ring of decoded frames with a decoder thread behind it. The render thread calls `want(t)` every paint: it
//! takes one short lock, notes where the picture should be, and returns the best frame already decoded (the exact one,
//! else the nearest, so a scrub shows something and sharpens when the decoder catches up). It never decodes and never
//! waits. The thread decodes the wanted frame first, then ahead in the direction of travel.
use crate::{Frame, FrameSource, Info};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
};

/// A frame to draw and whether it is the frame that was asked for. `value` is what the cache's map made of the decoded
/// frame (the `Frame` itself for `FrameCache::new`).
#[derive(Debug)]
pub struct Shown<T = Frame> {
    pub index: i64,
    pub value: Arc<T>,
    pub exact: bool,
}

type Ring<T> = VecDeque<(i64, Arc<T>)>;

struct State<T> {
    ring: Ring<T>,
    /// The frame `want` last asked for; None until it first asks, so nothing is decoded before anyone wants a frame.
    target: Option<i64>,
    /// +1 while playing or stepping forward, -1 when the position moves back.
    dir: i64,
    /// The index the decoder failed on (not retried until the target moves).
    bad: Option<i64>,
    error: Option<String>,
    quit: bool,
}

struct Shared<T> {
    st: Mutex<State<T>>,
    cv: Condvar,
}

pub struct FrameCache<T = Frame> {
    info: Info,
    ahead: i64,
    shared: Arc<Shared<T>>,
    worker: Option<JoinHandle<()>>,
}

impl FrameCache<Frame> {
    /// `cap` frames kept (a second at 24 fps is a good start), `ahead` decoded past the wanted one.
    pub fn new(source: Box<dyn FrameSource>, cap: usize, ahead: usize) -> Self {
        Self::with_map(source, cap, ahead, |f| f)
    }
}

impl<T: Send + Sync + 'static> FrameCache<T> {
    /// Like `new`, and `map` runs on the decoder thread on each decoded frame: the place to turn pixels into what the
    /// screen takes (the editor makes its GPU-ready image there), so the render thread only picks.
    pub fn with_map(mut source: Box<dyn FrameSource>, cap: usize, ahead: usize, map: impl Fn(Frame) -> T + Send + 'static) -> Self {
        let info = source.info().clone();
        let cap = cap.max(ahead + 2);
        let shared = Arc::new(Shared {
            st: Mutex::new(State { ring: VecDeque::new(), target: None, dir: 1, bad: None, error: None, quit: false }),
            cv: Condvar::new(),
        });
        let (sh, inf, ahead_n) = (shared.clone(), info.clone(), ahead as i64);
        // How far forward the source just decodes on (2 s, as AVFoundation's reader in the shim does).
        let hop = (info.fps * 2.0).round().max(1.0) as i64;
        let worker = std::thread::Builder::new()
            .name("picture-decode".into())
            .spawn(move || {
                // Decoding is background work: a frame late by a few ms is fine, an audio dropout is not.
                lower_priority();
                let mut last: Option<i64> = None;
                loop {
                    let idx = {
                        let mut st = sh.st.lock().unwrap();
                        loop {
                            if st.quit {
                                return;
                            }
                            if let Some(i) = next_missing(&st, &inf, ahead_n) {
                                break i;
                            }
                            st = sh.cv.wait(st).unwrap();
                        }
                    };
                    // A hop forward decodes on from where the source is: while playing, a decoder a frame or two
                    // behind skips ahead this way. Only going back or a long jump starts the source over, since a
                    // start-over decodes again from the keyframe: done on every hop it kept a 60 fps picture
                    // falling further behind once the Mac got busy (71 frames late after a heavy track was added).
                    if !last.is_some_and(|l| idx > l && idx - l <= hop) {
                        let _ = source.seek(inf.time_of(idx));
                    }
                    let res = source.frame_at((idx as f64 + 0.5) / inf.fps);
                    last = Some(idx);
                    let mut st = sh.st.lock().unwrap();
                    match res {
                        Ok(f) => {
                            st.error = None;
                            st.ring.push_back((idx, Arc::new(map(Frame { index: idx, ..f }))));
                            evict(&mut st, cap);
                        }
                        Err(e) => {
                            st.bad = Some(idx);
                            st.error = Some(e.to_string());
                        }
                    }
                }
            })
            .expect("starts the picture decoder thread");
        FrameCache { info, ahead: ahead as i64, shared, worker: Some(worker) }
    }

    pub fn info(&self) -> &Info {
        &self.info
    }
    pub fn ahead(&self) -> i64 {
        self.ahead
    }

    /// Says the picture should show the frame at `t` seconds (`playing` makes the decoder run forward) and returns the
    /// best decoded frame so far, None only before anything was decoded.
    pub fn want(&self, t: f64, playing: bool) -> Option<Shown<T>> {
        let idx = self.info.index_at(t);
        let mut st = self.shared.st.lock().unwrap();
        if st.target != Some(idx) {
            st.dir = if playing || st.target.is_none_or(|t| idx > t) { 1 } else { -1 };
            st.target = Some(idx);
            st.bad = None;
            self.shared.cv.notify_one();
        }
        best(&st.ring, idx)
    }

    /// What the decoder last failed with, if its newest try failed.
    pub fn error(&self) -> Option<String> {
        self.shared.st.lock().unwrap().error.clone()
    }

    /// Indexes in the ring, oldest first (for tests and the debug line).
    pub fn cached(&self) -> Vec<i64> {
        self.shared.st.lock().unwrap().ring.iter().map(|f| f.0).collect()
    }
}

impl<T> Drop for FrameCache<T> {
    fn drop(&mut self) {
        self.shared.st.lock().unwrap().quit = true;
        self.shared.cv.notify_all();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn next_missing<T>(st: &State<T>, info: &Info, ahead: i64) -> Option<i64> {
    let last = (info.frames() - 1).max(0);
    let target = st.target?;
    (0..=ahead)
        .map(|k| target + st.dir * k)
        .filter(|i| (0..=last).contains(i))
        .find(|i| Some(*i) != st.bad && !st.ring.iter().any(|f| f.0 == *i))
}

fn best<T>(ring: &Ring<T>, idx: i64) -> Option<Shown<T>> {
    // Nearest wins; on a tie the earlier frame (what was on screen a moment ago).
    ring.iter().min_by_key(|f| ((f.0 - idx).abs(), f.0 > idx)).map(|f| Shown { index: f.0, exact: f.0 == idx, value: f.1.clone() })
}

fn evict<T>(st: &mut State<T>, cap: usize) {
    while st.ring.len() > cap {
        // Drop the frame farthest from the target; behind it counts double so the ring leans ahead.
        let t = st.target.unwrap_or(0);
        let (pos, _) = st.ring.iter().enumerate().max_by_key(|(_, f)| if (f.0 - t) * st.dir < 0 { (t - f.0).abs() * 2 } else { (f.0 - t).abs() }).unwrap();
        st.ring.remove(pos);
    }
}

#[cfg(target_os = "macos")]
fn lower_priority() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, rel: i32) -> i32;
    }
    // QOS_CLASS_UTILITY: the app keeps the real-time threads for sound (bridge `rt/AudioPriority.h`).
    unsafe {
        pthread_set_qos_class_self_np(0x11, 0);
    }
}
#[cfg(not(target_os = "macos"))]
fn lower_priority() {}
