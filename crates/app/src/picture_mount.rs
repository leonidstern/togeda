//! M7: finding the project's picture on this computer and turning picture pins (comments with a `spot`) into the
//! view's pins. The picture file is the one in the project folder's `Picture/` (an agent's `togeda picture --attach`
//! or the app's Make Playable Copy put it there); its offset is the project's `videoAt`. Also the picture's cut marks
//! (Option+Shift+. and ,), the 2-pop check against the leader's flash, and the anchors of new and moved pins.
use crate::picture::{Pin, Spot};
use project::types::{Song, Thread};
use project::PPQ;
use std::path::{Path, PathBuf};
use togeda_video::{Frame, FrameSource, Info};

const VIDEO_EXT: &[&str] = &["mov", "mp4", "m4v", "mxf"];

/// Opens a picture file for the window: AVFoundation on a Mac, the person's ffmpeg on Linux. On Linux (screenshots and tests) the env
/// `TOGEDA_FAKE_PICTURE=<w>x<h>@<fps>x<frames>` stands in with generated frames, whatever the file is.
pub fn open_source(path: &Path) -> togeda_video::Result<Box<dyn FrameSource>> {
    // `shots` (the monkey's hostile project, guide pictures) draws them on a Mac too.
    #[cfg(any(not(target_os = "macos"), feature = "shots"))]
    if let Ok(spec) = std::env::var("TOGEDA_FAKE_PICTURE") {
        let n: Vec<f64> = spec.split(['x', '@']).filter_map(|p| p.parse().ok()).collect();
        if let [w, h, fps, frames] = n[..] { return Ok(Box::new(togeda_video::FakeSource::new(w as u32, h as u32, fps, frames as i64))); }
    }
    togeda_video::open_native(path)
}

/// A cut list played natively (CLAUDE.md "Played natively"): the engine's CutLive draws each frame from the list's text
/// and the project's Picture folder, at most 1920 wide. Mac app only; elsewhere the reason.
pub fn open_cut(c: &editor_core::to_share::CutPic, folder: &Path) -> togeda_video::Result<Box<dyn FrameSource>> {
    let info = Info { width: c.w.max(16), height: c.h.max(16), duration: c.dur.max(1.0 / c.fps), fps: c.fps, drop_frame: false, start_frame: 0 };
    #[cfg(all(feature = "native", target_os = "macos"))]
    {
        let pic = folder.join("Picture");
        let p = togeda_engine::cut::CutPlayer::list(&c.list, &pic.to_string_lossy(), &fonts().to_string_lossy()).map_err(togeda_video::Error::Open)?;
        Ok(Box::new(CutSource { player: p, info }))
    }
    #[cfg(not(all(feature = "native", target_os = "macos")))]
    {
        let _ = folder;
        #[cfg(not(target_os = "macos"))]
        if std::env::var("TOGEDA_FAKE_PICTURE").is_ok() {
            return Ok(Box::new(togeda_video::FakeSource::new(info.width, info.height, info.fps, info.frames())));
        }
        Err(togeda_video::Error::Unsupported("a cut list plays in the Togeda app for Mac"))
    }
}

/// An animated .svg or .html picture (Leo 2026-12-02, "Draw them in a hidden web view"): its text from the project,
/// played in a web view off screen that Togeda sets to each frame's time. `video` is the project's video key (its
/// kind, size, length, rate). Opened on the main thread. Mac app only.
pub fn open_code(video: &serde_json::Value, text: &str, fps: f64) -> togeda_video::Result<Box<dyn FrameSource>> {
    let kind = video["code"].as_str().unwrap_or("html");
    let (w, h) = (video["w"].as_u64().unwrap_or(1920).clamp(2, 4096) as u32 & !1, video["h"].as_u64().unwrap_or(1080).clamp(2, 4096) as u32 & !1);
    let info = Info { width: w, height: h, duration: video["dur"].as_f64().unwrap_or(30.0).max(0.1), fps: fps.max(1.0), drop_frame: false, start_frame: 0 };
    #[cfg(feature = "native")]
    {
        let page = macshell::mac::CodePage::open(include_str!("picture-frame.js"), kind, text, w, h)
            .ok_or(togeda_video::Error::Unsupported("an .svg or .html picture plays in the Togeda app for Mac"))?;
        Ok(Box::new(CodeSource { page, info }))
    }
    #[cfg(not(feature = "native"))]
    {
        let _ = (kind, text);
        #[cfg(not(target_os = "macos"))]
        if std::env::var("TOGEDA_FAKE_PICTURE").is_ok() {
            return Ok(Box::new(togeda_video::FakeSource::new(info.width, info.height, info.fps, info.frames())));
        }
        Err(togeda_video::Error::Unsupported("an .svg or .html picture plays in the Togeda app for Mac"))
    }
}

