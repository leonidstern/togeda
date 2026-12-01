//! The open window's inbox (`.togeda-inbox/` in a project's folder, `askWindow` of web/scripts/headless/togeda.ts):
//! an ask is written as `<id>.part`, moved to `<id>.flush` / `<id>.ask` / `<id>.togeda` (the song file's bytes: the
//! window brings the edits in and writes the file itself) and answered with `<id>.done`.
use anyhow::Result;
use std::{fs, path::Path, time::Duration};

/// Puts `bytes` in the inbox as `<id>.<ext>` and waits up to `wait_ms` for `<id>.done`: its text, or None when nothing
/// answered in time or `alive` said the window is gone; then the ask is taken back, and `taken` says whether the
/// window had already picked it up (so its outcome is unknown).
pub fn ask(dir: &Path, id: &str, ext: &str, bytes: &[u8], wait_ms: u64, alive: impl Fn() -> bool) -> Result<Answer> {
    let b = dir.join(".togeda-inbox");
    fs::create_dir_all(&b)?;
    let (file, done, tmp) = (b.join(format!("{id}.{ext}")), b.join(format!("{id}.done")), b.join(format!("{id}.part")));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &file)?;
    let read = || -> Result<Option<String>> {
        if !done.exists() { return Ok(None); }
        let a = String::from_utf8_lossy(&fs::read(&done)?).into_owned();
        let _ = fs::remove_file(&done);
        Ok(Some(a))
    };
    let until = std::time::Instant::now() + Duration::from_millis(wait_ms);
    while std::time::Instant::now() < until {
        if let Some(a) = read()? { return Ok(Answer::Said(a)); }
        if !alive() { break; } // the window closed meanwhile
        std::thread::sleep(Duration::from_millis(40));
    }
    if let Some(a) = read()? { return Ok(Answer::Said(a)); } // answered during the last wait
    Ok(Answer::None { taken: fs::remove_file(&file).is_err() })
}

/// What the window said, or that it said nothing (`taken`: the ask was gone when we took it back; when not, the
/// window may still have read it, since it reads before it removes).
pub enum Answer { Said(String), None { taken: bool } }
impl Answer {
    pub fn text(self) -> Option<String> { match self { Answer::Said(a) => Some(a), Answer::None { .. } => None } }
}
