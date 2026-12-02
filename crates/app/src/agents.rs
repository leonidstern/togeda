//! M6: working with agents on this computer. An agent is `togeda` (the Rust CLI or the TS one) editing the project's
//! `.togeda`. While this window has the project open it
//!
//! * keeps a heartbeat in the project's folder (`.togeda-window`: pid, time, `inbox: false`) so `togeda` knows a
//!   window is here but writes the file itself (this editor answers no inbox), and
//! * watches the file and merges what an agent saved into the open doc, live (Loro import: nothing of yours is
//!   replaced), then tells every panel the song changed.
//!
//! Saving takes the same `<file>.lock` as `togeda` and brings in the file's newest edits first.

use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};

use gpui::{App, Entity};

use crate::panels::Doc;

/// The folder the heartbeat lives in: the project's own folder (a backup or alternative has its own).
fn folder(file: &Path) -> PathBuf { file.parent().map(Path::to_path_buf).unwrap_or_default() }

pub use editor_core::lock::lock;

/// Writes the heartbeat (`dirty`: edits not in the file yet; `togeda` then reads the file as it is).
pub fn heartbeat(file: &Path, dirty: bool) {
    let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let v = serde_json::json!({ "pid": std::process::id(), "at": at, "inbox": false, "dirty": dirty });
    let dir = folder(file);
    let tmp = dir.join(".togeda-window.tmp");
    if fs::write(&tmp, v.to_string()).is_ok() { let _ = fs::rename(&tmp, dir.join(".togeda-window")); }
}

pub fn heartbeat_end(file: &Path) { let _ = fs::remove_file(folder(file).join(".togeda-window")); }

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let m = fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Starts the heartbeat and the watcher for the open project. `on_brought_in` gets a line for the status bar.
/// `playing` says where playback is (None when stopped): while it plays, an agent's edit waits for the next bar line
/// (a structural one for the next section), and the info bar names it and where it lands (web main.tsx `onNextBar`).
pub fn attach(doc: &Entity<Doc>, cx: &mut App, playing: impl Fn(&App) -> Option<editor_core::folder_edits::Playing> + 'static,
    on_brought_in: impl Fn(&mut App, String) + 'static) {
    use editor_core::folder_edits as fe;
    let file = doc.read(cx).path().to_path_buf();
    let doc = doc.downgrade();
    // The edits already in the file are not news.
    if let Some(d) = doc.upgrade() { d.update(cx, |d, cx| d.note_agent_edits(cx)); }
    cx.spawn(async move |cx| {
        let mut seen = stamp(&file);
        let mut beat = 0u32;
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if beat % 4 == 0 {
                match doc.read_with(cx, |d, _| d.dirty()) {
                    Ok(dirty) => heartbeat(&file, dirty),
                    Err(_) => break,
                }
            }
            // What is held back while an agent works ends 10 s after its last run: look again every second.
            if beat.is_multiple_of(4) && doc.update(cx, |d, cx| d.held_refresh(cx)).is_err() { break; }
            beat = beat.wrapping_add(1);
            let now = stamp(&file);
            if now == seen || now.is_none() { continue; }
            seen = now;
            // The window's own save: nothing to bring in (and no file read on the window's thread after every edit).
            if doc.read_with(cx, |d, _| d.edit.wrote_it()).unwrap_or(false) { continue; }
            let news = match doc.read_with(cx, |d, _| fe::news_in_file(&d.edit)) { Ok(n) => n.ok().flatten(), Err(_) => break };
            if let (Some((n, _)), Some(p)) = (&news, cx.update(|cx| playing(cx))) {
                let mut wait = fe::Wait::new(&p, n.structural);
                let mut text = fe::waiting_line(&n.label, wait.bar);
                cx.update(|cx| crate::info::drag(cx, &text));
                while let Some(q) = cx.update(|cx| playing(cx)) {
                    match wait.step(&q) {
                        fe::Step::Landed => break,
                        // The loop changed: the edit lands somewhere else now.
                        fe::Step::Moved => { text = fe::waiting_line(&n.label, wait.bar); cx.update(|cx| crate::info::drag(cx, &text)); }
                        fe::Step::Waiting => {}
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
            // The revision the landing was worked out for comes in; a newer save is news of its own (the stamp moved).
            let r = match &news {
                Some((_, parts)) => doc.update(cx, |d, cx| d.bring_in_parts(parts, cx)),
                None => doc.update(cx, |d, cx| d.bring_in(cx)),
            };
            match r {
                Ok(Ok(true)) => cx.update(|cx| on_brought_in(cx, format!("Brought in {} from the project's folder.", news.map_or_else(|| "an agent's edits".to_string(), |(n, _)| n.label)))),
                Ok(Ok(false)) => {}
                Ok(Err(e)) => cx.update(|cx| on_brought_in(cx, format!("Couldn't read the file: {e}"))),
                Err(_) => break,
            }
        }
        heartbeat_end(&file);
    })
    .detach();
}

/// Runs one Ask Agent (editor_core::agent_ask: sealed Claude Code through the person's login shell), waiting for it:
/// its end, 15 minutes at most, or `cancel`.
pub fn run_ask(ask: &editor_core::agent_ask::Ask, cancel: &std::sync::atomic::AtomicBool) -> editor_core::agent_ask::Done {
    let shell = ["/bin/zsh", "/bin/bash"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("/bin/sh");
    let mut cmd = std::process::Command::new(shell);
    cmd.args(ask.args()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let r = run_command(cmd, cancel, Duration::from_secs(15 * 60));
    let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
    editor_core::agent_ask::done(r.code, r.timed_out, r.stopped, &read(ask.out()), &read(ask.err()))
}

/// How a waited-for process ended.
#[derive(Debug, Default, PartialEq)]
pub struct Ended { pub code: Option<i32>, pub timed_out: bool, pub stopped: bool }

/// Starts `cmd` and waits: killed when `cancel` is set or `limit` passes. A command that can't start ends with 127.
pub fn run_command(mut cmd: std::process::Command, cancel: &std::sync::atomic::AtomicBool, limit: Duration) -> Ended {
    let Ok(mut child) = cmd.spawn() else { return Ended { code: Some(127), ..Default::default() } };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ended { code: st.code(), ..Default::default() },
            Ok(None) => {}
            Err(_) => return Ended::default(),
        }
        let stopped = cancel.load(std::sync::atomic::Ordering::SeqCst);
        let timed_out = start.elapsed() > limit;
        if stopped || timed_out {
            let _ = child.kill();
            let _ = child.wait();
            return Ended { code: None, timed_out, stopped };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
