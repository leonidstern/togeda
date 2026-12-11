//! Native picture decoding for the GPUI editor (M7 spike): a `FrameSource` gives the picture's frame at a time as RGBA,
//! `FrameCache` keeps a small ring of decoded frames and decodes ahead on its own thread so the render thread never
//! waits on a decoder. Three sources: `AvSource` (AVFoundation, macOS), `FfSource` (the person's ffmpeg program, Linux)
//! and `FakeSource` (generated frames with the frame number burned in, everywhere, for tests). Audio is not handled here. See README.md.
pub mod cache;
pub mod fake;
pub mod pin;
pub mod timecode;

#[cfg(target_os = "macos")]
pub mod av;
#[cfg(target_os = "macos")]
pub use av::{AvSource, export_sound, make_playable_copy, write_jpeg};
#[cfg(target_os = "linux")]
pub mod ffmpeg;
#[cfg(target_os = "linux")]
pub use ffmpeg::{FfSource, export_sound, make_playable_copy, write_jpeg};
pub use cache::{FrameCache, Shown};
pub use fake::FakeSource;

use std::{fmt, path::Path};

/// What a file says about its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    /// Seconds of picture.
    pub duration: f64,
    /// Frames a second (23.976 is 24000/1001). Constant: variable-rate files use their nominal rate.
    pub fps: f64,
    /// Drop-frame labels (only meaningful at 29.97 and 59.94).
    pub drop_frame: bool,
    /// The file's first timecode as a frame count at `fps` (01:00:00:00 at 24 fps is 86400), 0 when it has none.
    pub start_frame: i64,
}

impl Info {
    pub fn frames(&self) -> i64 {
        (self.duration * self.fps).round() as i64
    }
    pub fn rate(&self) -> timecode::Rate {
        timecode::Rate { fps: self.fps, df: self.drop_frame }
    }
    /// The frame that is on screen at `t` seconds into the picture, clamped to the picture.
    pub fn index_at(&self, t: f64) -> i64 {
        ((t * self.fps + 1e-6).floor() as i64).clamp(0, (self.frames() - 1).max(0))
    }
    pub fn time_of(&self, index: i64) -> f64 {
        index as f64 / self.fps
    }
    /// The timecode label of a frame index, as the file's own start timecode and drop frame say.
    pub fn timecode(&self, index: i64) -> String {
        timecode::frames_to_tc(self.start_frame + index, self.rate())
    }
}

/// One decoded picture frame, non-premultiplied RGBA8, row after row, `width * height * 4` bytes.
#[derive(Clone, Debug)]
pub struct Frame {
    pub index: i64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub enum Error {
    Open(String),
    Decode(String),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Open(m) => write!(f, "can't open the picture: {m}"),
            Error::Decode(m) => write!(f, "can't decode a frame: {m}"),
            Error::Unsupported(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

/// A picture that can give any of its frames. Methods take `&mut self`: a decoder keeps a read position and
/// `FrameCache` owns the source on one thread, so no locking inside.
pub trait FrameSource: Send {
    fn open(path: &Path) -> Result<Self>
    where
        Self: Sized;
    fn info(&self) -> &Info;
    /// A hint that the next `frame_at` calls start near `t` (a decoder restarts its reader there). Never required.
    fn seek(&mut self, t: f64) -> Result<()>;
    /// The frame on screen at `t` seconds into the picture (clamped). Sequential calls (t, t + 1 frame, ...) are the
    /// cheap case; a jump costs a seek.
    fn frame_at(&mut self, t: f64) -> Result<Frame>;
    /// A small picture of the frame near `t` (at most `tolerance` seconds off) at exactly `w` x `h` pixels, as BGRA
    /// bytes (opaque, `w * h * 4`), when the platform makes one cheaper than `frame_at` and a shrink (the filmstrip's
    /// tiles). None: use `frame_at`.
    fn thumb_at(&mut self, _t: f64, _tolerance: f64, _w: u32, _h: u32) -> Option<Vec<u8>> { None }
}

/// The platform's real source for a file: AVFoundation on macOS, the person's ffmpeg on Linux, nothing elsewhere
/// (use `FakeSource` in tests).
#[cfg(target_os = "macos")]
pub fn open_native(path: &Path) -> Result<Box<dyn FrameSource>> {
    Ok(Box::new(AvSource::open(path)?))
}
#[cfg(target_os = "linux")]
pub fn open_native(path: &Path) -> Result<Box<dyn FrameSource>> {
    Ok(Box::new(FfSource::open(path)?))
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn open_native(_: &Path) -> Result<Box<dyn FrameSource>> {
    Err(Error::Unsupported("native picture decoding is built for macOS and Linux only"))
}

/// Make Playable Copy and the guide audio read the file with AVFoundation or ffmpeg: a Mac or Linux only.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn make_playable_copy(_: &Path, _: &Path, _: &std::sync::atomic::AtomicU64) -> Result<std::path::PathBuf> {
    Err(Error::Unsupported("Make Playable Copy is built for macOS only"))
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn export_sound(_: &Path, _: &Path) -> Result<()> {
    Err(Error::Unsupported("reading a video's sound is built for macOS only"))
}
