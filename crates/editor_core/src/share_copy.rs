//! After Put Online without "Include history" (a clean copy): the window moves to the online copy, as the web does
//! (web/src/arrange/shareCopy.ts). The copy becomes a project on this Mac under the project's own name and folder
//! name, holding the copy's song and comments with the online id and the audio it plays; what was here stays as
//! "<Name> (before sharing)". `place` does the files; the app notes the rest in its state (`listed_before`).
use crate::edit::EditDoc;
use crate::share::{played_audio, Clean};
use crate::trackcopy::{audio_dirs, copy_files};
use anyhow::{anyhow, Result};
use project::edit::{Editor, Env};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The project's name once its clean copy is shared (shareCopy.ts beforeSharing).
pub fn before_sharing(name: &str) -> String { format!("{name} (before sharing)") }

/// What `place` made.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The online copy's project file, in its folder, which has the project's folder name.
    pub file: PathBuf,
    pub folder: PathBuf,
    /// The original's file now, and its name in the projects list.
    pub before_file: PathBuf,
    pub before_name: String,
    /// Audio files the copy plays that weren't found on this Mac.
    pub missing: usize,
}

impl Placed {
    /// The line after the window moved to the copy (`online`: `Online::line`).
    pub fn line(&self, online: &str) -> String {
        let mut s = format!("{online} This window now has the online copy; “{}” stays on this Mac.", self.before_name);
        match self.missing {
            0 => {}
            1 => s += " 1 audio file the copy plays wasn't found in this Mac's Audio Files.",
            n => s += &format!(" {n} audio files the copy plays weren't found in this Mac's Audio Files."),
        }
        s
    }
    /// Without the app shell the window can't move: where the copy is.
    pub fn where_line(&self, online: &str) -> String {
        format!("{online} Its copy is in {}; open it with File › Open…. The original stays in “{}”.", self.folder.display(), self.before_name)
    }
}

