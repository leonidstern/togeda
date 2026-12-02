//! Project alternatives (web arrange/alternatives.ts and main.tsx altItems, newAlternative, useAsMain, renameAlternative,
//! deleteAlternative; Logic's word): a variant of a project lives inside its folder as
//! `<Main folder>/Alternatives/<name>/<name>.togeda`, sharing the Main's Audio Files. The file side is
//! `project::alt` (the `togeda alt` CLI uses it too); this module is what the editor needs on top of it: the list for
//! the window's open project, and the actions on the open document. Every function returns Err with a sentence the
//! window can say.
use crate::edit::EditDoc;
use anyhow::{anyhow, Result};
use project::alt::{alternatives_in, main_dir_of, main_file_in, new_alternative, note_of, rename_alternative};
use project::file::read_parts;
use project::edit::{Editor, Env};
use std::path::{Path, PathBuf};

/// One line of File › Alternatives: Main, then each alternative, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub name: String, pub file: PathBuf, pub main: bool, pub current: bool }

fn same(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

/// The folder an open project's file is in, its Main's folder, and the alternative's name when it is one.
fn place(file: &Path) -> (PathBuf, PathBuf, Option<String>) {
    let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
    let main = main_dir_of(&dir);
    let alt = (main != dir).then(|| note_of(&dir).map_or_else(|| dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), |n| n.name));
    (dir, main, alt)
}

/// Is `file` an alternative of another project (rather than a Main)?
pub fn is_alternative(file: &Path) -> bool { place(file).2.is_some() }

/// The open project's name in the Alternatives list: "Main" or the alternative's name.
pub fn current_name(file: &Path) -> String { place(file).2.unwrap_or_else(|| "Main".into()) }

/// A tab's name: the project's name, then the alternative's when the tab holds one ("o11 Spot · V6 120 garage"), so
/// two tabs of one project read apart.
pub fn tab_name(project: &str, file: &Path) -> String {
    match place(file).2 {
        Some(alt) if !alt.is_empty() && alt != project => format!("{project} · {alt}"),
        _ => project.to_string(),
    }
}

/// Main and the project's alternatives, the open one marked.
pub fn list(file: &Path) -> Vec<Entry> {
    let (_, main, alt) = place(file);
    let mut out = vec![];
    if let Ok(m) = main_file_in(&main) { out.push(Entry { name: "Main".into(), current: alt.is_none(), file: m, main: true }); }
    for a in alternatives_in(&main) { out.push(Entry { current: same(&a.file, file), name: a.name, file: a.file, main: false }); }
    out
}

/// A name no alternative has ("Claude cut 2"); what New Alternative offers to start with.
pub fn free_name(file: &Path, want: &str) -> String { project::alt::free_name(&place(file).1, want) }

/// New Alternative…: the project as it is now (saved first) as a new alternative with its history and comments.
/// Returns its name and file; the one you were in stays as it was.
pub fn create(doc: &mut EditDoc, want: &str) -> Result<(String, PathBuf)> {
    if want.trim().is_empty() { return Err(anyhow!("Give the alternative a name.")); }
    doc.flush()?;
    new_alternative(&doc.path, want.trim())
}

/// Rename Alternative…: its folder and file take the new name (a free one: "Take 2" when "Take" is used). The open
/// document follows its file. Returns the new name.
pub fn rename(doc: &mut EditDoc, want: &str) -> Result<String> {
    let (_, main, alt) = place(&doc.path);
    let Some(from) = alt else { return Err(anyhow!("Main keeps the project's name; rename an alternative.")) };
    if want.trim().is_empty() { return Err(anyhow!("Give the alternative a name.")); }
    doc.flush()?;
    let name = rename_alternative(&main_file_in(&main)?, &from, want.trim(), &|_| false)?;
    doc.path = main.join("Alternatives").join(&name).join(format!("{name}.togeda"));
    doc.name = name.clone();
    doc.dirty = true;
    doc.save()?;
    Ok(name)
}

