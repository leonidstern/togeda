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
    // dir is a Backups folder; an alternative's (<Main>/Alternatives/<name>/Backups) uses the Main's store, also once
    // it is deleted or replaced (<Main>/Alternatives/.Trash/<name>/Backups).
    let owner = dir.parent().unwrap_or(Path::new("."));
    let up = owner.parent().filter(|p| p.file_name().is_some_and(|n| n == ".Trash")).and_then(Path::parent).or(owner.parent());
    match up {
        Some(alts) if alts.file_name().is_some_and(|n| n == "Alternatives") => {
            // Once they became groups the alternatives are kept in <Main>/Backups/Alternatives: the same store.
            let up = alts.parent().unwrap_or(Path::new("."));
            if up.file_name().is_some_and(|n| n == "Backups") { up.join("plugins") } else { up.join("Backups").join("plugins") }
        }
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
        // A blob already there is reused only when it holds what its name says (a damaged one is written again), and
        // is touched, so a prune running meanwhile sees it as new and leaves it (`prune_store`'s grace).
        let good = std::fs::read(&at).is_ok_and(|x| crate::audio::sha256_hex(&x) == h);
        if good { let _ = std::fs::File::options().append(true).open(&at).and_then(|f| f.set_modified(std::time::SystemTime::now())); }
        if !good {
            let tmp = store.join(format!(".{h}.{}", std::process::id()));
            std::fs::write(&tmp, &b)?;
            std::fs::rename(&tmp, &at)?;
        }
        shared.push(h);
    }
    let at = modified_ms(src);
    let tmp = to.with_extension(format!("togeda.{}.part", std::process::id()));
    write_parts_with(&tmp, &parts, at, &shared)?;
    std::fs::rename(&tmp, to)?;
    Ok(())
}

/// The `shared` list of a zipped `.togeda` (empty when it keeps none); None when its index can't be read, so a prune
/// keeps everything rather than guess.
fn shared_of(file: &Path) -> Option<Vec<String>> {
    let v = index_of(file)?;
    Some(v.get("shared").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default())
}

/// The modified time (ms) of the project file a backup was written from (its index's `at`).
pub fn source_at(backup: &Path) -> Option<f64> { index_of(backup)?.get("at")?.as_f64() }

/// The modified time of `src` as `write` records it.
pub fn modified_ms(src: &Path) -> f64 {
    std::fs::metadata(src).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_millis() as f64)
}

/// A zipped `.togeda`'s `togeda.json` (an empty object when it has none); None when it can't be read.
fn index_of(file: &Path) -> Option<Value> {
    let f = std::fs::File::open(file).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    let Ok(mut e) = z.by_name("togeda.json") else { return Some(Value::Object(Default::default())) };
    let mut s = String::new();
    std::io::Read::read_to_string(&mut e, &mut s).ok()?;
    serde_json::from_str::<Value>(&s).ok()
}

/// A folder's entries; an absent folder is empty, one that can't be read is None.
fn entries(d: &Path) -> Option<Vec<PathBuf>> {
    match std::fs::read_dir(d) {
        Ok(rd) => rd.map(|e| e.ok().map(|e| e.path())).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(vec![]),
        Err(_) => None,
    }
}

/// The Backups folders a store serves: the Main's and every alternative's, with their Agents folders (None when a
/// folder of alternatives can't be read).
fn served(store: &Path) -> Option<Vec<PathBuf>> {
    let backups = store.parent().unwrap_or(Path::new("."));
    let mut out = vec![backups.to_path_buf(), backups.join("Agents")];
    if let Some(main) = backups.parent() {
        let kept = crate::alt_groups::kept_dir(main);
        for alts in [main.join("Alternatives"), main.join("Alternatives").join(".Trash"), kept.clone(), kept.join(".Trash")] {
            for p in entries(&alts)? {
                out.push(p.join("Backups"));
                out.push(p.join("Backups").join("Agents"));
            }
        }
    }
    Some(out)
}

/// A blob written or reused this recently may belong to a backup still being written: a prune leaves it.
const GRACE: std::time::Duration = std::time::Duration::from_secs(600);

