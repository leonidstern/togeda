//! Templates (File › Save as Template…, File › New from Template ▸): a project's setup kept to start new projects
//! from: its tracks, groups and returns with their plug-ins and the plug-ins' settings, racks, sends, routing, faders,
//! Main's level and plug-ins, tempo and signature. No clips or audio unless asked. Kept in `<projects root>/Templates`
//! (~/Music/Togeda/Templates) as `<name>.togeda`; one with its audio is a folder `<name>/` holding `<name>.togeda` and
//! its Audio Files. One template can be the default: File › New Project then starts from it.
//!
//! A project made from a template gets its own new history (a fresh start, so it never shares a start with the
//! template or another project made from it: Bring In tells projects apart by their start) and a new id.
use crate::trackcopy::{copy_files, folder_name};
use anyhow::{anyhow, bail, Result};
use loro::LoroDoc;
use project::edit::{Editor, Env};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The folder templates live in, next to the projects.
pub fn dir(root: &Path) -> PathBuf { root.join("Templates") }

/// One template on this Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub name: String,
    pub file: PathBuf,
    /// It brings audio (a folder with Audio Files).
    pub audio: bool,
}

/// The templates in `root`'s Templates folder, by name.
pub fn list(root: &Path) -> Vec<Template> {
    let Ok(rd) = std::fs::read_dir(dir(root)) else { return vec![] };
    let mut out = vec![];
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') { continue; }
        if p.is_file() && p.extension().is_some_and(|x| x == "togeda") {
            out.push(Template { name, file: p, audio: false });
        } else if p.is_dir() {
            let f = p.join(format!("{name}.togeda"));
            if f.is_file() { out.push(Template { name, file: f, audio: true }); }
        }
    }
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

