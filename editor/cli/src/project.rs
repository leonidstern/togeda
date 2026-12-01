//! A project on disk: open it, edit it through the project crate's `Editor`, save it back the way
//! `togeda.ts` does (lock file, merge what changed since, backups in Backups/Agents, one move).
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use loro::LoroDoc;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use togeda_project::{
    edit::{Editor, Env},
    file::read_parts,
    types::LocalVersion,
};

pub const BACKUP_EVERY_MS: f64 = 5.0 * 60_000.0;
pub const AGENT_BACKUPS: usize = 20;
pub const NAME_MAX: usize = 1200;

pub struct Open {
    pub file: PathBuf,
    /// The project's folder (its Audio Files, Bounced Files, Picture).
    pub dir: PathBuf,
    /// The folder its file, Backups and the window's heartbeat are in (an alternative's own folder, else `dir`).
    pub own: PathBuf,
    pub ed: Editor,
    pub project: String,
    pub name: String,
    pub plugins: BTreeMap<String, Vec<u8>>,
    pub versions: Vec<LocalVersion>,
    /// The file as this run read it: (mtime ms, size).
    pub read: Option<(f64, i64)>,
    pub agent: String,
    pub what: String,
    pub read_only: bool,
    pub comments_changed: bool,
    pub parts_changed: bool,
}

pub fn stamp(file: &Path) -> (f64, i64) {
    match fs::metadata(file) {
        Ok(m) => (m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0), m.len() as i64),
        Err(_) => (0.0, -1),
    }
}

/// The .togeda of a project: the file itself, or the one in a project folder.
pub fn song_file_of(path: &str) -> Result<PathBuf> {
    let p = resolve(path);
    if p.to_string_lossy().ends_with(".togeda") { return Ok(p); }
    if p.is_dir() {
        let mut f: Vec<String> = fs::read_dir(&p)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".togeda") && !n.starts_with('.')).collect();
        f.sort();
        let own = format!("{}.togeda", basename(&p));
        if let Some(n) = f.iter().find(|n| **n == own).or(f.first()) { return Ok(p.join(n)); }
    }
    bail!("no project at {path} (a project folder or a .togeda file)")
}

pub fn open(path: &str) -> Result<Open> {
    let file = song_file_of(path)?;
    // TODO(window sync): when the Togeda window has the project open, togeda.ts first asks it to write the song
    // (.togeda-inbox/<id>.flush) so the run reads the person's latest. Not ported: see `window_has`.
    let parts = read_parts(&file)?;
    let doc = LoroDoc::new();
    doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    let comments = match &parts.comments { Some(b) => { let c = LoroDoc::new(); c.import(b).map_err(|e| anyhow!("comments.loro: {e}"))?; Some(c) } None => None };
    let ed = Editor::new(doc, comments, "agent", Env::real());
    let meta_name = match ed.doc.get_map("meta").get("name") {
        Some(loro::ValueOrContainer::Value(loro::LoroValue::String(s))) => s.to_string(),
        _ => String::new(),
    };
    let name = if !meta_name.is_empty() { meta_name } else { parts.name.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| stem(&file)) };
    // A backup (Backups/ or Backups/Agents/) reads its project's Audio Files; an alternative its Main's.
    let mut own = file.parent().map(Path::to_path_buf).unwrap_or_default();
    if basename(&own) == "Agents" && own.parent().is_some_and(|p| basename(p) == "Backups") { own = own.parent().unwrap().parent().unwrap().to_path_buf(); }
    else if basename(&own) == "Backups" { own = own.parent().unwrap().to_path_buf(); }
    let dir = if own.parent().is_some_and(|p| basename(p) == "Alternatives") { own.parent().unwrap().parent().unwrap().to_path_buf() } else { own.clone() };
    let read = Some(stamp(&file));
    Ok(Open {
        file, dir, own, ed, project: parts.project.clone().unwrap_or_else(uuid), name, plugins: parts.plugins, versions: parts.versions,
        read, agent: "agent".into(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false,
    })
}

