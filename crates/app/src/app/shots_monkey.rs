//! `shots --monkey`: a seeded monkey and drag fuzzer with invariants and shrinking (options 5 and 10 of the agentic UI
//! testing page, Leo 2026-12-04 "ok do all"). It presses what is on screen by name (crate::targets), drags clip parts,
//! edges, fades, the ruler and the Detail View's edge with and without keys, lets go of some drags after Esc, types
//! keys and runs commands, and after each action checks what must always hold:
//!
//! - nothing panics;
//! - the song stays sane (`sane` in state: no clip without length, on no track, before the project…);
//! - a drag that changed the song is one Undo step: Undo brings `song_sig` back exactly (and Redo goes on);
//! - Esc during a drag puts everything back when it is let go;
//! - with `--frame-ms`, a frame's work stays under it.
//!
//! Every action is written as `shots` steps with its checks (`keep:`, `same:`, `changed:`, `expect:sane=yes`), so a
//! failure is a script. It is then shrunk: actions are left out while the script still fails at the same check, each
//! try in its own `shots --test` process on a fresh copy of the project with a fresh home (a panic only ends that
//! process). What is left is written to `<out>/monkey-<seed>.test`: a failing test to fix and keep.
//!
//! `shots --monkey <project> [--seed N] [--runs R] [--steps K] [--size WxH] [--out DIR] [--frame-ms MS] [--focus F]`
//! (`F` one of [`FOCUSES`]: clips, fades, tracks, takes, roll, mixer, loop, sections, automation, tempo, detail,
//! plugins, chat, browser, keys).
use super::Shooter;
use std::path::{Path, PathBuf};

/// A small seeded generator (the same seed, the same run).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); self.0 >> 33 }
    fn below(&mut self, n: usize) -> usize { if n == 0 { 0 } else { (self.next() % n as u64) as usize } }
    fn chance(&mut self, pct: u64) -> bool { self.next() % 100 < pct }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> { if v.is_empty() { None } else { Some(&v[self.below(v.len())]) } }
}

/// Keys a person presses while working (Undo and Redo, arrows, Tab, Esc, Delete, Space, Return, letters that are
/// commands in some key set).
const KEYS: &[&str] = &["cmd-z", "cmd-shift-z", "escape", "tab", "delete", "backspace", "space", "enter", "left", "right", "up", "down",
    "alt-left", "alt-right", "shift-left", "cmd-a", "cmd-c", "cmd-v", "cmd-x", "cmd-d", "cmd-e", "b", "s", "a", "f", "i", "o", "r", "k",
    "cmd-1", "cmd-2", "alt-5", "equal", "minus", "cmd-m"];

/// What the monkey never touches, and why (Leo 2026-12-04, "cover everything": every command, control and menu row is
/// touched by the default round or listed here). Matched as words in a command's menu words, a control's name or a menu
/// row; `coverage.txt` lists what each one kept out.
pub const EXCLUDED: &[(&str, &str)] = &[
    ("Quit", "quits the app"),
    ("Close Tab", "closes the project's tab"), ("Close Window", "closes the window"), ("Reopen", "reopens a tab or the project"),
    ("Next Tab", "switches to another project's tab"), ("Previous Tab", "switches to another project's tab"),
    ("Minimize", "leaves the window"), ("Hide", "leaves the window"),
    ("Share", "network: puts the project online"), ("Send for Review", "network: uploads a mix"), ("Stop Sharing", "network"),
    ("Put Online", "network"), ("Sign In", "network: Google sign-in"), ("Sign Out", "network"), ("Feedback", "network: sends feedback"),
    ("from Link", "network: downloads a link"), ("Update", "network: app updates"),
    ("Help", "opens a web page"), ("Guide", "opens a web page"), ("Website", "opens a web page"), ("About", "the app's own window"),
    ("Licenses", "the app's own window"), ("Togeda Settings", "the app's own Settings window"),
    ("Import", "picks files outside the run's folder"), ("Open", "picks files outside the run's folder"),
    ("Show in Finder", "opens the Finder"), ("Save as New Project", "makes another project folder"),
    ("Save a Copy", "writes outside the run's folder"), ("Save As", "the Mac's save panel picks a place outside the run's folder"),
    ("Collect All and Save", "copies files from outside the run's folder"), ("Template", "writes to ~/Music/Togeda/Templates"),
    ("New Project", "switches the window to another project"), ("Combine into One Project", "folds other project folders in"),
    ("Trash", "moves projects to the Trash"), ("Delete Immediately", "deletes projects"),
    // The picture is the hostile project's stand-in (frames drawn, no file to read): what needs a real video stays out.
    ("New Cut", "picks a video file outside the run's folder"),
    ("Earlier Cut", "picks a video file outside the run's folder"), ("Guide Audio", "reads the video's sound (the stand-in has none)"),
    ("Playable Copy", "the Finder picks a video and AVFoundation copies it"), ("Share Picture Copy", "network: uploads the picture"),
    ("Full Screen", "takes over the screen"),
    ("Ask Agent", "starts Claude Code"), ("Ask Claude", "starts Claude Code"), ("Answer Claude", "starts Claude Code"),
    ("Rescan Plug-ins", "opens every plug-in on the Mac (iLok windows)"),
];

/// A sheet's buttons that end it (`Export 54 Files`, `Done`): the sweep presses them after the sheet's choices.
const CLOSERS: &[&str] = &["Export", "Done", "Cancel", "Save", "Close", "Send", "Set", "Add", "Delete", "Restore", "OK", "Measure", "Bounce", "Make", "Put", "Apply", "Render", "Commit", "Clean", "Keep", "Throw"];

/// Why the monkey leaves `name` alone, if it does.
pub fn excluded(name: &str) -> Option<&'static str> { EXCLUDED.iter().find(|(w, _)| name.contains(w)).map(|(_, r)| *r) }

