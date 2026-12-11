//! `togeda comments --frames <dir>` (picture pins rec 5): every comment with a pin on the picture as a JPEG of its
//! frame with the pin drawn on it, named comment-<id>-<timecode>.jpg, so an agent looks at what a comment means.
//! The Node CLI handed this to togeda-picture `--pin`; here the frame comes from crates/video (AVFoundation on a Mac,
//! the person's ffmpeg on Linux), the pin is drawn in Rust (`togeda_video::pin`) and ImageIO or ffmpeg writes the JPEG.
//! The picture is the project folder's Picture/<name> (where --attach and the window keep it), or TOGEDA_PICTURE_FILE.
use crate::comments::{pins, Spot};
use crate::project::Open;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set by main for `--dry-run`: a preview writes no files, the stills included.
pub static DRY: AtomicBool = AtomicBool::new(false);
/// Whether this run is a `--dry-run` preview.
pub fn dry() -> bool { DRY.load(Ordering::Relaxed) }

/// Stills are at most this many pixels on a side (togeda-picture's AVAssetImageGenerator maximumSize).
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
const MAX_SIDE: u32 = 1280;
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
const QUALITY: f64 = 0.85;

pub fn pinned_frames(o: &Open, dir: &Path, all: bool) -> Result<String> {
    let s = o.ed.song();
    let Some(name) = s.picture.video.as_ref().filter(|v| v.is_object()).map(|v| v["name"].as_str().unwrap_or("").to_string()) else {
        bail!("comments --frames: the project has no picture");
    };
    let list = pins(&s, o.ed.comments.as_ref(), all);
    if list.is_empty() { return Ok("no comments with a pin on the picture".into()); }
    if DRY.load(Ordering::Relaxed) { return Ok(format!("would save {} frame(s) to {}", list.len(), dir.display())); }
    let file = match std::env::var("TOGEDA_PICTURE_FILE") {
        Ok(f) => PathBuf::from(f),
        Err(_) => {
            // The stored name is the project's own claim: it stays inside the folder's Picture/.
            let pics = o.dir.join("Picture");
            let f = pics.join(&name);
            let inside = std::fs::canonicalize(&f).ok().zip(std::fs::canonicalize(&pics).ok()).is_some_and(|(f, p)| f.starts_with(p));
            if f.is_file() && !inside { bail!("comments --frames: the picture's name points outside the project's Picture/ folder"); }
            f
        }
    };
    if !file.is_file() {
        bail!("comments --frames: {name} isn't in the project's folder (Picture/); togeda picture <video> --to <project> --attach puts it there");
    }
    std::fs::create_dir_all(dir)?;
    #[allow(unused_mut)] // FnMut on a Mac, a plain fn elsewhere
    let mut still = stills(&file)?;
    let lines: Vec<String> = list.iter().map(|(id, body, sp)| {
        let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let path = dir.join(format!("comment-{safe}-{}.jpg", sp.timecode.replace([':', ';'], "-")));
        let made = still(sp, &path);
        let short: String = body.chars().take(60).collect();
        let mark = match &made { Ok(_) => String::new(), Err(e) => format!("(couldn't make: {e}) ") };
        format!("{mark}{}  {}  {short}", path.display(), sp.timecode)
    }).collect();
    Ok(lines.join("\n"))
}

/// A function that writes a pin's still: the frame at its second, scaled to fit, the pin on it, as a JPEG.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn stills(file: &Path) -> Result<impl FnMut(&Spot, &Path) -> Result<()>> {
    let mut src = togeda_video::open_native(file).map_err(|e| anyhow::anyhow!("comments --frames: {e}"))?;
    Ok(move |sp: &Spot, path: &Path| -> Result<()> {
        let mut f = togeda_video::pin::fit(&src.frame_at(sp.video_seconds)?, MAX_SIDE);
        togeda_video::pin::draw(&mut f, sp.x, sp.y, sp.w, sp.h);
        togeda_video::write_jpeg(path, &f, QUALITY)?;
        Ok(())
    })
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn stills(_: &Path) -> Result<fn(&Spot, &Path) -> Result<()>> {
    bail!("comments --frames reads the picture on a Mac or Linux only")
}
