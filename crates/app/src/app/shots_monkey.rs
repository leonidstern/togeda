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

/// Commands that leave the window, the computer or the network, or quit: never pressed by the monkey.
const NEVER: &[&str] = &["Quit", "Close", "Open", "Minimize", "Hide", "Finder", "Restart", "Feedback", "Help", "Website", "Share",
    "Online", "Upload", "Download", "Sign", "Import", "Link", "Template", "Reopen", "NewProject", "NewWindow", "Tab", "Update",
    "Guide", "Licenses", "About", "Settings", "Alternative", "Stop Sharing", "StopSharing", "Fold", "Trash", "Video", "Picture", "Agent"];

/// Menu rows the monkey doesn't pick (the same reasons).
const NEVER_ROWS: &[&str] = &["Ask Agent", "Show in Finder", "Save as New Project", "Import", "Share", "Send for Review", "Delete Immediately", "Empty Trash", "Video", "Picture", "Open"];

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
    Focus { name: "tempo", setup: &["do:ShowTempoTrack"], back: Some(("view", "arrangement")), words: &["Tempo", "tempo", "BPM", "Signature", "Ramp", "Time", "Bars"] },
    Focus { name: "detail", setup: &["show:clip:Lead Vox 1", "click:@clip:Lead Vox 1", "do:ShowDetailView"], back: None, words: &["Detail View edge", "Clip View", "Track View", "Gain", "Warp", "Loop", "Start", "End", "Transpose", "Plug-in", "card"] },
    Focus { name: "plugins", setup: &["click:@track:Bass", "do:ClipOrTrackView"], back: None, words: &["Plug-in", "plug-in", "Bypass", "Rack", "rack", "Macro", "knob", "Preset", "Look", "card"] },
    Focus { name: "chat", setup: &["do:ShowComments"], back: Some(("side", "chat")), words: &["Comment", "comment", "Chat", "chat", "Pin", "pin", "Reply", "Resolve", "Notes"] },
    Focus { name: "browser", setup: &[], back: None, words: &["Projects", "Sections", "My Library", "Plug-ins", "Collection", "browser", "Kind", "Category", "Format", "Maker", "Search"] },
    Focus { name: "keys", setup: &[], back: None, words: &[] },
];

fn focus_named(name: &str) -> anyhow::Result<&'static Focus> {
    FOCUSES.iter().find(|f| f.name == name).ok_or_else(|| anyhow::anyhow!("--focus: {name} isn't one of {}", FOCUSES.iter().map(|f| f.name).collect::<Vec<_>>().join(", ")))
}

fn commands() -> Vec<String> {
    crate::commands::COMMANDS.iter()
        .map(|c| (c.action)().name().trim_start_matches("togeda::").to_string())
        .filter(|n| !NEVER.iter().any(|w| n.contains(w)))
        .collect()
}

/// The name a step uses for a target: `@name`, or `@name#k` when several share it.
fn step_name(all: &[crate::targets::Target], t: &crate::targets::Target) -> String {
    let same: Vec<&crate::targets::Target> = all.iter().filter(|o| o.name == t.name).collect();
    if same.len() > 1 { format!("@{}#{}", t.name, same.iter().position(|o| *o == t).map_or(1, |i| i + 1)) } else { format!("@{}", t.name) }
}

/// One action as steps, made from what the window shows now.
fn action(s: &mut Shooter, rng: &mut Rng, cmds: &[String], focus: Option<&Focus>) -> anyhow::Result<Vec<String>> {
    let st = s.state_with(false)?;
    let get = |k: &str| st.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    // Wandered off the feature: back to it (its steps are an action like any other, so a failure's script has them).
    if let Some(f) = focus && let Some((k, v)) = f.back && get(k) != v && get("menu") != "yes" && get("sheet").is_empty() && rng.chance(70) {
        return Ok(f.setup.iter().map(|x| x.to_string()).collect());
    }
    // An open menu: mostly pick a row; a sheet: mostly leave it.
    if get("menu") == "yes" && rng.chance(60) {
        let rows: Vec<String> = get("menu_items").split(", ").map(|r| r.trim_end_matches(" (grey)").to_string())
            .filter(|r| !r.is_empty() && !NEVER_ROWS.iter().any(|w| r.contains(w))).collect();
        if let Some(r) = rng.pick(&rows) { return Ok(vec![format!("pick:{r}")]); }
    }
    if !get("sheet").is_empty() && rng.chance(50) { return Ok(vec!["key:escape".into()]); }
    let mut all = s.targets()?;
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
            vec!["keep:song_sig".into(), format!("hold{}:{from}>{end}", mods(rng)), "key:escape".into(), format!("up:{}", if end.starts_with('+') { from.clone() } else { end }), "same:song_sig".into()]
        }
        65..=79 => vec![format!("key:{}", rng.pick(KEYS).unwrap())],
        80..=92 => match rng.pick(cmds) { Some(c) => vec![format!("do:{c}")], None => vec![] },
        93..=95 => vec![format!("resize:{}x{}", 960 + rng.below(1600), 600 + rng.below(840))],
        _ => vec![format!("scroll:{},{},{},{}", 560 + rng.below(800), 140 + rng.below(400), rng.below(200) as i64 - 100, rng.below(200) as i64 - 100)],
    })
}

