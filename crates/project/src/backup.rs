//! Timed backups that keep plug-in settings once (Leo 2026-12-03, lean folders recs 2 and 3). A backup holds the
//! project, comments and versions; its plug-in settings go by content into the project's plug-in store,
//! `<Main>/Backups/plugins/<sha256>`, shared by every backup of the Main and its alternatives (an alternative's backups
//! stay in its own Backups folder). `togeda.json` names them (`shared`), and `read_parts` / `salvage` bring them back,
//! so a backup opens as before. Settings no backup names leave the store when backups are pruned.
//! Copies that are the person's to keep (recovered, damaged, before a format) stay whole files.
use crate::file::{read_parts, write_parts_with};
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// The project's plug-in store for a backup at `file`: `<Main>/Backups/plugins`.
pub fn store_for(file: &Path) -> PathBuf {
    let mut dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    if dir.file_name().is_some_and(|n| n == "Agents") { if let Some(p) = dir.parent() { dir = p.to_path_buf(); } }
    // dir is a Backups folder; an alternative's (<Main>/Alternatives/<name>/Backups) uses the Main's store.
    let owner = dir.parent().unwrap_or(Path::new("."));
    match owner.parent() {
        Some(alts) if alts.file_name().is_some_and(|n| n == "Alternatives") => alts.parent().unwrap_or(Path::new(".")).join("Backups").join("plugins"),
        _ => dir.join("plugins"),
    }
}

/// The plug-in settings a file's `togeda.json` (`info`) names as kept outside it, brought back from its store.
pub fn fill_shared(file: &Path, info: &Value, plugins: &mut BTreeMap<String, Vec<u8>>) {
    let Some(list) = info.get("shared").and_then(Value::as_array) else { return };
    let store = store_for(file);
    for h in list.iter().filter_map(Value::as_str) {
        if !crate::schema::is_sha(h) || plugins.contains_key(h) { continue; }
        if let Ok(b) = std::fs::read(store.join(h)) {
            if crate::audio::sha256_hex(&b) == h { plugins.insert(h.to_string(), b); }
        }
    }
}

/// Writes a backup of the project file `src` at `to`: everything but plug-in settings, which go once into the store.
pub fn write(src: &Path, to: &Path) -> Result<()> {
    let mut parts = read_parts(src)?;
    let store = store_for(to);
    std::fs::create_dir_all(&store)?;
    if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
    let mut shared = vec![];
    for (h, b) in std::mem::take(&mut parts.plugins) {
        let at = store.join(&h);
        if !at.exists() {
            let tmp = store.join(format!(".{h}.{}", std::process::id()));
            std::fs::write(&tmp, &b)?;
            std::fs::rename(&tmp, &at)?;
        }
        shared.push(h);
    }
    let at = std::fs::metadata(src).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64);
    let tmp = to.with_extension(format!("togeda.{}.part", std::process::id()));
    write_parts_with(&tmp, &parts, at, &shared)?;
    std::fs::rename(&tmp, to)?;
    Ok(())
}

/// The `shared` list of a `.togeda` (empty when it has none or can't be read).
fn shared_of(file: &Path) -> Vec<String> {
    let Ok(f) = std::fs::File::open(file) else { return vec![] };
    let Ok(mut z) = zip::ZipArchive::new(f) else { return vec![] };
    let Ok(mut e) = z.by_name("togeda.json") else { return vec![] };
    let mut s = String::new();
    if std::io::Read::read_to_string(&mut e, &mut s).is_err() { return vec![] }
    serde_json::from_str::<Value>(&s).ok().and_then(|v| v.get("shared").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())).unwrap_or_default()
}