/// A feature the monkey works on (`--focus`, Leo 2026-12-04: "lots of monkey cases … for each feature hence its cheap
/// to test, and fast"): steps that bring the window there, run first and again when it wandered off (`back`: a state
/// key and the value it has there), and the words that pick its parts on screen and its commands. Most actions stay on
/// those (the rest go anywhere, so the feature also meets the others).
pub struct Focus { pub name: &'static str, setup: &'static [&'static str], back: Option<(&'static str, &'static str)>, words: &'static [&'static str] }

pub const FOCUSES: &[Focus] = &[
    Focus { name: "clips", setup: &[], back: Some(("view", "arrangement")), words: &["clip:", "Clip", "Split", "Duplicate", "Consolidate", "Gain", "Mute", "Crop", "Separate", "Paste", "Copy", "Cut", "Nudge", "Delete", "Lock", "Warp"] },
    Focus { name: "fades", setup: &[], back: Some(("view", "arrangement")), words: &["|fadein", "|fadeout", "|left", "|right", "Fade", "Crossfade"] },
    Focus { name: "tracks", setup: &[], back: Some(("view", "arrangement")), words: &["track:", "Track", "Group", "Rename", "Color", "Solo", "Mute", "Record Enable", "Inactive", "Output", "Input", "Taller", "Shorter", "VCA"] },
    Focus { name: "takes", setup: &["show:Lead Vox", "do:ShowTakes"], back: Some(("view", "arrangement")), words: &["take:", "Lead Vox", "Take", "Comp", "Lane"] },
    Focus { name: "roll", setup: &["show:clip:Lead 1", "click:@clip:Lead 1", "do:ShowDetailView"], back: Some(("detail", "piano roll")), words: &["Note", "note", "Velocity", "Chance", "Quantize", "Pitch", "Fold", "Draw", "Lead ", "roll", "key"] },
    Focus { name: "mixer", setup: &["do:ToggleSessionView"], back: Some(("view", "session")), words: &["volume", "pan", "Send", "send", "Solo", "Mute", "Scene", "scene", "Launch", "Stop", "slot", "Main", "Record Enable"] },
    Focus { name: "loop", setup: &[], back: Some(("view", "arrangement")), words: &["ruler:loop", "bar:", "Loop", "Punch", "Locate", "Playhead", "Insert"] },
    Focus { name: "sections", setup: &[], back: Some(("view", "arrangement")), words: &["Section", "section", "Marker", "marker", "Verse", "Chorus", "Intro", "Bridge", "Outro", "Togeda Note"] },
    Focus { name: "automation", setup: &["show:Lead Vox", "key:a"], back: Some(("view", "arrangement")), words: &["Automation", "automation", "Volume", "volume", "Pan", "Lane", "Touch", "Latch", "point", "Lead Vox"] },
    Focus { name: "picture", setup: &["do:ShowPictureWindow"], back: Some(("picture_window", "yes")), words: &["Picture", "picture", "Cut", "Pops", "2-Pop", "Timecode", "Spot", "Size", "Reel", "frame"] },
    Focus { name: "tempo", setup: &["do:ShowTempoTrack"], back: Some(("view", "arrangement")), words: &["Tempo", "tempo", "BPM", "Signature", "Ramp", "Time", "Bars"] },
    Focus { name: "detail", setup: &["show:clip:Lead Vox 1", "click:@clip:Lead Vox 1", "do:ShowDetailView"], back: None, words: &["Detail View edge", "Clip View", "Track View", "Gain", "Warp", "Loop", "Start", "End", "Transpose", "Plug-in", "card"] },
    Focus { name: "plugins", setup: &["click:@track:Bass", "do:ClipOrTrackView"], back: None, words: &["Plug-in", "plug-in", "Bypass", "Rack", "rack", "Macro", "knob", "Preset", "Look", "card"] },
    Focus { name: "chat", setup: &["do:ShowComments"], back: Some(("side", "chat")), words: &["Comment", "comment", "Chat", "chat", "Pin", "pin", "Reply", "Resolve", "Notes"] },
    Focus { name: "browser", setup: &[], back: None, words: &["Projects", "Sections", "My Library", "Plug-ins", "Collection", "browser", "Category", "Format", "Maker", "Search"] },
    Focus { name: "keys", setup: &[], back: None, words: &[] },
];

fn focus_named(name: &str) -> anyhow::Result<&'static Focus> {
    FOCUSES.iter().find(|f| f.name == name).ok_or_else(|| anyhow::anyhow!("--focus: {name} isn't one of {}", FOCUSES.iter().map(|f| f.name).collect::<Vec<_>>().join(", ")))
}

/// The commands the monkey runs, by action name (what `do:` takes).
fn commands() -> Vec<String> { all_commands().into_iter().filter(|(w, _)| excluded(w).is_none()).map(|(_, a)| a).collect() }
/// Every command: its menu words and its action name.
fn all_commands() -> Vec<(String, String)> {
    // The Help menu's keyed items (Keyboard Shortcuts) too: they open sheets like commands.
    crate::commands::COMMANDS.iter().map(|c| (c.name.to_string(), (c.action)().name().trim_start_matches("togeda::").to_string()))
        .chain(crate::commands::HELP_KEYS.iter().map(|h| (h.name.to_string(), (h.action)().name().trim_start_matches("togeda::").to_string())))
        .collect()
}
fn words_of(action: &str) -> String { all_commands().into_iter().find(|(_, a)| a == action).map_or_else(|| action.to_string(), |(w, _)| w) }

/// What runs touched against what they could see (`coverage.json` per run, `coverage.txt` per round).
#[derive(Default)]
pub struct Coverage {
    /// Commands run, by menu words.
    pub commands: std::collections::BTreeSet<String>,
    /// Commands greyed where the sweep tried them (menu words → the focus).
    pub greyed: std::collections::BTreeMap<String, String>,
    /// Controls drawn, as patterns (`clip:*|left`, `* volume`) → kind.
    pub seen: std::collections::BTreeMap<String, String>,
    pub touched: std::collections::BTreeSet<String>,
    /// Menu rows shown and picked (patterns too).
    pub rows_seen: std::collections::BTreeSet<String>,
    pub rows_picked: std::collections::BTreeSet<String>,
}
impl Coverage {
    fn to_json(&self) -> String {
        serde_json::json!({ "commands": self.commands, "greyed": self.greyed, "seen": self.seen, "touched": self.touched,
            "rows_seen": self.rows_seen, "rows_picked": self.rows_picked }).to_string()
    }
    fn from_json(j: &str) -> anyhow::Result<Coverage> {
        let v: serde_json::Value = serde_json::from_str(j)?;
        let set = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let map = |k: &str| v[k].as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
        Ok(Coverage { commands: set("commands"), greyed: map("greyed"), seen: map("seen"), touched: set("touched"), rows_seen: set("rows_seen"), rows_picked: set("rows_picked") })
    }
    pub fn merge(&mut self, o: Coverage) {
        self.commands.extend(o.commands);
        for (k, v) in o.greyed { self.greyed.entry(k).or_insert(v); }
        for (k, v) in o.seen { self.seen.entry(k).or_insert(v); }
        self.touched.extend(o.touched);
        self.rows_seen.extend(o.rows_seen);
        self.rows_picked.extend(o.rows_picked);
    }
    /// Notes what one step that ran touched.
    fn ran(&mut self, step: &str, names: &[String]) {
        let step = step.strip_prefix("flicker:").unwrap_or(step);
        let Some((kind, v)) = step.split_once(':') else { return };
        let base = kind.split('.').next().unwrap_or(kind);
        match base {
            "do" => { self.commands.insert(words_of(v)); }
            "pick" => { self.rows_picked.insert(pattern(v, names)); }
            "click" | "right" | "dbl" | "shift" | "cmd" | "alt" | "drag" | "hold" | "move" => {
                let from = v.split('>').next().unwrap_or(v);
                if let Some(n) = from.strip_prefix('@') { self.touched.insert(pattern(n, names)); }
            }
            _ => {}
        }
    }
}

/// A control's or row's name with the project's own names and numbers folded out, so one kind of control counts once:
/// `clip:Bass 2|left` is `clip:*|left`, `lane:Keys|9.3` is `lane:*`, "Mute Bass" is "Mute *", "scene 12" is "scene #".
pub fn pattern(name: &str, names: &[String]) -> String {
    let n = name.trim().trim_end_matches(" (grey)");
    // A pop-up button named by the option it shows is one control whatever it shows.
    if let Some(c) = crate::targets::same_control(n) { return c; }
    // A row or button whose words say its state is one control in either state.
    for (x, y) in [("Float Picture Window", "Dock in Detail View"), ("Hide Takes", "Show Takes")] { if n == x { return y.to_string(); } }
    if n.starts_with("Apply to ") && (n.ends_with(" Note") || n.ends_with(" Notes")) { return "Apply to * Notes".into(); }
    // A Session View strip's In and Out buttons show the route ("Bass input: Microphone"): one each.
    for k in [" input: ", " output: "] { if let Some((a, _)) = n.split_once(k) { return format!("{}{k}*", pattern(a, names)); } }
    let n = match n.rsplit_once('#') { Some((a, k)) if k.chars().all(|c| c.is_ascii_digit()) && !k.is_empty() => a, _ => n };
    for p in ["clip:", "lane:", "track:", "take:", "bar:"] {
        if let Some(rest) = n.strip_prefix(p) {
            let part = if p == "clip:" { rest.rsplit_once('|').filter(|(_, b)| b.chars().all(|c| c.is_ascii_alphabetic())).map_or(String::new(), |(_, b)| format!("|{b}")) } else { String::new() };
            return format!("{p}*{part}");
        }
    }
    let mut out = n.to_string();
    // Whole words only: the marker "Pre" leaves "Save Preset" alone.
    for w in names { if out.contains(w.as_str()) { out = replace_words(&out, w, "*"); } }
    // Numbers (bars, scenes, dB, times) as one mark.
    let mut folded = String::new();
    let mut in_num = false;
    for c in out.chars() {
        if c.is_ascii_digit() { if !in_num { folded.push('#'); in_num = true; } }
        else if in_num && (c == '.' || c == ':') { }
        else { in_num = false; folded.push(c); }
    }
    // A copy made during the run ("Bass copy", "Bass copy 2") is the same kind of thing as its original.
    // Tracks the run made have their default names ("Audio 3", "MIDI 2", "Return B").
    let folded = folded.replace("Audio #", "*").replace("MIDI #", "*").replace("Group #", "*");
    // A count's word is one word whatever the count: "Export # Files" is "Export # File", "# Bars" "# Bar".
    let folded = folded.split(' ').scan(false, |after, w| { let o = if *after && w.len() > 3 && w.ends_with('s') { w[..w.len() - 1].to_string() } else { w.to_string() }; *after = w == "#"; Some(o) }).collect::<Vec<_>>().join(" ");
    let folded = folded.replace("* copy #", "*").replace("* copy", "*");
    // What changes with the song is one control: a history row's step (“Cut”), a plug-in's name after "for", a file name.
    let mut out = String::new();
    let mut quoted = false;
    for c in folded.chars() {
        match c { '“' => { quoted = true; out.push_str("“*"); } '”' => { quoted = false; out.push(c); } _ if quoted => {} _ => out.push(c) }
    }
    let out = match out.split_once(" sound for ") { Some((a, _)) => format!("{a} sound for *"), None => out };
    let out = out.replace(" undoes # steps", " undoes # step");
    // History's "Now" row is named by the last step: one row.
    let out = match out.split_once(": where the project is now") { Some(_) => "*: where the project is now".to_string(), None => out };
    if out.ends_with(".wav") && out.starts_with("# ") { return "# *.wav".into(); }
    out
}

/// `s` with each `w` that stands as words of its own (no letter or digit just before or after) replaced by `by`.
fn replace_words(s: &str, w: &str, by: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut prev: Option<char> = None;
    while let Some(i) = rest.find(w) {
        let before = rest[..i].chars().last().or(prev);
        let after = rest[i + w.len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric());
        let edge_l = w.chars().next().is_some_and(|c| !c.is_alphanumeric());
        let edge_r = w.chars().last().is_some_and(|c| !c.is_alphanumeric());
        out.push_str(&rest[..i]);
        if (edge_l || !word(before)) && (edge_r || !word(after)) { out.push_str(by); } else { out.push_str(w); }
        prev = w.chars().last();
        rest = &rest[i + w.len()..];
    }
    out.push_str(rest);
    out
}

/// The name a step uses for a target: `@name`, or `@name#k` when several share it.
fn step_name(all: &[crate::targets::Target], t: &crate::targets::Target) -> String {
    let same: Vec<&crate::targets::Target> = all.iter().filter(|o| o.name == t.name).collect();
    if same.len() > 1 { format!("@{}#{}", t.name, same.iter().position(|o| *o == t).map_or(1, |i| i + 1)) } else { format!("@{}", t.name) }
}

/// One action as steps, made from what the window shows now.
fn action(s: &mut Shooter, rng: &mut Rng, cmds: &[String], focus: Option<&Focus>, cov: &mut Coverage, names: &[String]) -> anyhow::Result<Vec<String>> {
    let st = s.state_with(false)?;
    let get = |k: &str| st.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    // Wandered off the feature: back to it (its steps are an action like any other, so a failure's script has them).
    if let Some(f) = focus && let Some((k, v)) = f.back && get(k) != v && get("menu") != "yes" && get("sheet").is_empty() && rng.chance(70) {
        return Ok(f.setup.iter().map(|x| x.to_string()).collect());
    }
    if get("menu") == "yes" { for r in get("menu_items").split(" | ").filter(|r| !r.is_empty()) { cov.rows_seen.insert(pattern(r, names)); } }
    // An open menu: mostly pick a row; a sheet: mostly leave it.
    if get("menu") == "yes" && rng.chance(60) {
        let rows: Vec<String> = get("menu_items").split(" | ").filter(|r| !r.is_empty() && !r.ends_with(" (grey)") && excluded(r).is_none())
            .map(String::from).collect();
        // A row this run hasn't picked yet first.
        let new: Vec<String> = rows.iter().filter(|r| !cov.rows_picked.contains(&pattern(r, names))).cloned().collect();
        if let Some(r) = rng.pick(if new.is_empty() { &rows } else { &new }) { return Ok(vec![format!("pick:{r}")]); }
    }
    if !get("sheet").is_empty() && rng.chance(30) { return Ok(vec!["key:escape".into()]); }
    let mut all = seen_targets(s, cov, names)?;
    // Something on screen that no step of this run has reached yet (what a press, scroll or sheet showed since the
    // sweep: a strip scrolled into view, a mode's choices), two actions in five: pressed, or pointed at for words.
    if rng.chance(40) {
        let new: Vec<&crate::targets::Target> = all.iter().filter(|t| !cov.touched.contains(&pattern(&t.name, names))).collect();
        if let Some(t) = rng.pick(&new) {
            let how = if t.kind == "words" { "move" } else { "click" };
            return Ok(vec![format!("{how}:{}", step_name(&all, t))]);
        }
    }
    // Mostly the feature's own parts and commands (three in four actions).
    let narrow = focus.is_some_and(|f| !f.words.is_empty()) && rng.chance(75);
    let fcmds: Vec<String>;
    let cmds = if narrow {
        let f = focus.unwrap();
        let mine: Vec<crate::targets::Target> = all.iter().filter(|t| f.words.iter().any(|w| t.name.contains(w))).cloned().collect();
        if !mine.is_empty() { all = mine; }
        fcmds = cmds.iter().filter(|c| f.words.iter().any(|w| c.contains(w))).cloned().collect();
        if fcmds.is_empty() { cmds } else { &fcmds[..] }
    } else if focus.is_some_and(|f| f.name == "keys") && rng.chance(60) {
        return Ok(vec![format!("key:{}", rng.pick(KEYS).unwrap())]);
    } else { cmds };
    let lanes: Vec<&crate::targets::Target> = all.iter().filter(|t| t.kind == "lane").collect();
    let lane_at = |rng: &mut Rng| -> Option<String> {
        let l = rng.pick(&lanes)?;
        Some(format!("{}|{}.{}", step_name(&all, l), 1 + rng.below(24), 1 + rng.below(4)))
    };
    let mods = |rng: &mut Rng| match rng.below(10) { 0 => ".alt", 1 => ".cmd", 2 => ".shift", 3 => ".cmd.alt", _ => "" };
    let roll = rng.below(100);
    Ok(match roll {
        // Press something on screen.
        0..=29 => {
            let Some(t) = rng.pick(&all) else { return Ok(vec![]) };
            let kind = match rng.below(20) { 0..=9 => "click", 10..=12 => "right", 13..=14 => "dbl", 15..=16 => "shift", 17..=18 => "cmd", _ => "alt" };
            vec![format!("{kind}:{}", step_name(&all, t))]
        }
        // Drag a part (the drag fuzzer): one Undo step when it changed the song.
        30..=54 => {
            let grabs: Vec<&crate::targets::Target> = all.iter().filter(|t| matches!(t.kind, "clip" | "edge" | "fade" | "bar" | "ruler" | "slider" | "track")).collect();
            let Some(g) = rng.pick(&grabs) else { return Ok(vec![]) };
            let to = if rng.chance(50) { lane_at(rng) } else { None }
                .unwrap_or_else(|| format!("+{},{}", rng.below(600) as i64 - 300, rng.below(300) as i64 - 150));
            vec![format!("drag{}:{}>{}", mods(rng), step_name(&all, g), to)]
        }
        // Esc in the middle of a drag, then let go: nothing may change.
        55..=64 => {
            // The timeline's own drags (a knob or fader keeps what it was dragged to, as in Live and Pro Tools).
            let grabs: Vec<&crate::targets::Target> = all.iter().filter(|t| matches!(t.kind, "clip" | "edge" | "fade")).collect();
            let Some(g) = rng.pick(&grabs) else { return Ok(vec![]) };
            let to = lane_at(rng).unwrap_or_else(|| "+40,0".into());
            let (from, end) = (step_name(&all, g), to.clone());
            // Not Option: an Option-press on an automation point deletes it at once, as a click does (Pro Tools,
            // Logic), and a point can sit on a small clip's fade handle (monkey 2026-12-04, automation seed 28).
            let m = match mods(rng) { ".alt" => "", ".cmd.alt" => ".cmd", m => m };
            vec!["keep:song_sig".into(), format!("hold{m}:{from}>{end}"), "key:escape".into(), format!("up:{}", if end.starts_with('+') { from.clone() } else { end }), "same:song_sig".into()]
        }
        65..=79 => vec![format!("key:{}", rng.pick(KEYS).unwrap())],
        80..=92 => match rng.pick(cmds) { Some(c) => vec![format!("do:{c}")], None => vec![] },
        93..=95 => vec![format!("resize:{}x{}", 960 + rng.below(1600), 600 + rng.below(840))],
        _ => vec![format!("scroll:{},{},{},{}", 560 + rng.below(800), 140 + rng.below(400), rng.below(200) as i64 - 100, rng.below(200) as i64 - 100)],
    })
}

/// What can be pressed now, noted as seen; without what the monkey leaves alone.
fn seen_targets(s: &mut Shooter, cov: &mut Coverage, names: &[String]) -> anyhow::Result<Vec<crate::targets::Target>> {
    let mut all = s.targets()?;
    for t in &all { cov.seen.entry(pattern(&t.name, names)).or_insert_with(|| t.kind.to_string()); }
    all.retain(|t| excluded(&t.name).is_none());
    Ok(all)
}

/// What one action did: the steps that ran (with their checks) and the failure, if any.
struct Done { ran: Vec<String>, failed: Option<String>, panic: Option<String> }

/// Runs one action's steps with the monkey's checks. `undo`: when the action changed the song, Undo must bring it back
/// exactly (one step; two when its press first closed a name field with typing in it) and Redo goes on.
fn perform(s: &mut Shooter, mut unit: Vec<String>, undo: bool, frame_ms: Option<f64>, out: &Path) -> anyhow::Result<Done> {
    // A press held and let go after Esc must leave the song as it was, unless the press first closed a name field
    // with typing in it (that keeps the typing, as it should): then only the rest is checked.
    // A unit with checks of its own (an Esc-held drag's `keep:` and `same:`) checks itself: no Undo asked of it.
    let undo = undo && !unit.iter().any(|u| u.starts_with("same:") || u.starts_with("changed:") || u.starts_with("keep:"));
    if unit.first().is_some_and(|u| u == "keep:song_sig") && s.value("naming")? == "yes" {
        unit.retain(|u| u != "keep:song_sig" && u != "same:song_sig");
    }
    // The song is kept just before the unit's last step, the edit: the steps that lead to it (a selection drawn, a
    // menu opened) may move a picked clip, an edit of their own that one Undo of the last step mustn't be asked for.
    // Watched frame by frame (`flicker:`): presses, keys, commands and menu rows; not drags, whose marks rightly move
    // and come back as the pointer passes (MONKEY_FLICKER=0 leaves it out).
    if watching() {
        for st in unit.iter_mut() {
            if ["click:", "right:", "dbl:", "shift:", "cmd:", "alt:", "key:", "do:", "pick:"].iter().any(|p| st.starts_with(p)) { *st = format!("flicker:{st}"); }
        }
    }
    // Layout problems (`looks`) the action brings: noted before it, checked after (MONKEY_LOOKS=0 leaves it out).
    let looks = std::env::var("MONKEY_LOOKS").map_or(true, |v| v != "0") && unit.iter().any(|u| u.starts_with("flicker:") || u.starts_with("drag"));
    if looks { unit.insert(0, "keep:looks".into()); }
    let k = unit.len().saturating_sub(1);
    if undo { for (i, st) in ["keep:song_sig", "keep:undo_steps", "keep:naming"].into_iter().enumerate() { unit.insert(k + i, st.into()); } }
    let mut ran = vec![];
    let mut failed = None;
    for st in &unit {
        let t0 = std::time::Instant::now();
        if std::env::var_os("MONKEY_TRACE").is_some() { eprintln!("step {st}"); }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.step(st, out)));
        if t0.elapsed().as_secs_f64() > 1.0 { eprintln!("slow step: {st} took {:.1} s", t0.elapsed().as_secs_f64()); }
        // MONKEY_TIMES=1: each press, drag, key or command's own time (handlers and what they queued, until idle) and
        // the frame that shows it, a line each in `<out>/times.tsv` (step, input ms, frame ms, quads, glyphs).
        if std::env::var_os("MONKEY_TIMES").is_some() && matches!(res, Ok(Ok(_))) && !["keep:", "expect:", "same:", "changed:"].iter().any(|p| st.starts_with(p)) {
            let input = t0.elapsed().as_secs_f64() * 1e3;
            if let Ok(f) = s.frame() {
                let get = |k: &str| f.iter().find(|(n, _)| *n == k).map_or(String::new(), |(_, v)| v.clone());
                use std::io::Write;
                let _ = std::fs::create_dir_all(out);
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(out.join("times.tsv")) {
                    let _ = writeln!(file, "{}\t{input:.2}\t{}\t{}\t{}", st.replace('\t', " "), get("frame.ms"), get("frame.quads"), get("frame.glyphs"));
                }
            }
        }
        // Release builds: each watched step's own time (press to settled) and its slowest frame, a line each in
        // `<out>/budget.tsv`; the round reports a kind of step over budget (100 ms, 8.3 ms) by the median of its
        // times (monkey.sh), so one slow moment of the machine isn't a finding.
        if !cfg!(debug_assertions) && st.starts_with("flicker:") && matches!(res, Ok(Ok(_))) {
            use std::io::Write;
            let _ = std::fs::create_dir_all(out);
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(out.join("budget.tsv")) {
                let _ = writeln!(file, "{}\t{:.2}\t{:.2}", st.trim_start_matches("flicker:").replace('\t', " "), s.step_ms, s.watch_max);
            }
        }
        match res {
            Ok(Ok(_)) => ran.push(st.clone()),
            // A flicker is a finding, not a name gone from the screen.
            Ok(Err(e)) if e.to_string().starts_with("flicker:") => { ran.push(st.clone()); failed = Some(e.to_string()); break; }
            // A name gone from the screen or a menu row not there: not a failure, the action is skipped.
            Ok(Err(_)) if !(st.starts_with("same:") || st.starts_with("expect:")) => break,
            Ok(Err(e)) => { ran.push(st.clone()); failed = Some(e.to_string()); break; }
            Err(p) => {
                ran.push(st.clone());
                let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                return Ok(Done { ran, failed: None, panic: Some(why) });
            }
        }
    }
    // An action whose last part was gone: its keeps go (nothing was undone).
    if failed.is_none() && undo && ran.len() < unit.len() && ran.len() >= k + 3 { ran.drain(k..k + 3); }
    // One action, or a few steps that end in one edit (a selection, its menu, a row): all of them ran, and the song
    // changed, then one Undo puts it back.
    if failed.is_none() && undo && ran.len() == unit.len() {
        if s.value("song_sig")? != s.kept_value("song_sig") {
            let (was, now) = (s.kept_value("undo_steps").parse::<usize>().unwrap_or(0), s.value("undo_steps")?.parse::<usize>().unwrap_or(0));
            // Only a field's typing may add a step; otherwise the action must be exactly one.
            let undos = if s.kept_value("naming") == "yes" && now == was + 2 { 2 } else { 1 };
            let mut steps = vec!["changed:song_sig"];
            steps.extend(std::iter::repeat_n("do:Undo", undos));
            steps.push("same:song_sig");
            steps.extend(std::iter::repeat_n("do:Redo", undos));
            for st in steps {
                ran.push(st.to_string());
                if let Err(e) = s.step(st, out) { failed = Some(e.to_string()); break; }
            }
        } else { ran.drain(k..k + 3); }
    }
    if failed.is_none() && !ran.is_empty() {
        // Sane, and no Undo step left open past the action (a held knob key that never came up).
        for st in ["expect:sane=yes", "expect:undo_held=no"].into_iter().chain(looks.then_some("nolooks:new")) {
            ran.push(st.into());
            if let Err(e) = s.step(st, out) { failed = Some(e.to_string()); break; }
        }
    }
    if failed.is_none() && let Some(ms) = frame_ms && !ran.is_empty() {
        s.step("frame", out)?;
        let st = format!("expect:frame.ms<{ms}");
        ran.push("frame".into());
        ran.push(st.clone());
        if let Err(e) = s.step(&st, out) { failed = Some(e.to_string()); }
    }
    Ok(Done { ran, failed, panic: None })
}

