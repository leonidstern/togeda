//! Projects on this Mac (the web Projects panel, web/src/localProjects.ts and arrange/pins.ts, now over folders in
//! ~/Music/Togeda): New Project, Pin to Top, Move to Trash and Restore, Delete Immediately, Rename. No window here.
//! A new project is `<root>/<name>/<name>.togeda` with Audio Files, Bounced Files and Backups, one empty "Audio 1"
//! track and no returns. Pins and the Trash are per person: a list of file paths in `editor-prefs.json`. Moving a
//! project to Trash only marks it (its folder stays where it is); Delete Immediately moves its folder into the
//! root's hidden `.Trash` (nothing is erased, Finder can put it back), so no scan lists it again.
use anyhow::{anyhow, bail, Context, Result};
use loro::{LoroDoc, LoroValue, TreeParentId};
use project::edit::{Editor, Env};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The name a new project starts with.
pub const DEFAULT_NAME: &str = "Untitled";

/// A folder name for a project name: no slashes or colons, trimmed.
pub fn folder_name(name: &str) -> String { crate::trackcopy::folder_name(name) }

fn genesis(doc: &LoroDoc, name: &str) -> Result<()> {
    let meta = doc.get_map("meta");
    meta.insert("schema", LoroValue::I64(1))?;
    meta.insert("ppq", LoroValue::I64(960))?;
    meta.insert("rate", LoroValue::I64(48000))?;
    meta.insert("bpm", LoroValue::I64(120))?;
    meta.insert("sig", LoroValue::from(vec![LoroValue::I64(4), LoroValue::I64(4)]))?;
    let tree = doc.get_tree("structure");
    let master = tree.create(TreeParentId::Root)?;
    let m = tree.get_meta(master)?;
    m.insert("kind", "master")?;
    m.insert("name", "Master")?; // the code's name for Main
    meta.insert("masterId", master.to_string())?;
    let track = tree.create(TreeParentId::Root)?;
    let d = tree.get_meta(track)?;
    d.insert("kind", "audio")?;
    d.insert("name", "Audio 1")?;
    d.insert("color", LoroValue::I64(0))?;
    d.insert("volumeDb", LoroValue::I64(0))?;
    d.insert("pan", LoroValue::I64(0))?;
    d.insert("mute", false)?;
    doc.set_next_commit_origin("sys:genesis");
    doc.commit();
    meta.insert("name", name)?;
    doc.commit();
    Ok(())
}

/// A name no folder in `root` has: "Untitled", then "Untitled 2"...
pub fn free_name(root: &Path, want: &str) -> String {
    let base = folder_name(want);
    (1..).map(|k| if k == 1 { base.clone() } else { format!("{base} {k}") }).find(|n| !root.join(n).exists()).expect("a free name")
}