/// Removes from the store of a backup at `file` the settings no backup names any more. A file that can't be read
/// keeps everything (nothing is removed on a guess), and so does a folder that can't be read or a blob from the last
/// 10 minutes (another project's backup may be writing it: the store is shared without a lock).
pub fn prune_store(file: &Path) {
    let store = store_for(file);
    let Ok(rd) = std::fs::read_dir(&store) else { return };
    let mut named = HashSet::new();
    let Some(dirs) = served(&store) else { return };
    for d in dirs {
        let Some(list) = entries(&d) else { return };
        for p in list {
            if p.extension().is_none_or(|x| x != "togeda") || !p.is_file() { continue; }
            let Ok(f) = std::fs::File::open(&p) else { return };
            let mut head = [0u8; 4];
            let zipped = std::io::Read::read_exact(&mut &f, &mut head).is_ok() && head == [0x50, 0x4b, 3, 4];
            // A bare snapshot (the first files) names nothing; a zip that can't be read might.
            if zipped && zip::ZipArchive::new(f).is_err() { return; }
            if zipped { let Some(s) = shared_of(&p) else { return }; named.extend(s); }
        }
    }
    let now = std::time::SystemTime::now();
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let fresh = e.metadata().and_then(|m| m.modified()).map_or(true, |m| now.duration_since(m).map_or(true, |a| a < GRACE));
        if crate::schema::is_sha(&n) && !named.contains(&n) && !fresh { let _ = std::fs::remove_file(e.path()); }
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
    fn an_old_alternatives_backups_kept_in_backups_use_the_mains_store() {
        let d = std::path::Path::new("/m");
        assert_eq!(store_for(&d.join("Song/Backups/Alternatives/v2/Backups/v2 1.togeda")), d.join("Song/Backups/plugins"));
        assert_eq!(store_for(&d.join("Song/Backups/Alternatives/v2/Backups/Agents/v2 1.togeda")), d.join("Song/Backups/plugins"));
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
        // Deleted (Delete Alternative, Use as Main): its backups still find the Main's store.
        std::fs::create_dir_all(d.join("Song/Alternatives/.Trash")).unwrap();
        std::fs::rename(d.join("Song/Alternatives/v2"), d.join("Song/Alternatives/.Trash/v2")).unwrap();
        assert_eq!(read_parts(&d.join("Song/Alternatives/.Trash/v2/Backups/v2 1.togeda")).unwrap().plugins, plugins);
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
        assert_eq!(std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap().count(), 2, "a blob from the last 10 minutes stays (another backup may be writing it)");
        let long_ago = std::time::SystemTime::now() - 2 * GRACE;
        for e in std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap() { std::fs::File::options().append(true).open(e.unwrap().path()).unwrap().set_modified(long_ago).unwrap(); }
        prune_store(&new);
        let left: Vec<String> = std::fs::read_dir(d.join("Song/Backups/plugins")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
        assert_eq!(left, now.keys().cloned().collect::<Vec<_>>());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_damaged_blob_in_the_store_is_written_again_and_an_unreadable_index_keeps_the_store() {
        let d = tmp("damaged");
        let main = d.join("Song/Song.togeda");
        let plugins = project(&main, &[b"omnisphere"]);
        let h = plugins.keys().next().unwrap().clone();
        let b1 = d.join("Song/Backups/Song 1.togeda");
        write(&main, &b1).unwrap();
        std::fs::write(d.join("Song/Backups/plugins").join(&h), b"garbage").unwrap();
        let b2 = d.join("Song/Backups/Song 2.togeda");
        write(&main, &b2).unwrap();
        assert_eq!(read_parts(&b2).unwrap().plugins, plugins, "the damaged blob was replaced");
        // a backup whose index isn't readable: nothing leaves the store
        std::fs::write(&b1, b"PK\x03\x04 not a zip").unwrap();
        std::fs::remove_file(&b2).unwrap();
        let long_ago = std::time::SystemTime::now() - 2 * GRACE;
        std::fs::File::options().append(true).open(d.join("Song/Backups/plugins").join(&h)).unwrap().set_modified(long_ago).unwrap();
        prune_store(&b1);
        assert!(d.join("Song/Backups/plugins").join(&h).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
