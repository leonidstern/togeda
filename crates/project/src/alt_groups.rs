//! Alternatives become groups (Leo 2026-12-07, "remove alternative tracks and use plain groups instead"): a project
//! that still has alternatives (`<Main>/Alternatives/<name>/<name>.togeda`, the old way of keeping variants) is made
//! into one project the first time it opens. Main's tracks go into a group "Main"; each alternative's tracks come in as
//! copies (`Editor::copy_tracks_from`, as Import Tracks: plug-ins with their settings, sends, automation, take lanes,
//! Session View clips) inside a group named after it, closed and Inactive, so only Main plays and the others load no
//! plug-ins until made Active. The project keeps Main's tempo, sections and Main track: a Bars track keeps its bars, a
//! Time track its time, and an alternative with another tempo says so in its group's name ("drums · 126 BPM").
//!
//! Nothing is lost: a version "Before alternatives became groups" is saved first, and the old Alternatives folder
//! moves whole (files, comments, history, backups) to `Backups/Alternatives`, where nothing opens or prunes it.
use crate::alt::{alternatives_in, main_file_in, Alt};
use crate::edit::trackcopy::CopyOpts;
use crate::edit::{holds_clips, map_of, Editor, Env};
use crate::file::read_parts;
use crate::types::LocalVersion;
use anyhow::{anyhow, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The version saved before the change.
pub const VERSION_NAME: &str = "Before alternatives became groups";
/// The group Main's own tracks go into.
pub const MAIN_GROUP: &str = "Main";

/// Where the old alternatives are kept once they are groups.
pub fn kept_dir(main: &Path) -> PathBuf { main.join("Backups").join("Alternatives") }

/// One alternative that became a group.
#[derive(Clone, Debug, PartialEq)]
pub struct Made { pub name: String, pub group: Option<String>, pub tracks: usize, pub bpm: Option<f64>, pub lost_sends: usize }

/// What the change did.
#[derive(Clone, Debug, PartialEq)]
pub struct Grouped { pub main_file: PathBuf, pub main_group: Option<String>, pub made: Vec<Made>, pub skipped: Vec<String>, pub kept: PathBuf }

/// Has the project in `main` (its folder) alternatives still to become groups?
pub fn has_alternatives(main: &Path) -> bool { !alternatives_in(main).is_empty() }

fn group_name(alt: &str, bpm: Option<f64>) -> String {
    match bpm { Some(b) => format!("{alt} · {} BPM", (b * 100.0).round() / 100.0), None => alt.to_string() }
}

/// The audio files an older alternative kept in its own folder, copied into Main's Audio Files when Main lacks them.
fn bring_audio(alt: &Alt, main: &Path) -> Result<()> {
    let own = alt.dir.join("Audio Files");
    let Ok(rd) = std::fs::read_dir(&own) else { return Ok(()) };
    let to = main.join("Audio Files");
    std::fs::create_dir_all(&to)?;
    for e in rd.flatten() {
        let n = e.file_name();
        if n.to_string_lossy().starts_with('.') || !e.path().is_file() { continue; }
        if !to.join(&n).exists() { std::fs::copy(e.path(), to.join(&n))?; }
    }
    Ok(())
}

/// Makes the alternatives of the project at `main_file` (its .togeda or folder) into groups of the Main, and moves
/// their folder to `Backups/Alternatives`. None when the project has none. `user` names the edits.
pub fn to_groups(main_file: &Path, user: &str) -> Result<Option<Grouped>> {
    let main_file = if main_file.is_dir() { main_file_in(main_file)? } else { main_file.to_path_buf() };
    let main = main_file.parent().ok_or_else(|| anyhow!("no folder"))?.to_path_buf();
    let alts = alternatives_in(&main);
    if alts.is_empty() { return Ok(None); }
    let _lock = crate::file::lock(&main_file, |_, l| format!("{} is being written by an agent; try again", l.display()))?;
    let parts = read_parts(&main_file)?;
    let mut ed = Editor::open(&main_file, user, Env::real())?;
    let mut plugins: BTreeMap<String, Vec<u8>> = parts.plugins.clone();
    let mut versions = parts.versions.clone();
    // The version first: the project exactly as it was.
    ed.commit();
    let at = ed.now();
    versions.push(LocalVersion { id: ed.new_id(), kind: "named".into(), name: Some(VERSION_NAME.into()), at, by: user.into(),
        vv: crate::edit::restore::vv_hex(&ed.doc), deleted: false, ed: None });

    let here = ed.song();
    let main_map = crate::edit::map_hash(map_of(&here));
    let top: Vec<String> = here.tracks.iter().filter(|t| t.parent.is_none() && !t.vca).map(|t| t.id.clone()).collect();
    let main_group = if top.iter().any(|id| here.tracks.iter().any(|t| t.id == *id && (holds_clips(Some(t)) || t.group))) {
        ed.tx("Alternatives as Groups", |e| e.group_tracks(&top, MAIN_GROUP, false))
    } else { None };
    let mut after = main_group.clone().or_else(|| ed.song().tracks.iter().filter(|t| t.parent.is_none()).last().map(|t| t.id.clone()));

    let (mut made, mut skipped) = (vec![], vec![]);
    for alt in &alts {
        let src = match Editor::open(&alt.file, "import", Env::real()) { Ok(s) => s, Err(_) => { skipped.push(alt.name.clone()); continue } };
        let there = src.song();
        let ids: Vec<String> = there.tracks.iter().filter(|t| holds_clips(Some(t)) || t.vca).map(|t| t.id.clone()).collect();
        let bpm = (crate::edit::map_hash(map_of(&there)) != main_map).then_some(there.bpm);
        let name = group_name(&alt.name, bpm);
        if ids.is_empty() { made.push(Made { name, group: None, tracks: 0, bpm, lost_sends: 0 }); continue; }
        let _ = bring_audio(alt, &main);
        if let Ok(p) = read_parts(&alt.file) {
            // The plug-in settings its tracks and returns point at (the file keeps them by hash).
            for t in there.tracks.iter().chain(there.returns.iter()) {
                for h in t.fx.iter().filter_map(|s| s.state_hash.as_deref()) {
                    if let Some(b) = p.plugins.get(h) { plugins.entry(h.to_string()).or_insert_with(|| b.clone()); }
                }
            }
        }
        let suffix = format!(" ({})", alt.name);
        let opts = CopyOpts { ids: ids.clone(), after: after.clone(), suffix, groups: true, in_order: true, ..Default::default() };
        let group = ed.tx(&format!("Alternative “{}” as a Group", alt.name), |e| {
            let c = e.copy_tracks_from(&src, &opts);
            e.copy_scenes_from(&src, &c.track_map);
            let s = e.song();
            // The copies at the top level (their groups hold the rest) go into the alternative's group.
            let top: Vec<String> = s.tracks.iter().filter(|t| t.parent.is_none() && c.track_map.values().any(|v| *v == t.id)).map(|t| t.id.clone()).collect();
            let g = e.group_tracks(&top, &name, true);
            if let Some(g) = &g { e.set_inactive(std::slice::from_ref(g), true); }
            (g, c.tracks.len(), c.lost_sends)
        });
        if let Some(g) = &group.0 { after = Some(g.clone()); }
        made.push(Made { name, group: group.0, tracks: group.1, bpm, lost_sends: group.2 });
    }

    let tmp = main_file.with_extension("togeda.tmp");
    let at = ed.now();
    ed.save(&tmp, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Main"), at, plugins, versions)?;
    std::fs::rename(&tmp, &main_file)?;
    // The old folder, kept whole where nothing lists, opens or prunes it.
    let kept = {
        let base = kept_dir(&main);
        let to = (1..).map(|k| if k == 1 { base.clone() } else { base.with_file_name(format!("Alternatives {k}")) }).find(|p| !p.exists()).expect("a free name");
        std::fs::create_dir_all(to.parent().unwrap_or(&main))?;
        std::fs::rename(main.join("Alternatives"), &to)?;
        to
    };
    Ok(Some(Grouped { main_file, main_group, made, skipped, kept }))
}

/// The sentence after it, for the window and the CLI.
pub fn line(g: &Grouped) -> String {
    let names: Vec<String> = g.made.iter().map(|m| format!("“{}”", m.name)).collect();
    let mut s = format!("This project's alternatives are groups now: {} (Inactive; make one Active to hear it)", names.join(", "));
    if g.main_group.is_some() { s = format!("{s}, beside the group “{MAIN_GROUP}”"); }
    s += &format!(". The version “{VERSION_NAME}” has the project as it was.");
    if !g.skipped.is_empty() { s += &format!(" Not read: {} (still in Backups/Alternatives).", g.skipped.join(", ")); }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_name_says_another_tempo() {
        assert_eq!(group_name("drums", Some(126.0)), "drums · 126 BPM");
        assert_eq!(group_name("v4c", None), "v4c");
    }
}

#[cfg(test)]
mod real {
    /// `ALT_CHECK=<copy of a project folder> cargo test -p togeda-project real -- --ignored`: every plug-in setting the
    /// grouped project's tracks point at is in its file (run after `to_groups` on a copy).
    #[test]
    #[ignore]
    fn every_setting_is_kept() {
        let Ok(dir) = std::env::var("ALT_CHECK") else { return };
        let file = crate::alt::main_file_in(std::path::Path::new(&dir)).unwrap();
        let parts = crate::file::read_parts(&file).unwrap();
        let ed = crate::edit::Editor::open(&file, "t", crate::edit::Env::real()).unwrap();
        let song = ed.song();
        let (mut n, mut missing) = (0, vec![]);
        for t in song.tracks.iter().chain(song.returns.iter()) {
            for h in t.fx.iter().filter_map(|s| s.state_hash.clone()) { n += 1; if !parts.plugins.contains_key(&h) { missing.push(format!("{} {h}", t.name)); } }
        }
        // The repair check's own rule too (every slot, Main's included).
        missing.extend(crate::check::missing_settings(&parts).into_iter().map(|h| format!("(slot) {h}")));
        println!("{n} settings, {} missing", missing.len());
        assert!(missing.is_empty(), "{missing:?}");
    }
}
