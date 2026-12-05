//! Clean Up Project (Leo 2026-12-03, lean folders recs 7 and 12; Pro Tools' Remove Unused): what a project folder
//! holds that nothing needs, with sizes, and the person's pick moved to the Trash (never deleted here).
//! * caches an older Togeda kept inside the folder (`Bounced Files/.render`, `Print Cache`: `cache::old_in`), ticked;
//! * sounds in Audio Files no `.togeda` of the folder names, in any version or backup (`inuse::unused_audio`), ticked;
//! * plug-in settings a `.togeda` keeps that nothing in its history names (`unused_settings`), ticked: these go from
//!   the file at its next save, through the caller (the window or `togeda`, the file's writers);
//! * bounces, listed and never ticked: they are the person's own.
use crate::file::Parts;
use anyhow::Result;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind { OldCache, UnusedAudio, UnusedSettings, Bounce }

#[derive(Clone, Debug)]
pub struct Item { pub kind: Kind, pub path: PathBuf, pub bytes: u64, pub ticked: bool, pub what: String }

fn size_of(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if m.is_file() { return m.len(); }
    if !m.is_dir() { return 0; }
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| size_of(&e.path())).sum()
}

/// "340 MB", "1.2 GB", "12 KB".
pub fn size_words(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else if b >= 1e6 { format!("{:.0} MB", b / 1e6) } else { format!("{:.0} KB", (b / 1e3).max(1.0)) }
}

/// The plug-in settings `parts` keeps that nothing in its history names (every edit and version ever, so Undo,
/// Preview and Restore keep theirs), nor a kept setting (a rack's members).
pub fn unused_settings(parts: &Parts) -> Result<Vec<String>> {
    if parts.plugins.is_empty() { return Ok(vec![]); }
    let doc = loro::LoroDoc::new();
    doc.import(&parts.song).map_err(|e| anyhow::anyhow!("{e}"))?;
    let all = doc.export_json_updates_without_peer_compression(&Default::default(), &doc.oplog_vv()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut named = HashSet::new();
    crate::inuse::hashes_in(serde_json::to_string(&all)?.as_bytes(), &mut named);
    // What a kept setting names (a rack's members) is kept too, followed only from kept ones: an unused rack's members go with it.
    let mut todo: Vec<String> = named.iter().filter(|h| parts.plugins.contains_key(*h)).cloned().collect();
    while let Some(k) = todo.pop() {
        let mut inside = HashSet::new();
        crate::inuse::hashes_in(&parts.plugins[&k], &mut inside);
        for h in inside { if parts.plugins.contains_key(&h) && named.insert(h.clone()) { todo.push(h); } }
    }
    Ok(parts.plugins.keys().filter(|h| !named.contains(*h)).cloned().collect())
}

/// The project files of a Main's folder whose settings Clean Up looks at: the Main's and its alternatives'.
fn project_files(main: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(main).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "togeda") && p.is_file()).collect();
    for e in std::fs::read_dir(main.join("Alternatives")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with('.') { continue; }
        let f = e.path().join(format!("{n}.togeda"));
        if f.is_file() { out.push(f); }
    }
    out.sort();
    out
}

/// What the Main's folder `main` holds that nothing needs.
pub fn survey(main: &Path) -> Result<Vec<Item>> {
    let mut out = vec![];
    for p in crate::cache::old_in(main) {
        out.push(Item { kind: Kind::OldCache, bytes: size_of(&p), what: format!("Old cache ({})", p.strip_prefix(main).unwrap_or(&p).display()), path: p, ticked: true });
    }
    for p in crate::inuse::unused_audio(main)? {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(Item { kind: Kind::UnusedAudio, bytes: size_of(&p), what: format!("Unused audio: {name}"), path: p, ticked: true });
    }
    for f in project_files(main) {
        let parts = crate::file::read_parts(&f)?;
        let unused = unused_settings(&parts)?;
        if unused.is_empty() { continue; }
        let bytes: u64 = unused.iter().map(|h| parts.plugins[h].len() as u64).sum();
        let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(Item { kind: Kind::UnusedSettings, bytes, what: format!("Plug-in settings nothing uses in {name} ({})", unused.len()), path: f, ticked: true });
    }
    let bounced = main.join("Bounced Files");
    for e in std::fs::read_dir(&bounced).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with('.') { continue; }
        out.push(Item { kind: Kind::Bounce, bytes: size_of(&e.path()), what: format!("Bounce: {n}"), path: e.path(), ticked: false });
    }
    // Only what really is in the folder: a linked Audio Files (or anything) that leads elsewhere is left out.
    let root = std::fs::canonicalize(main).unwrap_or_else(|_| main.to_path_buf());
    out.retain(|i| std::fs::canonicalize(&i.path).is_ok_and(|p| p.starts_with(&root)));
    Ok(out)
}

