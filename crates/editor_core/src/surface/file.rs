//! Controller files (Leo 2026-12-02, pick 3 of the controller scripts page): what a controller sends and how it
//! lights, in a small TOML file, so a person or their agent adds a controller with no code. Togeda ships the o11's
//! (`o11.toml`, built in); files in the Controllers folder (`~/Music/Togeda/Controllers`, `TOGEDA_CONTROLLERS`)
//! add others or replace a built-in one of the same name, and are read again when they change.
//!
//! ```toml
//! name = "o11"
//! ports = ["o11", "o11 Virtual"]   # port names, * for any text
//! channel = 15                      # 1-16
//! palette = "o11"                   # key lights: "o11" colours, or "on-off" (127 lit, 0 dark)
//! [controls]
//! keys = { notes = "36..51", light = true }
//! knobs = { cc = "21..36", mode = "relative-64" }
//! touch = { cc = "41..56" }
//! held = { ctrl = 103, alt = 104, shift = 107, tab = 108 }
//! page = { left = 105, right = 106 }
//! steps = { cc = 102 }
//! ```
use crate::midimap::KnobMode;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How a controller's keys light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    /// The o11's colours (its firmware's docs/leds.md): a velocity per colour.
    O11,
    /// 127 lit, 0 dark.
    OnOff,
}

/// Keys held for another meaning of the knobs and keys (as the o11's Ctrl, Alt, Shift and Tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mod { Ctrl, Alt, Shift, Tab }
impl Mod {
    fn from(s: &str) -> Option<Mod> { Some(match s { "ctrl" => Mod::Ctrl, "alt" => Mod::Alt, "shift" => Mod::Shift, "tab" => Mod::Tab, _ => return None }) }
}

/// A controller, read from its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Controller {
    pub name: String,
    pub ports: Vec<String>,
    /// 0-15.
    pub ch: u8,
    pub palette: Palette,
    /// Key n's note.
    pub keys: Vec<u8>,
    /// Whether the keys take light (a note back with the colour as velocity).
    pub key_light: bool,
    /// Knob n's CC.
    pub knobs: Vec<u8>,
    pub knob_mode: KnobMode,
    /// Knob n's touch CC (127 touched, 0 let go).
    pub touches: Vec<u8>,
    pub held: BTreeMap<Mod, u8>,
    pub page_left: Option<u8>,
    pub page_right: Option<u8>,
    /// A CC that turns the steps layout on (127) and off (0).
    pub steps_cc: Option<u8>,
    /// The file it came from; None for a built-in one.
    pub file: Option<PathBuf>,
}