#[cfg(feature = "native")]
struct CodeSource { page: macshell::mac::CodePage, info: Info }

#[cfg(feature = "native")]
impl FrameSource for CodeSource {
    fn open(_: &Path) -> togeda_video::Result<Self> { Err(togeda_video::Error::Unsupported("open a code picture with open_code")) }
    fn info(&self) -> &Info { &self.info }
    fn seek(&mut self, _: f64) -> togeda_video::Result<()> { Ok(()) }
    fn frame_at(&mut self, t: f64) -> togeda_video::Result<Frame> {
        let t = t.clamp(0.0, self.info.duration);
        // At most 1920 wide: the window shows it smaller, and every frame is a snapshot of the page.
        let (w, h) = if self.info.width > 1920 { (1920, ((self.info.height as u64 * 1920 / self.info.width as u64) as u32 & !1).max(2)) } else { (self.info.width, self.info.height) };
        // The page loads and runs its scripts first: wait for it a little.
        for _ in 0..50 {
            if let Some(rgba) = self.page.frame(t, w, h) { return Ok(Frame { index: self.info.index_at(t), width: w, height: h, rgba }); }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err(togeda_video::Error::Decode("the page didn't draw".into()))
    }
}

/// Inter for a cut list's titles: the app bundle's Resources/fonts, else the repository's (a development run).
#[cfg(all(feature = "native", target_os = "macos"))]
fn fonts() -> PathBuf {
    if let Ok(f) = std::env::var("TOGEDA_FONTS") { return f.into(); }
    let bundled = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.join("Resources/fonts")));
    bundled.filter(|p| p.is_dir()).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts"))
}

#[cfg(all(feature = "native", target_os = "macos"))]
struct CutSource { player: togeda_engine::cut::CutPlayer, info: Info }

#[cfg(all(feature = "native", target_os = "macos"))]
impl FrameSource for CutSource {
    fn open(_: &Path) -> togeda_video::Result<Self> { Err(togeda_video::Error::Unsupported("open a cut list with open_cut")) }
    fn info(&self) -> &Info { &self.info }
    fn seek(&mut self, _: f64) -> togeda_video::Result<()> { Ok(()) }
    fn frame_at(&mut self, t: f64) -> togeda_video::Result<Frame> {
        let t = t.clamp(0.0, self.info.duration);
        let (w, h) = if self.info.width > 1920 { (1920, ((self.info.height as u64 * 1920 / self.info.width as u64) as u32 & !1).max(2)) } else { (self.info.width, self.info.height) };
        // The shots' frames come from their decoders a moment later the first time: wait for them a little.
        for _ in 0..100 {
            if let Some((width, height, rgba)) = self.player.frame(t, false, w, h) {
                return Ok(Frame { index: self.info.index_at(t), width, height, rgba });
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err(togeda_video::Error::Decode("the cut list's frame wasn't ready".into()))
    }
}

/// The picture file in `<folder>/Picture/`: the one named like the project's video, else the newest video there.
pub fn find_picture(folder: &Path, video_name: Option<&str>) -> Option<PathBuf> {
    let dir = folder.join("Picture");
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()).is_some_and(|x| VIDEO_EXT.contains(&x.to_lowercase().as_str())))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    if let Some(n) = video_name {
        if let Some((_, p)) = files.iter().find(|(_, p)| p.file_name().and_then(|f| f.to_str()) == Some(n)) { return Some(p.clone()); }
    }
    files.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    files.into_iter().next().map(|(_, p)| p)
}

