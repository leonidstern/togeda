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
/// Agent copies kept per project (lean folders rec 3, was 20): every run is also a named step in History.
pub const AGENT_BACKUPS: usize = 5;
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
    /// Read from the window's copy of unsaved edits (`freshen`): only the window may save those.
    pub from_copy: bool,
}

impl Open {
    /// The name its bounces and exports take: an alternative's adds its own name, so it never writes over Main's files
    /// in the shared Bounced Files ("Song (Dark)  - mix.wav").
    pub fn out_name(&self) -> String { out_name_of(&self.name, &self.own, &self.dir) }
}
pub fn out_name_of(name: &str, own: &Path, dir: &Path) -> String {
    if own == dir { return name.to_string(); }
    let alt = basename(own);
    if alt.is_empty() || alt == name { name.to_string() } else { format!("{name} ({alt})") }
}

pub fn stamp(file: &Path) -> (f64, i64) {
    match fs::metadata(file) {
        Ok(m) => (m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0), m.len() as i64),
        Err(_) => (0.0, -1),
    }
}

/// The .togeda of a project: the file itself, or the one in a project folder. An old alternative's file
/// (`<Main>/Alternatives/<name>/`) is its Main's; a project that still has alternatives gets them as groups first
/// (`togeda_project::alt_groups`, Leo 2026-12-07), unless the window has it open (it does that itself) or the run is dry.
pub fn song_file_of(path: &str) -> Result<PathBuf> {
    let mut file = main_file_of(path)?;
    let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let main = togeda_project::alt::main_dir_of(&folder);
    if main != folder { file = togeda_project::alt::main_file_in(&main)?; }
    if togeda_project::alt_groups::has_alternatives(&main) && !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed) && window_state(&main).is_none() {
        // (said on stderr: the command's own answer, --json too, stays as it was)
        if let Some(g) = togeda_project::alt_groups::to_groups(&file, "agent")? { eprintln!("{}", togeda_project::alt_groups::line(&g)); }
    }
    Ok(file)
}
/// The .togeda of a project: the file itself, or the one in a project folder.
pub fn main_file_of(path: &str) -> Result<PathBuf> {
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

pub fn open(path: &str) -> Result<Open> { open_with(path, true) }
/// `open`; `fresh` false when the caller has just asked the window (a project kept open by a serve).
pub fn open_with(path: &str, fresh: bool) -> Result<Open> {
    let file = song_file_of(path)?;
    let copy = if fresh { freshen(&file) } else { None };
    open_from(path, copy)
}
/// `open`, reading `copy` (the window's unsaved edits, from `freshen`) in place of the file when given: the project
/// is still the file's (its path, its folder, where a save goes).
pub fn open_from(path: &str, copy: Option<PathBuf>) -> Result<Open> {
    let file = song_file_of(path)?;
    // (stamped before the read: a file replaced during it reads as changed later, never the other way round)
    let read = Some(stamp(&file));
    let (parts, from_copy) = match &copy { Some(c) => match read_parts(c) { Ok(p) => (p, true), Err(_) => (read_parts(&file)?, false) }, None => (read_parts(&file)?, false) };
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
    Ok(Open {
        file, dir, own, ed, project: parts.project.clone().unwrap_or_else(uuid), name, plugins: parts.plugins, versions: parts.versions.into_iter().filter(|v| v.kind != "auto").collect(),
        read, agent: "agent".into(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false, from_copy,
    })
}

// ---------- the window ----------

/// `windowState` of togeda.ts: the window has the project open and takes asks (`Inbox`), or runs an older page (`Old`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WinState { Inbox, Old }
static PROBED: std::sync::Mutex<Vec<(PathBuf, WinState)>> = std::sync::Mutex::new(Vec::new());
pub fn window_state(dir: &Path) -> Option<WinState> {
    let text = fs::read_to_string(dir.join(".togeda-window")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    // (JavaScript: a heartbeat with no `at` isn't "older than 4 s", and one with no pid can't be checked)
    if v["at"].as_f64().is_some_and(|at| now_ms() / 1000.0 - at > 4.0) { return None; }
    if let Some(pid) = v["pid"].as_i64().filter(|p| *p > 0) { if unsafe { libc::kill(pid as i32, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) { return None; } }
    // Togeda 0.1.313 wrote no "inbox": its page may or may not take asks, so the first flush finds out.
    Some(match v["inbox"].as_bool() { Some(false) => WinState::Old, Some(true) => WinState::Inbox, None => PROBED.lock().ok().and_then(|p| p.iter().find(|x| x.0 == dir).map(|x| x.1)).unwrap_or(WinState::Inbox) })
}
/// The Togeda window has the project open and takes asks (`TOGEDA_NO_WINDOW=1` says it doesn't).
pub fn window_has(own: &Path) -> bool {
    if std::env::var("TOGEDA_NO_WINDOW").is_ok_and(|v| !v.is_empty()) { return false; }
    window_state(own) == Some(WinState::Inbox)
}
fn heartbeat(dir: &Path) -> Option<serde_json::Value> { serde_json::from_str(&fs::read_to_string(dir.join(".togeda-window")).ok()?).ok() }

/// What a run hands the window through `.togeda-inbox/`: a flush (write the song now), a question, or the project's
/// new file (the window brings the edits in and writes it).
pub enum Ask { Flush, Ask(String), Song(Vec<u8>) }
/// `askWindow`: puts the ask in the inbox and waits up to `wait_ms` for `<id>.done`; None when nothing answered
/// (or the window closed meanwhile).
pub fn ask_window(dir: &Path, ask: &Ask, wait_ms: u64) -> Result<Option<String>> { Ok(ask_window_full(dir, ask, wait_ms)?.text()) }
/// The same, telling an ask nobody answered from one the window picked up and didn't answer.
pub fn ask_window_full(dir: &Path, ask: &Ask, wait_ms: u64) -> Result<togeda_project::inbox::Answer> {
    let id = uuid().replace('-', "");
    let (ext, bytes): (&str, &[u8]) = match ask { Ask::Flush => ("flush", b""), Ask::Ask(t) => ("ask", t.as_bytes()), Ask::Song(b) => ("togeda", b) };
    togeda_project::inbox::ask(dir, &id, ext, bytes, wait_ms, || window_has(dir))
}
/// `freshen`: asks the window for what it has now when it has the project open, so this run reads the person's
/// latest; and says once, loudly, when its page is too old to. The window's file changes only on Save (explicit save,
/// Leo 2026-12-03): with unsaved edits it writes them into a hidden copy beside the file and answers
/// "unsaved <copy>": the copy to read (returned here). None: the file holds everything.
pub fn freshen(file: &Path) -> Option<PathBuf> {
    let dir = file.parent()?;
    let mut copy = None;
    // Nothing unsaved in the window (its heartbeat says so): the file is what it has, no need to ask.
    if window_has(dir) && heartbeat(dir).is_none_or(|h| h["dirty"].as_bool() != Some(false)) {
        let answer = ask_window(dir, &Ask::Flush, 3000).ok().flatten();
        // No answer from a heartbeat without "inbox" (Togeda 0.1.313 with the window's older page): write as before.
        if answer.is_none() && heartbeat(dir).is_none_or(|h| h.get("inbox").is_none()) { if let Ok(mut p) = PROBED.lock() { p.push((dir.to_path_buf(), WinState::Old)); } }
        copy = answer.as_deref().and_then(unsaved_copy);
    }
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.load(std::sync::atomic::Ordering::Relaxed) && window_state(dir) == Some(WinState::Old) {
        WARNED.store(true, std::sync::atomic::Ordering::Relaxed);
        eprintln!("WARNING: Togeda has this project open but its window runs an older page, so its unsaved edits and plug-in changes aren't in the file this reads. In Togeda, click Restart on the \"New version is ready\" bar (or quit and reopen it), then run this again.");
    }
    copy
}
/// The copy a flush answer names ("unsaved <path>"), when it is there.
pub fn unsaved_copy(answer: &str) -> Option<PathBuf> {
    let p = PathBuf::from(answer.strip_prefix("unsaved ")?.trim_end());
    p.is_file().then_some(p)
}

// ---------- locks ----------

pub use togeda_project::file::FileLock;
/// The project's song as it reads now.
pub fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }

/// nameCommits: every commit of this run is "<agent>: <what>" (with the asking comment's thread, when there is one).
pub fn name_commits(o: &Open, agent: &str, what: &str) -> loro::Subscription {
    let t = std::env::var("TOGEDA_THREAD").ok().filter(|t| !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    let re = t.map_or(String::new(), |t| format!(" (re: comment {t})"));
    let keep = (NAME_MAX + 50).saturating_sub(re.len());
    let msg = format!("{}{re}", format!("{agent}: {what}").chars().take(keep).collect::<String>());
    o.ed.doc.set_record_timestamp(true);
    o.ed.doc.subscribe_pre_commit(Box::new(move |p| { p.modifier.set_message(&msg); true }))
}

/// A project a command outside the op tables writes, held as `run` holds an op's: the run lock taken before it opens,
/// its commits named, and a change to sections locked from Claude refused at the save. `read` opens one plainly.
pub struct Writing { pub o: Open, guard: Option<crate::ops_project::LockGuard>, _names: Option<loro::Subscription>, _run: Option<FileLock> }
impl Writing {
    pub fn open(path: &str, agent: &str, what: &str) -> Result<Writing> {
        let mut w = Writing::unnamed(path)?;
        w.o.agent = agent.into();
        w.o.what = what.into();
        w._names = Some(name_commits(&w.o, agent, what));
        Ok(w)
    }
    /// For the person's own step (taste decide's Keep or Revert): locked and guarded, its commits not an agent's.
    pub fn unnamed(path: &str) -> Result<Writing> {
        let run = run_lock(&song_file_of(path)?)?;
        let o = open(path)?;
        let guard = crate::ops_project::lock_guard(&o);
        Ok(Writing { o, guard, _names: None, _run: Some(run) })
    }
    pub fn read(path: &str) -> Result<Writing> { Ok(Writing { o: open(path)?, guard: None, _names: None, _run: None }) }
    /// The edits committed; refused when they touch a locked section.
    pub fn check(&mut self) -> Result<()> {
        self.o.ed.doc.commit();
        if let Some(g) = &self.guard { g.check(&self.o)?; }
        Ok(())
    }
    pub fn save(&mut self, dry: bool) -> Result<()> { self.check()?; if dry { Ok(()) } else { save(&mut self.o) } }
}
impl std::ops::Deref for Writing { type Target = Open; fn deref(&self) -> &Open { &self.o } }
impl std::ops::DerefMut for Writing { fn deref_mut(&mut self) -> &mut Open { &mut self.o } }

/// One writer at a time: `<file>.lock` (shared with the window), see `togeda_project::file::lock`.
pub fn with_lock(file: &Path) -> Result<FileLock> {
    togeda_project::file::lock(file, |f, l| format!("{} is being written by another run ({}); try again", basename(f), basename(l)))
}
/// The run lock a write command holds from open to save (`<file>.run.lock`, the process id in it).
pub fn run_lock(file: &Path) -> Result<FileLock> {
    let lock = PathBuf::from(format!("{}.run.lock", file.display()));
    let until = now_ms() + 60_000.0;
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut f) => { use std::io::Write; let _ = write!(f, "{}", std::process::id()); return Ok(FileLock::own(lock)); }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let mut stale = false;
                match fs::read_to_string(&lock).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                    Some(pid) if pid > 0 => { if unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) { stale = true; } }
                    _ => {}
                }
                if let Ok(m) = fs::metadata(&lock) { if m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 600) { stale = true; } } else { stale = true; }
                if stale { let _ = fs::remove_file(&lock); continue; }
                if now_ms() > until { return Err(crate::ops_project::CliError("busy", format!("{} is being written by another togeda (waited 60 s)", basename(file))).into()); }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

// ---------- versions ----------

/// Two lists as one: each version once, the newer rename or delete winning; auto versions (older files') are dropped
/// (no auto versions since Leo 2026-12-03, editor_core::versions::merge).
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
    list.retain(|v| v.kind != "auto");
    list
}