/// What can't be read in a file, in words for the person (or their agent).
pub type Problem = String;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    name: String,
    #[serde(default)]
    ports: Vec<String>,
    #[serde(default)]
    port: Option<String>,
    #[serde(default = "one")]
    channel: u8,
    #[serde(default)]
    palette: Option<String>,
    #[serde(default)]
    controls: RawControls,
}
fn one() -> u8 { 1 }

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawControls {
    keys: Option<RawKeys>,
    knobs: Option<RawKnobs>,
    touch: Option<RawCcs>,
    #[serde(default)]
    held: BTreeMap<String, u8>,
    page: Option<RawPage>,
    steps: Option<RawCc>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKeys { notes: Range, #[serde(default)] light: bool }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKnobs { cc: Range, #[serde(default)] mode: Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCcs { cc: Range }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCc { cc: u8 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPage { left: Option<u8>, right: Option<u8> }

/// "36..51" (both ends in), or a list of numbers.
#[derive(Deserialize)]
#[serde(untagged)]
enum Range { Text(String), List(Vec<u8>) }
impl Range {
    fn numbers(&self, what: &str) -> Result<Vec<u8>, Problem> {
        let v: Vec<u8> = match self {
            Range::List(l) => l.clone(),
            Range::Text(t) => {
                let (a, b) = t.split_once("..").ok_or_else(|| format!("{what}: \"{t}\" isn't a range like \"36..51\""))?;
                let (a, b): (u8, u8) = (a.trim().parse().map_err(|_| format!("{what}: \"{a}\" isn't a number"))?, b.trim().parse().map_err(|_| format!("{what}: \"{b}\" isn't a number"))?);
                if b < a { return Err(format!("{what}: {b} comes before {a}")); }
                (a..=b).collect()
            }
        };
        if v.iter().any(|n| *n > 127) { return Err(format!("{what}: numbers go from 0 to 127")); }
        if v.len() > 64 { return Err(format!("{what}: at most 64")); }
        Ok(v)
    }
}

fn knob_mode(s: Option<&str>) -> Result<KnobMode, Problem> {
    Ok(match s.unwrap_or("absolute") {
        "absolute" => KnobMode::Abs,
        "relative-64" | "bin-offset" => KnobMode::RelBin,
        "twos-complement" | "relative" => KnobMode::Rel2c,
        "sign-magnitude" => KnobMode::RelSign,
        o => return Err(format!("knobs: mode \"{o}\" isn't one of absolute, relative-64, twos-complement, sign-magnitude")),
    })
}

impl Controller {
    /// Reads a file's text. `file` is where it came from, kept for the person's list.
    pub fn parse(text: &str, file: Option<&Path>) -> Result<Controller, Problem> {
        let r: Raw = toml::from_str(text).map_err(|e| e.message().to_string())?;
        if r.name.trim().is_empty() { return Err("name is empty".into()); }
        if !(1..=16).contains(&r.channel) { return Err(format!("channel {} isn't 1 to 16", r.channel)); }
        let mut ports = r.ports;
        if let Some(p) = r.port { ports.insert(0, p); }
        if ports.is_empty() { return Err("no ports: say which MIDI port names it is".into()); }
        let palette = match r.palette.as_deref().unwrap_or("on-off") { "o11" => Palette::O11, "on-off" => Palette::OnOff, o => return Err(format!("palette \"{o}\" isn't o11 or on-off")) };
        let c = r.controls;
        let (keys, key_light) = match &c.keys { Some(k) => (k.notes.numbers("keys")?, k.light), None => (vec![], false) };
        let (knobs, knob_mode) = match &c.knobs { Some(k) => (k.cc.numbers("knobs")?, knob_mode(k.mode.as_deref())?), None => (vec![], KnobMode::Abs) };
        let touches = match &c.touch { Some(t) => t.cc.numbers("touch")?, None => vec![] };
        let mut held = BTreeMap::new();
        for (k, cc) in &c.held {
            let m = Mod::from(k).ok_or_else(|| format!("held: \"{k}\" isn't ctrl, alt, shift or tab"))?;
            held.insert(m, *cc);
        }
        let out = Controller {
            name: r.name.trim().to_string(), ports, ch: r.channel - 1, palette, keys, key_light, knobs, knob_mode, touches, held,
            page_left: c.page.as_ref().and_then(|p| p.left), page_right: c.page.as_ref().and_then(|p| p.right),
            steps_cc: c.steps.map(|s| s.cc), file: file.map(Path::to_path_buf),
        };
        out.check()?;
        Ok(out)
    }

    /// A CC used for two things can't work.
    fn check(&self) -> Result<(), Problem> {
        let mut seen: BTreeMap<u8, &str> = BTreeMap::new();
        let ccs = self.knobs.iter().map(|n| (*n, "knobs")).chain(self.touches.iter().map(|n| (*n, "touch")))
            .chain(self.held.values().map(|n| (*n, "held"))).chain(self.page_left.map(|n| (n, "page"))).chain(self.page_right.map(|n| (n, "page"))).chain(self.steps_cc.map(|n| (n, "steps")));
        for (n, what) in ccs {
            if n > 127 { return Err(format!("{what}: CC {n} isn't 0 to 127")); }
            if let Some(o) = seen.insert(n, what) { return Err(format!("CC {n} is in both {o} and {what}")); }
        }
        if !self.touches.is_empty() && self.touches.len() != self.knobs.len() { return Err(format!("touch has {} CCs for {} knobs", self.touches.len(), self.knobs.len())); }
        Ok(())
    }

    /// Whether a MIDI port is this controller's (names compared without case; * stands for any text).
    pub fn takes(&self, port: &str) -> bool { self.ports.iter().any(|p| glob(&p.to_lowercase(), &port.to_lowercase())) }
}

fn glob(pat: &str, s: &str) -> bool {
    match pat.split_once('*') {
        None => pat == s,
        Some((head, tail)) => s.starts_with(head) && (0..=s.len() - head.len()).any(|i| s.is_char_boundary(head.len() + i) && glob(tail, &s[head.len() + i..])),
    }
}

/// The o11's file, as Togeda ships it.
pub const O11: &str = include_str!("o11.toml");

/// The Controllers folder: `TOGEDA_CONTROLLERS`, else `~/Music/Togeda/Controllers`.
pub fn folder() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("TOGEDA_CONTROLLERS").map(PathBuf::from).filter(|p| p.is_absolute()) { return Some(p); }
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Music").join("Togeda").join("Controllers"))
}

/// Every controller: the built-in ones, then each `.toml` in `dir` (one with a built-in one's name takes its place).
/// Files that can't be read come back as (file name, problem).
pub fn load_all(dir: Option<&Path>) -> (Vec<Controller>, Vec<(String, Problem)>) {
    let mut out = vec![Controller::parse(O11, None).expect("the built-in o11 file reads")];
    let mut bad = vec![];
    let mut files: Vec<PathBuf> = dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    files.sort();
    for f in files.into_iter().take(200) {
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let text = match std::fs::metadata(&f) { Ok(m) if m.len() <= 64 * 1024 => std::fs::read_to_string(&f).map_err(|e| e.to_string()), Ok(_) => Err("over 64 KB".into()), Err(e) => Err(e.to_string()) };
        match text.and_then(|t| Controller::parse(&t, Some(&f))) {
            Ok(c) => match out.iter().position(|o| o.name.eq_ignore_ascii_case(&c.name)) { Some(i) => out[i] = c, None => out.push(c) },
            Err(e) => bad.push((name, e)),
        }
    }
    (out, bad)
}

/// What the folder looks like now (names, sizes and times), to read it again only when it changed.
pub fn stamp(dir: Option<&Path>) -> Vec<(String, u64, u128)> {
    let mut v: Vec<(String, u64, u128)> = dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
        Some((e.file_name().to_string_lossy().to_string(), m.len(), t))
    }).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_o11_file_reads() {
        let c = Controller::parse(O11, None).unwrap();
        assert_eq!((c.name.as_str(), c.ch, c.palette, c.knob_mode), ("o11", 14, Palette::O11, KnobMode::RelBin));
        assert_eq!((c.keys.first(), c.keys.last(), c.keys.len()), (Some(&36), Some(&51), 16));
        assert_eq!((c.knobs[0], c.knobs[15], c.touches[0], c.touches[15]), (21, 36, 41, 56));
        assert_eq!((c.held[&Mod::Ctrl], c.held[&Mod::Tab], c.page_left, c.page_right, c.steps_cc), (103, 108, Some(105), Some(106), Some(102)));
        assert!(c.takes("o11") && c.takes("O11 Virtual") && c.takes("o11 Port 1"));
        assert!(!c.takes("o11 Bridge"), "the AI device's port is the o11 app's");
    }

    #[test]
    fn problems_are_said_in_words() {
        let bad = |t: &str| Controller::parse(t, None).unwrap_err();
        assert!(bad("name = \"X\"").contains("no ports"));
        assert!(bad("name = \"X\"\nport = \"X\"\nchannel = 17").contains("channel 17"));
        assert!(bad("name = \"X\"\nport = \"X\"\n[controls]\nknobs = { cc = \"1..8\" }\ntouch = { cc = \"8..15\" }").contains("CC 8 is in both"));
        assert!(bad("name = \"X\"\nport = \"X\"\n[controls]\nknobs = { cc = \"9..1\" }").contains("comes before"));
        assert!(bad("name = \"X\"\nport = \"X\"\nbogus = 1").contains("bogus"));
        let ok = Controller::parse("name = \"Pads\"\nport = \"Pad*\"\n[controls]\nkeys = { notes = [36, 38, 40] }", None).unwrap();
        assert!(ok.takes("Pad Controller 2"));
        assert_eq!((ok.keys, ok.ch, ok.palette), (vec![36, 38, 40], 0, Palette::OnOff));
    }

    #[test]
    fn a_folder_adds_and_replaces() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("o11.toml"), "name = \"o11\"\nport = \"Mine\"").unwrap();
        std::fs::write(d.path().join("lp.toml"), "name = \"Pad\"\nport = \"Pad\"").unwrap();
        std::fs::write(d.path().join("broken.toml"), "name = ").unwrap();
        std::fs::write(d.path().join("notes.txt"), "not a controller").unwrap();
        let (cs, bad) = load_all(Some(d.path()));
        assert_eq!(cs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["o11", "Pad"]);
        assert_eq!(cs[0].ports, ["Mine"], "the person's o11 file takes the built-in one's place");
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].0, "broken.toml");
        let s = stamp(Some(d.path()));
        assert_eq!(s.len(), 4);
    }
}
