//! The `.togeda` file (web/src/arrange/songFile.ts): a zip with `togeda.json`, `song.loro`,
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
    let mut head = [0u8; 4];
    f.read_exact(&mut head)?;
    if head != [0x50, 0x4b, 3, 4] {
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
        parts.plugins.insert(hash.to_string(), b);
    }
    Ok(parts)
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
pub fn write_parts(path: &Path, parts: &Parts, at: f64) -> Result<()> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(File::create(path)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut info = serde_json::Map::new();
    info.insert("format".into(), FORMAT.into());
    info.insert("project".into(), parts.project.clone().map_or(Value::Null, Value::from));
    info.insert("name".into(), parts.name.clone().map_or(Value::Null, Value::from));
    info.insert("at".into(), at.into());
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
    z.finish()?;
    Ok(())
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

/// A lock whose holder is gone: its process no longer exists. A lock with no readable process id (an older
/// version's) counts as stale after 10 minutes. A live holder's lock is never taken over, however long it is held.
fn stale(l: &Path) -> bool {
    let text = std::fs::read_to_string(l).unwrap_or_default();
    match text.split(':').next().and_then(|p| p.trim().parse::<i32>().ok()) {
        Some(pid) if pid > 0 => unsafe { libc::kill(pid, 0) != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) },
        _ => std::fs::metadata(l).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() > 600),
    }
}

fn lock_path(file: &Path) -> PathBuf { PathBuf::from(format!("{}.lock", file.display())) }

/// One try: Ok(None) when someone else holds it.
fn take(l: &Path) -> Result<Option<FileLock>> {
    use std::io::Write;
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(l) {
            Ok(mut f) => {
                let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
                let token = format!("{}:{ns}", std::process::id());
                f.write_all(token.as_bytes())?;
                return Ok(Some(FileLock { path: l.to_path_buf(), token }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // A dead holder's lock goes.
                if stale(l) { let _ = std::fs::remove_file(l); continue; }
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
}