fn free_dir(root: &Path, base: &str) -> PathBuf {
    (1..).map(|k| root.join(if k == 1 { base.to_string() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name")
}

/// The copy written aside (`stage`), ready to take the project's place (`swap`).
#[derive(Debug)]
pub struct Staged {
    stage: PathBuf,
    old_file: PathBuf,
    name: String,
    missing: usize,
    /// The file is in its own project folder (`<Name>/<Name>.togeda`), which the copy takes over; else the copy gets
    /// a folder of its own beside the file and nothing of the original moves.
    own: bool,
}

impl Staged {
    /// Throws the copy away (it never took the project's place).
    pub fn discard(self) { let _ = std::fs::remove_dir_all(&self.stage); }
}

/// Whether `file` sits in a project folder named like it (a file opened from anywhere else, such as the Desktop, is
/// not: that folder must never be renamed).
fn own_folder(file: &Path) -> bool {
    file.parent().and_then(|d| d.file_name()).is_some_and(|d| file.file_stem() == Some(d))
}

/// Makes the online copy a project on this Mac and renames the original (`orig`, the window's document) to
/// "<Name> (before sharing)". The copy is written first, aside; the original is renamed only then, and each step
/// that fails puts back what it moved, so an error leaves the original as it was. `orig` follows its new place.
pub fn place(orig: &mut EditDoc, copy: &Clean, online: &str, user: &str) -> Result<Placed> {
    let st = stage(&orig.path, &orig.name, orig.plugin_states(), copy, online, user)?;
    swap(orig, st)
}

/// Step 1 of `place`, which reads and copies the audio, so it can run off the window's thread: the copy in a hidden
/// folder beside the project's (`file`, `name`: the original's file and name; `plugins`: its plug-in settings).
pub fn stage(file: &Path, name: &str, plugins: &BTreeMap<String, Vec<u8>>, copy: &Clean, online: &str, user: &str) -> Result<Staged> {
    let Some(song) = &copy.song else { return Err(anyhow!("There is no copy to open.")) };
    let old_folder = file.parent().ok_or_else(|| anyhow!("The project has no folder."))?;
    let root = old_folder.parent().ok_or_else(|| anyhow!("The project's folder has no place to put the copy."))?;
    if old_folder.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "Alternatives") { return Err(anyhow!("An alternative stays on this Mac.")); }
    let own = own_folder(file);
    let (root, old_name) = if own {
        (root, old_folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
    } else {
        (old_folder, file.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
    };
    let stage = root.join(format!(".sharing-{online}"));
    let _ = std::fs::remove_dir_all(&stage);
    let made = (|| -> Result<usize> {
        for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(stage.join(sub))?; }
        let mut ed = Editor::new(song.fork(), copy.comments.as_ref().map(|c| c.fork()), user, Env::real());
        let s = ed.song();
        let plugins: BTreeMap<String, Vec<u8>> = s.main.iter().chain(s.returns.iter()).chain(s.tracks.iter()).flat_map(|t| t.fx.iter())
            .filter_map(|f| f.state_hash.as_ref()).filter_map(|h| plugins.get(h).map(|b| (h.clone(), b.clone()))).collect();
        let at = ed.now();
        ed.save(&stage.join(format!("{old_name}.togeda")), Some(online), name, at, plugins, vec![])?;
        let mut blobs: Vec<String> = played_audio(song).into_iter().collect();
        for k in song.get_map("files").keys() { let k = k.to_string(); if !blobs.contains(&k) { blobs.push(k); } }
        Ok(copy_files(&audio_dirs(file), &blobs, &stage)?.1)
    })();
    match made {
        Ok(missing) => Ok(Staged { stage, old_file: file.to_path_buf(), name: name.to_string(), missing, own }),
        Err(e) => { let _ = std::fs::remove_dir_all(&stage); Err(anyhow!("Couldn't make the copy on this Mac: {e} “{name}” is as it was.")) }
    }
}

/// Steps 2 and 3 of `place`, on the window's thread: the original steps aside and the staged copy takes its place.
/// If the window's project moved meanwhile, nothing moves.
pub fn swap(orig: &mut EditDoc, st: Staged) -> Result<Placed> {
    let Staged { stage, old_file, name, missing, own } = st;
    if orig.path != old_file {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(anyhow!("The project moved while its copy was made; the copy wasn't opened."));
    }
    if !own {
        // Not in a project folder of its own: the copy goes into a new folder beside the file, the original stays.
        if let Err(e) = orig.flush() { let _ = std::fs::remove_dir_all(&stage); return Err(anyhow!("Couldn't save the project first: {e}")); }
        let folder_of = old_file.parent().ok_or_else(|| anyhow!("The project has no folder."))?;
        let stem = old_file.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = free_dir(folder_of, &stem);
        if let Err(e) = std::fs::rename(&stage, &folder) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(anyhow!("Couldn't put the copy in place: {e} “{name}” is as it was."));
        }
        return Ok(Placed { file: folder.join(format!("{stem}.togeda")), folder, before_file: old_file, before_name: name, missing });
    }
    let old_folder = old_file.parent().ok_or_else(|| anyhow!("The project has no folder."))?.to_path_buf();
    let root = old_folder.parent().ok_or_else(|| anyhow!("The project's folder has no place to put the copy."))?.to_path_buf();
    let old_name = old_folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let before_name = before_sharing(&name);
    if let Err(e) = orig.flush() { let _ = std::fs::remove_dir_all(&stage); return Err(anyhow!("Couldn't save the project first: {e}")); }

    // 2. The original steps aside.
    let before_folder = free_dir(&root, &before_sharing(&old_name));
    let before_stem = before_folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let before_file = before_folder.join(format!("{before_stem}.togeda"));
    // Puts the original back; if a rename fails, the window keeps the path that is really on disk and the error says
    // where the project is.
    let undo = |orig: &mut EditDoc, moved_file: bool| -> String {
        let at_before = before_folder.join(old_file.file_name().unwrap_or_default());
        if moved_file {
            if let Err(e) = std::fs::rename(&before_file, &at_before) {
                return format!(" Putting it back failed too ({e}): it is in “{}”; the online copy is in “{}”.", before_file.display(), stage.display());
            }
        }
        if let Err(e) = std::fs::rename(&before_folder, &old_folder) {
            orig.path = at_before.clone();
            return format!(" Putting it back failed too ({e}): it is in “{}”; the online copy is in “{}”.", before_folder.display(), stage.display());
        }
        orig.path = old_file.clone();
        orig.name = name.clone();
        let _ = std::fs::remove_dir_all(&stage);
        " It is as it was.".into()
    };
    if let Err(e) = std::fs::rename(&old_folder, &before_folder) { let _ = std::fs::remove_dir_all(&stage); return Err(anyhow!("Couldn't rename “{name}” on this Mac: {e} It is as it was.")); }
    let moved = before_folder.join(old_file.file_name().unwrap_or_default());
    if let Err(e) = std::fs::rename(&moved, &before_file) { let w = undo(orig, false); return Err(anyhow!("Couldn't rename “{name}” on this Mac: {e}{w}")); }
    orig.path = before_file.clone();
    orig.name = before_name.clone();
    orig.dirty = true;
    if let Err(e) = orig.save() { let w = undo(orig, true); return Err(anyhow!("Couldn't rename “{name}” on this Mac: {e}{w}")); }

    // 3. The copy takes the project's place.
    if let Err(e) = std::fs::rename(&stage, &old_folder) {
        // The copy is complete beside it, but without its place the window can't move: put the original back.
        let w = undo(orig, true);
        orig.dirty = true;
        let _ = orig.save();
        return Err(anyhow!("Couldn't put the copy in place: {e}{w}"));
    }
    Ok(Placed { file: old_folder.join(format!("{old_name}.togeda")), folder: old_folder, before_file, before_name, missing })
}

/// The projects list (`share::LOCAL_KEY`) with the original listed as "<Name> (before sharing)", shared as `copy`
/// (web setLocalProject), and the copy not listed: it's online. None when `project` isn't in the list.
pub fn listed_before(text: Option<&str>, project: &str, before_name: &str, copy: &str) -> Option<String> {
    let mut list: Vec<Value> = serde_json::from_str(text?).ok()?;
    let mut found = false;
    for p in list.iter_mut().filter(|p| p.get("id").and_then(Value::as_str) == Some(project)) {
        p["name"] = json!(before_name);
        p["sharedAs"] = json!(copy);
        found = true;
    }
    list.retain(|p| p.get("id").and_then(Value::as_str) != Some(copy));
    found.then(|| Value::Array(list).to_string())
}

/// Notes the move in the app's projects list (`listed_before`).
pub async fn note_in_app(client: &applink::Client, project: &str, p: &Placed, copy: &str) {
    let Ok(state) = client.app_state().await else { return }; // a failed read never replaces the list
    if let Some(list) = listed_before(state.get(crate::share::LOCAL_KEY).map(String::as_str), project, &p.before_name, copy) {
        let _ = client.app_state_set(crate::share::LOCAL_KEY, Some(list)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share::{clean_comments, clean_song};
    use loro::LoroDoc;

    fn open(dir: &Path) -> EditDoc {
        let f = crate::fixture::make_project(dir, "Demo").unwrap().togeda;
        EditDoc::open(&f, "t").unwrap()
    }
    fn clean(d: &EditDoc) -> Clean {
        let (song, ids) = clean_song(&d.ed.doc, |_| true).unwrap();
        let comments = clean_comments(&d.ed.comments.clone().unwrap_or_else(LoroDoc::new), &ids, "me", |_| None).unwrap();
        Clean { song: Some(song), comments: Some(comments) }
    }
    const ID: &str = "11111111-2222-4333-8444-555555555555";

    #[test]
    fn the_copy_takes_the_folder_and_the_original_steps_aside() {
        let dir = tempfile::tempdir().unwrap();
        let mut orig = open(dir.path());
        let before = orig.song().tracks.len();
        let c = clean(&orig);
        let placed = place(&mut orig, &c, ID, "t").unwrap();
        assert_eq!(placed.folder, dir.path().join("Demo"));
        assert_eq!(placed.file, dir.path().join("Demo/Demo.togeda"));
        assert_eq!(placed.before_file, dir.path().join("Demo (before sharing)/Demo (before sharing).togeda"));
        assert_eq!(placed.before_name, "Demo (before sharing)");
        assert_eq!(placed.line("The project is online."), "The project is online. This window now has the online copy; “Demo (before sharing)” stays on this Mac.");
        // The copy opens with the online id and the project's name and tracks.
        let copy = EditDoc::open(&placed.file, "t").unwrap();
        assert_eq!((copy.project_id(), copy.name.as_str()), (Some(ID), "Demo"));
        assert_eq!(copy.song().tracks.len(), before);
        assert!(placed.folder.join("Audio Files").is_dir());
        // The original keeps its id, has its new name, and the open document follows it.
        let kept = EditDoc::open(&placed.before_file, "t").unwrap();
        assert_eq!(kept.name, "Demo (before sharing)");
        assert_ne!(kept.project_id(), Some(ID));
        assert_eq!((orig.path.clone(), orig.name.clone()), (placed.before_file.clone(), "Demo (before sharing)".to_string()));
        assert!(!dir.path().join(".sharing-11111111-2222-4333-8444-555555555555").exists());
    }

    #[test]
    fn a_project_outside_its_own_folder_leaves_that_folder_alone() {
        let dir = tempfile::tempdir().unwrap();
        let first = open(dir.path());
        let desk = dir.path().join("Desktop");
        std::fs::create_dir_all(&desk).unwrap();
        std::fs::write(desk.join("notes.txt"), "mine").unwrap();
        std::fs::copy(&first.path, desk.join("Song.togeda")).unwrap();
        let mut orig = EditDoc::open(&desk.join("Song.togeda"), "t").unwrap();
        let c = clean(&orig);
        let placed = place(&mut orig, &c, ID, "t").unwrap();
        // The Desktop keeps its name and files; the copy gets its own folder there and the original doesn't move.
        assert!(desk.join("notes.txt").is_file() && desk.join("Song.togeda").is_file());
        assert_eq!(placed.file, desk.join("Song/Song.togeda"));
        assert_eq!((placed.before_file.clone(), orig.path.clone()), (desk.join("Song.togeda"), desk.join("Song.togeda")));
        assert_eq!(EditDoc::open(&placed.file, "t").unwrap().project_id(), Some(ID));
    }

    #[test]
    fn a_second_share_finds_a_free_name_for_the_original() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Demo (before sharing)")).unwrap();
        let mut orig = open(dir.path());
        let c = clean(&orig);
        let placed = place(&mut orig, &c, ID, "t").unwrap();
        assert_eq!(placed.before_file, dir.path().join("Demo (before sharing) 2/Demo (before sharing) 2.togeda"));
        assert!(EditDoc::open(&placed.before_file, "t").is_ok());
    }

    #[test]
    fn a_failure_leaves_the_original_where_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let mut orig = open(dir.path());
        let file = orig.path.clone();
        // No copy to place: nothing moves.
        assert!(place(&mut orig, &Clean::default(), ID, "t").is_err());
        assert_eq!(orig.path, file);
        assert!(file.exists());
    }

    #[test]
    fn the_list_names_the_original_and_drops_the_copy() {
        let list = json!([{ "id": "a", "name": "Demo", "at": 1 }, { "id": "b", "name": "Demo", "at": 2 }]).to_string();
        let got: Value = serde_json::from_str(&listed_before(Some(&list), "a", "Demo (before sharing)", "b").unwrap()).unwrap();
        assert_eq!(got, json!([{ "id": "a", "name": "Demo (before sharing)", "at": 1, "sharedAs": "b" }]));
        assert!(listed_before(Some(&list), "zzz", "x", "b").is_none());
        assert!(listed_before(None, "a", "x", "b").is_none());
    }
}
