//! A .togeda file's bytes, opened as the app opens one: the zip and its parts (project::file::read_parts), Loro's
//! import, the song read and the engine's snapshot. An error is fine; a panic, hang or crash is not.
#![no_main]
use libfuzzer_sys::fuzz_target;
use std::collections::HashMap;

fuzz_target!(|data: &[u8]| {
    thread_local! { static DIR: std::path::PathBuf = std::env::temp_dir().join(format!("togeda-fuzz-{}", std::process::id())); }
    let path = DIR.with(|d| { let _ = std::fs::create_dir_all(d); d.join("in.togeda") });
    std::fs::write(&path, data).unwrap();
    let Ok(d) = editor_core::edit::EditDoc::open(&path, "fuzz") else { return };
    let song = d.song();
    let tl = song.timeline();
    let frames: HashMap<String, f64> = song.clips.iter().filter_map(|c| c.blob.clone().map(|b| (b, 480_000.0))).collect();
    let _ = editor_core::session::build_snapshot(&song, &tl, 48_000, &frames);
});
