//! Audio a project folder still uses, anywhere (Leo 2026-12-02, rec 10): the one gate for anything that would delete
//! from `Audio Files`. A sound counts as used when any `.togeda` in the folder names it: the Main, every alternative
//! (those in `Alternatives/.Trash` too, which can be put back), every backup (`Backups/`, `Backups/Agents/`, an
//! alternative's own) and every saved version: the whole history is read, not just the project as it is now, so a
//! clip deleted since a version still counts. Plug-in settings count too (a kit's `togeda-audio:<sha256>`).
//! A file that can't be read makes the answer an error: then nothing may be deleted.
//! Today nothing in Togeda deletes from Audio Files (Delete Alternative, Empty Trash and fold move folders to a
//! Trash, and fold moves sounds into the Main's Audio Files); a cleanup added later goes through `unused_audio`.
use anyhow::{anyhow, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Folders that hold no project files.
const SKIP: &[&str] = &["Audio Files", "Bounced Files", "Picture", "Print Cache"];

/// Every `.togeda` under the project folder (the Main's, alternatives', backups'). A folder or entry that can't be read
/// is an error: a project missed there would make its sounds look unused.
fn project_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let rd = std::fs::read_dir(dir).map_err(|e| anyhow!("{}: {e}", dir.display()))?;
    for e in rd {
        let e = e.map_err(|e| anyhow!("{}: {e}", dir.display()))?;
        let p = e.path();
        let m = std::fs::symlink_metadata(&p).map_err(|e| anyhow!("{}: {e}", p.display()))?;
        let name = e.file_name().to_string_lossy().to_string();
        if m.is_dir() { if !SKIP.contains(&name.as_str()) { project_files(&p, out)?; } }
        else if m.is_file() && name.ends_with(".togeda") { out.push(p); }
    }
    Ok(())
}

/// The 64-hex runs in `text` (sound hashes), lower-cased.
pub(crate) fn hashes_in(text: &[u8], out: &mut HashSet<String>) {
    let mut i = 0;
    while i < text.len() {
        let n = text[i..].iter().take_while(|b| b.is_ascii_hexdigit()).count();
        if n == 64 { out.insert(String::from_utf8_lossy(&text[i..i + 64]).to_lowercase()); }
        i += n.max(1);
    }
}

/// The sounds one `.togeda` names, in its whole history and its plug-in settings.
pub fn audio_of(file: &Path) -> Result<HashSet<String>> {
    let parts = crate::file::read_parts(file)?;
    let mut out = HashSet::new();
    let doc = loro::LoroDoc::new();
    doc.import(&parts.song).map_err(|e| anyhow!("{}: {e}", file.display()))?;
    let all = doc.export_json_updates_without_peer_compression(&Default::default(), &doc.oplog_vv()).map_err(|e| anyhow!("{}: {e}", file.display()))?;
    hashes_in(serde_json::to_string(&all)?.as_bytes(), &mut out);
    for b in parts.plugins.values() { hashes_in(b, &mut out); }
    Ok(out)
}

/// What every `.togeda` the survey reads is now, as words that change when any of them is saved, added or removed:
/// each one's path, size and modified time (CodeRabbit on #736: a list kept by the Main's own state alone missed an
/// alternative saved meanwhile that uses a sound it offered to throw away).
pub fn files_stamp(main: &Path) -> String {
    let mut files = vec![];
    let _ = project_files(main, &mut files);
    files.sort();
    files.iter().map(|f| {
        let m = std::fs::metadata(f).ok();
        let at = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        format!("{}:{}:{at}", f.display(), m.map_or(0, |m| m.len()))
    }).collect::<Vec<_>>().join("|")
}

/// Every sound the project folder `main` (the Main's folder) uses, as above.
pub fn audio_in_use(main: &Path) -> Result<HashSet<String>> {
    let mut files = vec![];
    project_files(main, &mut files)?;
    if files.is_empty() { return Err(anyhow!("no project in {}", main.display())); }
    let mut out = HashSet::new();
    for f in files { out.extend(audio_of(&f)?); }
    Ok(out)
}

/// The files in `main`'s Audio Files that nothing above uses: the only ones a cleanup may delete.
pub fn unused_audio(main: &Path) -> Result<Vec<PathBuf>> {
    let used = audio_in_use(main)?;
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(main.join("Audio Files")) else { return Ok(out) };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if !std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) { continue; }
        let (h, _) = crate::audio::sha256_file(&p)?;
        if !used.contains(&h) { out.push(p); }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{write_parts, Parts};

    /// A project file whose history once had clips on these sounds; `now` stay, the rest were deleted since.
    fn file(path: &Path, once: &[&str], now: &[&str], plugins: &[(&str, &[u8])]) {
        let doc = loro::LoroDoc::new();
        let clips = doc.get_map("clips");
        for (i, h) in once.iter().enumerate() {
            let c = clips.insert_container(&format!("c{i}"), loro::LoroMap::new()).unwrap();
            c.insert("blob", *h).unwrap();
        }
        doc.commit();
        for (i, h) in once.iter().enumerate() { if !now.contains(h) { clips.delete(&format!("c{i}")).unwrap(); } }
        doc.commit();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let parts = Parts { song: doc.export(loro::ExportMode::Snapshot).unwrap(), plugins: plugins.iter().map(|(k, v)| (k.to_string(), v.to_vec())).collect(), ..Default::default() };
        write_parts(path, &parts, 0.0).unwrap();
    }

    #[test]
    fn a_sound_used_by_an_alternative_a_backup_a_version_or_a_kit_is_never_unused() {
        let d = std::env::temp_dir().join(format!("togeda-inuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let main = d.join("Night Drive");
        let audio = main.join("Audio Files");
        std::fs::create_dir_all(&audio).unwrap();
        let mut h = std::collections::BTreeMap::new();
        for n in ["main", "alt", "trashed-alt", "backup", "agent-backup", "version", "kit", "spare"] {
            let bytes = format!("RIFF {n}").into_bytes();
            std::fs::write(audio.join(format!("{n}.wav")), &bytes).unwrap();
            h.insert(n, crate::audio::sha256_hex(&bytes));
        }
        let kit_state = format!("<zone file=\"togeda-audio:{}\"/>", h["kit"]);
        // The Main plays "main"; "version" was on a clip deleted since (a saved version still has it).
        file(&main.join("Night Drive.togeda"), &[&h["main"], &h["version"]], &[&h["main"]], &[(&"a".repeat(64), kit_state.as_bytes())]);
        file(&main.join("Alternatives/Dark/Dark.togeda"), &[&h["alt"]], &[&h["alt"]], &[]);
        file(&main.join("Alternatives/.Trash/Old/Old.togeda"), &[&h["trashed-alt"]], &[&h["trashed-alt"]], &[]);
        file(&main.join("Backups/Night Drive 2026-12-01 10.00.00.togeda"), &[&h["backup"]], &[&h["backup"]], &[]);
        file(&main.join("Backups/Agents/Night Drive agent.togeda"), &[&h["agent-backup"]], &[&h["agent-backup"]], &[]);
        let unused = unused_audio(&main).unwrap();
        assert_eq!(unused, [audio.join("spare.wav")]);
        let used = audio_in_use(&main).unwrap();
        for n in ["main", "alt", "trashed-alt", "backup", "agent-backup", "version", "kit"] { assert!(used.contains(&h[n]), "{n} is in use"); }
        // A project file that can't be read: nothing may go.
        std::fs::write(main.join("Backups/Broken.togeda"), b"PK\x03\x04 broken").unwrap();
        assert!(unused_audio(&main).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
