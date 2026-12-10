//! Pick 4: finds the samples a Live Set plays on this Mac (Leo 2026-12-09, "do 1-9"). In order: beside the set (its
//! project folder's relative path), the User Library, the absolute path Live saved (also with this Mac's home folder
//! in place of another one's), Live 10's path hints, then a search by name (and size, when the set knows it) in the
//! set's folder, the folder above it and ~/Music/Ableton. What it finds is copied into the project's Audio Files by the
//! import; what it doesn't is listed in the report.
use super::read::{at, kids, num, val, N};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// How many files a search reads before it gives up.
const MAX_FILES: usize = 200_000;
const AUDIO: [&str; 9] = ["wav", "aif", "aiff", "flac", "mp3", "m4a", "ogg", "caf", "aac"];

pub struct Finder {
    dir: PathBuf, home: Option<PathBuf>,
    index: Option<HashMap<String, Vec<PathBuf>>>,
    /// Paths already settled, by what the set says.
    seen: HashMap<String, String>,
    pub found_by_search: usize, pub missing: usize,
}

impl Finder {
    pub fn new(set: &Path) -> Finder {
        let dir = set.parent().map(Path::to_path_buf).unwrap_or_default();
        Finder { dir, home: std::env::var_os("HOME").map(PathBuf::from), index: None, seen: HashMap::new(), found_by_search: 0, missing: 0 }
    }
    #[cfg(test)]
    pub fn with_home(set: &Path, home: &Path) -> Finder { let mut f = Finder::new(set); f.home = Some(home.to_path_buf()); f }

    /// A FileRef's sample: its path on this Mac, else "?/<name>" (the import reads only real paths).
    pub fn locate(&mut self, f: N) -> String {
        let rel = val(f, "RelativePath").filter(|s| !s.is_empty()).map(str::to_string);
        let abs = val(f, "Path").filter(|s| !s.is_empty()).map(str::to_string);
        // Live 10: the name, and the path as steps up and folder names.
        let legacy_name = val(f, "Name").filter(|s| !s.is_empty()).map(str::to_string);
        let legacy_rel: Option<Vec<String>> = at(f, "RelativePath").filter(|r| kids(*r).next().is_some()).map(|r| kids(r).filter_map(|e| e.attribute("Dir").map(str::to_string)).collect());
        let hint: Option<Vec<String>> = at(f, "SearchHint/PathHint").map(|r| kids(r).filter_map(|e| e.attribute("Dir").map(str::to_string)).collect());
        let size = num(f, "OriginalFileSize").or_else(|| num(f, "SearchHint/FileSize")).filter(|s| *s > 0.0).map(|s| s as u64);
        let name = abs.as_deref().or(rel.as_deref()).and_then(|p| p.rsplit(['/', '\\']).next()).map(str::to_string).or(legacy_name.clone()).unwrap_or_default();
        let said = format!("{rel:?}|{abs:?}|{legacy_name:?}|{legacy_rel:?}|{hint:?}|{size:?}");
        if let Some(p) = self.seen.get(&said) { return p.clone(); }

        let mut tries: Vec<PathBuf> = vec![];
        if let Some(r) = &rel {
            let r = r.replace('\\', "/");
            tries.push(self.dir.join(&r));
            if let Some(h) = &self.home {
                tries.push(h.join("Music/Ableton/User Library").join(&r));
                tries.push(h.join("Documents/Ableton/User Library").join(&r));
                tries.push(h.join("Music/Ableton/Factory Packs").join(&r));
            }
        }
        if let (Some(steps), Some(n)) = (&legacy_rel, &legacy_name) {
            let mut p = self.dir.clone();
            for s in steps { if s.is_empty() { p = p.parent().map(Path::to_path_buf).unwrap_or(p); } else { p.push(s); } }
            tries.push(p.join(n));
        }
        if let Some(a) = &abs { tries.push(PathBuf::from(a.replace('\\', "/"))); if let Some(m) = self.rehome(a) { tries.push(m); } }
        if let (Some(dirs), Some(n)) = (&hint, &legacy_name) {
            let a = format!("/{}/{n}", dirs.join("/"));
            tries.push(PathBuf::from(&a));
            if let Some(m) = self.rehome(&a) { tries.push(m); }
        }
        // A path the set names is taken as it is; only a search checks the size.
        let hit = tries.into_iter().find(|p| p.is_file());
        let out = match hit {
            Some(p) => p.to_string_lossy().to_string(),
            None => match self.search(&name, size) {
                Some(p) => { self.found_by_search += 1; p.to_string_lossy().to_string() }
                None => { self.missing += 1; format!("?/{name}") }
            },
        };
        self.seen.insert(said, out.clone());
        out
    }

    /// Another Mac's home folder ("/Users/<them>/…") as this one's.
    fn rehome(&self, a: &str) -> Option<PathBuf> {
        let h = self.home.as_ref()?;
        let rest = a.strip_prefix("/Users/").or_else(|| a.strip_prefix("/home/"))?;
        let (_, after) = rest.split_once('/')?;
        Some(h.join(after))
    }

    fn search(&mut self, name: &str, size: Option<u64>) -> Option<PathBuf> {
        if name.is_empty() { return None; }
        if self.index.is_none() {
            let mut roots = vec![self.dir.clone()];
            if let Some(up) = self.dir.parent() { if up.parent().is_some() { roots.push(up.to_path_buf()); } }
            if let Some(h) = &self.home { roots.push(h.join("Music/Ableton")); }
            let mut idx: HashMap<String, Vec<PathBuf>> = HashMap::new();
            let mut count = 0;
            for r in roots { walk(&r, 0, &mut idx, &mut count); }
            self.index = Some(idx);
        }
        let list = self.index.as_ref()?.get(&name.to_lowercase())?;
        list.iter().find(|p| size.is_none_or(|s| size_of(p) == Some(s))).cloned()
    }
}

fn size_of(p: &Path) -> Option<u64> { std::fs::metadata(p).ok().map(|m| m.len()) }

/// Audio files by lower-case name under `dir` (no links followed, at most 8 folders deep).
fn walk(dir: &Path, depth: usize, idx: &mut HashMap<String, Vec<PathBuf>>, count: &mut usize) {
    if depth > 8 || *count >= MAX_FILES { return; }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        *count += 1;
        if *count >= MAX_FILES { return; }
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            if e.file_name().to_string_lossy().starts_with('.') { continue; }
            walk(&p, depth + 1, idx, count);
        } else if ft.is_file() {
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if AUDIO.contains(&ext.as_str()) { idx.entry(e.file_name().to_string_lossy().to_lowercase()).or_default().push(p); }
        }
    }
}
