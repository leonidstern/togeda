//! What the panels read and change. `Doc` is the open project: its `Editor` (writes, undo by name) and the `Song` read
//! after each write, plus the person's own view state (selected track, hidden tracks). `Library` is what the
//! computer and the Togeda app offer: Mac projects in ~/Music/Togeda, the app's plug-ins and Places. The root view
//! owns one of each as a GPUI entity and feeds `Library` from the app link; panels observe them.
use applink::msg::{Place, PluginDesc};
use gpui::{Context, EventEmitter};
use project::edit::Editor;
use project::Song;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum DocEvent {
    /// The song changed (a write here, an undo, or edits brought in).
    Changed,
    /// The selected track changed.
    Selected(Option<String>),
    /// A panel asks the timeline to show a place (a section, a comment's bars), in ticks.
    Show { tick: f64 },
}

pub struct Doc {
    pub editor: Editor,
    pub song: Rc<Song>,
    pub path: PathBuf,
    /// The account or local name writes go out as.
    pub user: String,
    pub selected_track: Option<String>,
    /// Tracks this person hid (the Tracks list), never shared.
    pub hidden: BTreeSet<String>,
    /// The project's name (the file's, as the Projects list shows it).
    pub name: String,
    /// Named and auto versions kept in the .togeda (versions.json), newest last.
    pub versions: Vec<project::types::LocalVersion>,
}

impl EventEmitter<DocEvent> for Doc {}

impl Doc {
    pub fn new(editor: Editor, path: PathBuf, user: String) -> Doc {
        let song = editor.song();
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Doc { editor, song, path, user, selected_track: None, hidden: BTreeSet::new(), name, versions: vec![] }
    }
    pub fn open(path: &Path, user: &str) -> anyhow::Result<Doc> {
        let file = crate::session::find_togeda(path)?;
        let ed = Editor::open(&file, user, project::edit::Env::real())?;
        let parts = project::read_parts(&file)?;
        let mut d = Doc::new(ed, file, user.to_string());
        if let Some(n) = parts.name.filter(|n| !n.is_empty()) { d.name = n; }
        d.versions = parts.versions.into_iter().filter(|v| !v.deleted).collect();
        Ok(d)
    }
    /// Runs one named undo step and tells everyone the song changed.
    pub fn write<R>(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor) -> R) -> R {
        let r = self.editor.tx(name, f);
        self.changed(cx);
        r
    }
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        self.song = self.editor.song();
        cx.emit(DocEvent::Changed);
        cx.notify();
    }
    /// Re-reads the song after writes made straight on the editor, without telling anyone (set-up and tests).
    pub fn changed_quiet(&mut self) {
        self.song = self.editor.song();
    }
    pub fn select_track(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.selected_track != id {
            self.selected_track = id.clone();
            cx.emit(DocEvent::Selected(id));
            cx.notify();
        }
    }
    /// The project's folder (Audio Files, Bounced Files and Alternatives live here).
    pub fn folder(&self) -> PathBuf {
        self.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// A project on this Mac: its .togeda and folder; alternatives fold under their Main.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectEntry {
    pub name: String,
    pub file: PathBuf,
    /// Modified time, ms since 1970.
    pub at: f64,
    pub alternatives: Vec<ProjectEntry>,
}

#[derive(Default)]
pub struct Library {
    pub projects: Vec<ProjectEntry>,
    pub plugins: Vec<PluginDesc>,
    pub scanning: bool,
    pub places: Vec<Place>,
    /// Is the Togeda app connected (plug-ins, Places and playback come from it)?
    pub app: bool,
}

impl Library {
    /// ~/Music/Togeda on a Mac (Music\Togeda on Windows later).
    pub fn projects_root() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Music").join("Togeda")
    }
    /// Reads the projects folder: each folder with a .togeda is a project, `<Main>/Alternatives/<name>/` its
    /// alternatives. Newest first.
    pub fn scan_projects(root: &Path) -> Vec<ProjectEntry> {
        let mut out: Vec<ProjectEntry> = dirs(root).iter().filter_map(|d| entry(d)).collect();
        for p in &mut out {
            let alts = p.file.parent().map(|f| f.join("Alternatives")).unwrap_or_default();
            p.alternatives = dirs(&alts).iter().filter_map(|d| entry(d)).collect();
            p.alternatives.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        }
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

fn entry(dir: &Path) -> Option<ProjectEntry> {
    let file = crate::session::find_togeda(dir).ok()?;
    let at = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    let name = dir.file_name()?.to_string_lossy().to_string();
    Some(ProjectEntry { name, file, at, alternatives: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scans_projects_and_alternatives() {
        let root = tempfile::tempdir().unwrap();
        let mk = |p: &Path, n: &str| {
            std::fs::create_dir_all(p).unwrap();
            std::fs::write(p.join(format!("{n}.togeda")), b"x").unwrap();
        };
        mk(&root.path().join("Song A"), "Song A");
        mk(&root.path().join("Song A/Alternatives/Faster"), "Faster");
        mk(&root.path().join("Song B"), "Song B");
        std::fs::create_dir_all(root.path().join("Not a project")).unwrap();
        let list = Library::scan_projects(root.path());
        assert_eq!(list.len(), 2);
        let a = list.iter().find(|p| p.name == "Song A").unwrap();
        assert_eq!(a.alternatives.len(), 1);
        assert_eq!(a.alternatives[0].name, "Faster");
    }
}
