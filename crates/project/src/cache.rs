//! Where Togeda keeps what it can make again (Leo 2026-12-03, lean folders rec 1): plug-in prints and render scratch
//! live in the computer's cache folder, never in a project folder, so a project holds only what is the person's.
//! `~/Library/Caches/Togeda` on a Mac, `$XDG_CACHE_HOME/togeda` (else `~/.cache/togeda`) elsewhere, `TOGEDA_CACHE`
//! first (tests). Prints are shared by every project (their keys hash the chain and every sample that goes in);
//! scratch is per project folder.
use std::path::{Path, PathBuf};

/// Every project's prints together keep at most this much (the newest stay).
pub const PRINTS_MAX: u64 = 4 << 30;

pub fn root() -> PathBuf {
    if let Some(d) = std::env::var_os("TOGEDA_CACHE").filter(|v| !v.is_empty()) { return PathBuf::from(d); }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") { return home.join("Library").join("Caches").join("Togeda"); }
    match std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x).join("togeda"),
        None => home.join(".cache").join("togeda"),
    }
}

/// Plug-in prints by key (`<key>.f32`), shared by every project, the Togeda app's and `togeda`'s.
pub fn prints() -> PathBuf { root().join("Prints") }

/// A project folder's scratch (render runs, analysis prints, hashes of its Audio Files), by the folder's path.
pub fn project(folder: &Path) -> PathBuf {
    let p = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let h = crate::audio::sha256_hex(p.to_string_lossy().as_bytes());
    root().join("Projects").join(&h[..16])
}

/// Keeps the newest files in `dir` up to `max` bytes, removes the rest.
pub fn trim(dir: &Path, max: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<(PathBuf, std::time::SystemTime, u64)> = rd.filter_map(|e| e.ok())
        .filter_map(|e| { let m = e.metadata().ok()?; m.is_file().then_some(())?; Some((e.path(), m.modified().ok()?, m.len())) }).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1));
    let mut sum = 0u64;
    for (p, _, b) in all { sum += b; if sum > max { let _ = std::fs::remove_file(p); } }
}

/// Caches older Togedas kept inside a project folder (`Bounced Files/.render`, `Print Cache`): Clean Up Project
/// offers them, ticked.
pub fn old_in(folder: &Path) -> Vec<PathBuf> {
    [folder.join("Bounced Files").join(".render"), folder.join("Print Cache")].into_iter().filter(|p| p.is_dir()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-cache-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_project_folder_gets_its_own_scratch_outside_it() {
        let d = tmp("scratch");
        let a = project(&d.join("Song A"));
        let b = project(&d.join("Song B"));
        assert_ne!(a, b);
        assert!(!a.starts_with(&d), "scratch is never inside the project folder");
    }

    #[test]
    fn trim_keeps_the_newest_up_to_the_cap() {
        let d = tmp("trim");
        for i in 0..5u64 {
            let p = d.join(format!("{i}.f32"));
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            std::fs::File::options().write(true).open(&p).unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i)).unwrap();
        }
        trim(&d, 250);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
        left.sort();
        assert_eq!(left, ["3.f32", "4.f32"]);
    }
}