/// Whether actions are watched frame by frame for flicker (on unless MONKEY_FLICKER=0).
fn watching() -> bool { std::env::var("MONKEY_FLICKER").map_or(true, |v| v != "0") }

/// The sheet open, else the side panel a command opened (Quantize Audio, Normalize): what the sweep walks through.
fn held(s: &mut Shooter) -> anyhow::Result<String> {
    let sheet = s.value("sheet")?;
    Ok(if sheet.is_empty() { s.value("panel")? } else { sheet })
}

/// Steps that bring the window back after a sweep step: a name field, menu or sheet closed, playback stopped, the view
/// it started in, and the feature's own place.
fn tidy(s: &mut Shooter, view0: &str, focus: Option<&Focus>) -> anyhow::Result<Vec<String>> {
    let st = s.state_with(false)?;
    let get = |k: &str| st.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut v = vec![];
    if get("naming") == "yes" || get("menu") == "yes" || !get("sheet").is_empty() || get("audio_menu") == "yes" || get("midi_menu") == "yes"
        || get("plugin_picker") == "yes" || get("map_mode") == "yes" || !get("panel").is_empty() { v.push("key:escape".to_string()); }
    if get("playing") == "yes" { v.push("do:PlayStop".to_string()); }
    if get("view") != view0 { v.push("do:ToggleSessionView".to_string()); }
    if let Some(f) = focus && let Some((k, val)) = f.back && get(k) != val && get("view") == view0 { v.extend(f.setup.iter().map(|x| x.to_string())); }
    Ok(v)
}

