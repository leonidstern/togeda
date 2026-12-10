//! The `.togeda` file (web/src/arrange/songFile.ts (deleted with the web editor)): a zip with `togeda.json`, `song.loro`,
//! `comments.loro`, `plugins/<sha256>` and `versions.json`, or a first-version bare snapshot.
use crate::read::{read_song, Inputs};
use crate::types::{LocalVersion, Song};
use crate::util::utf16_prefix;
use anyhow::{anyhow, Context, Result};
use loro::LoroDoc;
use serde_json::Value;
use std::{collections::BTreeMap, fs::File, io::Read, path::{Path, PathBuf}, time::{Duration, Instant}};

pub const FORMAT: u64 = 1;

/// The parts of a `.togeda`.
#[derive(Default)]
pub struct Parts {
    pub project: Option<String>,
    pub name: Option<String>,
    pub song: Vec<u8>,
    pub comments: Option<Vec<u8>>,
    /// Plug-in settings by SHA-256.
    pub plugins: BTreeMap<String, Vec<u8>>,
    pub versions: Vec<LocalVersion>,
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `cleanVersions` (localVersions.ts): the versions in a list, anything else left out.
pub fn clean_versions(v: &Value) -> Vec<LocalVersion> {
    let Some(a) = v.as_array() else { return vec![] };
    a.iter().filter_map(|x| {
        let o = x.as_object()?;
        let id = o.get("id")?.as_str()?;
        let kind = o.get("kind")?.as_str().filter(|k| matches!(*k, "auto" | "named" | "restore"))?;
        let at = o.get("at")?.as_f64()?;
        let vv = o.get("vv")?.as_str().filter(|s| s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))?;
        Some(LocalVersion {
            id: id.to_string(), kind: kind.to_string(),
            name: o.get("name").and_then(Value::as_str).map(|s| utf16_prefix(s, 200)),
            at, by: o.get("by").and_then(Value::as_str).map(|s| utf16_prefix(s, 100)).unwrap_or_default(), vv: vv.to_string(),
            deleted: o.get("deleted").is_some_and(|d| !matches!(d, Value::Null | Value::Bool(false)) && d != &Value::from(0) && d != &Value::from("")),
            ed: o.get("ed").and_then(Value::as_f64),
        })
    }).collect()
}

pub fn read_parts(path: &Path) -> Result<Parts> {
    let mut f = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut head = [0u8; 5];
    // Like songFile.ts isZip: a zip starts PK 3 4 and has more after it; anything else (a file under 5 bytes too)
    // is a bare song snapshot, which then fails to import with its own message.
    let n = f.read(&mut head)?;
    if n < 5 || head[..4] != [0x50, 0x4b, 3, 4] {
        return Ok(Parts { song: std::fs::read(path)?, ..Default::default() });
    }
    let mut z = zip::ZipArchive::new(File::open(path)?)?;
    let mut parts = Parts::default();
    let info: Option<Value> = z.by_name("togeda.json").ok().and_then(|mut e| {
        let mut s = String::new();
        e.read_to_string(&mut s).ok()?;
        serde_json::from_str(&s).ok()
    }).filter(Value::is_object);
    if let Some(i) = &info {
        if i.get("format").and_then(Value::as_u64).is_some_and(|f| f > FORMAT) {
            return Err(anyhow!("This project was saved by a newer Togeda. Update Togeda, then open it again."));
        }
        parts.project = i.get("project").and_then(Value::as_str).filter(|s| is_uuid(s)).map(str::to_lowercase);
        parts.name = i.get("name").and_then(Value::as_str).map(|s| utf16_prefix(s, 200));
    }
    z.by_name("song.loro").map_err(|_| anyhow!("This .togeda has no project in it."))?.read_to_end(&mut parts.song)?;
    if let Ok(mut e) = z.by_name("comments.loro") {
        let mut b = vec![];
        e.read_to_end(&mut b)?;
        parts.comments = Some(b);
    }
    if let Ok(mut e) = z.by_name("versions.json") {
        let mut s = String::new();
        if e.read_to_string(&mut s).is_ok() {
            if let Ok(v) = serde_json::from_str::<Value>(&s) { parts.versions = v.get("versions").map(clean_versions).unwrap_or_default(); }
        }
    }
    let names: Vec<String> = z.file_names().map(str::to_string).collect();
    for n in names {
        let Some(hash) = n.strip_prefix("plugins/") else { continue };
        if !crate::schema::is_sha(hash) { continue; }
        let mut b = vec![];
        z.by_name(&n)?.read_to_end(&mut b)?;
        let b = settings_part(hash, &b).unwrap_or(b);
        parts.plugins.insert(hash.to_string(), b);
    }
    if let Some(i) = &info { crate::backup::fill_shared(path, i, &mut parts.plugins); }
    Ok(parts)
}

