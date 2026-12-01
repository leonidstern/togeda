//! M7: finding the project's picture on this computer and turning picture pins (comments with a `spot`) into the
//! view's pins. The picture file is the one in the project folder's `Picture/` (an agent's `togeda picture --attach`
//! or the app's Make Playable Copy put it there); its offset is the project's `videoAt`.
use crate::picture::Pin;
use project::types::Thread;
use std::path::{Path, PathBuf};
use togeda_video::Info;

const VIDEO_EXT: &[&str] = &["mov", "mp4", "m4v", "mxf"];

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

/// Pins for the picture: every open thread whose anchor carries a `spot` (x, y as parts of the frame), at the frame
/// its time falls on. `bpm` is the project's first tempo, `offset` where the picture starts, seconds.
pub fn pins_of(threads: &[Thread], info: &Info, bpm: f64, offset: f64) -> Vec<Pin> {
    threads
        .iter()
        .filter(|t| t.resolved.is_none())
        .filter_map(|t| {
            let a = &t.anchor;
            let piece = a.get("piece")?;
            if piece.get("k")?.as_str()? != "spot" { return None; }
            let tick = a.get("s")?.as_f64()?;
            let secs = tick / project::PPQ * 60.0 / bpm.max(1.0) - offset;
            let (x, y) = (piece.get("x")?.as_f64()? as f32, piece.get("y")?.as_f64()? as f32);
            Some(Pin { id: t.id.clone(), frame: info.index_at(secs.max(0.0)), x, y })
        })
        .collect()
}