// ---------- the window ----------

/// The Togeda window has the project open (its heartbeat is fresh and its process alive).
/// TODO(window sync): togeda.ts hands its edits to the window through .togeda-inbox/ and lets the window write the
/// file. Until that is ported this only detects the window, and `save` refuses rather than write under it.
pub fn window_has(own: &Path) -> bool {
    if std::env::var("TOGEDA_NO_WINDOW").is_ok_and(|v| !v.is_empty()) { return false; }
    let Ok(text) = fs::read_to_string(own.join(".togeda-window")) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
    let (pid, at) = (v["pid"].as_i64().unwrap_or(0), v["at"].as_f64().unwrap_or(0.0));
    if now_ms() / 1000.0 - at > 4.0 { return false; }
    if pid > 0 && unsafe { libc::kill(pid as i32, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) { return false; }
    v["inbox"].as_bool() != Some(false)
}

// ---------- locks ----------

/// One writer at a time: `<file>.lock`, made with O_EXCL; one older than 60 s is a crashed run's and is taken over.
pub struct FileLock(PathBuf);
impl Drop for FileLock { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
pub fn with_lock(file: &Path) -> Result<FileLock> {
    let lock = PathBuf::from(format!("{}.lock", file.display()));
    let until = now_ms() + 30_000.0;
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => return Ok(FileLock(lock)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(m) = fs::metadata(&lock) {
                    let age = m.modified().ok().and_then(|t| t.elapsed().ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
                    if age > 60_000.0 { let _ = fs::remove_file(&lock); continue; }
                }
                if now_ms() > until { bail!("{} is being written by another run ({}); try again", basename(file), basename(&lock)); }
                std::thread::sleep(Duration::from_millis(15 + (now_ms() as u64 % 30)));
            }
            Err(e) => return Err(e.into()),
        }
    }
}
/// The run lock a write command holds from open to save (`<file>.run.lock`, the process id in it).
pub fn run_lock(file: &Path) -> Result<FileLock> {
    let lock = PathBuf::from(format!("{}.run.lock", file.display()));
    let until = now_ms() + 60_000.0;
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut f) => { use std::io::Write; let _ = write!(f, "{}", std::process::id()); return Ok(FileLock(lock)); }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let mut stale = false;
                match fs::read_to_string(&lock).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                    Some(pid) if pid > 0 => { if unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) { stale = true; } }
                    _ => {}
                }
                if let Ok(m) = fs::metadata(&lock) { if m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 600) { stale = true; } } else { stale = true; }
                if stale { let _ = fs::remove_file(&lock); continue; }
                if now_ms() > until { bail!("{} is being written by another togeda (waited 60 s)", basename(file)); }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

// ---------- versions ----------

/// Two lists as one: each version once, the newer rename or delete winning; the newest 50 auto versions kept.
pub fn merge_versions(a: &[LocalVersion], b: &[LocalVersion]) -> Vec<LocalVersion> {
    let mut order: Vec<String> = vec![];
    let mut out: BTreeMap<String, LocalVersion> = BTreeMap::new();
    for v in a.iter().chain(b.iter()) {
        match out.get(&v.id) {
            None => { order.push(v.id.clone()); out.insert(v.id.clone(), v.clone()); }
            Some(was) => {
                let (e, we) = (v.ed.unwrap_or(0.0), was.ed.unwrap_or(0.0));
                if e > we || (v.deleted && !was.deleted && e >= we) { out.insert(v.id.clone(), v.clone()); }
            }
        }
    }
    let mut list: Vec<LocalVersion> = order.iter().map(|id| out[id].clone()).collect();
    list.sort_by(|x, y| x.at.partial_cmp(&y.at).unwrap_or(std::cmp::Ordering::Equal));
    let autos: Vec<&LocalVersion> = list.iter().filter(|v| v.kind == "auto" && !v.deleted).collect();
    let drop: std::collections::HashSet<String> = autos.iter().take(autos.len().saturating_sub(50)).map(|v| v.id.clone()).collect();
    list.into_iter().filter(|v| !drop.contains(&v.id)).collect()
}