/// Save as Template…: `src` (a project's .togeda) as the template `name`, replacing one of that name. `audio` keeps
/// the clips and copies their audio from `audio_dirs`; `sections` keeps the sections. Returns the template's file.
pub fn save_as(src: &Path, audio_dirs: &[PathBuf], name: &str, root: &Path, audio: bool, sections: bool) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() { bail!("Give the template a name."); }
    let base = folder_name(name);
    let dir = dir(root);
    std::fs::create_dir_all(&dir)?;
    let (plain, folder) = (dir.join(format!("{base}.togeda")), dir.join(&base));
    let from = Editor::open(src, "template", Env::real())?;
    let parts = project::read_parts(src)?;
    let mut ed = fresh(name)?;
    ed.make_template_from(&from, audio, sections);
    // Write next to it first, then swap, so a failed save leaves the old template.
    let tmp = dir.join(format!(".{base}.saving"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let made = (|| -> Result<()> {
        let file = tmp.join(format!("{base}.togeda"));
        let at = ed.now();
        ed.save(&file, Some(&project::util::uuid_v4()), name, at, parts.plugins.clone(), vec![])?;
        if audio {
            let blobs = blobs_of(&ed);
            let (_, missing) = copy_files(audio_dirs, &blobs, &tmp)?;
            if missing > 0 { bail!("{missing} of the project's audio files aren't on this Mac yet."); }
        }
        Ok(())
    })();
    if let Err(e) = made { let _ = std::fs::remove_dir_all(&tmp); return Err(e); }
    let _ = std::fs::remove_file(&plain);
    let _ = std::fs::remove_dir_all(&folder);
    let out = if audio {
        std::fs::rename(&tmp, &folder)?;
        folder.join(format!("{base}.togeda"))
    } else {
        std::fs::rename(tmp.join(format!("{base}.togeda")), &plain)?;
        let _ = std::fs::remove_dir_all(&tmp);
        plain
    };
    Ok(out)
}

/// The audio the clips play.
fn blobs_of(ed: &Editor) -> Vec<String> {
    let mut v: Vec<String> = ed.song().clips.iter().filter_map(|c| c.blob.clone()).collect();
    v.sort();
    v.dedup();
    v
}

/// An empty project named `name` with no tracks yet (the template's go in).
fn fresh(name: &str) -> Result<Editor> {
    let doc = LoroDoc::new();
    project::edit::genesis(&doc, name, true)?;
    Ok(Editor::new(doc, None, "", Env::real()))
}

/// New from Template: a new project in `root` from the template file `template`, named `name` (None: "Untitled",
/// " 2" and on). Its own history and id, the template's plug-in settings, and its audio when it has some. Returns
/// the new project's .togeda.
pub fn new_from(template: &Path, root: &Path, name: Option<&str>) -> Result<PathBuf> {
    if !template.is_file() { return Err(anyhow!("The template {} is gone.", template.display())); }
    let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => { if root.join(folder_name(n)).exists() { bail!("“{n}” already exists in {}.", root.display()); } n.to_string() }
        None => crate::projects::free_name(root, crate::projects::DEFAULT_NAME),
    };
    let folder = root.join(folder_name(&name));
    let made = (|| -> Result<PathBuf> {
        for sub in ["Audio Files", "Bounced Files", "Backups"] { std::fs::create_dir_all(folder.join(sub))?; }
        let src = Editor::open(template, "template", Env::real())?;
        let parts = project::read_parts(template)?;
        let mut ed = fresh(&name)?;
        // Clips (and their audio) come only when the template kept them.
        let with_audio = !src.song().clips.is_empty();
        ed.make_template_from(&src, with_audio, true);
        if with_audio {
            let blobs = blobs_of(&ed);
            let from = template.parent().map(|p| vec![p.join("Audio Files")]).unwrap_or_default();
            copy_files(&from, &blobs, &folder)?;
        }
        let file = folder.join(format!("{}.togeda", folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        let at = ed.now();
        let plugins: BTreeMap<String, Vec<u8>> = parts.plugins;
        ed.save(&file, Some(&project::util::uuid_v4()), &name, at, plugins, vec![])?;
        Ok(file)
    })();
    if made.is_err() { let _ = std::fs::remove_dir_all(&folder); }
    made
}

const PREF: &str = "defaultTemplate";

/// The default template (Set as Default), while its file is still there.
pub fn default_template() -> Option<PathBuf> {
    crate::prefs::get(PREF).and_then(|v| v.as_str().map(PathBuf::from)).filter(|p| p.is_file())
}
/// Set as Default / No Default Template.
pub fn set_default(t: Option<&Path>) {
    crate::prefs::set(PREF, t.map_or(serde_json::Value::Null, |p| serde_json::Value::from(p.to_string_lossy().to_string())));
}

/// File › New Project: from the default template when there is one, else the empty project.
pub fn create_new(root: &Path) -> Result<PathBuf> { create_from(root, default_template().as_deref()) }

/// A new project from `template`, else the empty one.
pub fn create_from(root: &Path, template: Option<&Path>) -> Result<PathBuf> {
    match template {
        Some(t) => new_from(&t, root, None),
        None => crate::projects::create(root, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::edit::NewFx;

    #[test]
    fn a_template_keeps_plug_ins_and_returns_but_no_clips() {
        let dir = tempfile::tempdir().unwrap();
        let fx = crate::projects::create(dir.path(), Some("Song")).unwrap();
        // A plug-in on a track, a return with one, and one on Main, with a saved setting.
        {
            let mut ed = Editor::open(&fx, "t", Env::real()).unwrap();
            let s = ed.song();
            let bass = s.tracks.iter().find(|t| t.name == "Audio 1").unwrap().id.clone();
            let main = s.main.as_ref().unwrap().id.clone();
            ed.add_fx(&bass, &NewFx { key: "a1".into(), plugin: "AU:EQ".into(), name: "AUNBandEQ".into(), ..Default::default() }, true);
            let ret = ed.add_return("Verb").unwrap();
            ed.add_fx(&ret, &NewFx { key: "r1".into(), plugin: "AU:Verb".into(), name: "AUReverb2".into(), ..Default::default() }, true);
            ed.add_fx(&main, &NewFx { key: "m1".into(), plugin: "AU:Lim".into(), name: "AUPeakLimiter".into(), ..Default::default() }, true);
            ed.set_tempo(97.0, 0.0);
            ed.commit();
            let parts = project::read_parts(&fx).unwrap();
            let mut plugins = parts.plugins.clone();
            plugins.insert("ab".repeat(32), b"state".to_vec());
            let at = ed.now();
            ed.save(&fx, parts.project.as_deref(), "Song", at, plugins, vec![]).unwrap();
        }
        let root = dir.path().join("Projects");
        std::fs::create_dir_all(&root).unwrap();
        let t = save_as(&fx, &[], "Band", &root, false, false).unwrap();
        assert_eq!(t, root.join("Templates/Band.togeda"));
        assert_eq!(list(&root), vec![Template { name: "Band".into(), file: t.clone(), audio: false }]);
        let ts = Editor::open(&t, "t", Env::real()).unwrap().song();
        assert!(ts.clips.is_empty() && ts.files.iter().all(|f| f.deleted), "no clips or audio");
        assert_eq!(ts.bpm.round(), 97.0);
        assert!(ts.tracks.iter().any(|t| t.name == "Audio 1" && t.fx.iter().any(|f| f.name == "AUNBandEQ")));
        assert_eq!(ts.tracks.iter().filter(|t| t.name.starts_with("Audio")).count(), 1, "the genesis track goes");
        assert!(ts.returns.iter().any(|r| r.name == "Verb" && r.fx.len() == 1));
        assert_eq!(ts.main.as_ref().unwrap().fx.len(), 1);
        assert_eq!(project::read_parts(&t).unwrap().plugins.get(&"ab".repeat(32)).map(Vec::as_slice), Some(&b"state"[..]));

        // A project from it: the same setup, its own id and history.
        let p = new_from(&t, &root, Some("Next Song")).unwrap();
        assert_eq!(p, root.join("Next Song/Next Song.togeda"));
        let (pp, tp) = (project::read_parts(&p).unwrap(), project::read_parts(&t).unwrap());
        assert_ne!(pp.project, tp.project);
        let ps = Editor::open(&p, "t", Env::real()).unwrap();
        let song = ps.song();
        assert_eq!(song.tracks.iter().filter(|t| !t.fx.is_empty()).count(), 1);
        assert!(song.returns.iter().any(|r| r.name == "Verb" && r.fx.len() == 1));
        assert_eq!(song.main.as_ref().unwrap().fx.len(), 1);
        assert!(pp.plugins.contains_key(&"ab".repeat(32)));
        // A fresh start: none of the template's changes are in its history.
        let td = Editor::open(&t, "t", Env::real()).unwrap();
        for (peer, _) in td.doc.oplog_vv().iter() { assert_eq!(ps.doc.oplog_vv().get(peer), None, "shares the template's peer {peer}"); }

        // The default: New Project starts from it, else the empty project.
        let n = create_from(&root, Some(&t)).unwrap();
        assert!(Editor::open(&n, "t", Env::real()).unwrap().song().returns.iter().any(|r| r.name == "Verb"));
        let n = create_from(&root, None).unwrap();
        assert!(Editor::open(&n, "t", Env::real()).unwrap().song().tracks.iter().any(|t| t.name == "Audio 1"));
    }

    #[test]
    fn a_template_with_audio_brings_its_clips() {
        let dir = tempfile::tempdir().unwrap();
        let f = crate::fixture::make_project(dir.path(), "Song").unwrap();
        let root = dir.path().join("Projects");
        std::fs::create_dir_all(&root).unwrap();
        let t = save_as(&f.togeda, &crate::trackcopy::audio_dirs(&f.togeda), "Kit", &root, true, true).unwrap();
        assert_eq!(t, root.join("Templates/Kit/Kit.togeda"));
        assert!(list(&root)[0].audio);
        let p = new_from(&t, &root, None).unwrap();
        let song = Editor::open(&p, "t", Env::real()).unwrap().song();
        assert!(!song.clips.is_empty());
        let n = std::fs::read_dir(p.parent().unwrap().join("Audio Files")).unwrap().count();
        assert_eq!(n, 2);
    }
}