// ---------- save ----------

fn togeda_files_newest(dir: &Path) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".togeda") && !togeda_project::check::is_kept_copy(n))
        .map(|n| { let t = stamp(&dir.join(&n)).0; (n, t) }).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    v
}
fn keep_newest(dir: &Path, n: usize) { for (f, _) in togeda_files_newest(dir).into_iter().skip(n) { let _ = fs::remove_file(dir.join(f)); } }

static BACKUP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A run asked from a comment writes only the asked project (guard.rs rec 3): checked by every save, and before a
/// command writes anything else into a project's folder (a picture's file, an alternative).
pub fn writable(file: &Path, name: &str) -> Result<()> {
    if let Some(g) = crate::guard::guard_of() {
        if !crate::guard::can_write(&g, file, &crate::guard::linked()) { bail!("This run was asked from a comment, so it changes only the asked project: {name} is read-only here (a project link in the person's own ask opens it for changes)."); }
    }
    Ok(())
}

/// Writes the project back: a backup of what was there first (Backups/Agents, the newest 5; Backups/, one every
/// 5 minutes, the newest 10), then the new file in one move.
/// A copy in the project's Backups (or Backups/Agents): never the file the window has open.
fn in_backups(file: &Path) -> bool {
    file.parent().is_some_and(|p| {
        basename(p) == "Backups" || basename(p) == "Agents" && p.parent().is_some_and(|b| basename(b) == "Backups")
    })
}