/// What failed: the step and the check's words, without the values that change from run to run.
fn failure_key(msg: &str) -> String {
    let msg = msg.trim();
    let msg = match msg.strip_prefix("line ").and_then(|r| r.split_once(": ")) { Some((_, rest)) => rest, None => msg };
    let m = msg.split(" was ").next().unwrap_or(msg);
    let m = m.split("failed:").next().unwrap_or(m);
    m.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()
}

/// Copies a project's folder (or a folder holding it) for one try, and gives the .togeda's path in the copy.
fn fresh_copy(project: &Path, into: &Path) -> anyhow::Result<PathBuf> {
    let (folder, file) = if project.is_dir() { (project.to_path_buf(), None) } else { (project.parent().unwrap_or(Path::new(".")).to_path_buf(), project.file_name().map(PathBuf::from)) };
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

/// One run: actions until a check fails (or `steps` are done). The failing actions, and the failure.
fn run_once(project: &Path, size: (f32, f32), seed: u64, steps: usize, frame_ms: Option<f64>, focus: Option<&Focus>, work: &Path) -> anyhow::Result<Option<(Vec<Vec<String>>, String)>> {
    let copy = fresh_copy(project, &work.join("project"))?;
    let mut s = Shooter::open(&copy.to_string_lossy(), size.0, size.1)?;
    s.quiet = true;
    let mut rng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
    let cmds = commands();
    let out = work.join("shots");
    let mut done: Vec<Vec<String>> = vec![];
    // The feature's way in comes first.
    let mut first: Option<Vec<String>> = focus.map(|f| f.setup.iter().map(|x| x.to_string()).collect()).filter(|v: &Vec<String>| !v.is_empty());
    for _ in 0..steps {
        let mut unit = match first.take() { Some(u) => u, None => action(&mut s, &mut rng, &cmds, focus)? };
        if unit.is_empty() { continue; }
        // A press held and let go after Esc must leave the song as it was, unless the press first closed a name field
        // with typing in it (that keeps the typing, as it should): then only the rest is checked.
        if unit.first().is_some_and(|u| u == "keep:song_sig") && s.value("naming")? == "yes" {
            unit.retain(|u| u != "keep:song_sig" && u != "same:song_sig");
        }
        let is_drag = unit.len() == 1 && unit[0].starts_with("drag");
        if is_drag { unit.insert(0, "keep:song_sig".into()); unit.insert(1, "keep:undo_steps".into()); unit.insert(2, "keep:naming".into()); }
        let mut ran = vec![];
        let mut failed = None;
        for st in &unit {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.step(st, &out)));
            match res {
                Ok(Ok(_)) => ran.push(st.clone()),
                // A name gone from the screen or a menu row not there: not a failure, the action is skipped.
                Ok(Err(e)) if !(st.starts_with("same:") || st.starts_with("expect:")) => { let _ = e; break; }
                Ok(Err(e)) => { ran.push(st.clone()); failed = Some(e.to_string()); break; }
                Err(p) => {
                    ran.push(st.clone());
                    let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                    done.push(ran);
                    return Ok(Some((done, format!("panic {why}"))));
                }
            }
        }
        // A drag whose part was gone: nothing ran but its keeps.
        if failed.is_none() && is_drag && ran.len() == 3 { ran.clear(); }
        if failed.is_none() && is_drag && ran.len() == 4 {
            // The drag changed the song: Undo must bring it back exactly, one step for the drag (and one more when its
            // press first closed a field with typing in it, which keeps the typing as its own step).
            if s.value("song_sig")? != s.kept_value("song_sig") {
                let (was, now) = (s.kept_value("undo_steps").parse::<usize>().unwrap_or(0), s.value("undo_steps")?.parse::<usize>().unwrap_or(0));
                // Only a field's typing may add a step; otherwise the drag must be exactly one.
                let undos = if s.kept_value("naming") == "yes" && now == was + 2 { 2 } else { 1 };
                let mut steps = vec!["changed:song_sig"];
                steps.extend(std::iter::repeat_n("do:Undo", undos));
                steps.push("same:song_sig");
                steps.extend(std::iter::repeat_n("do:Redo", undos));
                for st in steps {
                    ran.push(st.to_string());
                    if let Err(e) = s.step(st, &out) { failed = Some(e.to_string()); break; }
                }
            } else { ran.drain(..3); }
        }
        if failed.is_none() && !ran.is_empty() {
            // Sane, and no Undo step left open past the action (a held knob key that never came up).
            for st in ["expect:sane=yes", "expect:undo_held=no"] {
                ran.push(st.into());
                if let Err(e) = s.step(st, &out) { failed = Some(e.to_string()); break; }
            }
        }
        if failed.is_none() && let Some(ms) = frame_ms && !ran.is_empty() {
            s.step("frame", &out)?;
            let st = format!("expect:frame.ms<{ms}");
            ran.push("frame".into());
            ran.push(st.clone());
            if let Err(e) = s.step(&st, &out) { failed = Some(e.to_string()); }
        }
        if ran.is_empty() { continue; }
        done.push(ran);
        if let Some(f) = failed { return Ok(Some((done, f))); }
    }
    // What it did, to read (`<out>/work-<seed>/run.test`), a script that passes.
    std::fs::write(work.join("run.test"), script(&copy.to_string_lossy(), size, &done))?;
    Ok(None)
}