/// The Backups folders a store serves: the Main's and every alternative's, with their Agents folders.
fn served(store: &Path) -> Vec<PathBuf> {
    let backups = store.parent().unwrap_or(Path::new("."));
    let mut out = vec![backups.to_path_buf(), backups.join("Agents")];
    if let Some(main) = backups.parent() {
        for alts in [main.join("Alternatives"), main.join("Alternatives").join(".Trash")] {
            for e in std::fs::read_dir(&alts).into_iter().flatten().flatten() {
                out.push(e.path().join("Backups"));
                out.push(e.path().join("Backups").join("Agents"));
            }
        }
    }
    out
}

/// Removes from the store of a backup at `file` the settings no backup names any more. A file that can't be read
/// keeps everything (nothing is removed on a guess).
pub fn prune_store(file: &Path) {
    let store = store_for(file);
    let Ok(rd) = std::fs::read_dir(&store) else { return };
    let mut named = HashSet::new();
    for d in served(&store) {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "togeda") || !p.is_file() { continue; }
            let Ok(f) = std::fs::File::open(&p) else { return };
            let mut head = [0u8; 4];
            let zipped = std::io::Read::read_exact(&mut &f, &mut head).is_ok() && head == [0x50, 0x4b, 3, 4];
            // A bare snapshot (the first files) names nothing; a zip that can't be read might.
            if zipped && zip::ZipArchive::new(f).is_err() { return; }
            named.extend(shared_of(&p));
        }
    }
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if crate::schema::is_sha(&n) && !named.contains(&n) { let _ = std::fs::remove_file(e.path()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{write_parts, Parts};

    fn tmp(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-backup-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn project(at: &Path, states: &[&[u8]]) -> BTreeMap<String, Vec<u8>> {
        let plugins: BTreeMap<String, Vec<u8>> = states.iter().map(|b| (crate::audio::sha256_hex(b), b.to_vec())).collect();
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        write_parts(at, &Parts { song: vec![1, 2, 3], plugins: plugins.clone(), ..Default::default() }, 0.0).unwrap();
        plugins
    }

    #[test]
    fn a_backup_keeps_each_plug_in_setting_once_and_opens_whole() {
        let d = tmp("once");
        let main = d.join("Song").join("Song.togeda");
        let plugins = project(&main, &[b"omnisphere", b"reverb"]);
        let b1 = d.join("Song/Backups/Song 1.togeda");
        let b2 = d.join("Song/Backups/Agents/Song 2.togeda");
        write(&main, &b1).unwrap();
        write(&main, &b2).unwrap();
        assert_eq!(std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap().count(), 2, "two settings, kept once for two backups");
        assert_eq!(read_parts(&b1).unwrap().plugins, plugins);
        assert_eq!(read_parts(&b2).unwrap().plugins, plugins);
        assert!(crate::check::salvage(&b2).unwrap().parts.plugins == plugins, "repair reads them too");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_alternatives_backups_use_the_mains_store() {
        let d = tmp("alt");
        let alt = d.join("Song/Alternatives/v2/v2.togeda");
        let plugins = project(&alt, &[b"omnisphere"]);
        let b = d.join("Song/Alternatives/v2/Backups/v2 1.togeda");
        std::fs::create_dir_all(b.parent().unwrap()).unwrap();
        write(&alt, &b).unwrap();
        assert!(d.join("Song/Backups/plugins").join(plugins.keys().next().unwrap()).is_file());
        assert_eq!(read_parts(&b).unwrap().plugins, plugins);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn settings_no_backup_names_leave_the_store() {
        let d = tmp("prune");
        let main = d.join("Song/Song.togeda");
        project(&main, &[b"old setting"]);
        let old = d.join("Song/Backups/Song old.togeda");
        write(&main, &old).unwrap();
        let now = project(&main, &[b"new setting"]);
        let new = d.join("Song/Backups/Song new.togeda");
        write(&main, &new).unwrap();
        assert_eq!(std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap().count(), 2);
        std::fs::remove_file(&old).unwrap();
        prune_store(&new);
        let left: Vec<String> = std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
        assert_eq!(left, now.keys().cloned().collect::<Vec<_>>());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
