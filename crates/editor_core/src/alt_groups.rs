//! A project that still has alternatives gets them as groups when it opens (`project::alt_groups`, Leo 2026-12-07):
//! before the window reads it, so the engine and the editor read the grouped project. An old alternative's own file
//! opens its Main. The info bar says what happened once the project connects (`repair::note`).
use crate::session::find_togeda;
use project::alt::{main_dir_of, main_file_in};
use project::alt_groups::{has_alternatives, line, to_groups};
use std::path::{Path, PathBuf};

/// The project file to open for `p` (a .togeda or its folder): its Main's when `p` is an old alternative's, with the
/// alternatives made into groups first. `p` itself when it isn't a project file.
pub fn on_open(p: &Path, user: &str) -> PathBuf {
    let Ok(f) = find_togeda(p) else { return p.to_path_buf() };
    let folder = f.parent().unwrap_or(Path::new("")).to_path_buf();
    let main = main_dir_of(&folder);
    let file = if main != folder { main_file_in(&main).unwrap_or(f) } else { f };
    if has_alternatives(&main) {
        match to_groups(&file, user) {
            Ok(Some(g)) => crate::repair::note(&file, line(&g)),
            Ok(None) => {}
            Err(e) => { let l = format!("The project's alternatives couldn't become groups: {e}"); eprintln!("{l}"); crate::repair::note(&file, l); }
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;
    use crate::fixture::make_project;

    /// An alternative made the old way: a copy of the project inside `<Main>/Alternatives/<name>/`.
    fn old_alt(main_file: &Path, name: &str, edit: impl FnOnce(&mut EditDoc)) -> PathBuf {
        let (_, file) = project::alt::new_alternative(main_file, name).unwrap();
        let mut d = EditDoc::open(&file, "t").unwrap();
        edit(&mut d);
        d.dirty = true;
        d.save().unwrap();
        file
    }

    #[test]
    fn alternatives_become_inactive_groups_beside_main_and_nothing_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let main_file = make_project(dir.path(), "Demo").unwrap().togeda;
        let main_tracks = EditDoc::open(&main_file, "t").unwrap().song().tracks.iter().filter(|t| project::edit::holds_clips(Some(t))).count();
        let cut = old_alt(&main_file, "Claude cut", |d| { let v = d.song().clips[0].id.clone(); d.ed.tx("Delete", |e| e.soft_delete(&[v])); });
        let fast = old_alt(&main_file, "Fast", |d| { d.ed.tx("Tempo", |e| e.set_tempo(140.0, 0.0)); });
        // Opening the alternative's own file opens the Main, grouped.
        let opened = on_open(&cut, "t");
        assert_eq!(opened, main_file);
        let doc = EditDoc::open(&main_file, "t").unwrap();
        let song = doc.song();
        let groups: Vec<&project::types::Track> = song.tracks.iter().filter(|t| t.group && t.parent.is_none()).collect();
        let names: Vec<&str> = groups.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Main", "Claude cut", "Fast · 140 BPM"]);
        assert!(!groups[0].off && groups[1].off && groups[2].off, "only Main plays");
        assert!(!groups[0].closed && groups[1].closed);
        let inside = |g: &str| song.tracks.iter().filter(|t| t.parent.as_deref() == Some(g) && !t.group).count();
        assert_eq!((inside(&groups[0].id), inside(&groups[1].id), inside(&groups[2].id)), (main_tracks, main_tracks, main_tracks));
        // The project keeps Main's tempo; a version has it as it was; the old folder is kept whole.
        assert_eq!(song.bpm, 120.0);
        assert!(doc.versions.iter().any(|v| v.name.as_deref() == Some(project::alt_groups::VERSION_NAME)));
        assert!(!main_file.parent().unwrap().join("Alternatives").exists());
        let kept = project::alt_groups::kept_dir(main_file.parent().unwrap());
        assert!(kept.join("Claude cut/Claude cut.togeda").is_file() && kept.join("Fast/Fast.togeda").is_file());
        assert!(fast.parent().is_some_and(|p| !p.exists()));
        // Said once in the info bar; opening again changes nothing.
        assert!(crate::repair::take_notes(&main_file).iter().any(|l| l.contains("alternatives are groups now")));
        let before = std::fs::read(&main_file).unwrap();
        assert_eq!(on_open(&main_file, "t"), main_file);
        assert_eq!(std::fs::read(&main_file).unwrap(), before);
        // A kept alternative opens as a project of its own (nothing to group there).
        assert_eq!(on_open(&kept.join("Fast"), "t"), kept.join("Fast/Fast.togeda"));
    }
}
