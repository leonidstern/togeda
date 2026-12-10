//! A `.togeda` read part by part, so a damaged one still opens with what can be read (Leo 2026-12-02, rec 2): a zip
//! whose index is gone is read entry by entry, an entry that fails its check is left out and named, a plug-in setting
//! whose bytes aren't its hash is dropped, and what a backup still holds (the project's history, plug-in settings) is
//! taken from it. Nothing here writes: the caller copies the damaged file into Backups first, then writes `parts`.
//! Also the file's format (rec 3): `format` None is a file from before `togeda.json` had one.
use crate::file::{clean_versions, Parts, FORMAT};
use crate::util::utf16_prefix;
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What was wrong with the file and what came back from a backup.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// The zip's own list of entries was unreadable: the entries were found one by one.
    pub zip_rebuilt: bool,
    /// `togeda.json` (the project's name and id) failed its check.
    pub index_bad: bool,
    /// The project's history (`song.loro`) couldn't be read.
    pub song_bad: bool,
    pub comments_bad: bool,
    pub versions_bad: bool,
    /// Plug-in settings left out: unreadable, or their bytes aren't their name's hash.
    pub plugins_bad: usize,
    /// Settings a plug-in slot points at that the file doesn't hold (after what backups gave back).
    pub plugins_missing: BTreeSet<String>,
    /// The backup the history came from, when `song_bad`.
    pub song_from: Option<PathBuf>,
    /// Plug-in settings a backup gave back.
    pub plugins_back: usize,
}

impl Found {
    /// Something in the file was damaged (a rewrite repairs it).
    pub fn damaged(&self) -> bool {
        self.zip_rebuilt || self.index_bad || self.song_bad || self.comments_bad || self.versions_bad || self.plugins_bad > 0 || self.plugins_back > 0
    }
    /// What was repaired or is missing, in a few words each ("its comments couldn't be read").
    pub fn words(&self) -> Vec<String> {
        let mut w = vec![];
        let pl = |n: usize, one: &str, many: &str| if n == 1 { one.to_string() } else { format!("{n} {many}") };
        if self.song_bad { w.push(match &self.song_from { Some(b) => format!("the project came back from its backup “{}”", b.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()), None => "the project couldn't be read".into() }); }
        if self.index_bad { w.push("its name and id couldn't be read".into()); }
        if self.comments_bad { w.push("its comments couldn't be read".into()); }
        if self.versions_bad { w.push("its version list couldn't be read".into()); }
        if self.plugins_back > 0 { w.push(format!("{} came back from Backups", pl(self.plugins_back, "a plug-in's settings", "plug-ins' settings"))); }
        let missing = self.plugins_missing.len();
        if missing > 0 { w.push(format!("{} with default settings", pl(missing, "1 plug-in opens", "plug-ins open"))); }
        if w.is_empty() && self.zip_rebuilt { w.push("its file index was rebuilt".into()); }
        w
    }
}

/// A file read part by part.
#[derive(Default)]
pub struct Salvaged {
    pub parts: Parts,
    /// `togeda.json`'s format; None when it has none (a file from before formats, or a bare snapshot).
    pub format: Option<u64>,
    pub found: Found,
}

/// Every entry of a stored zip from its local headers (when the central directory at its end is gone, as in a file
/// cut short): (name, bytes, whether they pass their CRC). Compressed entries and entries cut off are skipped.
fn scan_local(b: &[u8]) -> Vec<(String, Vec<u8>, bool)> {
    let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut out = vec![];
    let mut i = 0;
    while i + 30 <= b.len() {
        if b[i..i + 4] != [0x50, 0x4b, 3, 4] { i += 1; continue; }
        let (flags, method, crc, size, nlen, xlen) = (u16(i + 6), u16(i + 8), u32(i + 14), u32(i + 18) as usize, u16(i + 26), u16(i + 28));
        let start = i + 30 + nlen + xlen;
        // Stored, or Deflated (files since lean folders rec 4, 2026-12-03).
        if !(method == 0 || method == 8) || flags & 8 != 0 || start + size > b.len() { i += 4; continue; }
        let name = String::from_utf8_lossy(&b[i + 30..i + 30 + nlen]).to_string();
        let raw = &b[start..start + size];
        let data = if method == 0 { Some(raw.to_vec()) } else {
            let mut out = vec![];
            std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(raw), &mut out).ok().map(|_| out)
        };
        let (data, ok) = match data { Some(d) => { let ok = crc32(&d) == crc; (d, ok) } None => (vec![], false) };
        out.push((name, data, ok));
        i = start + size;
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in data {
        c ^= x as u32;
        for _ in 0..8 { c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }; }
    }
    !c
}

