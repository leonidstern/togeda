//! The live player (Leo 2026-12-03, S1 of the print-less page): `togeda-play`, the app's engine and plug-in host with no
//! window, playing a project to the Mac's output in real time. `togeda play` runs it; `togeda tui` drives it over its
//! stdin and reads its JSON lines (`--json`), and falls back to a bounce when it isn't here (S3).
use anyhow::{bail, Result};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

/// Where `togeda-play` is: `TOGEDA_PLAY` (a path; "0" turns the live player off), beside this `togeda` (the app's
/// Helpers/cli, a cargo target folder), on the PATH, else in /Applications/Togeda.app.
pub fn player_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TOGEDA_PLAY") {
        if p == "0" { return None; }
        if !p.is_empty() { return Some(PathBuf::from(p)); }
    }
    let exe = std::env::current_exe().ok().map(|e| e.canonicalize().unwrap_or(e));
    if let Some(p) = exe.as_ref().and_then(|e| e.parent()).map(|d| d.join("togeda-play")).filter(|p| p.is_file()) { return Some(p); }
    let on_path = std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("togeda-play")).find(|p| p.is_file()));
    // (the npm build has no engine library to run it with: the installed app's copy then)
    on_path.or_else(|| Some(PathBuf::from("/Applications/Togeda.app/Contents/Helpers/cli/togeda-play")).filter(|p| cfg!(target_os = "macos") && p.is_file()))
}

/// `togeda play <project> [--from <bar>] [--solo <track>] [--json]`: the live player in this terminal.
pub fn play_cmd(rest: &[String]) -> Result<()> {
    let Some(p) = player_path() else { bail!("togeda-play isn't here: it comes with the Togeda app for Mac (Contents/Helpers/cli). `togeda bounce` makes a WAV instead") };
    let st = Command::new(&p).args(rest).status()?;
    if !st.success() { std::process::exit(st.code().unwrap_or(1)); }
    Ok(())
}

/// A running `togeda-play --json`: commands go in on its stdin, its lines come back through `rx`.
pub struct LivePlayer { child: Child, stdin: ChildStdin, rx: Receiver<serde_json::Value>, pub ready: bool, pub playing: bool }

impl LivePlayer {
    pub fn start(project: &str) -> Result<LivePlayer> {
        let Some(p) = player_path() else { bail!("no togeda-play") };
        let mut child = Command::new(p).arg(project).arg("--json").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) { if tx.send(v).is_err() { break; } }
            }
        });
        Ok(LivePlayer { child, stdin, rx, ready: false, playing: false })
    }
    /// One command line (`play 9`, `stop`, `solo Bass`, `song <file>`); false when the player is gone.
    pub fn send(&mut self, line: &str) -> bool { writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush()).is_ok() }
    /// What it said since the last look.
    pub fn said(&mut self) -> Vec<serde_json::Value> { self.rx.try_iter().collect() }
    /// It ended by itself (an error at start, a crash).
    pub fn ended(&mut self) -> bool { matches!(self.child.try_wait(), Ok(Some(_))) }
    pub fn quit(&mut self) {
        let _ = self.send("quit");
        for _ in 0..20 { if self.ended() { return; } std::thread::sleep(std::time::Duration::from_millis(25)); }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