/// A `plugins/<sha256>` part as the plug-ins take it: its own bytes when they hash to its name. `togeda` (until
/// 2026-12-07) kept large settings as their base64 text under the hash of the decoded bytes; those are decoded here, so
/// the plug-ins get their settings instead of the defaults (every Omnisphere an agent set up played its default patch).
/// None when neither matches.
pub fn settings_part(hash: &str, b: &[u8]) -> Option<Vec<u8>> {
    if crate::audio::sha256_hex(b) == hash { return Some(b.to_vec()); }
    let text = !b.is_empty() && b.iter().all(|c| c.is_ascii_alphanumeric() || b"+/=\r\n".contains(c));
    let raw = if text { crate::util::b64_decode(std::str::from_utf8(b).ok()?)? } else { return None };
    (crate::audio::sha256_hex(&raw) == hash).then_some(raw)
}

/// Opens a `.togeda` as a whole `Song`.
pub fn open_song(path: &Path) -> Result<Song> {
    let parts = read_parts(path)?;
    let doc = LoroDoc::new();
    doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    let comments = match &parts.comments {
        Some(b) => { let c = LoroDoc::new(); c.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?; Some(c) }
        None => None,
    };
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(read_song(Inputs {
        doc: &doc, project_id: parts.project.clone(), name_hint: parts.name.clone().unwrap_or(stem), comments: comments.as_ref(),
        versions: parts.versions.clone(), plugins: parts.plugins.iter().map(|(k, v)| (k.clone(), v.len())).collect(),
    }))
}

/// Writes the parts as a `.togeda` zip (songFile.ts songFileBlob): togeda.json, song.loro, comments.loro,
/// plugins/<sha256>, versions.json. `at` is the time in `togeda.json`.
pub fn write_parts(path: &Path, parts: &Parts, at: f64) -> Result<()> { write_parts_with(path, parts, at, &[]) }

/// `write_parts`, naming in `togeda.json` the plug-in settings kept outside the file (`shared`: a backup's, in its
/// project's plug-in store, `backup::store_for`); `read_parts` brings them back from there.
pub fn write_parts_with(path: &Path, parts: &Parts, at: f64, shared: &[String]) -> Result<()> {
    write_parts_packed(path, parts, at, shared, Pack::File)
}

/// How hard a write compresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    /// A project file or a backup: deflate level 3.
    File,
    /// The hidden copy of unsaved edits, written after every edit: stored, not deflated (real-use profile rec 10, Leo
    /// 2026-12-05). o11 Spot: 8 ms instead of 23 ms a write, 7.5 MB instead of 0.8 MB. Level 1 saved only 4 ms. Nobody
    /// keeps it: Save writes the real file compressed.
    Working,
}

/// `write_parts_with` at a chosen compression.
pub fn write_parts_packed(path: &Path, parts: &Parts, at: f64, shared: &[String], pack: Pack) -> Result<()> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(File::create(path)?);
    // Compressed (lean folders rec 4, Leo 2026-12-03): plug-in settings are mostly text, so a file and each of its
    // backups shrink about 8 times (12 MB to 1.6 MB measured). Level 3 keeps a save quick; every reader inflates.
    let opts = match pack {
        Pack::File => zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(3)),
        Pack::Working => zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    };
    let mut info = serde_json::Map::new();
    info.insert("format".into(), FORMAT.into());
    info.insert("project".into(), parts.project.clone().map_or(Value::Null, Value::from));
    info.insert("name".into(), parts.name.clone().map_or(Value::Null, Value::from));
    info.insert("at".into(), at.into());
    if !shared.is_empty() { info.insert("shared".into(), shared.into()); }
    z.start_file("togeda.json", opts)?;
    z.write_all(serde_json::to_string(&Value::Object(info))?.as_bytes())?;
    z.start_file("song.loro", opts)?;
    z.write_all(&parts.song)?;
    if let Some(c) = &parts.comments { z.start_file("comments.loro", opts)?; z.write_all(c)?; }
    for (h, b) in &parts.plugins { z.start_file(format!("plugins/{h}"), opts)?; z.write_all(b)?; }
    if !parts.versions.is_empty() {
        z.start_file("versions.json", opts)?;
        z.write_all(serde_json::to_string(&serde_json::json!({ "versions": parts.versions }))?.as_bytes())?;
    }
    // On the disk before the caller renames it over the project: a crash or power loss right after leaves the old
    // file or the new one, never an empty one.
    z.finish()?.sync_all()?;
    Ok(())
}