/// Every entry: (name, bytes or None when it failed its check).
fn entries(bytes: &[u8]) -> (Vec<(String, Option<Vec<u8>>)>, bool) {
    use std::io::Read;
    if let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
        let names: Vec<String> = z.file_names().map(str::to_string).collect();
        let list = names.into_iter().map(|n| {
            let mut b = vec![];
            let got = z.by_name(&n).ok().and_then(|mut e| e.read_to_end(&mut b).ok()).map(|_| b);
            (n, got)
        }).collect();
        return (list, false);
    }
    (scan_local(bytes).into_iter().map(|(n, b, ok)| (n, ok.then_some(b))).collect(), true)
}

/// Whether bytes are a Loro doc that imports.
fn imports(b: &[u8]) -> bool { import(b).is_some() }
fn import(b: &[u8]) -> Option<loro::LoroDoc> {
    let d = loro::LoroDoc::new();
    (!b.is_empty() && d.import(b).is_ok()).then_some(d)
}

/// Reads a `.togeda` part by part (`file::read_parts`, keeping what it can). Fails only when it isn't a project at
/// all (no file, no entry), or was saved by a newer Togeda.
pub fn salvage(path: &Path) -> Result<Salvaged> {
    let bytes = std::fs::read(path).map_err(|e| anyhow!("open {}: {e}", path.display()))?;
    let mut s = Salvaged::default();
    if bytes.len() < 5 || bytes[..4] != [0x50, 0x4b, 3, 4] {
        // A bare snapshot (the first version's file).
        s.found.song_bad = !imports(&bytes);
        s.parts.song = bytes;
        return Ok(s);
    }
    let (list, rebuilt) = entries(&bytes);
    if list.is_empty() { return Err(anyhow!("This .togeda has no project in it.")); }
    s.found.zip_rebuilt = rebuilt;
    let get = |n: &str| list.iter().find(|(x, _)| x == n);
    if let Some((_, b)) = get("togeda.json") {
        match b.as_deref().map(|b| serde_json::from_slice::<Value>(b)) {
            Some(Ok(i)) if i.is_object() => {
                if let Some(f) = i.get("format").and_then(Value::as_u64) {
                    if f > FORMAT { return Err(anyhow!("This project was saved by a newer Togeda. Update Togeda, then open it again.")); }
                    s.format = Some(f);
                }
                s.parts.project = i.get("project").and_then(Value::as_str).filter(|x| x.len() == 36 && x.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')).map(str::to_lowercase);
                s.parts.name = i.get("name").and_then(Value::as_str).map(|x| utf16_prefix(x, 200));
                crate::backup::fill_shared(path, &i, &mut s.parts.plugins);
            }
            // An index that fails its check is damage; one that reads but says nothing useful is an old file's.
            None => s.found.index_bad = true,
            _ => {}
        }
    }
    // The song imported once: checked here, and its plug-in slots read from the same doc below.
    let song = match get("song.loro") {
        Some((_, Some(b))) => import(b).inspect(|_| s.parts.song = b.clone()),
        _ => None,
    };
    if song.is_none() { s.found.song_bad = true; }
    if let Some((_, b)) = get("comments.loro") {
        match b { Some(b) if imports(b) => s.parts.comments = Some(b.clone()), _ => s.found.comments_bad = true }
    }
    if let Some((_, b)) = get("versions.json") {
        match b.as_deref().map(serde_json::from_slice::<Value>) {
            Some(Ok(v)) => s.parts.versions = v.get("versions").map(clean_versions).unwrap_or_default(),
            _ => s.found.versions_bad = true,
        }
    }
    for (n, b) in &list {
        let Some(hash) = n.strip_prefix("plugins/") else { continue };
        if !crate::schema::is_sha(hash) { continue; }
        match b.as_deref().and_then(|b| crate::file::settings_part(hash, b)) { Some(b) => { s.parts.plugins.insert(hash.to_string(), b); } None => s.found.plugins_bad += 1 }
    }
    if let Some(doc) = &song { s.found.plugins_missing = missing_in(doc, &s.parts); }
    Ok(s)
}

/// The settings the project's plug-in slots point at that `parts` doesn't hold.
pub fn missing_settings(parts: &Parts) -> BTreeSet<String> {
    import(&parts.song).map_or_else(BTreeSet::new, |doc| missing_in(&doc, parts))
}

/// `missing_settings` of a song already imported: only the track tree is read (`read::slot_settings`), not the song.
fn missing_in(doc: &loro::LoroDoc, parts: &Parts) -> BTreeSet<String> {
    crate::read::slot_settings(doc).into_iter().filter(|h| !parts.plugins.contains_key(h)).collect()
}

/// The settings the project's saved versions name that `parts` doesn't hold (each version read at its mark), so a
/// repair keeps what Preview, Restore and Bring Back Tracks of a version need.
pub fn missing_version_settings(parts: &Parts) -> BTreeSet<String> {
    use loro::ToJson;
    fn under_sh(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::Array(a) => a.iter().for_each(|x| under_sh(x, out)),
            Value::Object(o) => o.iter().for_each(|(k, x)| match x.as_str() {
                Some(h) if k == "sh" && crate::schema::is_sha(h) => { out.insert(h.to_string()); }
                _ => under_sh(x, out),
            }),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    let doc = loro::LoroDoc::new();
    if doc.import(&parts.song).is_err() { return out; }
    for v in parts.versions.iter().filter(|v| !v.deleted && !v.vv.is_empty()) {
        let Some(vv) = crate::edit::restore::from_hex(&v.vv).and_then(|b| loro::VersionVector::decode(&b).ok()) else { continue };
        if !doc.oplog_vv().includes_vv(&vv) { continue; }
        let Ok(fork) = doc.fork_at(&doc.vv_to_frontiers(&vv)) else { continue };
        under_sh(&fork.get_deep_value().to_json_value(), &mut out);
    }
    out.retain(|h| !parts.plugins.contains_key(h));
    out
}

/// The backups of a project, newest first: `.togeda` files in its `Backups` folder (and `Backups/Agents`).
pub fn backups_of(file: &Path) -> Vec<PathBuf> {
    let dir = file.parent().unwrap_or(Path::new(".")).join("Backups");
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = [dir.clone(), dir.join("Agents")].iter()
        .filter_map(|d| std::fs::read_dir(d).ok()).flatten().filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "togeda") && p.is_file())
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().map(|(_, p)| p).collect()
}