/// `shots --monkey-run <project> <seed> <steps> <WxH> <work> <frame-ms|->`: one run, its answer in `<work>/run.json`.
pub fn monkey_run(args: &[String]) -> anyhow::Result<()> {
    let [project, seed, steps, size, work, frame, focus] = args else { anyhow::bail!("--monkey-run takes 7 values") };
    let focus = if focus == "-" { None } else { Some(focus_named(focus)?) };
    let (w, h) = size.split_once('x').ok_or_else(|| anyhow::anyhow!("WxH"))?;
    let work = PathBuf::from(work);
    let found = run_once(Path::new(project), (w.parse()?, h.parse()?), seed.parse()?, steps.parse()?, frame.parse().ok(), focus, &work)?;
    std::fs::write(work.join("run.json"), serde_json::to_string(&found)?)?;
    Ok(())
}

pub fn monkey(args: &[String]) -> anyhow::Result<()> {
    let (mut project, mut seed, mut runs, mut steps, mut size, mut out, mut frame_ms) = (None::<PathBuf>, 1u64, 1usize, 200usize, (1440.0f32, 900.0f32), PathBuf::from("monkey"), None::<f64>);
    let mut focus: Option<&'static Focus> = None;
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
            "--size" => { let v = val()?; let (w, h) = v.split_once('x').ok_or_else(|| anyhow::anyhow!("--size WxH"))?; size = (w.parse()?, h.parse()?); }
            p => project = Some(PathBuf::from(p)),
        }
    }
    let project = project.ok_or_else(|| anyhow::anyhow!("shots --monkey <project> [--seed N] [--runs R] [--steps K] [--size WxH] [--out DIR] [--frame-ms MS] [--focus FEATURE]"))?;
    let project = std::fs::canonicalize(&project)?;
    std::fs::create_dir_all(&out)?;
    let out = std::fs::canonicalize(&out)?;
    let mut failed = 0;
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
            .arg(frame_ms.map_or("-".to_string(), |m| m.to_string())).arg(focus.map_or("-", |f| f.name)).env("HOME", work.join("home"));
        let ran = cmd.output()?;
        let found: Option<(Vec<Vec<String>>, String)> = match std::fs::read_to_string(work.join("run.json")) {
            Ok(j) => serde_json::from_str(&j)?,
            Err(_) => Some((vec![], format!("the run ended without an answer: {}", String::from_utf8_lossy(&ran.stderr).lines().find(|l| l.contains("panicked")).unwrap_or("no message")))),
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
    if failed > 0 { anyhow::bail!("{failed} of {runs} runs failed"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failure_is_the_same_whatever_its_values_and_line() {
        let a = super::failure_key("line 12: same:song_sig failed: song_sig was \"0c86\" and is \"d33c\"");
        let b = super::failure_key("line 40: same:song_sig failed: song_sig was \"aaaa\" and is \"bbbb\"");
        assert_eq!(a, b);
        assert_ne!(a, super::failure_key("line 3: expect:sane=yes failed: sane is \"clip X has no length\""));
    }

    #[test]
    fn the_monkey_never_presses_what_leaves_the_window() {
        let c = super::commands();
        assert!(!c.is_empty());
        assert!(c.iter().all(|n| !n.contains("Quit") && !n.contains("Open")), "{c:?}");
    }
}
