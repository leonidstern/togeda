//! A cut list (or a plain picture file) played by the engine's `CutLive` (native/services/CutRender.mm): the shots
//! through AVPlayer, the layers drawn on the GPU, each frame handed back as RGBA for the picture window. Mac only.
use std::ffi::{c_char, c_int, c_void, CString};

extern "C" {
    fn togeda_engine_cut_open() -> *mut c_void;
    fn togeda_engine_cut_list(cut: *mut c_void, list: *const c_char, picture: *const c_char, fonts: *const c_char, err: *mut c_char, len: usize) -> c_int;
    fn togeda_engine_cut_video(cut: *mut c_void, path: *const c_char, err: *mut c_char, len: usize) -> c_int;
    fn togeda_engine_cut_rgba(cut: *mut c_void, t: f64, playing: c_int, w: c_int, h: c_int, out: *mut u8, cap: usize, ow: *mut c_int, oh: *mut c_int) -> c_int;
    fn togeda_engine_cut_close(cut: *mut c_void);
    fn togeda_engine_cut_display_p3(on: c_int);
}

/// Live frames in Display P3 instead of sRGB, for windows color-managed in Display P3 (the app's). Every player.
pub fn display_p3(on: bool) { unsafe { togeda_engine_cut_display_p3(on as c_int) } }

/// One player. Not shared between threads at once (`&mut self`), but it may move to another thread.
pub struct CutPlayer(*mut c_void);
// CutLive keeps its own queues; one caller at a time is all it asks.
unsafe impl Send for CutPlayer {}

fn c(s: &str) -> Result<CString, String> { CString::new(s).map_err(|_| "a name has a NUL in it".to_string()) }
fn said(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

impl CutPlayer {
    /// A cut list from its own text (the project's .cut), the project's Picture folder and a folder with Inter's fonts.
    pub fn list(list: &str, picture: &str, fonts: &str) -> Result<Self, String> {
        let me = CutPlayer(unsafe { togeda_engine_cut_open() });
        let (l, p, f) = (c(list)?, c(picture)?, c(fonts)?);
        let mut err = [0u8; 512];
        if unsafe { togeda_engine_cut_list(me.0, l.as_ptr(), p.as_ptr(), f.as_ptr(), err.as_mut_ptr() as *mut c_char, err.len()) } != 0 { return Err(said(&err)); }
        Ok(me)
    }
    /// A plain picture file, played the same way.
    pub fn video(path: &str) -> Result<Self, String> {
        let me = CutPlayer(unsafe { togeda_engine_cut_open() });
        let p = c(path)?;
        let mut err = [0u8; 512];
        if unsafe { togeda_engine_cut_video(me.0, p.as_ptr(), err.as_mut_ptr() as *mut c_char, err.len()) } != 0 { return Err(said(&err)); }
        Ok(me)
    }
    /// The frame at `t` seconds fitted in `w` x `h`, as (width, height, RGBA); None before the first frame is ready.
    pub fn frame(&mut self, t: f64, playing: bool, w: u32, h: u32) -> Option<(u32, u32, Vec<u8>)> {
        let mut buf = vec![0u8; w as usize * h as usize * 4];
        for _ in 0..2 {
            let (mut ow, mut oh) = (0, 0);
            let rc = unsafe { togeda_engine_cut_rgba(self.0, t, playing as c_int, w as c_int, h as c_int, buf.as_mut_ptr(), buf.len(), &mut ow, &mut oh) };
            match rc {
                0 => { buf.truncate(ow as usize * oh as usize * 4); return Some((ow as u32, oh as u32, buf)); }
                2 => buf.resize(ow.max(0) as usize * oh.max(0) as usize * 4, 0),
                _ => return None,
            }
        }
        None
    }
}

impl Drop for CutPlayer {
    fn drop(&mut self) { unsafe { togeda_engine_cut_close(self.0) } }
}
