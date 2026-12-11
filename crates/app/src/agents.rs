//! M6: working with agents on this computer. An agent is `togeda` (the Rust CLI or the TS one) editing the project's
//! `.togeda`. While this window has the project open it
//!
//! * keeps a heartbeat in the project's folder (`.togeda-window`: pid, time, `inbox: true`, `dirty`: edits since the
//!   last Save) so `togeda` knows a window is here and asks it through `.togeda-inbox/` (editor_core::window_inbox):
//!   for what it has now (flush: the file changes only on Save, so the window writes its hidden copy of unsaved edits
//!   and answers `unsaved <path>`, which the run reads instead of the file; "ok" when the file holds it all), what the person selected (`togeda selection`), to point them at bars (`togeda show`), and to take an
//!   agent's edits instead of writing the file itself (the window stays the file's one writer);
//! * writes the person's edits, comments, play and stop, the bar playing and selection to `.togeda-events.jsonl` as
//!   they happen (`togeda watch --window`), and
//! * watches the file and merges what an agent saved into the open doc, live (Loro import: nothing of yours is
//!   replaced), then tells every panel the song changed.
//!
//! While playing, an agent's edit (from the inbox or the file) waits for the next bar line, or the next section's
//! start when it moves things, and the info bar names it and where it lands ("Claude: Bass −6 dB, from bar 17").
//! Saving takes the same `<file>.lock` as `togeda` and brings in the file's newest edits first.

use std::{fs, path::{Path, PathBuf}, rc::Rc, time::{Duration, SystemTime}};

use editor_core::folder_edits as fe;
use editor_core::window_inbox::{self as wi, Ask, Glance, Kind};
use gpui::{App, AsyncApp, Entity, WeakEntity};

use crate::panels::Doc;

/// The folder the heartbeat lives in: the project's own folder (a backup or alternative has its own).
fn folder(file: &Path) -> PathBuf { file.parent().map(Path::to_path_buf).unwrap_or_default() }

pub use editor_core::lock::lock;

fn now_secs() -> f64 { SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) }

/// Writes the heartbeat (`dirty`: edits since the last Save; `togeda` then asks for a flush before it reads).
pub fn heartbeat(file: &Path, dirty: bool) {
    let v = serde_json::json!({ "pid": std::process::id(), "at": now_secs(), "inbox": true, "dirty": dirty });
    let dir = folder(file);
    let tmp = dir.join(".togeda-window.tmp");
    if fs::write(&tmp, v.to_string()).is_ok() { let _ = fs::rename(&tmp, dir.join(".togeda-window")); }
}

pub fn heartbeat_end(file: &Path) { let _ = fs::remove_file(folder(file).join(".togeda-window")); }

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

type Look<T> = Box<dyn Fn(&App) -> Option<T>>;
type Say = Box<dyn Fn(&mut App, String)>;
type Answer = Box<dyn Fn(&mut App, Ask) -> Result<serde_json::Value, String>>;

/// What the watcher asks of the window it runs in.
pub struct Hooks {
    /// Where playback is (None when stopped): an agent's edit waits for its bar while playing.
    pub playing: Look<fe::Playing>,
    /// A line for the status bar.
    pub said: Say,
    /// An agent's question (`selection`, `show`): its JSON answer, or why not.
    pub ask: Answer,
    /// What `watch --window` compares (None: nothing to say).
    pub glance: Look<Glance>,
    /// Before a flush: what open plug-in windows and controllers hold goes into the project (the old page's
    /// songFolder.ts `readOpenEditors`), so the agent reads it.
    pub before_flush: Box<dyn Fn(&mut App)>,
    /// The window's edited dot follows whether any open project has unsaved edits (agents' edits brought in too).
    pub edited: Box<dyn Fn(&mut App)>,
}

