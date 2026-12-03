//! Helpers of the "midi" spec tests (crates/cli/spec/midi.md): a temp HOME per test, runs of the built `togeda`,
//! project fixtures and a few direct edits (locked notes, protected tracks) through the project crate.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const BIN: &str = env!("CARGO_BIN_EXE_togeda");

/// What one run printed.
pub struct Out { pub code: i32, pub out: String, pub err: String }
impl Out {
    pub fn ok(&self) -> bool { self.code == 0 }
    pub fn both(&self) -> String { format!("{}{}", self.out, self.err) }
    /// stdout parsed as one JSON value.
    pub fn json(&self) -> Value { serde_json::from_str(self.out.trim()).unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.both())) }
}

/// A temp HOME (also TOGEDA_PATTERNS' parent) that goes away with the value.
pub struct Home { pub root: PathBuf }
impl Drop for Home { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

impl Home {
    pub fn new(name: &str) -> Home {
        let root = std::env::temp_dir().join(format!("togeda-spec-midi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Home { root }
    }
    pub fn path(&self, name: &str) -> String { self.root.join(name).to_string_lossy().to_string() }
    pub fn run(&self, args: &[&str]) -> Out { self.run_env(args, &[]) }
    pub fn run_env(&self, args: &[&str], env: &[(&str, &str)]) -> Out {
        let mut c = Command::new(BIN);
        c.args(args).current_dir(&self.root).env("HOME", &self.root).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0")
            .env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "you").env("TOGEDA_PATTERNS", self.root.join("patterns"));
        for (k, v) in env { c.env(k, v); }
        let o = c.output().expect("togeda runs");
        Out { code: o.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&o.stdout).to_string(), err: String::from_utf8_lossy(&o.stderr).to_string() }
    }
    /// A run that must succeed; returns stdout.
    pub fn good(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.ok(), "togeda {args:?} failed ({}): {}", o.code, o.both());
        o.out
    }
    /// A new project "p" (folder root/p, file root/p/p.togeda).
    pub fn project(&self) -> Proj { self.project_named("p") }
    pub fn project_named(&self, name: &str) -> Proj {
        let dir = self.path(name);
        self.good(&["new", &dir, "--name", name]);
        Proj { home: self, dir, name: name.to_string() }
    }
}

