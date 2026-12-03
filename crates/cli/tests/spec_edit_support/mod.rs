//! Shared helpers of the edit-command spec tests (spec_edit*.rs): a temp HOME with a project, a runner, WAV makers.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const BIN: &str = env!("CARGO_BIN_EXE_togeda");

pub struct R {
    pub code: i32,
    pub out: String,
    pub err: String,
}
impl R {
    pub fn ok(&self) -> bool { self.code == 0 }
    pub fn all(&self) -> String { format!("{}{}", self.out, self.err) }
    pub fn json(&self) -> Value { serde_json::from_str(self.out.trim()).unwrap_or_else(|e| panic!("not json ({e}): {}", self.out)) }
}

pub struct Env {
    pub root: PathBuf,
    pub proj: String,
    pub extra: Vec<(String, String)>,
}
impl Drop for Env {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

pub fn fake_render() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-render/fake-render.sh").to_string_lossy().to_string()
}

impl Env {
    /// A fresh temp HOME with a project `p` made by `togeda new` (one empty track "Audio 1").
    pub fn new(test: &str) -> Env {
        let root = std::env::temp_dir().join(format!("togeda-spec-edit-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let proj = root.join("p").to_string_lossy().to_string();
        let e = Env { root, proj, extra: vec![] };
        let r = e.raw(&["new", &e.proj.clone(), "--name", "Spec"]);
        assert!(r.ok(), "{}", r.all());
        e
    }
    /// The same, with the stand-in togeda-render.
    pub fn fake(test: &str) -> Env {
        let mut e = Env::new(test);
        e.extra.push(("TOGEDA_RENDER".into(), fake_render()));
        e
    }
    pub fn raw(&self, args: &[&str]) -> R {
        let mut c = Command::new(BIN);
        c.args(args).env("HOME", &self.root).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "spec");
        for (k, v) in &self.extra { c.env(k, v); }
        let o = c.output().expect("togeda runs");
        R { code: o.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&o.stdout).to_string(), err: String::from_utf8_lossy(&o.stderr).to_string() }
    }
    /// `togeda <cmd> <project> <rest…>`
    pub fn t(&self, cmd: &str, rest: &[&str]) -> R {
        let mut a = vec![cmd, self.proj.as_str()];
        a.extend_from_slice(rest);
        self.raw(&a)
    }
    /// Runs and asserts success.
    pub fn go(&self, cmd: &str, rest: &[&str]) -> R {
        let r = self.t(cmd, rest);
        assert!(r.ok(), "togeda {cmd} {rest:?} failed ({}): {}", r.code, r.all());
        r
    }
    pub fn file(&self) -> PathBuf { Path::new(&self.proj).join("p.togeda") }
    pub fn bytes(&self) -> Vec<u8> { std::fs::read(self.file()).unwrap() }
    pub fn audio_files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(Path::new(&self.proj).join("Audio Files")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        v.sort();
        v
    }
    pub fn backups(&self) -> usize {
        std::fs::read_dir(Path::new(&self.proj).join("Backups/Agents")).map(|d| d.flatten().count()).unwrap_or(0)
    }
    /// `info --json`'s result.
    pub fn info(&self) -> Value { self.go("info", &["--json"]).json()["result"].clone() }
    pub fn track(&self, name: &str) -> Value {
        let i = self.info();
        i["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name || t["id"] == name).unwrap_or_else(|| panic!("no track {name}: {i}")).clone()
    }
    pub fn clips(&self, track: &str) -> Vec<Value> { self.track(track)["clips"].as_array().unwrap().clone() }
    pub fn dump(&self) -> Value { serde_json::from_str(self.go("__dump", &[]).out.trim()).unwrap() }
    /// Writes a WAV into the temp dir and returns its path.
    pub fn wav(&self, name: &str, rate: u32, samples: &[i16]) -> String {
        let p = self.root.join(name);
        write_wav(&p, rate, samples);
        p.to_string_lossy().to_string()
    }
    pub fn sine(&self, name: &str, rate: u32, secs: f64) -> String { self.wav(name, rate, &sine(rate, secs, 440.0, 0.5)) }
    /// Imports a file onto a new track; returns the clip's id.
    pub fn import(&self, path: &str) -> String {
        let r = self.go("import", &[path]);
        clip_id(&r.out)
    }
    pub fn import_at(&self, path: &str, track: &str, at: &str) -> String {
        let r = self.go("import", &[path, "--track", track, "--at", at]);
        clip_id(&r.out)
    }
    pub fn history(&self) -> Vec<String> { self.go("history", &[]).out.lines().map(|s| s.to_string()).collect() }
}

pub fn clip_id(out: &str) -> String {
    let i = out.rfind('#').unwrap_or_else(|| panic!("no #id in {out}"));
    out[i + 1..].split(|c: char| c.is_whitespace()).next().unwrap().to_string()
}
pub fn hash(id: &str) -> String { format!("#{id}") }

pub fn write_wav(p: &Path, rate: u32, s: &[i16]) {
    let n = (s.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&n.to_le_bytes());
    for v in s { b.extend_from_slice(&v.to_le_bytes()); }
    std::fs::write(p, b).unwrap();
}
pub fn sine(rate: u32, secs: f64, hz: f64, amp: f64) -> Vec<i16> {
    (0..(rate as f64 * secs) as usize).map(|i| ((i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() * amp * 32767.0) as i16).collect()
}
/// Short bursts of a tone every `every` seconds (a click track).
pub fn clicks(rate: u32, secs: f64, every: f64) -> Vec<i16> {
    let n = (rate as f64 * secs) as usize;
    let step = (rate as f64 * every) as usize;
    (0..n).map(|i| if i % step < 400 { ((i % 40) as i16 - 20) * 1000 } else { 0 }).collect()
}
/// A tone loud only inside the given (from, to) second ranges, silent elsewhere.
pub fn gated(rate: u32, secs: f64, loud: &[(f64, f64)], amp: f64) -> Vec<i16> {
    let t = sine(rate, secs, 440.0, amp);
    t.into_iter().enumerate().map(|(i, v)| { let s = i as f64 / rate as f64; if loud.iter().any(|(a, b)| s >= *a && s < *b) { v } else { 0 } }).collect()
}
/// A clip's start/end as printed ("3.1.1").
pub fn span(c: &Value) -> (String, String) { (c["at"].as_str().unwrap().to_string(), c["to"].as_str().unwrap().to_string()) }