// ---------- save ----------

fn togeda_files_newest(dir: &Path) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".togeda"))
        .map(|n| { let t = stamp(&dir.join(&n)).0; (n, t) }).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    v
}
fn keep_newest(dir: &Path, n: usize) { for (f, _) in togeda_files_newest(dir).into_iter().skip(n) { let _ = fs::remove_file(dir.join(f)); } }

static BACKUP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Writes the project back: a backup of what was there first (Backups/Agents, the newest 20; Backups/, one every
/// 5 minutes, the newest 10), then the new file in one move.
pub fn save(o: &mut Open) -> Result<()> {
    let _lock = with_lock(&o.file)?;
    // Someone wrote the file since this run read it (another agent, the window): their edits merge in (it's a CRDT).
    if o.file.exists() && o.read.is_some_and(|r| r != stamp(&o.file)) {
        let disk = read_parts(&o.file)?;
        if let (Some(dp), true) = (&disk.project, !o.project.is_empty()) {
            if *dp != o.project { bail!("{} now holds another project ({}): another program saved over it. Nothing merged; this run's edits aren't saved (the file's backup is in Backups/)", basename(&o.file), disk.name.clone().unwrap_or_else(|| dp.clone())); }
        }
        o.ed.import(&disk.song)?;
        if let Some(dc) = &disk.comments {
            match &o.ed.comments {
                Some(c) => { let _ = c.import(dc); }
                None => { let c = LoroDoc::new(); let _ = c.import(dc); o.ed.comments = Some(c); }
            }
        }
        for (k, v) in disk.plugins { o.plugins.entry(k).or_insert(v); }
        if !disk.versions.is_empty() { o.versions = merge_versions(&disk.versions, &o.versions); }
    }
    if o.file.exists() {
        // Milliseconds and a counter: two saves in one second keep two backups (the name sorts by time).
        let seq = BACKUP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1000;
        let t = iso(now_ms()).replace([':', 'T'], "-").replacen('.', "-", 1).trim_end_matches('Z').to_string();
        let stamp_text = format!("{t}{seq:03}");
        let label: String = format!("{} {}", o.agent, o.what).chars().map(|c| if "/\\:*?\"<>|\n".contains(c) { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        let agents = o.own.join("Backups").join("Agents");
        fs::create_dir_all(&agents)?;
        let s = stem(&o.file);
        fs::copy(&o.file, agents.join(format!("{s} {stamp_text} before {label}.togeda")))?;
        keep_newest(&agents, AGENT_BACKUPS);
        let backups = o.own.join("Backups");
        let newest = togeda_files_newest(&backups).first().map_or(0.0, |x| x.1);
        if now_ms() - newest >= BACKUP_EVERY_MS {
            fs::copy(&o.file, backups.join(format!("{s} {stamp_text}.togeda")))?;
            keep_newest(&backups, 10);
        }
    }
    let in_backups = o.file.parent().is_some_and(|p| matches!(basename(p).as_str(), "Backups" | "Agents"));
    if !in_backups && window_has(&o.own) {
        bail!("Togeda has this project open, and handing it the edit through its inbox isn't ported to the Rust CLI yet: close the project in Togeda, or set TOGEDA_NO_WINDOW=1 to write the file anyway; nothing was saved");
    }
    let tmp = PathBuf::from(format!("{}.{}.part", o.file.display(), std::process::id()));
    o.ed.save(&tmp, Some(&o.project), &o.name, now_ms(), o.plugins.clone(), o.versions.clone())?;
    fs::rename(&tmp, &o.file)?;
    o.read = Some(stamp(&o.file));
    Ok(())
}