/// A project of a Home.
pub struct Proj<'a> { pub home: &'a Home, pub dir: String, pub name: String }
impl<'a> Proj<'a> {
    pub fn file(&self) -> PathBuf { Path::new(&self.dir).join(format!("{}.togeda", self.name)) }
    pub fn bytes(&self) -> Vec<u8> { std::fs::read(self.file()).unwrap() }
    pub fn agent_backups(&self) -> usize {
        std::fs::read_dir(Path::new(&self.dir).join("Backups").join("Agents")).map(|d| d.count()).unwrap_or(0)
    }
    /// `togeda <cmd> <project> <rest…>`.
    pub fn run(&self, cmd: &str, rest: &[&str]) -> Out {
        let mut a = vec![cmd, self.dir.as_str()];
        a.extend_from_slice(rest);
        self.home.run(&a)
    }
    pub fn run_env(&self, cmd: &str, rest: &[&str], env: &[(&str, &str)]) -> Out {
        let mut a = vec![cmd, self.dir.as_str()];
        a.extend_from_slice(rest);
        self.home.run_env(&a, env)
    }
    pub fn good(&self, cmd: &str, rest: &[&str]) -> String {
        let o = self.run(cmd, rest);
        assert!(o.ok(), "togeda {cmd} {rest:?} failed ({}): {}", o.code, o.both());
        o.out
    }
    /// The run must fail with this exit code and leave the file as it was, with no backup written.
    pub fn refused(&self, cmd: &str, rest: &[&str], code: i32) -> Out {
        let (before, backups) = (self.bytes(), self.agent_backups());
        let o = self.run(cmd, rest);
        assert_eq!(o.code, code, "togeda {cmd} {rest:?}: {}", o.both());
        assert_eq!(self.bytes(), before, "togeda {cmd} {rest:?} changed the file");
        assert_eq!(self.agent_backups(), backups, "togeda {cmd} {rest:?} wrote a backup");
        o
    }
    /// The run must fail (any non-zero code) and leave the file as it was, with no backup written.
    pub fn refused_fail(&self, cmd: &str, rest: &[&str]) -> Out {
        let (before, backups) = (self.bytes(), self.agent_backups());
        let o = self.run(cmd, rest);
        assert_ne!(o.code, 0, "togeda {cmd} {rest:?} should fail: {}", o.both());
        assert_eq!(self.bytes(), before, "togeda {cmd} {rest:?} changed the file");
        assert_eq!(self.agent_backups(), backups, "togeda {cmd} {rest:?} wrote a backup");
        o
    }
    pub fn midi_track(&self, name: &str) -> String { self.good("midi-track", &[name]); name.to_string() }
    pub fn audio_track(&self, name: &str) { self.good("track", &[name]); }
    /// A MIDI clip on a MIDI track from `at` with these notes (JSON); returns its id.
    pub fn clip(&self, track: &str, at: u32, bars: u32, notes: &str) -> String {
        let (a, b) = (at.to_string(), bars.to_string());
        let out = self.good("midi", &[track, "--at", &a, "--bars", &b, "--notes", notes]);
        out.trim().rsplit('#').next().unwrap().to_string()
    }
    pub fn info(&self) -> Value { self.run("info", &["--json"]).json()["result"].clone() }
    pub fn track(&self, name: &str) -> Value {
        self.info()["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no track {name}")).clone()
    }
    /// A track's clip ids in order.
    pub fn clips(&self, track: &str) -> Vec<String> {
        self.track(track)["clips"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect()
    }
    pub fn notes(&self, clip: &str) -> Vec<Value> {
        let o = self.run("notes", &[&format!("#{clip}"), "--json"]);
        assert!(o.ok(), "{}", o.both());
        o.json()["result"].as_array().unwrap().clone()
    }
    /// (pitch name, at) of a clip's notes, sorted by at then pitch number.
    pub fn shape(&self, clip: &str) -> Vec<(String, f64)> {
        let mut v = self.notes(clip);
        v.sort_by(|a, b| (a["at"].as_f64().unwrap(), a["note"].as_i64().unwrap()).partial_cmp(&(b["at"].as_f64().unwrap(), b["note"].as_i64().unwrap())).unwrap());
        v.iter().map(|n| (n["pitch"].as_str().unwrap().to_string(), n["at"].as_f64().unwrap())).collect()
    }
    pub fn ids(&self, clip: &str) -> Vec<String> { self.notes(clip).iter().map(|n| n["id"].as_str().unwrap().to_string()).collect() }
    pub fn history(&self) -> Vec<String> { self.good("history", &[]).lines().map(str::to_string).collect() }
    /// The project's scale as `info --json` shows it.
    pub fn scale(&self) -> Value { self.info()["scale"].clone() }
    /// Copies the project folder to another name in the same home (same ids), for runs that must match.
    pub fn copy_to(&self, name: &str) -> Proj<'a> {
        let to = self.home.path(name);
        copy_dir(Path::new(&self.dir), Path::new(&to));
        std::fs::rename(Path::new(&to).join(format!("{}.togeda", self.name)), Path::new(&to).join(format!("{name}.togeda"))).unwrap();
        Proj { home: self.home, dir: to, name: name.to_string() }
    }
    /// Imports a tiny WAV onto a new audio track named `track`; returns the audio clip's id.
    pub fn audio_clip(&self, track: &str) -> String {
        let wav = Path::new(&self.dir).join("tiny.wav");
        write_wav(&wav);
        let w = wav.to_string_lossy().to_string();
        let out = self.good("import", &[&w, "--track", "new"]);
        let _ = track;
        out.trim().rsplit('#').next().unwrap().to_string()
    }
    // ----- direct edits through the project crate (what the CLI has no flag for) -----
    pub fn edit(&self, f: impl FnOnce(&mut togeda_project::edit::Editor)) {
        use togeda_project::edit::{Editor, Env};
        let file = self.file();
        let parts = togeda_project::read_parts(&file).unwrap();
        let mut ed = Editor::open(&file, "fixture", Env::real()).unwrap();
        f(&mut ed);
        let tmp = file.with_extension("fixture.part");
        ed.save(&tmp, parts.project.as_deref(), self.name.as_str(), 1.0, parts.plugins, parts.versions).unwrap();
        std::fs::rename(&tmp, &file).unwrap();
    }
    /// Locks one note of a clip for agents (note value `lk`), by its index in the clip.
    pub fn lock_note(&self, clip: &str, index: usize) {
        use togeda_project::edit::notes2::NoteEdit;
        self.edit(|ed| {
            let song = ed.song();
            let c = song.clips.iter().find(|c| c.id == clip).unwrap();
            let mut ns = c.notes.clone().unwrap();
            ns.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
            let e = NoteEdit { lk: Some(true), ..NoteEdit::of(&ns[index]) };
            ed.edit_notes_full(clip, &[e], &[], true, false);
        });
    }
    /// Locks a whole clip's notes for agents (`nl`).
    pub fn lock_clip(&self, clip: &str) { self.edit(|ed| ed.lock_clip_notes(clip, true, true)); }
    /// Protects a track by name.
    pub fn protect(&self, track: &str) {
        let id = self.track(track)["id"].as_str().unwrap().to_string();
        self.edit(|ed| ed.set_protected(&[id], true, "Anna"));
    }
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() { copy_dir(&e.path(), &t); } else { std::fs::copy(e.path(), t).unwrap(); }
    }
}

/// 0.1 s of a mono 48 kHz 16-bit square wave.
pub fn write_wav(path: &Path) {
    let n = 4800u32;
    let mut d = Vec::new();
    for i in 0..n { let s: i16 = if (i / 50) % 2 == 0 { 8000 } else { -8000 }; d.extend_from_slice(&s.to_le_bytes()); }
    let mut h = Vec::new();
    h.extend_from_slice(b"RIFF"); h.extend_from_slice(&(36 + d.len() as u32).to_le_bytes()); h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes()); h.extend_from_slice(&1u16.to_le_bytes()); h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&48000u32.to_le_bytes()); h.extend_from_slice(&96000u32.to_le_bytes()); h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes()); h.extend_from_slice(b"data"); h.extend_from_slice(&(d.len() as u32).to_le_bytes());
    h.extend_from_slice(&d);
    std::fs::write(path, h).unwrap();
}

/// Four off-grid notes: C3 at 0.1 (vel 80), E3 at 1.2, F#3 at 2.05 (vel 120, 0.5 long), C#3 at 3 (0.25 long).
pub const OFF: &str = r#"[{"pitch":"C3","at":0.1,"length":1,"velocity":80},{"pitch":"E3","at":1.2,"length":1},{"pitch":"F#3","at":2.05,"length":0.5,"velocity":120},{"pitch":"C#3","at":3,"length":0.25}]"#;

pub fn approx(a: f64, b: f64) -> bool { (a - b).abs() < 1e-3 }
