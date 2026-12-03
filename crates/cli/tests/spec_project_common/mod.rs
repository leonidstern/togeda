//! Helpers of the `spec_project*` test files (crates/cli/spec/project.md): a sandbox (own HOME and current folder,
//! removed on drop), runs of the built `togeda`, small WAVs and a fake Togeda window for the inbox rules.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::io::Write;

pub const BIN: &str = env!("CARGO_BIN_EXE_togeda");

/// One run: exit code, stdout, stderr.
pub struct R { pub code: i32, pub out: String, pub err: String }
impl R {
    /// Asserts exit 0 and gives the run back.
    pub fn ok(self) -> R { assert_eq!(self.code, 0, "expected success: {}", self.all()); self }
    /// Asserts the exit code.
    pub fn code(self, c: i32) -> R { assert_eq!(self.code, c, "expected exit {c}: {}", self.all()); self }
    pub fn all(&self) -> String { format!("exit {} | stdout: {} | stderr: {}", self.code, self.out.trim(), self.err.trim()) }
    /// stdout parsed as one JSON value (the whole stdout).
    pub fn json(&self) -> Value { serde_json::from_str(self.out.trim()).unwrap_or_else(|e| panic!("stdout isn't JSON ({e}): {}", self.all())) }
    /// The `result` of an `--json` envelope that says ok.
    pub fn result(&self) -> Value { let j = self.json(); assert_eq!(j["ok"], true, "{}", self.all()); j["result"].clone() }
}

pub struct Sb { pub root: PathBuf }
impl Sb {
    /// A fresh sandbox: HOME and the folder every run starts in (`<root>/cwd`).
    pub fn new(name: &str) -> Sb {
        let root = std::env::temp_dir().join(format!("togeda-spec-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("cwd")).unwrap();
        Sb { root }
    }
    pub fn p(&self, rel: &str) -> String { self.root.join(rel).to_string_lossy().into_owned() }
    pub fn path(&self, rel: &str) -> PathBuf { self.root.join(rel) }
    pub fn command(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
        let mut c = Command::new(BIN);
        c.args(args).current_dir(self.root.join("cwd")).env("HOME", &self.root).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "you");
        for k in ["TOGEDA_THREAD", "TOGEDA_AGENT_ICON", "TOGEDA_BRIEF", "TOGEDA_SONGS", "DAW_BRIDGE_SONGS", "DAW_BRIDGE_DATA", "TOGEDA_APP_DATA", "TOGEDA_GUARD", "TOGEDA_ASK"] { c.env_remove(k); }
        for (k, v) in env { c.env(k, v); }
        c
    }
    fn finish(out: std::process::Output) -> R {
        R { code: out.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&out.stdout).into_owned(), err: String::from_utf8_lossy(&out.stderr).into_owned() }
    }
    pub fn run(&self, args: &[&str]) -> R { self.run_env(args, &[]) }
    pub fn run_env(&self, args: &[&str], env: &[(&str, &str)]) -> R { Self::finish(self.command(args, env).output().unwrap()) }
    /// A run with this text on stdin.
    pub fn run_stdin(&self, args: &[&str], stdin: &str) -> R {
        let mut c = self.command(args, &[]);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut ch = c.spawn().unwrap();
        ch.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        Self::finish(ch.wait_with_output().unwrap())
    }
    /// `new <root>/<rel>` (asserted); the project's folder.
    pub fn new_project(&self, rel: &str) -> String {
        let p = self.p(rel);
        self.run(&["new", &p]).ok();
        p
    }
    /// `info --json` result.
    pub fn info(&self, p: &str) -> Value { self.run(&["info", p, "--json"]).ok().result() }
    /// Track names in order, as `info --json` lists them.
    pub fn tracks(&self, p: &str) -> Vec<String> {
        self.info(p)["tracks"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }
    /// `__dump` (the whole document as JSON).
    pub fn dump(&self, p: &str) -> Value { serde_json::from_str(&self.run(&["__dump", p]).ok().out).unwrap() }
    /// Commit lines of `history` (without the time column).
    pub fn history(&self, p: &str) -> Vec<String> { self.run(&["history", p]).ok().out.lines().map(|l| l.to_string()).collect() }
    /// The project's .togeda file for a project folder.
    pub fn file(&self, p: &str) -> PathBuf {
        let d = Path::new(p);
        d.join(format!("{}.togeda", d.file_name().unwrap().to_string_lossy()))
    }
    /// A short mono 16-bit 48 kHz WAV of a square wave (`secs` long, `period` frames), written at `<root>/<rel>`.
    pub fn wav(&self, rel: &str, secs: f64, period: usize) -> String {
        let path = self.path(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let n = (secs * 48000.0) as usize;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n as u32 * 2).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(48000u32.to_le_bytes()); b.extend(96000u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend((n as u32 * 2).to_le_bytes());
        for i in 0..n { let v: i16 = if (i % period) < period / 2 { 8000 } else { -8000 }; b.extend(v.to_le_bytes()); }
        std::fs::write(&path, b).unwrap();
        path.to_string_lossy().into_owned()
    }
}
impl Drop for Sb { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

/// Every file under `dir` (recursive), as paths relative to it, sorted.
pub fn tree(dir: &Path) -> Vec<String> {
    fn walk(d: &Path, base: &Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                out.push(p.strip_prefix(base).unwrap().to_string_lossy().into_owned());
                if p.is_dir() { walk(&p, base, out); }
            }
        }
    }
    let mut v = vec![];
    walk(dir, dir, &mut v);
    v.sort();
    v
}

fn now_secs() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() }