/// Seconds of the project at a beat (the tempo map when there is one, else the first tempo), and back.
pub fn secs_of_beat(song: &Song, beat: f64) -> f64 {
    match &song.tempo {
        Some(m) => m.frame_at(beat * PPQ) / song.rate.max(1.0),
        None => beat * 60.0 / song.bpm.max(1.0),
    }
}
pub fn beat_of_secs(song: &Song, secs: f64) -> f64 {
    match &song.tempo {
        Some(m) => m.tick_at(secs * song.rate.max(1.0)) / PPQ,
        None => secs * song.bpm.max(1.0) / 60.0,
    }
}

/// A comment pinned to a box or point of a frame. `n` is its number as in the Chat (every thread counted).
pub fn pins_of(song: &Song, threads: &[Thread], info: &Info, offset: f64, me: &str) -> Vec<Pin> {
    threads
        .iter()
        .enumerate()
        .filter(|(_, t)| t.resolved.is_none())
        .filter_map(|(i, t)| {
            let a = &t.anchor;
            let s = spot_of(a.get("piece")?)?;
            let tick = a.get("s")?.as_f64()?;
            let secs = secs_of_beat(song, tick / PPQ) - offset;
            let agent = t.author.starts_with("agent:");
            Some(Pin { id: t.id.clone(), n: i + 1, frame: info.index_at(secs.max(0.0)), spot: s, mine: !agent && project::comments::is_me(&t.author, me) })
        })
        .collect()
}

fn spot_of(piece: &serde_json::Value) -> Option<Spot> {
    if piece.get("k")?.as_str()? != "spot" { return None; }
    let f = |k: &str| piece.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    Some(Spot { x: f("x"), y: f("y"), w: f("w"), h: f("h") })
}

/// The anchor piece the web writes (collab.ts Piece "spot"): parts of the frame, rounded to 1/10000.
pub fn spot_json(s: Spot) -> serde_json::Value {
    let r = |v: f32| ((v.clamp(0.0, 1.0) as f64) * 1e4).round() / 1e4;
    serde_json::json!({ "k": "spot", "x": r(s.x), "y": r(s.y), "w": r(s.w), "h": r(s.h) })
}

/// A new pin's anchor (collab.ts commentOnPicture): a time comment at the playhead's tick on the frame's spot.
pub fn pin_anchor(tick: f64, s: Spot) -> serde_json::Value {
    serde_json::json!({ "k": "time", "s": tick.max(0.0).round(), "e": null, "track": null, "piece": spot_json(s) })
}

/// Where the picture's cuts play, in seconds of the project (meta `videoCuts` are seconds of the video).
pub fn cut_secs(song: &Song) -> Vec<f64> {
    song.picture.cuts.iter().map(|c| song.picture.at + c).collect()
}

/// The places Option+Shift+. and , go to, in seconds of the project: the picture's first frame, every cut and its last
/// frame (Pro Tools' Tab on a video track). `fps` is the picture's rate.
pub fn stops(song: &Song, duration: Option<f64>, fps: f64) -> Vec<f64> {
    let at = song.picture.at;
    let dur = duration.or_else(|| song.picture.video.as_ref()?.get("dur")?.as_f64());
    let mut out = vec![at];
    out.extend(cut_secs(song));
    if let Some(d) = dur.filter(|d| *d > 0.0) { out.push(at + (d - 1.0 / fps.max(1.0)).max(0.0)); }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    out
}

/// The next (or previous) stop from `now`, seconds; None past the last one.
pub fn next_stop(stops: &[f64], now: f64, forward: bool) -> Option<f64> {
    const EPS: f64 = 1e-3;
    if forward { stops.iter().copied().find(|s| *s > now + EPS) } else { stops.iter().rev().copied().find(|s| *s < now - EPS) }
}

