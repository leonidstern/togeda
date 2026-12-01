//! The open window's inbox (`.togeda-inbox/` in a project's folder, `askWindow` of web/scripts/headless/togeda.ts):
//! an ask is written as `<id>.part`, moved to `<id>.flush` / `<id>.ask` / `<id>.togeda` (the song file's bytes: the
//! window brings the edits in and writes the file itself) and answered with `<id>.done`.
use anyhow::Result;
use std::{fs, path::Path, time::Duration};

/// Puts `bytes` in the inbox as `<id>.<ext>` and waits up to `wait_ms` for `<id>.done`: its text, or None when nothing
/// answered in time or `alive` said the window is gone (the ask is taken back).
pub fn ask(dir: &Path, id: &str, ext: &str, bytes: &[u8], wait_ms: u64, alive: impl Fn() -> bool) -> Result<Option<String>> {
    let b = dir.join(".togeda-inbox");
    fs::create_dir_all(&b)?;
    let (file, done, tmp) = (b.join(format!("{id}.{ext}")), b.join(format!("{id}.done")), b.join(format!("{id}.part")));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &file)?;
    let until = std::time::Instant::now() + Duration::from_millis(wait_ms);
    while std::time::Instant::now() < until {
        if done.exists() {
            let a = String::from_utf8_lossy(&fs::read(&done)?).into_owned();
            let _ = fs::remove_file(&done);
            return Ok(Some(a));
        }
        if !alive() { break; } // the window closed meanwhile
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = fs::remove_file(&file);
    Ok(None)
}