/// Waits while playing until a folder edit's landing comes (the info bar names it and its bar meanwhile), keeping the
/// heartbeat going so `togeda` knows the window is still here.
async fn wait_for_bar(cx: &mut AsyncApp, hooks: &Hooks, doc: &WeakEntity<Doc>, file: &Path, n: &fe::News) {
    let Some(p) = cx.update(|cx| (hooks.playing)(cx)) else { return };
    let mut wait = fe::Wait::new(&p, n.structural);
    let mut text = fe::waiting_line(&n.label, wait.bar);
    cx.update(|cx| crate::info::drag(cx, &text));
    let mut beat = std::time::Instant::now();
    while let Some(q) = cx.update(|cx| (hooks.playing)(cx)) {
        match wait.step(&q) {
            fe::Step::Landed => break,
            // The loop changed: the edit lands somewhere else now.
            fe::Step::Moved => { text = fe::waiting_line(&n.label, wait.bar); cx.update(|cx| crate::info::drag(cx, &text)); }
            fe::Step::Waiting => {}
        }
        if beat.elapsed() >= Duration::from_secs(1) {
            beat = std::time::Instant::now();
            match doc.read_with(cx, |d, _| d.unsaved()) { Ok(dirty) => heartbeat(file, dirty), Err(_) => return }
        }
        cx.background_executor().timer(Duration::from_millis(4)).await;
    }
    // The line stays a moment after it landed.
    let t2 = text.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(3)).await;
        cx.update(|cx| if cx.try_global::<crate::info::Info>().is_some_and(|i| i.text() == t2) { crate::info::drag(cx, "") });
    }).detach();
}

/// An agent's new file from the inbox: brought in (at its bar while playing), then "ok"; else why not.
async fn take_edit(cx: &mut AsyncApp, hooks: &Hooks, doc: &WeakEntity<Doc>, file: &Path, path: &Path) -> String {
    let parts = match project::read_parts(path) { Ok(p) => p, Err(e) => return format!("the window couldn't read it: {e}") };
    let same = doc.read_with(cx, |d, _| match (d.edit.project_id(), parts.project.as_deref()) { (Some(a), Some(b)) => a == b, _ => true });
    match same { Ok(true) => {}, Ok(false) => return "the window didn't take it (another project's file)".into(), Err(_) => return "the window closed".into() }
    let news = match doc.read_with(cx, |d, _| fe::news(&d.edit.ed.doc, &d.song, &parts.song)) {
        Ok(Ok(n)) => n,
        Ok(Err(e)) => return format!("the window couldn't read it: {e}"),
        Err(_) => return "the window closed".into(),
    };
    if let Some(n) = &news { wait_for_bar(cx, hooks, doc, file, n).await; }
    // Answered once the edits are in; the file is written right after, off this thread (the timeline's save job: the
    // agent still holds the file's lock until it has the answer).
    match doc.update(cx, |d, cx| d.bring_in_parts(&parts, cx)) {
        Ok(Ok(_)) => {
            if let Some(n) = news { cx.update(|cx| (hooks.said)(cx, fe::brought_line(&n.label))); }
            "ok".into()
        }
        Ok(Err(e)) => format!("the window couldn't take it: {e}"),
        Err(_) => "the window closed".into(),
    }
}

/// Answers what `togeda` left in the inbox, oldest first.
async fn answer_inbox(cx: &mut AsyncApp, hooks: &Hooks, doc: &WeakEntity<Doc>, file: &Path) {
    let dir = folder(file);
    for it in wi::inbox(&dir) {
        let answer = match it.kind {
            // A read: the agent reads what the window has, unsaved edits included. The file changes only on Save, so
            // they go into the hidden copy beside it and the answer names it ("unsaved" and its path); "ok" when the
            // file holds everything. The person's edits stay unsaved.
            Kind::Flush => match { cx.update(|cx| (hooks.before_flush)(cx)); doc.update(cx, |d, _| d.edit.copy_for_agents()) } {
                Ok(Ok(None)) => "ok".into(),
                Ok(Ok(Some(copy))) => format!("unsaved {}", copy.display()),
                Ok(Err(e)) => format!("the window couldn't write its edits: {e}"),
                Err(_) => return,
            },
            Kind::Ask => match wi::parse_ask(&it.body) {
                Ok(a) => match cx.update(|cx| (hooks.ask)(cx, a)) { Ok(v) => v.to_string(), Err(e) => e },
                Err(e) => e,
            },
            Kind::Edit => take_edit(cx, hooks, doc, file, &it.path).await,
        };
        wi::done(&dir, &it.id, &answer);
    }
}