/// What a damaged file lacks, from its backups (newest first): its history when that couldn't be read (only a
/// backup of the same project: its id, when the file still names one), and plug-in settings its slots point at.
pub fn fill_from_backups(s: &mut Salvaged, backups: &[PathBuf]) {
    // Settings left out as damaged may be ones only a saved version names: those come back too, said with the rest.
    let mut versions = if s.found.plugins_bad > 0 && !s.found.song_bad { missing_version_settings(&s.parts) } else { BTreeSet::new() };
    versions.retain(|h| !s.found.plugins_missing.contains(h));
    for b in backups {
        if !s.found.song_bad && s.found.plugins_missing.is_empty() && versions.is_empty() { break; }
        let Ok(other) = salvage(b) else { continue };
        if other.found.song_bad { continue; }
        if s.parts.project.is_some() && other.parts.project.is_some() && other.parts.project != s.parts.project { continue; }
        if s.found.song_bad {
            s.parts.song = other.parts.song.clone();
            if s.parts.comments.is_none() { s.parts.comments = other.parts.comments.clone(); }
            if s.parts.project.is_none() { s.parts.project = other.parts.project.clone(); }
            if s.parts.name.is_none() { s.parts.name = other.parts.name.clone(); }
            for (h, v) in &other.parts.plugins { s.parts.plugins.entry(h.clone()).or_insert_with(|| v.clone()); }
            s.found.song_bad = false;
            s.found.song_from = Some(b.clone());
            s.found.plugins_missing = missing_settings(&s.parts);
            continue;
        }
        let back: Vec<String> = s.found.plugins_missing.iter().chain(versions.iter()).filter(|h| other.parts.plugins.contains_key(*h)).cloned().collect();
        for h in back {
            s.parts.plugins.insert(h.clone(), other.parts.plugins[&h].clone());
            s.found.plugins_missing.remove(&h);
            versions.remove(&h);
            s.found.plugins_back += 1;
        }
    }
    // A song that came back from a backup was read whole: the history is the backup's (still damage, said so).
    if s.found.song_from.is_some() { s.found.song_bad = true; }
}