/// Moves the ticked files and folders to the Trash; settings are left to the caller (`Kind::UnusedSettings`: drop
/// `unused_settings` from that file's plug-ins and save it). Returns what went.
pub fn trash(items: &[Item]) -> Result<Vec<PathBuf>> {
    let mut gone = vec![];
    let mut seen = HashSet::new();
    for i in items.iter().filter(|i| i.ticked && i.kind != Kind::UnusedSettings) {
        if !seen.insert(i.path.clone()) || !i.path.exists() { continue; }
        crate::alt::to_trash(&i.path)?;
        gone.push(i.path.clone());
    }
    Ok(gone)
}

/// Just before the ticked items go: unticks the unused audio something now uses (an alternative saved since the
/// list was made), and names each one. Errors when the folder can't be read, so nothing goes on a guess.
pub fn untick_used(main: &Path, items: &mut [Item]) -> Result<Vec<String>> {
    if !items.iter().any(|i| i.ticked && i.kind == Kind::UnusedAudio) { return Ok(vec![]); }
    let used = crate::inuse::audio_in_use(main)?;
    let mut kept = vec![];
    for i in items.iter_mut().filter(|i| i.ticked && i.kind == Kind::UnusedAudio) {
        // Gone meanwhile: nothing to trash. Unreadable: no guess, nothing moves (CodeRabbit on #736).
        let h = match crate::audio::sha256_file(&i.path) {
            Ok((h, _)) => h,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(anyhow::anyhow!("{}: {e}", i.path.display())),
        };
        if used.contains(&h) {
            i.ticked = false;
            kept.push(i.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{read_parts, write_parts};

    fn tmp(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-clean-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A song whose one fx slot names `state` (as `sh`), with `extra` settings kept beside it.
    fn song_naming(state: &str) -> Vec<u8> {
        let doc = loro::LoroDoc::new();
        doc.get_map("fx:t1:s1").insert("sh", state).unwrap();
        doc.commit();
        doc.export(loro::ExportMode::Snapshot).unwrap()
    }

    #[test]
    fn settings_nothing_names_are_found_and_named_ones_kept() {
        let used = crate::audio::sha256_hex(b"used");
        let old = crate::audio::sha256_hex(b"old");
        let parts = Parts { song: song_naming(&used), plugins: [(used.clone(), b"used".to_vec()), (old.clone(), b"old".to_vec())].into(), ..Default::default() };
        assert_eq!(unused_settings(&parts).unwrap(), vec![old]);
    }

    #[test]
    fn an_unused_racks_members_go_with_it_and_a_used_racks_stay() {
        let member = crate::audio::sha256_hex(b"member");
        let rack_bytes = format!("rack of {member}").into_bytes();
        let rack = crate::audio::sha256_hex(&rack_bytes);
        let other = crate::audio::sha256_hex(b"other");
        let plugins: std::collections::BTreeMap<String, Vec<u8>> = [(member.clone(), b"member".to_vec()), (rack.clone(), rack_bytes)].into();
        let unused = Parts { song: song_naming(&other), plugins: plugins.clone(), ..Default::default() };
        let mut got = unused_settings(&unused).unwrap();
        got.sort();
        let mut want = vec![member.clone(), rack.clone()];
        want.sort();
        assert_eq!(got, want);
        let used = Parts { song: song_naming(&rack), plugins, ..Default::default() };
        assert!(unused_settings(&used).unwrap().is_empty());
    }

    #[test]
    fn survey_lists_old_caches_unused_audio_and_settings_and_bounces_unticked() {
        let d = tmp("survey");
        let main = d.join("Song");
        std::fs::create_dir_all(main.join("Bounced Files/.render/print-cache")).unwrap();
        std::fs::write(main.join("Bounced Files/.render/print-cache/x.f32"), vec![0u8; 1000]).unwrap();
        std::fs::write(main.join("Bounced Files/Song - mix.wav"), b"mix").unwrap();
        std::fs::create_dir_all(main.join("Audio Files")).unwrap();
        std::fs::write(main.join("Audio Files/Lost.wav"), b"nobody uses me").unwrap();
        let used = crate::audio::sha256_hex(b"used");
        let old = crate::audio::sha256_hex(b"old");
        write_parts(&main.join("Song.togeda"), &Parts { song: song_naming(&used), plugins: [(used.clone(), b"used".to_vec()), (old, b"old".to_vec())].into(), ..Default::default() }, 0.0).unwrap();
        let items = survey(&main).unwrap();
        let kinds: Vec<(Kind, bool)> = items.iter().map(|i| (i.kind.clone(), i.ticked)).collect();
        assert_eq!(kinds, vec![(Kind::OldCache, true), (Kind::UnusedAudio, true), (Kind::UnusedSettings, true), (Kind::Bounce, false)]);
        let gone = trash(&items).unwrap();
        assert_eq!(gone.len(), 2);
        assert!(!main.join("Bounced Files/.render").exists() && !main.join("Audio Files/Lost.wav").exists());
        assert!(main.join("Bounced Files/Song - mix.wav").exists(), "a bounce stays unless ticked");
        assert_eq!(read_parts(&main.join("Song.togeda")).unwrap().plugins.len(), 2, "settings wait for the file's writer");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn audio_an_alternative_saved_since_uses_is_kept_and_a_new_bounce_is_listed() {
        let d = tmp("alt-since");
        let main = d.join("Song");
        std::fs::create_dir_all(main.join("Audio Files")).unwrap();
        std::fs::write(main.join("Audio Files/Lost.wav"), b"nobody uses me yet").unwrap();
        write_parts(&main.join("Song.togeda"), &Parts { song: song_naming("x"), ..Default::default() }, 0.0).unwrap();
        let mut items = survey(&main).unwrap();
        assert!(items.iter().any(|i| i.kind == Kind::UnusedAudio && i.ticked), "offered while nothing uses it");
        // Clean Up cancelled; an alternative that uses the sound is saved, and a bounce made.
        let h = crate::audio::sha256_hex(b"nobody uses me yet");
        std::fs::create_dir_all(main.join("Alternatives/B")).unwrap();
        write_parts(&main.join("Alternatives/B/B.togeda"), &Parts { song: song_naming(&h), ..Default::default() }, 0.0).unwrap();
        std::fs::create_dir_all(main.join("Bounced Files")).unwrap();
        std::fs::write(main.join("Bounced Files/Song - mix.wav"), b"mix").unwrap();
        let again = survey(&main).unwrap();
        assert!(again.iter().all(|i| i.kind != Kind::UnusedAudio), "opened again, the sound isn't listed");
        assert!(again.iter().any(|i| i.kind == Kind::Bounce), "and the new bounce is");
        assert_eq!(untick_used(&main, &mut items).unwrap(), vec!["Lost.wav".to_string()], "an old list says it keeps it");
        assert!(trash(&items).unwrap().is_empty() && main.join("Audio Files/Lost.wav").exists(), "and nothing is trashed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)]
    fn an_unreadable_ticked_sound_stops_the_clean_up() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("unreadable");
        let main = d.join("Song");
        std::fs::create_dir_all(main.join("Audio Files")).unwrap();
        let f = main.join("Audio Files/Locked.wav");
        std::fs::write(&f, b"can't read me").unwrap();
        write_parts(&main.join("Song.togeda"), &Parts { song: song_naming("x"), ..Default::default() }, 0.0).unwrap();
        let mut items = survey(&main).unwrap();
        assert!(items.iter().any(|i| i.kind == Kind::UnusedAudio && i.ticked));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        let r = untick_used(&main, &mut items);
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(r.is_err(), "it can't be checked: an error, not a guess ({r:?})");
        assert!(f.exists(), "and nothing was trashed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_folder_that_leads_outside_is_left_out() {
        let d = tmp("linked");
        let main = d.join("Song");
        let outside = d.join("Elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("Theirs.wav"), b"not ours").unwrap();
        std::fs::create_dir_all(&main).unwrap();
        std::os::unix::fs::symlink(&outside, main.join("Audio Files")).unwrap();
        write_parts(&main.join("Song.togeda"), &Parts { song: song_naming("x"), ..Default::default() }, 0.0).unwrap();
        assert!(survey(&main).unwrap().iter().all(|i| i.kind != Kind::UnusedAudio), "nothing outside the folder is offered");
        let _ = std::fs::remove_dir_all(&d);
    }
}