pub fn save(o: &mut Open) -> Result<()> {
    let lock = with_lock(&o.file)?;
    writable(&o.file, &o.name)?;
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
    let in_backups = in_backups(&o.file);
    // Checked before the backup too, so a refused save writes and prunes no agent backups.
    if o.from_copy && !in_backups && !window_has(&o.own) {
        bail!("Togeda closed this project while the run went on, so its unsaved edits are in this run but not saved: nothing was saved. Run it again");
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
        let copy = agents.join(format!("{s} {stamp_text} before {label}.togeda"));
        togeda_project::backup::write(&o.file, &copy)?;
        keep_newest(&agents, AGENT_BACKUPS);
        let backups = o.own.join("Backups");
        let newest = togeda_files_newest(&backups).first().map_or(0.0, |x| x.1);
        if now_ms() - newest >= BACKUP_EVERY_MS {
            togeda_project::backup::write(&o.file, &backups.join(format!("{s} {stamp_text}.togeda")))?;
            keep_newest(&backups, 10);
        }
        togeda_project::backup::prune_store(&copy);
    }
    let tmp = PathBuf::from(format!("{}.{}.part", o.file.display(), std::process::id()));
    o.ed.save(&tmp, Some(&o.project), &o.name, now_ms(), o.plugins.clone(), o.versions.clone())?;
    // The window has the project open: it brings the edits in and writes the file (one writer).
    if !in_backups && window_has(&o.own) {
        let bytes = fs::read(&tmp);
        let _ = fs::remove_file(&tmp);
        // The window is the file's only writer while it answers (it can wait for a bar): the file lock goes, the run
        // lock still keeps other agents out.
        drop(lock);
        use togeda_project::inbox::Answer;
        match ask_window_full(&o.own, &Ask::Song(bytes?), 60_000)? {
            // `read` stays as it was: the window may have written its own unsaved edits too, which this copy doesn't
            // hold, so a serve opens the file again (kept.rs) and a later save merges them in.
            Answer::Said(a) if a == "ok" => return Ok(()),
            Answer::Said(a) => bail!("Togeda has this project open and didn't take the edit: {a}"),
            // The window reads an ask before it takes the file away, so even an ask taken back may have been read:
            // say only what is known.
            Answer::None { taken } => bail!("Togeda has this project open and didn't answer (waited 60 s){}: check the project before running this again",
                if taken { "" } else { "; the edit was taken back, but it may already have been read" }),
        }
    }
    // Read with the window's unsaved edits and the window closed since (Don't Save, a crash): writing now would save
    // edits the person never saved, or threw away.
    if o.from_copy && !in_backups {
        let _ = fs::remove_file(&tmp);
        bail!("Togeda closed this project while the run went on, so its unsaved edits are in this run but not saved: nothing was saved. Run it again");
    }
    fs::rename(&tmp, &o.file)?;
    o.read = Some(stamp(&o.file));
    Ok(())
}