/// Starts the heartbeat, the inbox, the live events and the watcher for the open project.
pub fn attach(doc: &Entity<Doc>, cx: &mut App, hooks: Hooks) {
    let file = doc.read(cx).path().to_path_buf();
    let doc = doc.downgrade();
    // The edits already in the file are not news.
    if let Some(d) = doc.upgrade() { d.update(cx, |d, cx| d.note_agent_edits(cx)); }
    let hooks = Rc::new(hooks);
    cx.spawn(async move |cx| {
        let dir = folder(&file);
        let mut seen = stamp(&file);
        let mut beat = 0u32;
        let mut watch = wi::Watch::default();
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if beat.is_multiple_of(4) {
                match doc.read_with(cx, |d, _| d.unsaved()) {
                    Ok(dirty) => heartbeat(&file, dirty),
                    Err(_) => break,
                }
            }
            // What is held back while an agent works ends 10 s after its last run: look again every second.
            if beat.is_multiple_of(4) && doc.update(cx, |d, cx| d.held_refresh(cx)).is_err() { break; }
            // A write of the hidden copy that failed is tried again; and the window's edited dot follows the projects.
            if beat.is_multiple_of(4) && doc.update(cx, |d, _| if d.edit.dirty { let _ = d.edit.keep(); }).is_err() { break; }
            if beat.is_multiple_of(4) { cx.update(|cx| (hooks.edited)(cx)); }
            beat = beat.wrapping_add(1);
            // The person's edits, comments, play and selection, for `togeda watch --window`.
            if let Some(g) = cx.update(|cx| (hooks.glance)(cx)) {
                let now = now_secs() * 1000.0;
                for e in watch.step(&g, now) { wi::event(&dir, now, &e); }
            }
            answer_inbox(cx, &hooks, &doc, &file).await;
            let now = stamp(&file);
            if now == seen || now.is_none() { continue; }
            seen = now;
            // The window's own save: nothing to bring in (and no file read on the window's thread after every edit).
            if doc.read_with(cx, |d, _| d.edit.wrote_it()).unwrap_or(false) { continue; }
            let news = match doc.read_with(cx, |d, _| fe::news_in_file(&d.edit)) { Ok(n) => n.ok().flatten(), Err(_) => break };
            if let Some((n, _)) = &news { wait_for_bar(cx, &hooks, &doc, &file, n).await; }
            // The revision the landing was worked out for comes in; a newer save is news of its own (the stamp moved).
            let r = match &news {
                Some((_, parts)) => doc.update(cx, |d, cx| d.bring_in_parts(parts, cx)),
                None => doc.update(cx, |d, cx| d.bring_in(cx)),
            };
            match r {
                Ok(Ok(true)) => cx.update(|cx| (hooks.said)(cx, news.map_or_else(|| "Brought in an agent's edits from the project's folder.".to_string(), |(n, _)| fe::brought_line(&n.label)))),
                Ok(Ok(false)) => {}
                Ok(Err(e)) => cx.update(|cx| (hooks.said)(cx, format!("Couldn't read the file: {e}"))),
                Err(_) => break,
            }
        }
        heartbeat_end(&file);
    })
    .detach();
}