/// Writes the window's heartbeat (`<dir>/.togeda-window`) with `at` seconds ago.
pub fn heartbeat(dir: &Path, age_secs: f64, pid: u32, inbox: Option<bool>) {
    let mut v = serde_json::json!({ "at": now_secs() - age_secs, "pid": pid, "dirty": true });
    if let Some(i) = inbox { v["inbox"] = Value::Bool(i); }
    let tmp = dir.join(".togeda-window.part");
    std::fs::write(&tmp, v.to_string()).unwrap();
    std::fs::rename(&tmp, dir.join(".togeda-window")).unwrap();
}

/// A process id that is certainly dead: a child that has already exited.
pub fn dead_pid() -> u32 {
    let mut c = Command::new("true").spawn().unwrap();
    let id = c.id();
    c.wait().unwrap();
    id
}

/// A stand-in Togeda window: keeps a fresh heartbeat in `dir` and answers what a run puts in `.togeda-inbox/`
/// (`.flush`, `.ask`, `.togeda`) with the handler's text in `<id>.done`. Stops (and joins) on drop.
pub struct FakeWindow { stop: Arc<AtomicBool>, log: Arc<Mutex<Vec<String>>>, th: Option<std::thread::JoinHandle<()>> }
impl FakeWindow {
    /// `handler(ext, bytes)` returns the answer (None: never answers).
    pub fn start(dir: &Path, inbox: bool, handler: impl Fn(&str, &[u8]) -> Option<String> + Send + 'static) -> FakeWindow {
        let (stop, log) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(vec![])));
        heartbeat(dir, 0.0, std::process::id(), Some(inbox));
        let (s, l, d) = (stop.clone(), log.clone(), dir.to_path_buf());
        let th = std::thread::spawn(move || {
            let mut last = std::time::Instant::now();
            while !s.load(Ordering::Relaxed) {
                if last.elapsed().as_millis() > 300 { heartbeat(&d, 0.0, std::process::id(), Some(inbox)); last = std::time::Instant::now(); }
                if let Ok(rd) = std::fs::read_dir(d.join(".togeda-inbox")) {
                    for e in rd.flatten() {
                        let p = e.path();
                        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_string();
                        if !matches!(ext.as_str(), "flush" | "ask" | "togeda") { continue; }
                        let Ok(bytes) = std::fs::read(&p) else { continue };
                        l.lock().unwrap().push(ext.clone());
                        let _ = std::fs::remove_file(&p);
                        if let Some(a) = handler(&ext, &bytes) { let _ = std::fs::write(p.with_extension("done"), a); }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        FakeWindow { stop, log, th: Some(th) }
    }
    /// The extensions of the asks seen so far, in order.
    pub fn log(&self) -> Vec<String> { self.log.lock().unwrap().clone() }
}
impl Drop for FakeWindow { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); if let Some(t) = self.th.take() { let _ = t.join(); } } }