/// After a rename into `file`'s folder: the folder's entry is on the disk too (a no-op where folders can't be synced).
pub fn sync_dir(file: &Path) {
    #[cfg(unix)]
    if let Some(d) = file.parent() {
        if let Ok(f) = File::open(if d.as_os_str().is_empty() { Path::new(".") } else { d }) { let _ = f.sync_all(); }
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Why a project file can't be written where it is (deeper recs 9), or None: a locked file (Finder's Locked or no
/// write permission), a read-only disk (a disk image, a shared volume) or a folder Togeda can't write in. Checked
/// when the project opens, so it opens read-only instead of failing every save.
pub fn read_only(file: &Path) -> Option<String> {
    let meta = std::fs::metadata(file).ok()?;
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const UF_IMMUTABLE: u32 = 0x2; // Finder's Locked
        if meta.st_flags() & UF_IMMUTABLE != 0 { return Some("the file is locked in the Finder".into()); }
    }
    if meta.permissions().readonly() { return Some("the file is locked".into()); }
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) {
            let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
            if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 && st.f_flag & libc::ST_RDONLY != 0 {
                return Some("it is on a read-only disk".into());
            }
        }
    }
    // The folder: saves write a new file beside the project and rename it over (and keep a lock file there).
    let probe = dir.join(format!(".togeda-write-check-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => { let _ = std::fs::remove_file(&probe); None }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
        Err(_) => Some("Togeda can't write in its folder".into()),
    }
}

/// A lock file held until dropped. The file holds this holder's token (`<pid>:<nanos>`), and drop removes it only
/// while it still does: a lock taken over by another holder meanwhile is theirs, never deleted by a late drop.
#[derive(Debug)]
pub struct FileLock { path: PathBuf, token: String }
impl FileLock {
    /// Takes over a lock file this process just made (its content is the token).
    pub fn own(path: PathBuf) -> Self {
        let token = std::fs::read_to_string(&path).unwrap_or_default();
        FileLock { path, token }
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.path).is_ok_and(|t| t == self.token) { let _ = std::fs::remove_file(&self.path); }
    }
}

/// The lock was busy (another writer holds it): the one error `lock` and `try_lock` give for it.
#[derive(Debug)]
pub struct LockBusy(pub String);
impl std::fmt::Display for LockBusy { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) } }
impl std::error::Error for LockBusy {}

/// A lock whose holder is gone: its process no longer exists. A lock with no id (empty: made in place on a disk without
/// links, its maker may still be about to write) or some other text (an older version's) counts as stale after 10
/// minutes. `take` links a written lock in, so a Save killed while locking (kill_recover) leaves no empty lock where
/// links work. A live holder's lock is never taken over, however long it is held.
fn stale(l: &Path) -> bool {
    let text = std::fs::read_to_string(l).unwrap_or_default();
    let older_than = |secs: u64| std::fs::metadata(l).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() >= secs);
    match text.split(':').next().and_then(|p| p.trim().parse::<i32>().ok()) {
        Some(pid) if pid > 0 => unsafe { libc::kill(pid, 0) != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) },
        _ => older_than(600),
    }
}

/// Token files a killed locker left beside the lock (`<lock>.<pid>.<ns>.tmp` whose process is gone): the next lock
/// taken clears them, so failures don't pile up beside the project.
fn sweep_tokens(l: &Path) {
    let (Some(dir), Some(name)) = (l.parent(), l.file_name().and_then(|n| n.to_str())) else { return };
    let Ok(rd) = std::fs::read_dir(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }) else { return };
    let me = std::process::id();
    for e in rd.flatten() {
        let n = e.file_name();
        let Some(rest) = n.to_str().and_then(|n| n.strip_prefix(name)).and_then(|r| r.strip_prefix('.')).and_then(|r| r.strip_suffix(".tmp")) else { continue };
        let Some(pid) = rest.split('.').next().and_then(|p| p.parse::<i32>().ok()) else { continue };
        let gone = pid > 0 && pid as u32 != me && unsafe { libc::kill(pid, 0) != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) };
        if gone { let _ = std::fs::remove_file(e.path()); }
    }
}

