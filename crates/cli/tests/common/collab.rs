//! Helpers for the collab group's spec tests (spec_collab*.rs): a temp HOME per test, a runner for the `togeda` binary
//! and a few readers. Included with `#[path = "common/collab.rs"] mod h;` so it never clashes with a shared mod.rs.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const RS: &str = env!("CARGO_BIN_EXE_togeda");

pub fn fake_render() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-render/fake-render.sh").to_string_lossy().to_string()
}

pub struct Out { pub code: i32, pub out: String, pub err: String }
impl Out {
    pub fn ok(&self) -> bool { self.code == 0 }
    /// stdout and stderr together, for messages that go to either.
    pub fn all(&self) -> String { format!("{}{}", self.out, self.err) }
    pub fn json(&self) -> Value { serde_json::from_str(self.out.trim()).unwrap_or_else(|e| panic!("not json ({e}): {} / {}", self.out, self.err)) }
    pub fn result(&self) -> Value { self.json()["result"].clone() }
    pub fn changes(&self) -> Vec<String> { self.json()["changes"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default() }
}

pub struct Env { pub root: PathBuf }
impl Drop for Env { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

impl Env {
    pub fn new(name: &str) -> Env {
        let root = std::env::temp_dir().join(format!("togeda-collab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Env { root }
    }
    pub fn path(&self, rel: &str) -> String { self.root.join(rel).to_string_lossy().to_string() }
    pub fn run(&self, args: &[&str]) -> Out { self.run_env(args, &[]) }
    pub fn run_env(&self, args: &[&str], envs: &[(&str, &str)]) -> Out { self.run_in(&self.root, args, envs) }
    pub fn run_in(&self, cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> Out {
        let mut c = Command::new(RS);
        c.args(args).current_dir(cwd).env("HOME", &self.root).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test")
            .env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "you").env_remove("TOGEDA_THREAD").env_remove("TOGEDA_GUARD")
            .env_remove("TOGEDA_ASK").env_remove("TOGEDA_RENDER");
        for (k, v) in envs { c.env(k, v); }
        let o = c.output().unwrap();
        Out { code: o.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&o.stdout).to_string(), err: String::from_utf8_lossy(&o.stderr).to_string() }
    }
    /// Runs and demands success.
    pub fn must(&self, args: &[&str]) -> Out {
        let o = self.run(args);
        assert!(o.ok(), "{args:?} failed: {} {}", o.out, o.err);
        o
    }
    /// A new project folder `name` (one track "Audio 1", 120 BPM 4/4); returns its path.
    pub fn project(&self, name: &str) -> String {
        let p = self.path(name);
        self.must(&["new", &p, "--name", "Song"]);
        p
    }
    /// The project's .togeda bytes, to see that a failed run saved nothing.
    pub fn bytes(&self, project: &str) -> Vec<u8> {
        let name = Path::new(project).file_name().unwrap().to_string_lossy().to_string();
        std::fs::read(Path::new(project).join(format!("{name}.togeda"))).unwrap()
    }
    pub fn comments(&self, project: &str) -> Vec<Value> { self.must(&["--json", "comments", project]).result().as_array().unwrap().clone() }
    pub fn comments_all(&self, project: &str) -> Vec<Value> { self.must(&["--json", "comments", project, "--all"]).result().as_array().unwrap().clone() }
    /// The id of a comment just added ("comment <id>").
    pub fn comment(&self, project: &str, args: &[&str]) -> String {
        let mut a = vec!["comment", project];
        a.extend_from_slice(args);
        let o = self.must(&a);
        o.out.trim().strip_prefix("comment ").unwrap_or_else(|| panic!("{}", o.out)).to_string()
    }
    pub fn thread(&self, project: &str, id: &str) -> Value {
        self.comments_all(project).into_iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no thread {id}"))
    }
    /// `info` text, to see what the song holds.
    pub fn info(&self, project: &str) -> String { self.must(&["info", project]).out }
    /// `json` of the project, as one string, to compare before and after.
    pub fn song(&self, project: &str) -> String { self.must(&["json", project]).out }
    pub fn history(&self, project: &str) -> String { self.must(&["history", project]).out }
    /// The first clip id ("#...") of a track line in `info`.
    pub fn clip_id(&self, project: &str, name: &str) -> String {
        let info = self.info(project);
        let line = info.lines().find(|l| l.contains(name) && l.contains('#')).unwrap_or_else(|| panic!("no clip {name}: {info}"));
        let at = line.rfind('#').unwrap();
        line[at..].split_whitespace().next().unwrap().to_string()
    }
    /// A mono 16-bit 48 kHz sine; `amp` 0..1.
    pub fn wav(&self, rel: &str, amp: f64, secs: f64) -> String {
        let p = self.root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let n = (48000.0 * secs) as u32;
        let mut d = Vec::new();
        d.extend_from_slice(b"RIFF");
        d.extend_from_slice(&(36 + n * 2).to_le_bytes());
        d.extend_from_slice(b"WAVEfmt ");
        d.extend_from_slice(&16u32.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&48000u32.to_le_bytes());
        d.extend_from_slice(&96000u32.to_le_bytes());
        d.extend_from_slice(&2u16.to_le_bytes());
        d.extend_from_slice(&16u16.to_le_bytes());
        d.extend_from_slice(b"data");
        d.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n { d.extend_from_slice(&((amp * 32767.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48000.0).sin()) as i16).to_le_bytes()); }
        std::fs::write(&p, d).unwrap();
        p.to_string_lossy().to_string()
    }
    pub fn write(&self, rel: &str, text: &str) -> String {
        let p = self.root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p.to_string_lossy().to_string()
    }
}