#[cfg(test)]
mod window_copy_tests {
    use super::*;
    /// Explicit save: a flush answer names the window's hidden copy of unsaved edits; "ok" (or a copy that isn't
    /// there) means the file is what the window has.
    #[test]
    fn a_flush_answer_names_the_copy_to_read() {
        let dir = std::env::temp_dir().join(format!("togeda-copy-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let copy = dir.join(".Song.togeda.unsaved");
        assert_eq!(unsaved_copy(&format!("unsaved {}", copy.display())), None, "not there");
        fs::write(&copy, b"x").unwrap();
        assert_eq!(unsaved_copy(&format!("unsaved {}\n", copy.display())), Some(copy));
        assert_eq!(unsaved_copy("ok"), None);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod from_copy_tests {
    use super::*;
    #[test]
    fn only_a_copy_in_backups_counts_as_a_backup() {
        assert!(in_backups(Path::new("/m/Song/Backups/Song 1.togeda")));
        assert!(in_backups(Path::new("/m/Song/Backups/Agents/Song 1.togeda")));
        assert!(!in_backups(Path::new("/m/Agents/Agents.togeda")));
        assert!(!in_backups(Path::new("/m/Song/Song.togeda")));
    }
    /// The window's unsaved edits came into this run, then the window closed (Don't Save): the run saves nothing.
    #[test]
    fn a_run_on_the_windows_unsaved_edits_never_saves_them_once_the_window_is_gone() {
        let dir = std::env::temp_dir().join(format!("togeda-fromcopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Song.togeda");
        let doc = LoroDoc::new();
        togeda_project::edit::genesis(&doc, "Song", true).unwrap();
        let mut o = Open { file: file.clone(), dir: dir.clone(), own: dir.clone(), ed: Editor::new(doc, None, "agent", Env::real()), project: uuid(), name: "Song".into(), plugins: Default::default(), versions: vec![], read: None, agent: "agent".into(), what: String::new(), read_only: false, comments_changed: false, parts_changed: false, from_copy: false };
        save(&mut o).unwrap();
        let copy = dir.join(".Song.togeda.unsaved");
        fs::copy(&file, &copy).unwrap();
        let saved = fs::read(&file).unwrap();
        let mut o = open_from(&file.to_string_lossy(), Some(copy)).unwrap();
        assert!(o.from_copy);
        o.ed.add_track("Bass", None, None);
        o.ed.commit();
        assert!(save(&mut o).unwrap_err().to_string().contains("nothing was saved"));
        assert_eq!(fs::read(&file).unwrap(), saved);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod out_name_tests {
    use super::*;
    #[test]
    fn an_alternatives_bounces_never_take_mains_name() {
        let main = Path::new("/m/Song");
        assert_eq!(out_name_of("Song", main, main), "Song");
        assert_eq!(out_name_of("Song", &main.join("Alternatives").join("Dark"), main), "Song (Dark)");
    }
}