fn lock_path(file: &Path) -> PathBuf { PathBuf::from(format!("{}.lock", file.display())) }

/// One try: Ok(None) when someone else holds it. The token is written to a file of its own first and that file is
/// linked in as the lock, so a lock file is never seen empty while its maker lives (a maker paused between making it
/// and writing its id would block others for 10 minutes if killed there). The token's file is made new (never through
/// a link someone left at its name). Where links can't be made (some network disks), the lock is made in place.
fn take(l: &Path) -> Result<Option<FileLock>> {
    use std::io::Write;
    loop {
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let token = format!("{}:{ns}", std::process::id());
        let tmp = PathBuf::from(format!("{}.{}.{ns}.tmp", l.display(), std::process::id()));
        let wrote = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).and_then(|mut f| f.write_all(token.as_bytes()));
        let linked = wrote.as_ref().map(|_| std::fs::hard_link(&tmp, l)).map_err(|_| ());
        if wrote.is_ok() { let _ = std::fs::remove_file(&tmp); }
        let made = match linked {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            // No links here (or no room for the token's file): make the lock in place.
            _ => std::fs::OpenOptions::new().write(true).create_new(true).open(l).and_then(|mut f| {
                f.write_all(token.as_bytes()).inspect_err(|_| { let _ = std::fs::remove_file(l); })
            }),
        };
        match made {
            Ok(()) => {
                // Off the caller's thread (the window takes the lock with no wait): the folder walk never delays it.
                let lp = l.to_path_buf();
                let _ = std::thread::Builder::new().name("lock-sweep".into()).spawn(move || sweep_tokens(&lp));
                return Ok(Some(FileLock { path: l.to_path_buf(), token }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // A dead holder's lock goes.
                if stale(l) && std::fs::remove_file(l).is_ok() { continue; }
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// One writer at a time: `<file>.lock`, made with O_EXCL (what `togeda` and the window share); one whose process
/// is gone is a crashed run's and is taken over. Waits up to 30 s, then fails with `LockBusy(busy(file, lock))`.
pub fn lock(file: &Path, busy: impl Fn(&Path, &Path) -> String) -> Result<FileLock> { lock_for(file, busy, Duration::from_secs(30)) }

/// The same, waiting at most `wait` (zero: one try, never sleeps: for a thread that must not block).
pub fn lock_for(file: &Path, busy: impl Fn(&Path, &Path) -> String, wait: Duration) -> Result<FileLock> {
    let l = lock_path(file);
    let until = Instant::now() + wait;
    loop {
        if let Some(k) = take(&l)? { return Ok(k); }
        if Instant::now() >= until { return Err(anyhow::Error::new(LockBusy(busy(file, &l)))); }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        std::thread::sleep(Duration::from_millis(15 + ms % 30));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_locked_file_is_read_only() {
        let dir = std::env::temp_dir().join(format!("togeda-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("P.togeda");
        std::fs::write(&f, b"x").unwrap();
        use super::read_only;
        assert_eq!(read_only(&f), None, "a file in a folder Togeda writes");
        let mut p = std::fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&f, p.clone()).unwrap();
        assert_eq!(read_only(&f).as_deref(), Some("the file is locked"));
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&f, p).unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().count() == 1, "the check leaves nothing behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn lock_is_exclusive_and_released() {
        let dir = std::env::temp_dir().join(format!("togeda-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.togeda");
        let l = PathBuf::from(format!("{}.lock", f.display()));
        let held = lock(&f, |_, _| "busy".into()).unwrap();
        assert!(l.exists());
        drop(held);
        assert!(!l.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_token_file_left_by_a_killed_locker_is_cleared_by_the_next_lock() {
        let dir = std::env::temp_dir().join(format!("togeda-lock-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let l = dir.join("a.togeda.lock");
        let dead = dir.join("a.togeda.lock.2147483646.123.tmp"); // no such process
        let live = dir.join(format!("a.togeda.lock.{}.5.tmp", std::process::id()));
        std::fs::write(&dead, "x").unwrap();
        std::fs::write(&live, "x").unwrap();
        let held = take(&l).unwrap().expect("free");
        for _ in 0..200 { if !dead.exists() { break; } std::thread::sleep(Duration::from_millis(5)); } // swept behind
        assert!(!dead.exists() && live.exists(), "only a dead locker's token file goes");
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_new_lock_holds_its_holders_id_from_the_start() {
        let dir = std::env::temp_dir().join(format!("togeda-lock-linked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let l = dir.join("a.togeda.lock");
        let held = take(&l).unwrap().expect("free");
        let text = std::fs::read_to_string(&l).unwrap();
        assert!(text.starts_with(&format!("{}:", std::process::id())), "never empty, so never taken for a dead maker's: {text:?}");
        assert!(take(&l).unwrap().is_none(), "held");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no token file left beside it");
        drop(held);
        assert!(!l.exists());
    }

    #[test]
    fn an_empty_lock_is_kept_ten_minutes_since_its_maker_may_still_write_its_id() {
        let dir = std::env::temp_dir().join(format!("togeda-lock-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.togeda");
        let l = PathBuf::from(format!("{}.lock", f.display()));
        std::fs::write(&l, b"").unwrap(); // made, then killed before its id was written
        let age = |secs| std::fs::File::options().write(true).open(&l).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(secs)).unwrap();
        age(30);
        assert!(lock_for(&f, |_, _| "busy".into(), Duration::ZERO).is_err(), "an empty lock may be a paused writer about to write its id");
        age(601);
        let held = lock_for(&f, |_, _| "busy".into(), Duration::ZERO).expect("an empty lock 10 minutes old is a dead writer's");
        drop(held);
        assert!(!l.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use std::io::Write;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("togeda-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const PROJECT: &str = "0e9b6c62-1111-4222-8333-444455556666";

    /// A small Loro snapshot with `bpm` in meta.
    fn snapshot(bpm: f64) -> Vec<u8> {
        let doc = LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("schema", 1).unwrap();
        meta.insert("ppq", 960).unwrap();
        meta.insert("rate", 48000).unwrap();
        meta.insert("bpm", bpm).unwrap();
        doc.commit();
        doc.export(loro::ExportMode::Snapshot).unwrap()
    }

    /// A zip with the given entries, stored.
    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (n, b) in entries {
            z.start_file(*n, o).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap();
    }

    fn version(id: &str, kind: &str, deleted: bool, ed: Option<f64>) -> LocalVersion {
        LocalVersion {
            id: id.into(),
            kind: kind.into(),
            name: (kind == "named").then(|| "Mix \u{1F3B5}".to_string()),
            at: 1.7e12,
            by: "anna".into(),
            vv: "00ab".into(),
            deleted,
            ed,
        }
    }

    #[test]
    fn everything_round_trips() {
        let d = dir("all");
        let f = d.join("all.togeda");
        let comments = LoroDoc::new();
        comments.get_map("comments").insert("c1", "x").unwrap();
        comments.commit();
        let p1 = "a".repeat(64);
        let p2 = "0123456789abcdef".repeat(4);
        let parts = Parts {
            project: Some(PROJECT.to_uppercase()),
            name: Some("Night Drive".into()),
            song: snapshot(100.0),
            comments: Some(comments.export(loro::ExportMode::Snapshot).unwrap()),
            plugins: BTreeMap::from([
                (p1.clone(), vec![9, 8, 7]),
                (p2.clone(), b"settings".to_vec()),
            ]),
            versions: vec![
                version("v1", "named", false, None),
                version("v2", "auto", true, Some(5.0)),
                version("v3", "restore", false, Some(0.5)),
            ],
        };
        write_parts(&f, &parts, 1.0).unwrap();
        let names: Vec<String> = zip::ZipArchive::new(File::open(&f).unwrap())
            .unwrap()
            .file_names()
            .map(str::to_string)
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(
            sorted,
            [
                format!("plugins/{p1}"),
                format!("plugins/{p2}"),
                "comments.loro".into(),
                "song.loro".into(),
                "togeda.json".into(),
                "versions.json".into()
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
        );
        let back = read_parts(&f).unwrap();
        // The id reads back lower-cased, like the page.
        assert_eq!(back.project.as_deref(), Some(PROJECT));
        assert_eq!(back.name, parts.name);
        assert_eq!(back.song, parts.song);
        assert_eq!(back.comments, parts.comments);
        assert_eq!(back.plugins, parts.plugins);
        assert_eq!(back.versions.len(), 3);
        for (a, b) in back.versions.iter().zip(&parts.versions) {
            assert_eq!(
                (&a.id, &a.kind, &a.name, a.at, &a.by, &a.vv, a.deleted, a.ed),
                (&b.id, &b.kind, &b.name, b.at, &b.by, &b.vv, b.deleted, b.ed)
            );
        }
        let song = open_song(&f).unwrap();
        assert_eq!(song.bpm, 100.0);
        assert_eq!(song.plugins.get(&p1), Some(&3));
        assert_eq!(song.plugins.get(&p2), Some(&8));
        assert_eq!(song.versions.len(), 3);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn no_versions_means_no_versions_entry() {
        let d = dir("nov");
        let f = d.join("a.togeda");
        write_parts(
            &f,
            &Parts {
                song: snapshot(90.0),
                ..Default::default()
            },
            0.0,
        )
        .unwrap();
        let z = zip::ZipArchive::new(File::open(&f).unwrap()).unwrap();
        assert!(!z
            .file_names()
            .any(|n| n == "versions.json" || n == "comments.loro"));
        let back = read_parts(&f).unwrap();
        assert!(
            back.comments.is_none()
                && back.versions.is_empty()
                && back.plugins.is_empty()
                && back.project.is_none()
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_bare_snapshot_opens_without_comments_or_plugins() {
        let d = dir("bare");
        let f = d.join("First Draft.togeda");
        let snap = snapshot(133.0);
        std::fs::write(&f, &snap).unwrap();
        let parts = read_parts(&f).unwrap();
        assert_eq!(parts.song, snap);
        assert!(
            parts.project.is_none()
                && parts.name.is_none()
                && parts.comments.is_none()
                && parts.plugins.is_empty()
                && parts.versions.is_empty()
        );
        let song = open_song(&f).unwrap();
        // No index: the name comes from the file's name, there is no project id.
        assert_eq!(
            (song.bpm, song.name.as_str(), song.project_id.clone()),
            (133.0, "First Draft", None)
        );
        assert!(song.comments.is_empty() && song.versions.is_empty() && song.plugins.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_under_five_bytes_is_a_bare_song_that_fails_to_import() {
        let d = dir("tiny");
        for (i, bytes) in [&b""[..], b"PK", b"abc", b"PK\x03\x04"]
            .into_iter()
            .enumerate()
        {
            let f = d.join(format!("t{i}.togeda"));
            std::fs::write(&f, bytes).unwrap();
            assert_eq!(read_parts(&f).unwrap().song, bytes, "{bytes:?}");
            let e = open_song(&f).err().expect("not a song").to_string();
            assert!(e.starts_with("song.loro:"), "{e}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_newer_format_is_refused() {
        let d = dir("newer");
        let f = d.join("n.togeda");
        zip_of(
            &f,
            &[
                ("togeda.json", br#"{"format":2,"project":null,"name":"x"}"#),
                ("song.loro", &snapshot(120.0)),
            ],
        );
        let e = read_parts(&f).err().expect("refused").to_string();
        assert!(e.contains("newer Togeda"), "{e}");
        assert!(open_song(&f).is_err());
        // The current format, and a missing or non-number format, open.
        for idx in [
            &br#"{"format":1}"#[..],
            br#"{"name":"x"}"#,
            br#"{"format":"9"}"#,
        ] {
            zip_of(&f, &[("togeda.json", idx), ("song.loro", &snapshot(120.0))]);
            read_parts(&f).unwrap();
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_malformed_index_still_opens_with_the_file_name() {
        let d = dir("badidx");
        let f = d.join("Rough Mix.togeda");
        for idx in [
            &b"{not json"[..],
            b"null",
            b"[1,2]",
            b"42",
            b"",
            &[0xff, 0xfe],
        ] {
            zip_of(&f, &[("togeda.json", idx), ("song.loro", &snapshot(111.0))]);
            let p = read_parts(&f).unwrap();
            assert!(p.project.is_none() && p.name.is_none(), "{idx:?}");
            let s = open_song(&f).unwrap();
            assert_eq!((s.bpm, s.name.as_str()), (111.0, "Rough Mix"));
        }
        // No index at all.
        zip_of(&f, &[("song.loro", &snapshot(111.0))]);
        assert_eq!(open_song(&f).unwrap().bpm, 111.0);
        // A project that is no id is left out; a name is cut to 200 characters.
        let long = "n".repeat(300);
        zip_of(
            &f,
            &[
                (
                    "togeda.json",
                    format!(r#"{{"format":1,"project":"nope","name":"{long}"}}"#).as_bytes(),
                ),
                ("song.loro", &snapshot(111.0)),
            ],
        );
        let p = read_parts(&f).unwrap();
        assert_eq!((p.project, p.name.map(|n| n.len())), (None, Some(200)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_zip_without_a_song_says_so() {
        let d = dir("nosong");
        let f = d.join("x.togeda");
        zip_of(
            &f,
            &[("togeda.json", br#"{"format":1}"#), ("comments.loro", b"x")],
        );
        let e = read_parts(&f).err().expect("no song").to_string();
        assert!(e.contains("no project in it"), "{e}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_sha_named_plugin_entries_are_read() {
        let d = dir("plug");
        let f = d.join("p.togeda");
        let ok = "b".repeat(64);
        let upper = "B".repeat(64);
        let short = "b".repeat(63);
        zip_of(
            &f,
            &[
                ("song.loro", &snapshot(120.0)),
                (&format!("plugins/{ok}"), b"ok"),
                (&format!("plugins/{upper}"), b"upper"),
                (&format!("plugins/{short}"), b"short"),
                ("plugins/", b""),
                ("plugins/notahash", b"x"),
                (&format!("other/{ok}"), b"x"),
            ],
        );
        let p = read_parts(&f).unwrap();
        assert_eq!(p.plugins.keys().collect::<Vec<_>>(), [&ok]);
        assert_eq!(p.plugins[&ok], b"ok");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn settings_an_older_togeda_kept_as_base64_text_open_as_the_plug_ins_bytes() {
        // `togeda fx … patch` kept an Omnisphere's settings as base64 text named by the decoded bytes' hash: the window
        // handed the text to the plug-in and the file check called it damaged, so every Omnisphere played its default.
        let d = dir("b64part");
        let f = d.join("p.togeda");
        let raw: Vec<u8> = b"bplist00\x00\x01\xffOmnisphere multi".to_vec();
        let h = crate::audio::sha256_hex(&raw);
        let text = crate::util::b64_encode(&raw);
        let ok = crate::audio::sha256_hex(b"plain");
        zip_of(&f, &[("song.loro", &snapshot(120.0)), (&format!("plugins/{h}"), text.as_bytes()), (&format!("plugins/{ok}"), b"plain")]);
        let p = read_parts(&f).unwrap();
        assert_eq!(p.plugins[&h], raw, "decoded");
        assert_eq!(p.plugins[&ok], b"plain", "bytes that match their name stay as they are");
        let c = crate::check::salvage(&f).unwrap();
        assert_eq!((c.found.plugins_bad, c.parts.plugins.get(&h)), (0, Some(&raw)), "not damaged");
        assert_eq!(settings_part(&h, b"not it"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn versions_json_is_cleaned_and_bad_json_is_empty() {
        let d = dir("ver");
        let f = d.join("v.togeda");
        let good = serde_json::json!({ "versions": [
            { "id": "a", "kind": "named", "name": "ok", "at": 5, "by": "x", "vv": "00ff" },
            { "id": "b", "kind": "auto", "at": 6, "vv": "", "deleted": true, "ed": 2 },
            { "id": "c", "kind": "bogus", "at": 7, "vv": "00" },
            { "id": "d", "kind": "auto", "at": 8, "vv": "XYZ" },
            { "kind": "auto", "at": 9, "vv": "00" },
            "junk",
        ] });
        zip_of(
            &f,
            &[
                ("song.loro", &snapshot(120.0)),
                ("versions.json", good.to_string().as_bytes()),
            ],
        );
        let v = read_parts(&f).unwrap().versions;
        assert_eq!(
            v.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(!v[0].deleted && v[0].ed.is_none() && v[0].by == "x");
        assert!(v[1].deleted && v[1].ed == Some(2.0) && v[1].by.is_empty() && v[1].name.is_none());
        for bad in [&b"{oops"[..], b"[]", br#"{"versions":"no"}"#, b""] {
            zip_of(
                &f,
                &[("song.loro", &snapshot(120.0)), ("versions.json", bad)],
            );
            assert!(read_parts(&f).unwrap().versions.is_empty(), "{bad:?}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `crates/fixtures/format/full.togeda` was written once by the old TypeScript writer (songFileBlob, via
    /// crates/project/parity/make-format-fixture.mjs) and is frozen: the format stays readable after web/src is gone.
    #[test]
    fn the_typescript_written_file_opens_fully() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/format/full.togeda");
        let z = zip::ZipArchive::new(File::open(&f).unwrap()).unwrap();
        let mut names: Vec<&str> = z.file_names().collect();
        names.sort();
        assert_eq!(
            names,
            [
                "comments.loro",
                "plugins/1111111111111111111111111111111111111111111111111111111111111111",
                "plugins/2222222222222222222222222222222222222222222222222222222222222222",
                "song.loro",
                "togeda.json",
                "versions.json",
            ]
        );
        let p = read_parts(&f).unwrap();
        assert_eq!(
            (p.project.as_deref(), p.name.as_deref()),
            (Some(PROJECT), Some("Night Drive"))
        );
        assert!(!p.song.is_empty() && p.comments.as_ref().is_some_and(|c| !c.is_empty()));
        assert_eq!(p.plugins["1".repeat(64).as_str()], b"settings one");
        assert_eq!(p.plugins["2".repeat(64).as_str()], b"two");
        assert_eq!(p.versions.len(), 3);
        assert_eq!(
            (
                p.versions[0].id.as_str(),
                p.versions[0].kind.as_str(),
                p.versions[0].name.as_deref(),
                p.versions[0].vv.as_str()
            ),
            ("v1", "named", Some("First mix"), "00ab")
        );
        assert!(
            p.versions[1].deleted && p.versions[1].ed == Some(5.0) && p.versions[1].name.is_none()
        );
        assert_eq!(
            (p.versions[2].kind.as_str(), p.versions[2].by.as_str()),
            ("restore", "ben")
        );

        let s = open_song(&f).unwrap();
        assert_eq!(
            (s.project_id.as_deref(), s.name.as_str(), s.bpm, s.sig),
            (Some(PROJECT), "Night Drive", 96.0, (3, 4))
        );
        assert_eq!(s.tracks.len(), 1);
        assert_eq!(s.tracks[0].name, "Bass");
        assert_eq!(s.clips.len(), 1);
        assert_eq!(s.clips[0].name, "Line");
        assert_eq!(s.comments.len(), 1);
        assert_eq!(
            (s.comments[0].author.as_str(), s.comments[0].body.as_str()),
            ("anna", "Louder bass")
        );
        assert_eq!(s.comments[0].replies.len(), 1);
        assert_eq!(s.comments[0].replies[0].body, "Done");
        assert_eq!(s.versions.len(), 3);
        assert_eq!(s.plugins.values().copied().collect::<Vec<_>>(), [12, 3]);
    }

    #[test]
    fn a_late_drop_leaves_another_holders_lock_and_no_wait_is_busy_at_once() {
        let dir = std::env::temp_dir().join(format!("togeda-lock2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.togeda");
        let l = lock_path(&f);
        let mine = lock(&f, |_, _| "busy".into()).unwrap();
        // The lock file is replaced by another holder's (a live process: this one's id with another token).
        std::fs::write(&l, format!("{}:other", std::process::id())).unwrap();
        drop(mine);
        assert!(l.exists(), "someone else's lock stays");
        let t = Instant::now();
        let e = lock_for(&f, |_, _| "busy".into(), Duration::ZERO).unwrap_err();
        assert!(e.downcast_ref::<LockBusy>().is_some() && t.elapsed() < Duration::from_millis(200), "no waiting");
        // A holder that is gone is stale and taken over; an old lock of a live holder is not.
        std::fs::write(&l, "999999999:x").unwrap();
        assert!(lock_for(&f, |_, _| "busy".into(), Duration::ZERO).is_ok());
        std::fs::write(&l, format!("{}:x", std::process::id())).unwrap();
        assert!(lock_for(&f, |_, _| "busy".into(), Duration::ZERO).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parts_round_trip() {
        let dir = std::env::temp_dir().join(format!("togeda-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.togeda");
        let parts = Parts { project: Some("00000000-0000-4000-8000-0000000000a2".into()), name: Some("P".into()), song: vec![1, 2, 3], ..Default::default() };
        write_parts(&f, &parts, 0.0).unwrap();
        let back = read_parts(&f).unwrap();
        assert_eq!((back.project, back.name, back.song), (parts.project, parts.name, parts.song));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plug_in_settings_are_stored_compressed_and_read_back_the_same() {
        let dir = dir("deflate");
        let f = dir.join("p.togeda");
        let state: Vec<u8> = (0..200_000).flat_map(|i| format!("<P id=\"{}\" v=\"0.5\"/>", i % 97).into_bytes()).collect();
        let hash = "a".repeat(64);
        let parts = Parts { song: vec![7; 1000], plugins: [(hash.clone(), state.clone())].into(), ..Default::default() };
        write_parts(&f, &parts, 0.0).unwrap();
        let size = std::fs::metadata(&f).unwrap().len() as usize;
        assert!(size * 5 < state.len(), "{size} bytes for {} of settings", state.len());
        assert_eq!(read_parts(&f).unwrap().plugins[&hash], state);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
