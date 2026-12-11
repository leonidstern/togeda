//! Open Recent where the system keeps no list for the app (Linux, later Windows): a plain text file in the app's
//! data folder, one project file per line, newest first. The Mac keeps its own (NSDocumentController, Shell.swift).
use std::path::{Path, PathBuf};

/// How many projects the file keeps (the menus show the first 10).
pub const KEEP: usize = 20;

pub struct Recent {
    file: PathBuf,
}

impl Recent {
    /// The list in `dir` (the app's data folder).
    pub fn in_dir(dir: &Path) -> Recent {
        Recent { file: dir.join("recent-projects.txt") }
    }

    /// Every project in the file, newest first, also ones no longer on disk.
    pub fn all(&self) -> Vec<PathBuf> {
        let Ok(text) = std::fs::read_to_string(&self.file) else { return Vec::new() };
        let mut out: Vec<PathBuf> = Vec::new();
        for line in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
            let p = PathBuf::from(line);
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// Projects still on disk, newest first.
    pub fn list(&self) -> Vec<PathBuf> {
        self.all().into_iter().filter(|p| p.exists()).collect()
    }

    /// `path` goes first (once). Relative paths are made absolute; a path with a line break is left out.
    pub fn note(&self, path: &Path) -> std::io::Result<()> {
        let path = absolute(path);
        let Some(s) = path.to_str() else { return Ok(()) };
        if s.contains(['\n', '\r']) {
            return Ok(());
        }
        let mut all = self.all();
        all.retain(|p| p != &path);
        all.insert(0, path);
        all.truncate(KEEP);
        self.write(&all)
    }

    pub fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn write(&self, all: &[PathBuf]) -> std::io::Result<()> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = String::new();
        for p in all {
            text.push_str(&p.to_string_lossy());
            text.push('\n');
        }
        // Written beside and moved over, so a crash never leaves half a list.
        let tmp = self.file.with_extension("txt.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.file)
    }
}

/// The project file to keep for a project's folder: its .togeda, once one is written. None before.
pub fn project_file_in(folder: &Path) -> Option<PathBuf> {
    if folder.extension().is_some_and(|x| x.eq_ignore_ascii_case("togeda")) {
        return Some(folder.to_path_buf());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("togeda")))
        .collect();
    files.sort();
    files.into_iter().next()
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        return p.to_path_buf();
    }
    std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_once() {
        let dir = tempfile::tempdir().unwrap();
        let r = Recent::in_dir(dir.path());
        let (a, b) = (dir.path().join("A.togeda"), dir.path().join("B.togeda"));
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        assert!(r.list().is_empty());
        r.note(&a).unwrap();
        r.note(&b).unwrap();
        r.note(&a).unwrap();
        assert_eq!(r.list(), vec![a.clone(), b.clone()]);
        // Gone from disk: kept in the file, left out of the menu.
        std::fs::remove_file(&b).unwrap();
        assert_eq!(r.list(), vec![a.clone()]);
        assert_eq!(r.all().len(), 2);
        r.clear().unwrap();
        assert!(r.all().is_empty());
        r.clear().unwrap();
    }

    #[test]
    fn keeps_twenty() {
        let dir = tempfile::tempdir().unwrap();
        let r = Recent::in_dir(dir.path());
        for i in 0..30 {
            r.note(&dir.path().join(format!("{i}.togeda"))).unwrap();
        }
        let all = r.all();
        assert_eq!(all.len(), KEEP);
        assert_eq!(all[0], dir.path().join("29.togeda"));
        assert!(r.note(Path::new("/tmp/a\nb.togeda")).is_ok());
        assert_eq!(r.all()[0], dir.path().join("29.togeda"));
    }

    #[test]
    fn folder_to_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(project_file_in(dir.path()), None);
        std::fs::write(dir.path().join("Song.togeda"), "").unwrap();
        assert_eq!(project_file_in(dir.path()), Some(dir.path().join("Song.togeda")));
        assert_eq!(project_file_in(Path::new("/x/Pkg.togeda")), Some(PathBuf::from("/x/Pkg.togeda")));
    }
}