/// The sweep before the random actions (Leo 2026-12-04, "cover everything"): every command once where it can run,
/// every kind of control pressed once, every right-click menu opened and each of its rows picked, each checked as an
/// action is (Undo brings a changed song back, sane, no Undo step left open). The actions it ran go into `done`.
#[allow(clippy::too_many_arguments, unused_assignments)]
fn sweep(s: &mut Shooter, focus: Option<&Focus>, cov: &mut Coverage, names: &[String], frame_ms: Option<f64>, out: &Path, done: &mut Vec<Vec<String>>) -> anyhow::Result<Option<String>> {
    let view0 = s.value("view")?;
    let fname = focus.map_or("any", |f| f.name);
    let mut last_sheet: String;
    // One action and its tidying, as `done` keeps them; a failure or panic ends the sweep.
    macro_rules! act { ($unit:expr, $undo:expr) => {{
        let d = perform(s, $unit, $undo, frame_ms, out)?;
        for st in &d.ran { cov.ran(st, names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
        if let Some(f) = d.failed { return Ok(Some(f)); }
        last_sheet = held(s)?;
        let t = tidy(s, &view0, focus)?;
        if !t.is_empty() {
            let d = perform(s, t, false, None, out)?;
            if !d.ran.is_empty() { done.push(d.ran); }
            if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
            if let Some(f) = d.failed { return Ok(Some(f)); }
        }
    }}; }
    // 0. Menus whose rows wake with what is picked: a lane's with a time range on it (Delete Time, Insert Silence,
    // Split), a clip's with that clip picked. Each menu opened inside its selection, its rows not yet picked picked.
    // First, while the song's start is in view with its clips (later steps scroll off to empty bars).
    let all = seen_targets(s, cov, names)?;
    let mut picked_menus: Vec<(Vec<String>, String)> = vec![];
    if let Some(l) = all.iter().find(|t| t.kind == "lane" && t.name != "lane:Main") {
        picked_menus.push((vec![format!("drag:@{}|2>@{}|4", l.name, l.name)], format!("right:@{}|3", l.name)));
    }
    for c in all.iter().filter(|t| t.kind == "clip" && !t.name.contains('|')).take(3) {
        let name = step_name(&all, c);
        picked_menus.push((vec![format!("click:{name}")], format!("right:{name}")));
    }
    for (pre, menu) in picked_menus {
        let d = perform(s, pre.iter().cloned().chain([menu.clone()]).collect(), false, None, out)?;
        for st in &d.ran { cov.ran(st, names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
        if s.value("menu")? != "yes" { act!(vec![], false); continue; }
        let rows: Vec<String> = s.value("menu_items")?.split(" | ").map(|r| r.to_string()).filter(|r| !r.is_empty()).collect();
        for r in &rows { cov.rows_seen.insert(pattern(r, names)); }
        act!(vec!["key:escape".to_string()], false);
        for r in rows {
            if r.ends_with(" (grey)") || excluded(&r).is_some() || cov.rows_picked.contains(&pattern(&r, names)) { continue; }
            let was = s.value("undo_steps")?;
            act!(pre.iter().cloned().chain([menu.clone(), format!("pick:{r}")]).collect(), true);
            // Taken back, so the next row finds the selection's clips as they were (Delete leaves Insert Silence none).
            if s.value("undo_steps")? != was { act!(vec!["do:Undo".to_string()], false); }
        }
    }
    // Each sheet command with the selection it ran on (Normalize needs a clip), so 1b can open it again.
    let mut sheets: Vec<(String, Vec<String>)> = Vec::new();
    // 1. Commands: each once, where it can run (a greyed one is noted with the feature it was greyed in).
    for (words, a) in all_commands() {
        if excluded(&words).is_some() || matches!(a.as_str(), "Undo" | "Redo") { continue; }
        // Greyed with nothing picked: try it on a clip, a time range, a track, then two clips.
        let mut ready = !s.greyed()?.contains(&words.as_str());
        let mut used = vec![];
        if !ready {
            for setup in setups(&s.targets()?) {
                act!(setup.clone(), false);
                if !s.greyed()?.contains(&words.as_str()) { ready = true; used = setup; break; }
            }
        }
        if !ready { cov.greyed.entry(words).or_insert_with(|| fname.to_string()); continue; }
        act!(vec![format!("do:{a}")], true);
        if !last_sheet.is_empty() { sheets.push((a.clone(), used)); }
    }
    // 1b. What a command's sheet holds (Export, Bounce, Save Version …): each kind of its controls pressed once.
    for (a, setup) in sheets {
        let mut tried = std::collections::BTreeSet::new();
        // The sheet's own controls: those drawn only while it is open.
        let behind: std::collections::HashSet<String> = s.targets()?.into_iter().map(|t| t.name).collect();
        // Left open between presses, so a choice that shows more (Stems shows which tracks) is followed.
        let mut opens = 0;
        let mut shown: std::collections::HashSet<String> = std::collections::HashSet::new();
        // Where the sheet is: round what it drew when it first opened (a press may open a panel beside it, the Chat).
        let mut rect: Option<(f32, f32, f32, f32)> = None;
        for _ in 0..150 {
            if held(s)?.is_empty() {
                if opens == 3 { break; }
                opens += 1;
                let d = perform(s, setup.iter().cloned().chain([format!("do:{a}")]).collect(), false, None, out)?;
                if !d.ran.is_empty() { done.push(d.ran); }
                if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
                if held(s)?.is_empty() { break; }
            }
            let all = seen_targets(s, cov, names)?;
            if rect.is_none() {
                let own: Vec<&crate::targets::Target> = all.iter().filter(|t| !behind.contains(&t.name)).collect();
                if own.is_empty() { break; }
                rect = Some(own.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |r, t| (r.0.min(t.x), r.1.min(t.y), r.2.max(t.x + t.w), r.3.max(t.y + t.h))));
            }
            let (x0, y0, x1, y1) = rect.unwrap();
            let inside = |t: &crate::targets::Target| { let (cx_, cy_) = (t.x + t.w / 2.0, t.y + t.h / 2.0); cx_ >= x0 && cx_ <= x1 && cy_ >= y0 && cy_ <= y1 };
            let fresh = |t: &&crate::targets::Target| { let p = pattern(&t.name, names); inside(t) && !behind.contains(&t.name) && !tried.contains(&p) && !cov.touched.contains(&p) && excluded(&t.name).is_none() };
            // What the last press showed first (Stems' track list before the Mix button next to it).
            // Else from the foot up: the mode buttons on top (Stems, Mix) last, so what one mode shows is pressed first.
            // The sheet's own verbs (Export 54 Files, Done, Cancel) close it: they go after every choice.
            let closes = |t: &crate::targets::Target| CLOSERS.iter().any(|w| t.name == *w || t.name.starts_with(&format!("{w} ")));
            let Some(t) = all.iter().filter(fresh).find(|t| !shown.contains(&t.name) && !closes(t))
                .or_else(|| all.iter().rev().filter(fresh).find(|t| !closes(t)))
                .or_else(|| all.iter().filter(fresh).find(|t| !shown.contains(&t.name)))
                .or_else(|| all.iter().rev().find(fresh)) else { break };
            tried.insert(pattern(&t.name, names));
            let name = step_name(&all, t);
            shown = all.iter().map(|t| t.name.clone()).collect();
            let side0 = (s.value("side")?, s.value("panel")?);
            let d = perform(s, vec![format!("click:{name}")], true, frame_ms, out)?;
            // What the press showed in the sheet (Stems' formats and files): the sheet grew. A press that opened a
            // panel beside it (the Chat) grows nothing.
            if !held(s)?.is_empty() && (s.value("side")?, s.value("panel")?) == side0 {
                for o in s.targets()?.iter().filter(|o| !behind.contains(&o.name) && !shown.contains(&o.name)) {
                    // A sheet grows down (or up), never sideways: what shows beside it is another panel.
                    if let Some(r) = rect.as_mut() && o.x + o.w / 2.0 >= r.0 && o.x + o.w / 2.0 <= r.2 { *r = (r.0, r.1.min(o.y), r.2, r.3.max(o.y + o.h)); }
                }
            }
            for st in &d.ran { cov.ran(st, names); }
            if !d.ran.is_empty() { done.push(d.ran); }
            if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
            if let Some(f) = d.failed { return Ok(Some(f)); }
            // A popup the press opened (a format list): each of its rows picked, the popup opened again for each.
            if s.value("menu")? == "yes" {
                let rows: Vec<String> = s.value("menu_items")?.split(" | ").filter(|r| !r.is_empty()).map(String::from).collect();
                for r in &rows { cov.rows_seen.insert(pattern(r, names)); }
                act!(vec!["key:escape".to_string()], false);
                for r in rows {
                    if r.ends_with(" (grey)") || excluded(&r).is_some() || cov.rows_picked.contains(&pattern(&r, names)) || held(s)?.is_empty() { continue; }
                    let now = seen_targets(s, cov, names)?;
                    // The popup's button may have taken the row's name: press what is at its place.
                    let Some(b) = now.iter().find(|o| (o.x - t.x).abs() < 1.0 && (o.y - t.y).abs() < 1.0) else { break };
                    let d = perform(s, vec![format!("click:{}", step_name(&now, b)), format!("pick:{r}")], true, frame_ms, out)?;
                    for st in &d.ran { cov.ran(st, names); }
                    if !d.ran.is_empty() { done.push(d.ran); }
                    if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
                    if let Some(f) = d.failed { return Ok(Some(f)); }
                    if s.value("menu")? == "yes" { act!(vec!["key:escape".to_string()], false); }
                }
            }
        }
        if !held(s)?.is_empty() { act!(vec!["key:escape".to_string()], false); }
    }
    // 2. Controls: each kind pressed once (the first drawn of each pattern).
    let mut tried = std::collections::BTreeSet::new();
    for _ in 0..600 {
        let all = seen_targets(s, cov, names)?;
        let Some(t) = all.iter().find(|t| { let p = pattern(&t.name, names); !tried.contains(&p) && !cov.touched.contains(&p) }) else { break };
        tried.insert(pattern(&t.name, names));
        // Words that explain what is under the pointer (the info bar's) are reached by pointing at them.
        let how = if t.kind == "words" { "move" } else { "click" };
        let name = step_name(&all, t);
        let d = perform(s, vec![format!("{how}:{name}")], true, frame_ms, out)?;
        for st in &d.ran { cov.ran(st, names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
        if let Some(f) = d.failed { return Ok(Some(f)); }
        // A button that opens a menu (the picture window's Window ▾, Snap, Launch): each of its rows picked, the
        // menu opened again for each.
        if how == "click" && s.value("menu")? == "yes" {
            let rows: Vec<String> = s.value("menu_items")?.split(" | ").filter(|r| !r.is_empty()).map(String::from).collect();
            for r in &rows { cov.rows_seen.insert(pattern(r, names)); }
            act!(vec!["key:escape".to_string()], false);
            for r in rows {
                if r.ends_with(" (grey)") || excluded(&r).is_some() || cov.rows_picked.contains(&pattern(&r, names)) { continue; }
                if crate::targets::find(&seen_targets(s, cov, names)?, &name, f32::MAX, f32::MAX).is_err() { break; }
                act!(vec![format!("click:{name}"), format!("pick:{r}")], true);
            }
        } else {
            last_sheet = held(s)?;
            let t = tidy(s, &view0, focus)?;
            if !t.is_empty() {
                let d = perform(s, t, false, None, out)?;
                if !d.ran.is_empty() { done.push(d.ran); }
                if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
                if let Some(f) = d.failed { return Ok(Some(f)); }
            }
        }
    }
    // 3. Right-click menus: each kind of part's menu opened once and each of its rows picked.
    // A track's or lane's menu differs with what it is (a group, takes, automation shown, MIDI): those open on
    // several of them, a row already picked skipped.
    let mut menus: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut opened = std::collections::HashSet::new();
    let mut picks = 0;
    for _ in 0..300 {
        let all = seen_targets(s, cov, names)?;
        let room = |t: &crate::targets::Target| menus.get(&pattern(&t.name, names)).copied().unwrap_or(0) < if matches!(t.kind, "track" | "lane") { 12 } else { 1 };
        let Some(t) = all.iter().find(|t| !opened.contains(&t.name) && room(t) && matches!(t.kind, "clip" | "track" | "lane" | "bar" | "ruler" | "slider" | "button" | "control" | "edge" | "fade")) else { break };
        *menus.entry(pattern(&t.name, names)).or_insert(0) += 1;
        opened.insert(t.name.clone());
        let name = step_name(&all, t);
        let d = perform(s, vec![format!("right:{name}")], false, None, out)?;
        for st in &d.ran { cov.ran(st, names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { return Ok(Some(format!("panic {p}"))); }
        if s.value("menu")? != "yes" { act!(vec![], false); continue; }
        let rows: Vec<String> = s.value("menu_items")?.split(" | ").map(|r| r.to_string()).filter(|r| !r.is_empty()).collect();
        for r in &rows { cov.rows_seen.insert(pattern(r, names)); }
        act!(vec!["key:escape".to_string()], false);
        for r in rows {
            if picks >= 400 { break; }
            if r.ends_with(" (grey)") || excluded(&r).is_some() || cov.rows_picked.contains(&pattern(&r, names)) { continue; }
            picks += 1;
            // A clip's menu on that clip alone, as a person right-clicks one (not the whole song picked by an earlier Select All).
            let pre = if t.kind == "clip" { vec![format!("click:{name}")] } else { vec![] };
            act!(pre.into_iter().chain([format!("right:{name}"), format!("pick:{r}")]).collect(), true);
        }
    }
    Ok(None)
}

/// Selections that make greyed commands runnable: a clip, a time range on a track with clips, a track, two clips (and
/// taller waves).
fn setups(all: &[crate::targets::Target]) -> Vec<Vec<String>> {
    let clips: Vec<&crate::targets::Target> = all.iter().filter(|t| t.kind == "clip" && !t.name.contains('|')).collect();
    let mut out = vec![];
    if let Some(c) = clips.first() { out.push(vec![format!("click:{}", step_name(all, c))]); }
    if let Some(l) = all.iter().find(|t| t.kind == "lane" && t.name != "lane:Main") {
        out.push(vec![format!("drag:@{}|2>@{}|4", l.name, l.name)]);
    }
    if let Some(t) = all.iter().find(|t| t.kind == "track") { out.push(vec![format!("click:{}", step_name(all, t))]); }
    if let [a, b, ..] = clips.as_slice() { out.push(vec![format!("click:{}", step_name(all, a)), format!("shift:{}", step_name(all, b))]); }
    // Not a selection: the waves made taller, so Reset Waveform Zoom has something to reset.
    out.push(vec!["do:WaveformZoomIn".to_string()]);
    out
}

/// What failed: the step and the check's words, without the values that change from run to run.
fn failure_key(msg: &str) -> String {
    let msg = msg.trim();
    let msg = match msg.strip_prefix("line ").and_then(|r| r.split_once(": ")) { Some((_, rest)) => rest, None => msg };
    if let Some(check) = msg.strip_prefix(super::CHECK_FAILED) {
        return check.split(" — ").next().unwrap_or(check).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
    }
    let m = msg.split(" was ").next().unwrap_or(msg);
    let m = m.split("failed:").next().unwrap_or(m);
    m.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()
}

/// Copies a project's folder (or a folder holding it) for one try, and gives the .togeda's path in the copy.
fn fresh_copy(project: &Path, into: &Path) -> anyhow::Result<PathBuf> {
    let (mut folder, mut file) = if project.is_dir() { (project.to_path_buf(), None) } else { (project.parent().unwrap_or(Path::new(".")).to_path_buf(), project.file_name().map(PathBuf::from)) };
    // An old alternative plays its Main's Audio Files: the Main's folder is copied, the alternative opened inside it
    // (which opens the Main, its alternatives made groups).
    if let (Some(alts), Some(f)) = (folder.parent().filter(|a| a.file_name().is_some_and(|n| n == "Alternatives")), file.clone())
        && let (Some(main), Some(alt)) = (alts.parent(), folder.file_name()) {
        file = Some(Path::new("Alternatives").join(alt).join(f));
        folder = main.to_path_buf();
    }
    let _ = std::fs::remove_dir_all(into);
    copy_dir(&folder, into)?;
    Ok(match file { Some(f) => into.join(f), None => into.to_path_buf() })
}

fn copy_dir(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let p = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &p)?; } else { std::fs::copy(e.path(), &p)?; }
    }
    Ok(())
}

/// The script for some actions, opening `open`.
fn script(open: &str, size: (f32, f32), units: &[Vec<String>]) -> String {
    let mut t = format!("open: {open}\nsize: {}x{}\n", size.0, size.1);
    for u in units { for st in u { t.push_str(st); t.push('\n'); } }
    t
}

/// Runs a script in its own process on a fresh copy; the failure's words, or None when it passed.
fn try_script(project: &Path, size: (f32, f32), units: &[Vec<String>], work: &Path) -> anyhow::Result<Option<String>> {
    let copy = fresh_copy(project, &work.join("project"))?;
    let home = work.join("home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home)?;
    let file = work.join("try.test");
    std::fs::write(&file, script(&copy.to_string_lossy(), size, units))?;
    let out = std::process::Command::new(std::env::current_exe()?).arg("--test").arg(&file).env("HOME", &home).output()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { return Ok(None); }
    // A panic ends the process: its message is the failure.
    let line = text.lines().find(|l| l.starts_with("FAIL ")).map(|l| l.splitn(3, ' ').nth(2).unwrap_or(l).trim().to_string())
        .or_else(|| text.lines().find(|l| l.contains("panicked")).map(|l| format!("panic {}", l.split("panicked").nth(1).unwrap_or(l).trim())))
        .unwrap_or_else(|| "no answer".into());
    Ok(Some(line))
}

/// Leaves out actions while the script still fails the same way (ddmin over whole actions, the last one kept).
fn shrink(project: &Path, size: (f32, f32), mut units: Vec<Vec<String>>, key: &str, work: &Path, budget: usize) -> anyhow::Result<Vec<Vec<String>>> {
    let mut tries = 0;
    let started = std::time::Instant::now();
    // Failures are mostly near where they show: first the shortest end of the run that still fails (1, 2, 4 … actions),
    // then actions left out of that.
    let mut k = 1;
    while k < units.len() {
        tries += 1;
        let tail = units[units.len() - k..].to_vec();
        if matches!(try_script(project, size, &tail, work)?, Some(f) if failure_key(&f) == key) { units = tail; break; }
        k *= 2;
    }
    eprintln!("shrink: {} actions at the end fail alone ({:.0} s)", units.len(), started.elapsed().as_secs_f64());
    let mut chunk = (units.len() / 2).max(1);
    while chunk >= 1 && tries < budget && started.elapsed().as_secs() < 600 {
        let mut i = 0;
        let mut cut_any = false;
        while i + 1 < units.len() && tries < budget && started.elapsed().as_secs() < 600 {
            let end = (i + chunk).min(units.len() - 1);
            let mut fewer = units[..i].to_vec();
            fewer.extend_from_slice(&units[end..]);
            tries += 1;
            match try_script(project, size, &fewer, work)? {
                Some(f) if failure_key(&f) == key => { units = fewer; cut_any = true; }
                _ => i = end,
            }
        }
        if !cut_any { if chunk == 1 { break; } chunk /= 2; } else { chunk = chunk.min((units.len() / 2).max(1)); }
    }
    eprintln!("shrunk to {} actions in {tries} tries", units.len());
    Ok(units)
}

/// One run: the sweep (`sweep`), then actions until a check fails (or `steps` are done). The failing actions, and the
/// failure. What it touched goes to `<work>/coverage.json`.
#[allow(clippy::too_many_arguments)]
fn run_once(project: &Path, size: (f32, f32), seed: u64, steps: usize, frame_ms: Option<f64>, focus: Option<&Focus>, do_sweep: bool, work: &Path) -> anyhow::Result<Option<(Vec<Vec<String>>, String)>> {
    let copy = fresh_copy(project, &work.join("project"))?;
    let mut s = Shooter::open(&copy.to_string_lossy(), size.0, size.1)?;
    s.quiet = true;
    let mut rng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
    let cmds = commands();
    let out = work.join("shots");
    let mut done: Vec<Vec<String>> = vec![];
    let mut cov = Coverage::default();
    let names = s.project_names()?;
    let keep_cov = |cov: &Coverage| std::fs::write(work.join("coverage.json"), cov.to_json());
    // The feature's way in comes first.
    let first: Vec<String> = focus.map(|f| f.setup.iter().map(|x| x.to_string()).collect()).unwrap_or_default();
    if !first.is_empty() {
        let d = perform(&mut s, first, false, frame_ms, &out)?;
        for st in &d.ran { cov.ran(st, &names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { keep_cov(&cov)?; return Ok(Some((done, format!("panic {p}")))); }
        if let Some(f) = d.failed { keep_cov(&cov)?; return Ok(Some((done, f))); }
    }
    if do_sweep && let Some(f) = sweep(&mut s, focus, &mut cov, &names, frame_ms, &out, &mut done)? { keep_cov(&cov)?; return Ok(Some((done, f))); }
    for _ in 0..steps {
        let unit = action(&mut s, &mut rng, &cmds, focus, &mut cov, &names)?;
        if unit.is_empty() { continue; }
        let is_drag = unit.len() == 1 && unit[0].starts_with("drag");
        let d = perform(&mut s, unit, is_drag, frame_ms, &out)?;
        for st in &d.ran { cov.ran(st, &names); }
        if !d.ran.is_empty() { done.push(d.ran); }
        if let Some(p) = d.panic { keep_cov(&cov)?; return Ok(Some((done, format!("panic {p}")))); }
        if let Some(f) = d.failed { keep_cov(&cov)?; return Ok(Some((done, f))); }
    }
    keep_cov(&cov)?;
    // What it did, to read (`<out>/work-<seed>/run.test`), a script that passes.
    std::fs::write(work.join("run.test"), script(&copy.to_string_lossy(), size, &done))?;
    Ok(None)
}

/// `shots --monkey-run <project> <seed> <steps> <WxH> <work> <frame-ms|->`: one run, its answer in `<work>/run.json`.
pub fn monkey_run(args: &[String]) -> anyhow::Result<()> {
    let [project, seed, steps, size, work, frame, focus, sweep] = args else { anyhow::bail!("--monkey-run takes 8 values") };
    let focus = if focus == "-" { None } else { Some(focus_named(focus)?) };
    let (w, h) = size.split_once('x').ok_or_else(|| anyhow::anyhow!("WxH"))?;
    let work = PathBuf::from(work);
    let found = run_once(Path::new(project), (w.parse()?, h.parse()?), seed.parse()?, steps.parse()?, frame.parse().ok(), focus, sweep == "sweep", &work)?;
    std::fs::write(work.join("run.json"), serde_json::to_string(&found)?)?;
    Ok(())
}

pub fn monkey(args: &[String]) -> anyhow::Result<()> {
    let (mut project, mut seed, mut runs, mut steps, mut size, mut out, mut frame_ms) = (None::<PathBuf>, 1u64, 1usize, 200usize, (1440.0f32, 900.0f32), PathBuf::from("monkey"), None::<f64>);
    let mut focus: Option<&'static Focus> = None;
    let mut no_sweep = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or_else(|| anyhow::anyhow!("{a} needs a value"));
        match a.as_str() {
            "--seed" => seed = val()?.parse()?,
            "--runs" => runs = val()?.parse()?,
            "--steps" => steps = val()?.parse()?,
            "--out" => out = PathBuf::from(val()?),
            "--frame-ms" => frame_ms = Some(val()?.parse()?),
            "--focus" => focus = Some(focus_named(&val()?)?),
            "--no-sweep" => no_sweep = true,
            "--size" => { let v = val()?; let (w, h) = v.split_once('x').ok_or_else(|| anyhow::anyhow!("--size WxH"))?; size = (w.parse()?, h.parse()?); }
            p => project = Some(PathBuf::from(p)),
        }
    }
    let project = project.ok_or_else(|| anyhow::anyhow!("shots --monkey <project> [--seed N] [--runs R] [--steps K] [--size WxH] [--out DIR] [--frame-ms MS] [--focus FEATURE]"))?;
    let project = std::fs::canonicalize(&project)?;
    std::fs::create_dir_all(&out)?;
    let out = std::fs::canonicalize(&out)?;
    let mut failed = 0;
    let mut cov = Coverage::default();
    for r in 0..runs as u64 {
        let seed = seed + r;
        let tag = focus.map_or(String::new(), |f| format!("{}-", f.name));
        let work = out.join(format!("work-{tag}{seed}"));
        let t = std::time::Instant::now();
        // The run in its own process with a fresh home, as each replay is (the kept view, settings and selection
        // would otherwise differ between the run and its replays).
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("home"))?;
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.arg("--monkey-run").arg(&project).arg(seed.to_string()).arg(steps.to_string()).arg(format!("{}x{}", size.0, size.1)).arg(&work)
            .arg(frame_ms.map_or("-".to_string(), |m| m.to_string())).arg(focus.map_or("-", |f| f.name))
            // The first run of a round sweeps (every command, control and menu row once) before its random actions.
            .arg(if r == 0 && !no_sweep { "sweep" } else { "-" }).env("HOME", work.join("home"));
        // A run that stops answering is a failure, not a stalled round: killed after MONKEY_RUN_LIMIT seconds (300).
        let limit = std::env::var("MONKEY_RUN_LIMIT").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(300.0);
        let err_file = work.join("stderr.txt");
        let mut child = cmd.stdout(std::process::Stdio::null()).stderr(std::fs::File::create(&err_file)?).spawn()?;
        let hung = loop {
            if child.try_wait()?.is_some() { break false; }
            if t.elapsed().as_secs_f64() > limit { let _ = child.kill(); let _ = child.wait(); break true; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let stderr = std::fs::read_to_string(&err_file).unwrap_or_default();
        if hung {
            failed += 1;
            let last = stderr.lines().rev().find(|l| l.starts_with("slow step") || l.starts_with("step ")).unwrap_or("rerun with MONKEY_TRACE=1 to see the step");
            println!("FAIL {tag}seed {seed}  the run stopped answering for {limit:.0} s ({last})\n     {}", work.display());
            continue;
        }
        if let Ok(j) = std::fs::read_to_string(work.join("coverage.json")) && let Ok(c) = Coverage::from_json(&j) { cov.merge(c); }
        let found: Option<(Vec<Vec<String>>, String)> = match std::fs::read_to_string(work.join("run.json")) {
            Ok(j) => serde_json::from_str(&j)?,
            Err(_) => Some((vec![], format!("the run ended without an answer: {}", stderr.lines().find(|l| l.contains("panicked")).unwrap_or("no message")))),
        };
        match found {
            None => println!("ok   {tag}seed {seed}  ({steps} actions, {:.1} s)", t.elapsed().as_secs_f64()),
            Some((units, why)) => {
                failed += 1;
                let key = failure_key(&why);
                // The whole run must fail the same way on its own before it is shrunk.
                let units = match try_script(&project, size, &units, &work)? {
                    Some(f) if failure_key(&f) == key => shrink(&project, size, units, &key, &work, 300)?,
                    other => { eprintln!("seed {seed}: the run fails as {other:?} when replayed, not as {key:?}; kept unshrunk"); units }
                };
                let file = out.join(format!("monkey-{tag}{seed}.test"));
                let open = project.to_string_lossy().to_string();
                let fl = focus.map_or(String::new(), |f| format!(" --focus {}", f.name));
                std::fs::write(&file, format!("# shots --monkey {}{fl} --seed {seed}: {why}\n{}", project.display(), script(&open, size, &units)))?;
                println!("FAIL {tag}seed {seed}  {why}\n     {} ({} actions)", file.display(), units.len());
            }
        }
    }
    std::fs::write(out.join("coverage.json"), cov.to_json())?;
    if failed > 0 { anyhow::bail!("{failed} of {runs} runs failed"); }
    Ok(())
}

/// `shots --monkey-coverage <dest dir> <coverage.json | dir> …`: what a round's runs touched against what exists, in
/// `<dest>/coverage.txt` (commands by menu words, controls and menu rows as patterns, each never-touched one listed,
/// EXCLUDED with its reasons), and one line `coverage: commands a/b, controls c/d, menu rows e/f`.
pub fn monkey_coverage(args: &[String]) -> anyhow::Result<()> {
    let (dest, inputs) = args.split_first().ok_or_else(|| anyhow::anyhow!("--monkey-coverage <dest> <coverage.json|dir>…"))?;
    let mut cov = Coverage::default();
    for i in inputs {
        let p = Path::new(i);
        let file = if p.is_dir() { p.join("coverage.json") } else { p.to_path_buf() };
        if let Ok(j) = std::fs::read_to_string(&file) { cov.merge(Coverage::from_json(&j)?); }
    }
    let (text, line) = coverage_text(&cov);
    std::fs::create_dir_all(dest)?;
    std::fs::write(Path::new(dest).join("coverage.txt"), text)?;
    println!("{line}");
    Ok(())
}

/// The report: three tables (commands, controls by kind, menu rows) with counts and what was never touched, then
/// EXCLUDED.
fn coverage_text(cov: &Coverage) -> (String, String) {
    use std::fmt::Write;
    let mut t = String::new();
    let cmds = all_commands();
    let can: Vec<&(String, String)> = cmds.iter().filter(|(w, _)| excluded(w).is_none()).collect();
    let ran = can.iter().filter(|(w, _)| cov.commands.contains(w)).count();
    let controls: Vec<(&String, &String)> = cov.seen.iter().filter(|(n, _)| excluded(n).is_none()).collect();
    let touched = controls.iter().filter(|(n, _)| cov.touched.contains(*n)).count();
    // A pop-up's options fold into the pop-up (`targets::one_control`): it counts once, with the controls, not as a row.
    let rows: Vec<&String> = cov.rows_seen.iter().filter(|r| !r.ends_with(" (grey)") && !r.starts_with("pop-up ") && excluded(r).is_none()).collect();
    let picked = rows.iter().filter(|r| cov.rows_picked.contains(**r)).count();
    let line = format!("coverage: commands {ran}/{}, controls {touched}/{}, menu rows {picked}/{}", can.len(), controls.len(), rows.len());
    let _ = writeln!(t, "{line}\n(excluded: {} commands, {} controls, {} menu rows; see EXCLUDED at the end)\n", cmds.len() - can.len(),
        cov.seen.len() - controls.len(), cov.rows_seen.iter().filter(|r| excluded(r).is_some()).count());
    let _ = writeln!(t, "## Commands never run ({})", can.len() - ran);
    for (w, _) in can.iter().filter(|(w, _)| !cov.commands.contains(w)) {
        match cov.greyed.get(w) { Some(f) => { let _ = writeln!(t, "  {w}  (not runnable here: greyed in focus {f})"); } None => { let _ = writeln!(t, "  {w}"); } }
    }
    let _ = writeln!(t, "\n## Controls by kind (touched/drawn)");
    let mut kinds: std::collections::BTreeMap<&str, (usize, usize, Vec<&str>)> = Default::default();
    for (n, k) in &controls {
        let e = kinds.entry(k.as_str()).or_default();
        e.1 += 1;
        if cov.touched.contains(*n) { e.0 += 1 } else { e.2.push(n.as_str()) }
    }
    for (k, (a, b, never)) in &kinds {
        let _ = writeln!(t, "  {k}: {a}/{b}");
        for n in never { let _ = writeln!(t, "    never: {n}"); }
    }
    let _ = writeln!(t, "\n## Menu rows never picked ({})", rows.len() - picked);
    for r in rows.iter().filter(|r| !cov.rows_picked.contains(**r)) { let _ = writeln!(t, "  {r}"); }
    let _ = writeln!(t, "\n## EXCLUDED (never touched on purpose)");
    for (w, why) in EXCLUDED { let _ = writeln!(t, "  {w}: {why}"); }
    (t, line)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_fold_as_whole_words_and_states_fold_into_one_control() {
        let names = vec!["Pre".to_string(), "Bass".to_string()];
        assert_eq!(super::pattern("Save Preset", &names), "Save Preset");
        assert_eq!(super::pattern("Mute Bass", &names), "Mute *");
        assert_eq!(super::pattern("Pre · Bar 3", &names), "* · Bar #");
        assert_eq!(super::pattern("Bass input: Microphone", &names), super::pattern("Bass input: None", &names));
        assert_eq!(super::pattern("Apply to 3 Notes", &names), super::pattern("Apply to All Notes", &names));
        assert_eq!(super::pattern("Export 1 File", &names), super::pattern("Export 54 Files", &names));
    }

    #[test]
    fn a_failure_is_the_same_whatever_its_values_and_line() {
        let a = super::failure_key("line 12: same:song_sig failed: song_sig was \"0c86\" and is \"d33c\"");
        let b = super::failure_key("line 40: same:song_sig failed: song_sig was \"aaaa\" and is \"bbbb\"");
        assert_eq!(a, b);
        let c = super::failure_key("line 3: check failed: expect:sane=yes — sane is \"clip X has no length\"");
        assert_eq!(c, super::failure_key("line 9: check failed: expect:sane=yes — sane is \"clip Y overlaps\""));
        assert_ne!(a, super::failure_key("line 3: check failed: expect:sane=yes — sane is \"clip X has no length\""));
    }

    #[test]
    fn the_monkey_never_presses_what_leaves_the_window() {
        let c = super::commands();
        assert!(!c.is_empty());
        assert!(c.iter().all(|n| !n.contains("Quit") && !n.contains("Open")), "{c:?}");
    }
}