/// Where the head pop plays, seconds of the project: the first clip on the Pops track (meta `videoPops`).
pub fn head_pop_secs(song: &Song) -> Option<f64> {
    let t = song.picture.pops.as_deref()?;
    let tick = song.clips.iter().filter(|c| c.span.t == t && c.lane.is_none()).map(|c| c.span.s).fold(f64::INFINITY, f64::min);
    tick.is_finite().then(|| secs_of_beat(song, tick / PPQ))
}

/// A frame's fingerprint as the web's (video-worker.ts PRINT): its brightness on a 16 x 9 grid, 0..255.
pub const PRINT: usize = 16 * 9;
pub fn print_of(f: &Frame) -> [f32; PRINT] {
    let (w, h) = (f.width.max(1) as usize, f.height.max(1) as usize);
    let mut sum = [0f64; PRINT];
    let mut n = [0u32; PRINT];
    // Every other pixel each way is plenty for a 16 x 9 average and a quarter of the work.
    for y in (0..h).step_by(2) {
        let row = (y * 9 / h).min(8) * 16;
        for x in (0..w).step_by(2) {
            let i = (y * w + x) * 4;
            let Some(p) = f.rgba.get(i..i + 3) else { continue };
            let k = row + (x * 16 / w).min(15);
            sum[k] += 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
            n[k] += 1;
        }
    }
    std::array::from_fn(|k| if n[k] > 0 { (sum[k] / n[k] as f64) as f32 } else { 0.0 })
}

/// The 2-pop's flash (conform.ts findFlash): a single frame unlike the frames on both sides of it, which look like each
/// other, within `range` frames of `near`. `prints` are (frame index, fingerprint), any order.
pub fn find_flash(prints: &[(i64, [f32; PRINT])], near: i64, range: i64) -> Option<i64> {
    let at = |f: i64| prints.iter().find(|p| p.0 == f).map(|p| &p.1);
    let d = |f: i64, g: i64| -> Option<f32> {
        let (a, b) = (at(f)?, at(g)?);
        Some(a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).sum::<f32>() / PRINT as f32)
    };
    let mut best: Option<(i64, f32)> = None;
    for f in (near - range).max(1)..=near + range {
        let (Some(before), Some(after), Some(around)) = (d(f - 1, f), d(f, f + 1), d(f - 1, f + 1)) else { continue };
        let a = before.min(after);
        if a < 30.0 || around > a * 0.5 { continue; }
        if best.is_none_or(|b| a > b.1) { best = Some((f, a)); }
    }
    best.map(|b| b.0)
}

/// What Check 2-Pop Sync found: whether it's in sync, and the line the picture shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PopCheck { pub ok: bool, pub text: String }

/// Reads the frames a second either side of the head pop (`pop_secs` into the picture) and compares the flash with it.
/// Runs off the main thread: it decodes about 50 frames.
pub fn check_pop(src: &mut dyn FrameSource, pop_secs: f64) -> PopCheck {
    let info = src.info().clone();
    let pop = info.index_at(pop_secs.max(0.0));
    let win = info.fps.round() as i64;
    let from = (pop - win - 1).max(0);
    let _ = src.seek(info.time_of(from));
    let mut prints = vec![];
    for i in from..=(pop + win + 1).min(info.frames() - 1) {
        // The middle of the frame, so rounding never lands on the frame before.
        match src.frame_at(info.time_of(i) + 0.5 / info.fps) {
            Ok(f) => prints.push((i, print_of(&f))),
            Err(e) => return PopCheck { ok: false, text: format!("2-pop not checked: {e}") },
        }
    }
    let tc = |f: i64| info.timecode(f);
    match find_flash(&prints, pop, win) {
        None => PopCheck { ok: false, text: format!("No flash in the picture near the 2-pop ({})", tc(pop)) },
        Some(f) if f == pop => PopCheck { ok: true, text: "2-pop in sync with the picture's flash".into() },
        Some(f) => {
            let k = (f - pop).abs();
            PopCheck { ok: false, text: format!("2-pop {k} frame{} {}: the flash is at {}", if k == 1 { "" } else { "s" }, if pop > f { "late" } else { "early" }, tc(f)) }
        }
    }
}