/// Runs one Ask Agent (editor_core::agent_ask: the picked agent, locked down, through the person's login shell), waiting for it:
/// its end, 15 minutes at most, or `cancel`.
pub fn run_ask(ask: &editor_core::agent_ask::Ask, cancel: &std::sync::atomic::AtomicBool) -> editor_core::agent_ask::Done {
    let shell = ["/bin/zsh", "/bin/bash"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("/bin/sh");
    let mut cmd = std::process::Command::new(shell);
    cmd.args(ask.args()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let r = run_command(cmd, cancel, Duration::from_secs(15 * 60));
    let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
    let mut d = editor_core::agent_ask::done_for(ask.runner, r.code, r.timed_out, r.stopped, &read(ask.out()), &read(ask.err()));
    // kept as this runner's, so another agent picked later starts its own session
    d.session = d.session.map(|s| ask.runner.keep_session(&s));
    d
}

/// Runs one Ask Agent for a Look (editor_core::look: sealed Claude Code in the look's desk, only `togeda look`), waiting
/// for it: its end, 5 minutes at most, or `cancel`.
pub fn run_look(desk: &Path, prompt: &str, cancel: &std::sync::atomic::AtomicBool) -> editor_core::agent_ask::Done {
    let shell = ["/bin/zsh", "/bin/bash"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("/bin/sh");
    let mut cmd = std::process::Command::new(shell);
    cmd.args(editor_core::look::args(desk, prompt)).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let r = run_command(cmd, cancel, Duration::from_secs(5 * 60));
    let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
    editor_core::agent_ask::done(r.code, r.timed_out, r.stopped, &read(desk.join("run.json")), &read(desk.join("run.err")))
}

/// How a waited-for process ended.
#[derive(Debug, Default, PartialEq)]
pub struct Ended { pub code: Option<i32>, pub timed_out: bool, pub stopped: bool }

/// The process groups of the runs going now (Ask Agent, a look's agent): Quit stops them all (`stop_all`).
static RUNNING: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());

/// Ends a run's whole process group: the shell, Claude Code and every `togeda` it started. TERM first, KILL after
/// `grace` for whatever is still there.
fn end_group(pgid: i32, grace: Duration) {
    if pgid <= 1 { return; }
    unsafe { libc::kill(-pgid, libc::SIGTERM); }
    let t = std::time::Instant::now();
    while t.elapsed() < grace && unsafe { libc::kill(-pgid, 0) } == 0 { std::thread::sleep(Duration::from_millis(20)); }
    unsafe { libc::kill(-pgid, libc::SIGKILL); }
}

/// Quit (and Restart): every run still going ends with Togeda, children included (Leo 2026-12-07, "when quit stop
/// running in background what ever u run"). A `togeda serve` one of them started ends by itself once this process is
/// gone (`TOGEDA_SERVE_OWNER`).
pub fn stop_all() {
    let groups: Vec<i32> = std::mem::take(&mut *RUNNING.lock().unwrap_or_else(|e| e.into_inner()));
    for &g in &groups { unsafe { libc::kill(-g, libc::SIGTERM); } }
    for g in groups { end_group(g, Duration::from_millis(500)); }
}

/// How many runs are going (tests).
pub fn running() -> usize { RUNNING.lock().unwrap_or_else(|e| e.into_inner()).len() }

/// Starts `cmd` and waits: killed when `cancel` is set or `limit` passes. A command that can't start ends with 127.
/// It runs in a process group of its own, which a stop, a time-out or Quit ends whole (Claude Code's `togeda`
/// commands too, not only the shell), and a `togeda serve` it starts knows this process as its owner.
pub fn run_command(mut cmd: std::process::Command, cancel: &std::sync::atomic::AtomicBool, limit: Duration) -> Ended {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0).env("TOGEDA_SERVE_OWNER", std::process::id().to_string());
    // The app ignores some signals (an ignored signal stays ignored through exec): the run gets them back, so a stop
    // or Quit ends Claude Code and its `togeda` commands with TERM, as a terminal would, not only with the KILL after.
    unsafe {
        cmd.pre_exec(|| {
            for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGPIPE] { libc::signal(s, libc::SIG_DFL); }
            Ok(())
        });
    }
    let Ok(mut child) = cmd.spawn() else { return Ended { code: Some(127), ..Default::default() } };
    let pgid = child.id() as i32;
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).push(pgid);
    let forget = || RUNNING.lock().unwrap_or_else(|e| e.into_inner()).retain(|&g| g != pgid);
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                // What it left behind in its group (a `togeda` still printing) ends with it.
                forget();
                end_group(pgid, Duration::from_millis(200));
                return Ended { code: st.code(), ..Default::default() };
            }
            Ok(None) => {}
            Err(_) => { forget(); return Ended::default(); }
        }
        let stopped = cancel.load(std::sync::atomic::Ordering::SeqCst);
        let timed_out = start.elapsed() > limit;
        if stopped || timed_out {
            forget();
            end_group(pgid, Duration::from_millis(500));
            let _ = child.kill();
            let _ = child.wait();
            return Ended { code: None, timed_out, stopped };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