/// Where Delete Alternative… puts a folder: Alternatives/.Trash (hidden from the list, nothing is erased).
pub fn trash_dir(main: &Path) -> PathBuf { main.join("Alternatives").join(".Trash") }

/// Delete Alternative…: the open alternative's folder moves to the project's Alternatives/.Trash (put it back to
/// restore it). Returns the Main's file, which the window opens next.
pub fn delete(doc: &mut EditDoc) -> Result<PathBuf> {
    let (dir, main, alt) = place(&doc.path);
    let Some(name) = alt else { return Err(anyhow!("Main can't be deleted here.")) };
    doc.flush()?;
    let main_file = main_file_in(&main)?;
    let trash = trash_dir(&main);
    std::fs::create_dir_all(&trash)?;
    let base = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(name);
    let to = (1..).map(|k| trash.join(if k == 1 { base.clone() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name");
    std::fs::rename(&dir, &to)?;
    Ok(main_file)
}

/// What Use as Main did.
#[derive(Clone, Debug)]
pub struct Used { pub main_file: PathBuf, pub name: String, pub kept: String }

/// Use as Main: the Main becomes this alternative's project (written into the Main's file as new edits, so its history
/// stays), what the Main was is kept as the alternative "Main before <name>", and this alternative goes to the
/// project's Alternatives/.Trash. The window opens the Main next.
pub fn use_as_main(doc: &mut EditDoc, user: &str) -> Result<Used> {
    let (dir, main, alt) = place(&doc.path);
    let Some(name) = alt else { return Err(anyhow!("Open an alternative to use it as Main.")) };
    doc.flush()?;
    doc.ed.doc.commit();
    let main_file = main_file_in(&main)?;
    // What the Main is now stays as an alternative first.
    let (kept, _) = new_alternative(&main_file, &format!("Main before {name}"))?;
    let target = loro::LoroDoc::new();
    target.import(&doc.ed.doc.export(loro::ExportMode::Snapshot)?).map_err(|e| anyhow!("song: {e}"))?;
    let _lock = crate::lock::lock(&main_file)?;
    let parts = read_parts(&main_file)?;
    let mut ed = Editor::open(&main_file, user, Env::real())?;
    ed.tx(&format!("Use “{name}” as Main"), |e| e.apply_state(&target))?;
    let mut plugins = parts.plugins.clone();
    plugins.extend(doc.plugin_states().iter().map(|(k, v)| (k.clone(), v.clone())));
    let tmp = main_file.with_extension("togeda.tmp");
    let at = ed.now();
    ed.save(&tmp, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Main"), at, plugins, parts.versions)?;
    std::fs::rename(&tmp, &main_file)?;
    let trash = trash_dir(&main);
    std::fs::create_dir_all(&trash)?;
    let base = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.clone());
    let to = (1..).map(|k| trash.join(if k == 1 { base.clone() } else { format!("{base} {k}") })).find(|p| !p.exists()).expect("a free name");
    std::fs::rename(&dir, &to)?;
    Ok(Used { main_file, name: name.clone(), kept })
}

/// The sentence after Use as Main.
pub fn used_line(u: &Used) -> String { format!("“{}” is the Main now. What it was is the alternative “{}”.", u.name, u.kept) }

/// Where the playhead, the view and the loop stand, handed from one window to the next when Togeda opens another
/// alternative (the app opens one project a window): the same bar plays in each (web main.tsx switchProject's `spot`).
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub to: PathBuf,
    pub playhead: f64,
    pub x_beats: f64,
    pub y_px: f64,
    pub ppb: f64,
    pub playing: bool,
    /// The loop as `looping::Loop::to_json`.
    pub looped: serde_json::Value,
    /// Bring Tracks to Main…: the alternative whose tracks the next window offers.
    pub bring_from: Option<PathBuf>,
}

const KEY: &str = "alt-spot";

impl Spot {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "to": self.to, "playhead": self.playhead, "x": self.x_beats, "y": self.y_px, "ppb": self.ppb,
            "playing": self.playing, "loop": self.looped, "bring": self.bring_from })
    }
    fn from_json(v: &serde_json::Value) -> Option<Spot> {
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64());
        Some(Spot { to: PathBuf::from(v.get("to")?.as_str()?), playhead: f("playhead")?, x_beats: f("x")?, y_px: f("y")?, ppb: f("ppb")?,
            playing: v.get("playing").and_then(|x| x.as_bool()).unwrap_or(false), looped: v.get("loop").cloned().unwrap_or_default(),
            bring_from: v.get("bring").and_then(|x| x.as_str()).map(PathBuf::from) })
    }
    /// Kept for the next window, which opens `to`.
    pub fn hand_over(&self) { crate::prefs::set(KEY, self.to_json()); }
    /// What the last window handed over for `file`, once; anything meant for another project is dropped.
    pub fn take(file: &Path) -> Option<Spot> {
        let v = crate::prefs::get(KEY)?;
        if v.is_null() { return None; }
        crate::prefs::set(KEY, serde_json::Value::Null);
        Spot::from_json(&v).filter(|s| same(&s.to, file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::make_project;

    fn open() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = make_project(dir.path(), "Demo").unwrap().togeda;
        (dir, EditDoc::open(&file, "t").unwrap())
    }
    fn names(file: &Path) -> Vec<String> { list(file).into_iter().map(|e| e.name).collect() }

    #[test]
    fn a_new_alternative_is_a_copy_inside_the_folder_and_the_open_project_stays() {
        let (d, mut doc) = open();
        let tracks = doc.song().tracks.len();
        assert_eq!(names(&doc.path), ["Main"]);
        let (name, file) = create(&mut doc, "Claude cut").unwrap();
        assert_eq!(name, "Claude cut");
        assert_eq!(file, d.path().join("Demo/Alternatives/Claude cut/Claude cut.togeda"));
        assert!(file.exists());
        assert_eq!(names(&doc.path), ["Main", "Claude cut"]);
        assert!(list(&doc.path)[0].current && !list(&doc.path)[1].current, "the open project is still the Main");
        // It opens as its own project with the same tracks, and lists the same family.
        let alt = EditDoc::open(&file, "t").unwrap();
        assert_eq!(alt.song().tracks.len(), tracks);
        assert!(is_alternative(&file) && !is_alternative(&doc.path));
        assert_eq!(current_name(&file), "Claude cut");
        assert_eq!(tab_name("Demo", &file), "Demo · Claude cut", "two tabs of one project read apart");
        assert_eq!(tab_name("Demo", &doc.path), "Demo");
        assert!(list(&file).iter().any(|e| e.name == "Claude cut" && e.current));
        // A taken name gets a number; an empty one is refused.
        assert_eq!(create(&mut doc, "claude cut").unwrap().0, "claude cut 2");
        assert!(create(&mut doc, "  ").is_err());
        assert_eq!(free_name(&doc.path, "Claude cut"), "Claude cut 3");
    }

    #[test]
    fn rename_moves_the_folder_and_the_open_document_follows() {
        let (d, mut doc) = open();
        let (_, file) = create(&mut doc, "Take").unwrap();
        let mut alt = EditDoc::open(&file, "t").unwrap();
        assert!(rename(&mut doc, "Nope").is_err(), "Main isn't renamed here");
        assert_eq!(rename(&mut alt, "Better").unwrap(), "Better");
        assert_eq!(alt.path, d.path().join("Demo/Alternatives/Better/Better.togeda"));
        assert!(alt.path.exists() && !file.exists());
        assert_eq!(names(&alt.path), ["Main", "Better"]);
        assert_eq!(alt.name, "Better");
        // It saves to the new place.
        let again = EditDoc::open(&alt.path, "t").unwrap();
        assert_eq!(again.name, "Better");
    }

    #[test]
    fn delete_moves_the_folder_to_the_hidden_trash_and_keeps_it() {
        let (d, mut doc) = open();
        let (_, file) = create(&mut doc, "Take").unwrap();
        let mut alt = EditDoc::open(&file, "t").unwrap();
        assert!(delete(&mut doc).is_err());
        let main = delete(&mut alt).unwrap();
        assert_eq!(main, doc.path);
        assert!(!file.exists());
        assert!(d.path().join("Demo/Alternatives/.Trash/Take/Take.togeda").exists());
        assert_eq!(names(&doc.path), ["Main"], "the list skips the trash");
        // The same name again doesn't clash in the trash.
        let (_, f2) = create(&mut doc, "Take").unwrap();
        let mut alt2 = EditDoc::open(&f2, "t").unwrap();
        delete(&mut alt2).unwrap();
        assert!(d.path().join("Demo/Alternatives/.Trash/Take 2").exists());
    }

    #[test]
    fn use_as_main_writes_the_alternative_into_the_main_and_keeps_the_old_main() {
        let (d, mut doc) = open();
        let main_file = doc.path.clone();
        let clips0 = doc.song().clips.iter().filter(|c| !c.span.t.is_empty()).count();
        let (_, file) = create(&mut doc, "Cut").unwrap();
        let mut alt = EditDoc::open(&file, "t").unwrap();
        // The alternative loses a clip and gains a section; the Main meanwhile gains another section.
        let victim = alt.song().clips[0].id.clone();
        alt.ed.tx("Delete", |e| e.soft_delete(&[victim]));
        alt.ed.tx("Add Section", |e| { e.add_marker(0.0, "Alt"); });
        alt.dirty = true;
        doc.ed.tx("Add Section", |e| { e.add_marker(960.0 * 8.0, "Main only"); });
        doc.dirty = true;
        doc.save().unwrap();
        let used = use_as_main(&mut alt, "t").unwrap();
        assert_eq!(used.main_file, main_file);
        assert_eq!(used.kept, "Main before Cut");
        assert_eq!(used_line(&used), "“Cut” is the Main now. What it was is the alternative “Main before Cut”.");
        // The Main file now holds the alternative's state.
        let now = EditDoc::open(&main_file, "t").unwrap();
        assert_eq!(now.song().clips.iter().filter(|c| !c.span.t.is_empty()).count(), clips0 - 1);
        let marks: Vec<String> = now.song().markers.iter().map(|m| m.name.clone()).collect();
        assert!(marks.contains(&"Alt".to_string()) && !marks.contains(&"Main only".to_string()), "{marks:?}");
        // The old Main is an alternative; the used one is in the trash.
        assert_eq!(names(&main_file), ["Main", "Main before Cut"]);
        let before = list(&main_file).pop().unwrap();
        let old = EditDoc::open(&before.file, "t").unwrap();
        assert!(old.song().markers.iter().any(|m| m.name == "Main only"));
        assert_eq!(old.song().clips.iter().filter(|c| !c.span.t.is_empty()).count(), clips0);
        assert!(d.path().join("Demo/Alternatives/.Trash/Cut").exists());
        assert!(use_as_main(&mut doc, "t").is_err(), "the Main can't be used as Main");
    }

    #[test]
    fn the_spot_is_handed_over_once_and_only_to_its_project() {
        let s = Spot { to: PathBuf::from("/tmp/x/Main.togeda"), playhead: 12.5, x_beats: 4.0, y_px: 30.0, ppb: 16.0, playing: true, looped: serde_json::json!({"a": 1}), bring_from: Some("/tmp/x/alt.togeda".into()) };
        assert_eq!(Spot::from_json(&s.to_json()), Some(s.clone()));
        // `take` reads the person's prefs file: only the parts that need no disk are checked here.
        assert!(Spot::from_json(&serde_json::json!({ "to": "/a" })).is_none());
    }
}