/// A copy in Backups that is the person's to keep, never pruned with the timed backups: a recovery copy, a damaged
/// original, a copy from before a newer Togeda converted the file.
pub fn is_kept_copy(name: &str) -> bool {
    // Only the last brackets, the ones Togeda adds: a project named "Demo (damaged goods)" has timed backups too.
    let Some(stem) = name.strip_suffix(").togeda") else { return false };
    let Some((_, tag)) = stem.rsplit_once(" (") else { return false };
    tag == "recovered" || ["damaged ", "before format ", "not recovered ", "from crash "].iter().any(|p| tag.starts_with(p))
}

/// The file's format is older than the one the next save writes: a copy is kept first (rec 3).
pub fn older_format(format: Option<u64>) -> bool { format.unwrap_or(0) < FORMAT }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::write_parts;
    use std::collections::BTreeMap;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-check-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Backups")).unwrap();
        d
    }

    const ID: &str = "0e9b6c62-1111-4222-8333-444455556666";

    /// A song with one track whose insert points at `hash`.
    fn song(hash: &str) -> Vec<u8> {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("schema", 1).unwrap();
        meta.insert("bpm", 100).unwrap();
        let tree = doc.get_tree("structure");
        let n = tree.create(loro::TreeParentId::Root).unwrap();
        let m = tree.get_meta(n).unwrap();
        m.insert("id", "t1").unwrap();
        m.insert("kind", "audio").unwrap();
        m.insert("name", "Keys").unwrap();
        let slot = m.insert_container("fx:s1", loro::LoroMap::new()).unwrap();
        slot.insert("plugin", "AU:Test").unwrap();
        slot.insert("sh", hash).unwrap();
        doc.commit();
        doc.export(loro::ExportMode::Snapshot).unwrap()
    }

    fn parts(hash: &str, with_state: bool) -> Parts {
        let state = b"omni".to_vec();
        Parts {
            project: Some(ID.into()), name: Some("Night Drive".into()), song: song(hash),
            plugins: if with_state { BTreeMap::from([(hash.to_string(), state)]) } else { BTreeMap::new() },
            ..Default::default()
        }
    }

    #[test]
    fn the_settings_named_are_those_a_full_read_finds_without_reading_the_song() {
        // Tracks, a group's child, returns past the fourth, Main and a deleted slot.
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("schema", 1).unwrap();
        meta.insert("masterId", "main").unwrap();
        let tree = doc.get_tree("structure");
        let sha = |n: u32| crate::audio::sha256_hex(&n.to_le_bytes());
        let node = |parent: loro::TreeParentId, id: &str, kind: &str, n: u32, extra: Option<&str>| {
            let t = tree.create(parent).unwrap();
            let m = tree.get_meta(t).unwrap();
            m.insert("id", id).unwrap();
            m.insert("kind", kind).unwrap();
            let slot = m.insert_container("fx:a", loro::LoroMap::new()).unwrap();
            slot.insert("plugin", "AU:Test").unwrap();
            slot.insert("sh", sha(n)).unwrap();
            if let Some(k) = extra {
                let gone = m.insert_container(k, loro::LoroMap::new()).unwrap();
                gone.insert("plugin", "AU:Gone").unwrap();
                gone.insert("sh", sha(999)).unwrap();
                gone.insert("deleted", true).unwrap();
            }
            (t, m)
        };
        node(loro::TreeParentId::Root, "t1", "audio", 1, Some("fx:z"));
        let (g, gm) = node(loro::TreeParentId::Root, "g1", "audio", 2, None);
        gm.insert("group", true).unwrap();
        node(loro::TreeParentId::Node(g), "t2", "audio", 3, None);
        for r in 0..6 { node(loro::TreeParentId::Root, &format!("r{r}"), "return", 10 + r, None); }
        node(loro::TreeParentId::Root, "main", "master", 20, None);
        doc.commit();
        let song = crate::read::read_song(crate::read::Inputs { doc: &doc, project_id: None, name_hint: String::new(), comments: None, versions: vec![], plugins: Default::default() });
        let full: BTreeSet<String> = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).flat_map(|t| t.fx.iter()).filter_map(|s| s.state_hash.clone()).collect();
        assert_eq!(full.len(), 3 + 4 + 1, "tracks, four returns, Main");
        assert_eq!(crate::read::slot_settings(&doc), full);
    }

    #[test]
    fn a_sound_file_reads_with_nothing_found() {
        let d = dir("ok");
        let f = d.join("a.togeda");
        let h = crate::audio::sha256_hex(b"omni");
        write_parts(&f, &parts(&h, true), 0.0).unwrap();
        let reads = crate::read::whole_reads();
        let s = salvage(&f).unwrap();
        assert_eq!(crate::read::whole_reads(), reads, "the check reads the track tree, not the whole song (120 fps rec 2)");
        assert_eq!(s.found, Found::default());
        assert!(!s.found.damaged() && s.found.words().is_empty());
        assert_eq!((s.format, s.parts.plugins.len()), (Some(FORMAT), 1));
        assert!(!older_format(s.format) && older_format(None) && older_format(Some(0)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_cut_short_is_read_entry_by_entry() {
        let d = dir("cut");
        let f = d.join("a.togeda");
        let h = crate::audio::sha256_hex(b"omni");
        write_parts(&f, &parts(&h, true), 0.0).unwrap();
        let b = std::fs::read(&f).unwrap();
        // The central directory at the end is gone.
        std::fs::write(&f, &b[..b.len() - 120]).unwrap();
        assert!(crate::file::read_parts(&f).is_err(), "the normal reader gives up");
        let s = salvage(&f).unwrap();
        assert!(s.found.zip_rebuilt && !s.found.song_bad);
        assert_eq!((s.parts.project.as_deref(), s.parts.plugins.len()), (Some(ID), 1));
        assert!(s.found.damaged());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_bad_setting_comes_back_from_a_backup_and_a_bad_song_from_the_newest_good_backup() {
        let d = dir("bk");
        let f = d.join("a.togeda");
        let h = crate::audio::sha256_hex(b"omni");
        // The backup holds the setting.
        write_parts(&d.join("Backups/Night Drive 2026-12-01 10.00.00.togeda"), &parts(&h, true), 0.0).unwrap();
        // The file's setting entry doesn't match its hash, and its comments don't import.
        let mut p = parts(&h, false);
        p.plugins.insert(h.clone(), b"not omni".to_vec());
        p.comments = Some(b"junk".to_vec());
        write_parts(&f, &p, 0.0).unwrap();
        let mut s = salvage(&f).unwrap();
        assert_eq!((s.found.plugins_bad, s.found.plugins_missing.len(), s.found.comments_bad), (1, 1, true));
        fill_from_backups(&mut s, &backups_of(&f));
        assert_eq!((s.found.plugins_back, s.found.plugins_missing.len()), (1, 0));
        assert_eq!(s.parts.plugins[&h], b"omni");
        let w = s.found.words().join("; ");
        assert!(w.contains("comments couldn't be read") && w.contains("a plug-in's settings came back"), "{w}");
        assert!(!w.contains("default settings"), "{w}");

        // An unreadable history: the backup's comes back, and says from which.
        let mut q = parts(&h, true);
        q.song = b"\x00broken".to_vec();
        write_parts(&f, &q, 0.0).unwrap();
        let mut s = salvage(&f).unwrap();
        assert!(s.found.song_bad);
        fill_from_backups(&mut s, &backups_of(&f));
        assert!(s.found.song_from.is_some() && imports(&s.parts.song));
        assert!(s.found.words()[0].contains("came back from its backup “Night Drive 2026-12-01 10.00.00”"));
        // A backup of another project is never used.
        let mut other = parts(&h, true);
        other.project = Some("11111111-1111-4111-8111-111111111111".into());
        for b in backups_of(&f) { std::fs::remove_file(b).unwrap(); }
        write_parts(&d.join("Backups/Other.togeda"), &other, 0.0).unwrap();
        let mut s = salvage(&f).unwrap();
        fill_from_backups(&mut s, &backups_of(&f));
        assert!(s.found.song_from.is_none() && s.found.words()[0] == "the project couldn't be read");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_bad_setting_only_a_version_names_comes_back_too() {
        let d = dir("ver");
        let f = d.join("a.togeda");
        let (old, new) = (crate::audio::sha256_hex(b"old"), crate::audio::sha256_hex(b"new"));
        // A version saved while the insert played `old`; the insert plays `new` now.
        let doc = loro::LoroDoc::new();
        doc.import(&song(&old)).unwrap();
        let vv = crate::edit::restore::vv_hex(&doc);
        let tree = doc.get_tree("structure");
        let n = tree.roots()[0];
        let slot = tree.get_meta(n).unwrap().insert_container("fx:s1", loro::LoroMap::new()).unwrap();
        slot.insert("plugin", "AU:Test").unwrap();
        slot.insert("sh", new.as_str()).unwrap();
        doc.commit();
        let version = crate::types::LocalVersion { id: "v1".into(), kind: "named".into(), vv, ..Default::default() };
        let mut p = parts(&new, false);
        p.song = doc.export(loro::ExportMode::Snapshot).unwrap();
        p.versions = vec![version];
        p.plugins = BTreeMap::from([(new.clone(), b"new".to_vec()), (old.clone(), b"old".to_vec())]);
        write_parts(&d.join("Backups/Night Drive 2026-12-01 10.00.00.togeda"), &p, 0.0).unwrap();
        p.plugins.insert(old.clone(), b"damaged".to_vec());
        write_parts(&f, &p, 0.0).unwrap();
        let mut s = salvage(&f).unwrap();
        assert_eq!((s.found.plugins_bad, s.found.plugins_missing.len()), (1, 0), "the arrangement has what it plays");
        assert_eq!(missing_version_settings(&s.parts), BTreeSet::from([old.clone()]));
        fill_from_backups(&mut s, &backups_of(&f));
        assert_eq!((s.found.plugins_back, s.parts.plugins.get(&old).map(Vec::as_slice)), (1, Some(&b"old"[..])));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_missing_setting_with_no_backup_opens_with_defaults() {
        let d = dir("miss");
        let f = d.join("a.togeda");
        let h = crate::audio::sha256_hex(b"omni");
        write_parts(&f, &parts(&h, false), 0.0).unwrap();
        let mut s = salvage(&f).unwrap();
        fill_from_backups(&mut s, &backups_of(&f));
        assert!(!s.found.damaged(), "nothing in the file to rewrite");
        assert_eq!(s.found.words(), ["1 plug-in opens with default settings"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn kept_copies_are_named_and_a_newer_format_is_refused() {
        assert!(is_kept_copy("A (recovered).togeda") && is_kept_copy("A (damaged 2026-12-02 10.00.00).togeda") && is_kept_copy("A (before format 1).togeda"));
        assert!(is_kept_copy("A (not recovered 2026-12-02 10.00.00).togeda"));
        assert!(!is_kept_copy("A 2026-12-02 10.00.00.togeda"));
        // A project's own name is not Togeda's tag: its timed backups are pruned.
        assert!(!is_kept_copy("Demo (damaged goods) 2026-12-02 10.00.00.togeda") && !is_kept_copy("B (before format x) 2026-12-02 10.00.00.togeda"));
        let d = dir("newer");
        let f = d.join("n.togeda");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("togeda.json", o).unwrap();
        std::io::Write::write_all(&mut z, br#"{"format":99}"#).unwrap();
        z.finish().unwrap();
        assert!(salvage(&f).err().unwrap().to_string().contains("newer Togeda"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
