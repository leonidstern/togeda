//! AVFoundation source (macOS). Thin Rust over `src/shim/av_shim.m`: the shim owns an AVAssetReader that decodes
//! forward and restarts on a jump. Chosen over objc2 crates because none are in the offline registry and the calls
//! needed (reader, sample buffers, pixel buffers) are a screenful of Objective-C; see README.md.
use crate::{Error, Frame, FrameSource, Info, Result};
use std::{
    ffi::{CString, c_char, c_void},
    path::Path,
};

#[repr(C)]
#[derive(Default)]
struct TvInfo {
    width: u32,
    height: u32,
    duration: f64,
    fps: f64,
    drop_frame: i32,
    start_frame: i64,
    first_pts: f64,
}

unsafe extern "C" {
    fn tv_open(path: *const c_char, info: *mut TvInfo, err: *mut c_char, cap: usize) -> *mut c_void;
    fn tv_seek(h: *mut c_void, t: f64);
    fn tv_read(h: *mut c_void, t: f64, rgba: *mut u8, cap: usize, w: *mut u32, hgt: *mut u32, err: *mut c_char, cap_err: usize) -> i32;
    fn tv_close(h: *mut c_void);
    fn tv_thumb(h: *mut c_void, t: f64, tolerance: f64, w: u32, hgt: u32, bgra: *mut u8, cap: usize) -> i32;
    fn tv_display_p3(on: i32);
    fn tv_playable_copy(src: *const c_char, dir: *const c_char, out: *mut c_char, outcap: usize, progress: *mut f64, err: *mut c_char, cap: usize) -> i32;
    fn tv_export_sound(src: *const c_char, dst: *const c_char, err: *mut c_char, cap: usize) -> i32;
    fn tv_write_jpeg(path: *const c_char, rgba: *const u8, w: u32, h: u32, quality: f64, err: *mut c_char, cap: usize) -> i32;
}

/// Frames opened after this come in Display P3 (for a window color-managed in Display P3, the app's); the CLI's
/// stills and sheets never set it, so they stay as the video is.
pub fn display_p3(on: bool) { unsafe { tv_display_p3(on as i32) } }

/// A frame as a JPEG file (ImageIO), `quality` 0..1: the stills `togeda comments --frames` writes.
pub fn write_jpeg(path: &Path, f: &Frame, quality: f64) -> Result<()> {
    if f.rgba.len() < f.width as usize * f.height as usize * 4 {
        return Err(Error::Decode("frame smaller than its size".into()));
    }
    let c = CString::new(path.to_str().ok_or_else(|| Error::Open("path is not valid UTF-8".into()))?).map_err(|_| Error::Open("path has a NUL".into()))?;
    let mut err = [0u8; 256];
    let rc = unsafe { tv_write_jpeg(c.as_ptr(), f.rgba.as_ptr(), f.width, f.height, quality, err.as_mut_ptr() as *mut c_char, err.len()) };
    if rc != 0 {
        return Err(Error::Decode(message(&err)));
    }
    Ok(())
}

fn cpath(p: &Path) -> Result<CString> {
    CString::new(p.to_str().ok_or_else(|| Error::Open("path is not valid UTF-8".into()))?).map_err(|_| Error::Open("path has a NUL".into()))
}

/// Make Playable Copy: an H.264 `.mov` of `src` (same frames, same timecode) into `dir`; returns its path. Blocks until
/// done, so call it off the window's thread. `progress` gets 0..1 about ten times a second (`f64` bits).
pub fn make_playable_copy(src: &Path, dir: &Path, progress: &std::sync::atomic::AtomicU64) -> Result<std::path::PathBuf> {
    let (s, d) = (cpath(src)?, cpath(dir)?);
    let (mut out, mut err) = ([0u8; 2048], [0u8; 512]);
    // The shim writes an f64; an AtomicU64 holds the same eight bytes.
    let rc = unsafe { tv_playable_copy(s.as_ptr(), d.as_ptr(), out.as_mut_ptr() as *mut c_char, out.len(), progress.as_ptr() as *mut f64, err.as_mut_ptr() as *mut c_char, err.len()) };
    if rc != 0 {
        return Err(Error::Decode(message(&err)));
    }
    Ok(std::path::PathBuf::from(message(&out)))
}

/// The video's own sound as a 24-bit WAV at `dst` (the guide audio). Blocks until done.
pub fn export_sound(src: &Path, dst: &Path) -> Result<()> {
    let (s, d) = (cpath(src)?, cpath(dst)?);
    let mut err = [0u8; 512];
    let rc = unsafe { tv_export_sound(s.as_ptr(), d.as_ptr(), err.as_mut_ptr() as *mut c_char, err.len()) };
    if rc != 0 {
        return Err(Error::Decode(message(&err)));
    }
    Ok(())
}

fn message(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

pub struct AvSource {
    h: *mut c_void,
    info: Info,
}

// The handle is used from one thread at a time (FrameCache owns the source on its decoder thread).
unsafe impl Send for AvSource {}

impl FrameSource for AvSource {
    fn open(path: &Path) -> Result<Self> {
        let c = CString::new(path.to_str().ok_or_else(|| Error::Open("path is not valid UTF-8".into()))?).map_err(|_| Error::Open("path has a NUL".into()))?;
        let (mut raw, mut err) = (TvInfo::default(), [0u8; 256]);
        let h = unsafe { tv_open(c.as_ptr(), &mut raw, err.as_mut_ptr() as *mut c_char, err.len()) };
        if h.is_null() {
            return Err(Error::Open(message(&err)));
        }
        let info = Info {
            width: raw.width,
            height: raw.height,
            duration: raw.duration,
            fps: raw.fps,
            drop_frame: raw.drop_frame != 0,
            start_frame: raw.start_frame,
        };
        Ok(AvSource { h, info })
    }
    fn info(&self) -> &Info {
        &self.info
    }
    fn seek(&mut self, t: f64) -> Result<()> {
        unsafe { tv_seek(self.h, t) };
        Ok(())
    }
    fn frame_at(&mut self, t: f64) -> Result<Frame> {
        let t = t.clamp(0.0, (self.info.duration - 0.5 / self.info.fps).max(0.0));
        let cap = self.info.width as usize * self.info.height as usize * 4;
        let (mut rgba, mut err, mut w, mut hgt) = (vec![0u8; cap], [0u8; 256], 0u32, 0u32);
        let rc = unsafe { tv_read(self.h, t, rgba.as_mut_ptr(), cap, &mut w, &mut hgt, err.as_mut_ptr() as *mut c_char, err.len()) };
        if rc != 0 {
            return Err(Error::Decode(message(&err)));
        }
        rgba.truncate(w as usize * hgt as usize * 4);
        Ok(Frame { index: self.info.index_at(t), width: w, height: hgt, rgba })
    }
    fn thumb_at(&mut self, t: f64, tolerance: f64, w: u32, h: u32) -> Option<Vec<u8>> {
        if w == 0 || h == 0 { return None; }
        let t = t.clamp(0.0, (self.info.duration - 0.5 / self.info.fps).max(0.0));
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let rc = unsafe { tv_thumb(self.h, t, tolerance.max(0.0), w, h, bgra.as_mut_ptr(), bgra.len()) };
        (rc == 0).then_some(bgra)
    }
}

impl Drop for AvSource {
    fn drop(&mut self) {
        unsafe { tv_close(self.h) };
    }
}