/// File › New Project: a new project in `root`. `name` None is "Untitled" (" 2" and on when taken); a typed name that
/// is taken or looks like a variant of another project is refused (make an alternative instead). Returns its .togeda.
pub fn create(root: &Path, name: Option<&str>) -> Result<PathBuf> {
    let (name, dir) = match name.map(str::trim).filter(|n| !n.is_empty()) {
        None => { let n = free_name(root, DEFAULT_NAME); let d = root.join(&n); (n, d) }
        Some(n) => {
            let dir = root.join(folder_name(n));
            if dir.exists() { bail!("“{n}” already exists in {}.", root.display()); }
            if let Some(like) = project::alt::look_alike_of(&dir, &folder_name(n)) {
                bail!("“{n}” looks like a variant of “{like}”: make it an alternative inside that project (File › New Alternative…) instead.");
            }
            (n.to_string(), dir)
        }
    };
    for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(dir.join(sub))?; }
    let doc = LoroDoc::new();
    genesis(&doc, &name)?;
    let file = dir.join(format!("{}.togeda", dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    let mut ed = Editor::new(doc, None, "gpui", Env::real());
    ed.commit();
    let at = ed.now();
    ed.save(&file, Some(&project::util::uuid_v4()), &name, at, BTreeMap::new(), vec![])?;
    Ok(file)
}

/// Rename Project…: its folder and file take the name (a free one is required); the project's name inside follows.
/// The project must not be the open one. Returns the new .togeda.
pub fn rename(file: &Path, want: &str) -> Result<PathBuf> {
    let want = want.trim();
    if want.is_empty() { bail!("Give the project a name."); }
    let dir = file.parent().ok_or_else(|| anyhow!("no folder"))?;
    let root = dir.parent().ok_or_else(|| anyhow!("no folder"))?;
    let new_dir = root.join(folder_name(want));
    if new_dir != dir && new_dir.exists() { bail!("“{want}” already exists in {}.", root.display()); }
    let mut parts = project::file::read_parts(file)?;
    parts.name = Some(want.to_string());
    let at = std::fs::metadata(file).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    let tmp = file.with_extension("togeda.tmp");
    project::file::write_parts(&tmp, &parts, at)?;
    std::fs::rename(&tmp, file)?;
    if new_dir != dir { std::fs::rename(dir, &new_dir)?; }
    let stem = new_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let now = new_dir.join(format!("{stem}.togeda"));
    let old = new_dir.join(file.file_name().ok_or_else(|| anyhow!("no file name"))?);
    if old != now { std::fs::rename(&old, &now).with_context(|| format!("rename {}", old.display()))?; }
    Ok(now)
}

/// Delete Immediately: the project's folder moves to `<root>/.Trash` (hidden from the Projects list, nothing is
/// erased). Returns where it went.
pub fn delete_now(file: &Path) -> Result<PathBuf> {
    let dir = file.parent().ok_or_else(|| anyhow!("no folder"))?;
    let bin = dir.parent().ok_or_else(|| anyhow!("no folder"))?.join(".Trash");
    std::fs::create_dir_all(&bin)?;
    let base = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let to = (1..).map(|k| bin.join(if k == 1 { base.clone() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name");
    std::fs::rename(dir, &to)?;
    Ok(to)
}

/// What this person set on their projects: the pinned (first is on top) and the ones in Trash, by .togeda path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub pins: Vec<PathBuf>,
    /// When each went to Trash, ms since 1970.
    pub trashed: BTreeMap<PathBuf, f64>,
}

impl Marks {
    pub fn pinned(&self, p: &Path) -> bool { self.pins.iter().any(|x| x == p) }
    pub fn in_trash(&self, p: &Path) -> bool { self.trashed.contains_key(p) }
    /// Pin to Top puts it first; Unpin takes it out.
    pub fn pin(&mut self, p: &Path, on: bool) {
        self.pins.retain(|x| x != p);
        if on { self.pins.insert(0, p.to_path_buf()); }
    }
    /// Move to Trash (a trashed project is unpinned), or Restore.
    pub fn trash(&mut self, p: &Path, on: bool, now: f64) {
        if on { self.pin(p, false); self.trashed.insert(p.to_path_buf(), now); } else { self.trashed.remove(p); }
    }
    /// A project that moved or went away: out of both lists.
    pub fn forget(&mut self, p: &Path) { self.pins.retain(|x| x != p); self.trashed.remove(p); }
    /// A project that was renamed keeps its pin.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for x in &mut self.pins { if x == from { *x = to.to_path_buf(); } }
        if let Some(t) = self.trashed.remove(from) { self.trashed.insert(to.to_path_buf(), t); }
    }
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "pins": self.pins.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
            "trashed": self.trashed.iter().map(|(p, t)| (p.to_string_lossy().to_string(), serde_json::json!(t))).collect::<serde_json::Map<_, _>>(),
        })
    }
    pub fn from_json(v: &serde_json::Value) -> Marks {
        Marks {
            pins: v.get("pins").and_then(|p| p.as_array()).map(|a| a.iter().filter_map(|s| s.as_str()).map(PathBuf::from).collect()).unwrap_or_default(),
            trashed: v.get("trashed").and_then(|t| t.as_object()).map(|o| o.iter().filter_map(|(k, t)| Some((PathBuf::from(k), t.as_f64()?))).collect()).unwrap_or_default(),
        }
    }
    pub fn load() -> Marks { crate::prefs::get("projects").map(|v| Marks::from_json(&v)).unwrap_or_default() }
    pub fn save(&self) { crate::prefs::set("projects", self.to_json()); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_project_with_one_audio_track() {
        let root = tempfile::tempdir().unwrap();
        let f = create(root.path(), None).unwrap();
        assert_eq!(f, root.path().join("Untitled/Untitled.togeda"));
        for sub in ["Audio Files", "Bounced Files", "Backups"] { assert!(root.path().join("Untitled").join(sub).is_dir()); }
        let ed = Editor::open(&f, "gpui", Env::real()).unwrap();
        let s = ed.song();
        assert_eq!((s.tracks.len(), s.returns.len(), s.name.as_str()), (1, 0, "Untitled"));
        assert_eq!(s.tracks[0].name, "Audio 1");
        // The next one takes a free name, never a copy of a look-alike.
        assert_eq!(create(root.path(), None).unwrap(), root.path().join("Untitled 2/Untitled 2.togeda"));
    }

    #[test]
    fn typed_names_are_free_and_not_look_alikes() {
        let root = tempfile::tempdir().unwrap();
        create(root.path(), Some("Night Drive")).unwrap();
        assert!(create(root.path(), Some("Night Drive")).is_err());
        assert!(create(root.path(), Some("Night Drive v2")).is_err());
        assert!(create(root.path(), Some("Morning")).is_ok());
    }

    #[test]
    fn renames_and_deletes() {
        let root = tempfile::tempdir().unwrap();
        let f = create(root.path(), Some("Alpha")).unwrap();
        create(root.path(), Some("Zulu")).unwrap();
        assert!(rename(&f, "Zulu").is_err());
        let g = rename(&f, "Bravo").unwrap();
        assert_eq!(g, root.path().join("Bravo/Bravo.togeda"));
        assert!(!root.path().join("Alpha").exists());
        assert_eq!(project::file::read_parts(&g).unwrap().name.as_deref(), Some("Bravo"));
        let to = delete_now(&g).unwrap();
        assert_eq!(to, root.path().join(".Trash/Bravo"));
        assert!(to.join("Bravo.togeda").is_file() && !root.path().join("Bravo").exists());
    }

    #[test]
    fn marks_pin_trash_and_round_trip() {
        let (a, b) = (PathBuf::from("/m/A/A.togeda"), PathBuf::from("/m/B/B.togeda"));
        let mut m = Marks::default();
        m.pin(&a, true);
        m.pin(&b, true);
        assert_eq!(m.pins, vec![b.clone(), a.clone()]);
        m.trash(&b, true, 5.0);
        assert!(m.in_trash(&b) && !m.pinned(&b));
        assert_eq!(Marks::from_json(&m.to_json()), m);
        m.moved(&a, &b);
        assert_eq!(m.pins, vec![b.clone()]);
        m.trash(&b, false, 0.0);
        assert!(!m.in_trash(&b));
    }
}
