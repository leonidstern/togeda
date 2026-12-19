//! `bounce` and what builds on it (togeda.ts `bounce`, `prepRender`, `snapshot`): the project's ESN1 snapshot is
//! written from the full reader (the same values `Engine.fill` reads off the Model), handed to togeda-render with
//! its sources, and the rows it answers are named for the tracks. Plug-ins that play are printed by the plug-in
//! host (`printPlugins`, src/print.rs).
use crate::hits::{audio_paths, render_bin};
use crate::json::*;

use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use std::path::PathBuf;

/// `--dry` on a measuring command (analyze, masking, spectrum; print less P3): its bounces leave plug-ins out.
pub static DRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn dry() -> bool { DRY.load(std::sync::atomic::Ordering::Relaxed) }
use std::process::Command;

use togeda_project::types::{Song, Track};
use togeda_snapshot::input::*;

#[derive(Default, Clone)]
pub struct BounceOpts {
    pub out: Option<String>,
    pub tail: f64,
    pub tail_given: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub from_tick: Option<f64>,
    pub to_tick: Option<f64>,
    pub track: Option<String>,
    pub tracks: Option<Vec<String>>,
    pub print_only: Option<Vec<String>>,
    pub stems: bool,
    pub heard: bool,
    pub dry: bool,
}

/// What `Engine.fill` reads off the Model: the app's own builder (`togeda_snapshot::song::input`) at the project's rate,
/// so a bounce plays what the app plays.
pub fn snapshot_input(s: &Song) -> SnapshotInput {
    let frames: HashMap<String, f64> = s.files.iter().map(|f| (f.hash.clone(), f.frames)).collect();
    togeda_snapshot::song::input(s, &s.timeline(), s.rate as u32, &frames, |_| {})
}

/// togeda-render, as `renderBin` finds it.
pub fn render_tool() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("TOGEDA_RENDER") {
        let p = PathBuf::from(p);
        if !p.exists() { bail!("no togeda-render at {}: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)", p.display()); }
        return Ok(p);
    }
    render_bin().map_err(|_| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        anyhow!("no togeda-render at {}: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)", root.join("build-bridge").join("togeda-render").display())
    })
}

fn js_int(x: f64) -> String { num(js_round(x)) }

/// `prepRender`: run-XXXX in the project's cache folder (`cache::project`, never the project folder) with the snapshot and its sources.
pub fn prep_render(o: &Open, s: &Song) -> Result<PathBuf> {
    let built = togeda_snapshot::build(&snapshot_input(s));
    let files = audio_paths(o);
    let recipe: HashMap<&str, &togeda_snapshot::warp::RenderSpec> = built.renders.iter().map(|r| (r.key.as_str(), r)).collect();
    let base = togeda_project::cache::project(&o.dir);
    std::fs::create_dir_all(&base)?;
    let tmp = loop {
        let d = base.join(format!("run-{}", &uuid().replace('-', "")[..6]));
        match std::fs::create_dir(&d) { Ok(()) => break d, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {} Err(e) => return Err(e.into()) }
    };
    std::fs::write(tmp.join("song.esn1"), &built.bytes)?;
    let lines: Vec<String> = built.sources.iter().map(|(i, h)| match recipe.get(h.as_str()) {
        Some(r) => format!("{i}\t{h}\t{}\trender\t{}\t{}\t{}\t{}", files.get(&r.blob).map_or(String::new(), |p| p.to_string_lossy().into()), r.mode, num(r.transpose), if r.formants { 1 } else { 0 },
            r.map.iter().map(|x| num(*x)).collect::<Vec<_>>().join(",")),
        None => format!("{i}\t{h}\t{}", files.get(h).map_or(String::new(), |p| p.to_string_lossy().into())),
    }).collect();
    std::fs::write(tmp.join("sources.tsv"), lines.join("\n") + "\n")?;
    Ok(tmp)
}

pub fn song_end(s: &Song) -> f64 {
    let map = s.tempo.as_ref().expect("tempo map");
    s.clips.iter().filter(|c| !c.mute && c.lane.is_none()).fold(0.0f64, |a, c| a.max(js_round(map.frame_at(c.end_tick))))
}

/// Plug-ins that play (not bypassed) on a track, a return or Main.
pub fn playing_plugins(s: &Song, only: Option<&[String]>) -> Vec<String> {
    s.tracks.iter().chain(s.returns.iter()).chain(s.main.iter())
        .filter(|t| only.is_none_or(|ids| ids.contains(&t.id)))
        .flat_map(|t| t.fx.iter().filter(|f| !f.bypass && !t.off).map(|f| format!("{} on {}", f.name, t.name)).collect::<Vec<_>>())
        .collect()
}

fn safe_name(n: &str) -> String {
    let t: String = n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let t = t.trim();
    if t.is_empty() { "Track".into() } else { t.into() }
}

/// togeda.ts `bounce`: the mix (or a track's stem, or every track's) as WAVs through togeda-render; the answer as the
/// Node CLI gives it.
pub fn bounce(o: &Open, b: &BounceOpts) -> Result<J> { bounce_song(o, &o.ed.song(), b) }
/// Where a bounce or export the person named goes (#950): a bare name ("Final Mix") lands in the project's Bounced Files,
/// a path (a folder in it) where it says; `ext` (".wav", ".m4a", ".dawproject"; "" for a stems folder) is added when
/// missing. A name already taken is refused unless `replace`, naming it as the project sees it.
pub fn named_out(o: &Open, name: &str, ext: &str, replace: bool) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." { return Err(usage(format!("\"{name}\" isn't a file name: give one, like \"Final Mix\""))); }
    let bare = !name.contains('/') && !name.contains('\\');
    let mut p = if bare { o.dir.join("Bounced Files").join(name) } else { resolve(name) };
    if !ext.is_empty() && !name.to_lowercase().ends_with(ext) { p = PathBuf::from(format!("{}{ext}", p.display())); }
    if p.exists() && !replace {
        let shown = p.strip_prefix(&o.dir).map_or(p.display().to_string(), |r| r.display().to_string());
        return Err(usage(format!("{shown} is taken: give another name, or add --replace to write over it")));
    }
    Ok(p)
}
/// Flags of bounce and export that take no value: a word after one is the name (`--replace "Final Mix"`).
pub const NAME_AFTER: [&str; 7] = ["out", "replace", "stems", "heard", "dry", "m4a", "dawproject"];
/// The name a bounce or export was given: its first word, or `--out <name>` (the same), or the word after one of
/// its flags that take none (`--m4a "Final Mix"`, `--replace "Final Mix"`).
pub fn out_name(a: &crate::args::Args) -> Result<Option<String>> {
    let given: Vec<String> = a.pos.first().cloned().into_iter().chain(NAME_AFTER.iter().filter_map(|f| a.flags.get(*f).cloned().flatten())).collect();
    if a.flags.get("out").is_some_and(Option::is_none) { return Err(usage("--out needs a name: --out \"Final Mix\"")); }
    if given.len() > 1 { return Err(usage(format!("one name for the file, not {}", given.iter().map(|g| format!("\"{g}\"")).collect::<Vec<_>>().join(" and ")))); }
    Ok(given.into_iter().next())
}
/// `bounce` of a project's song as given (Consolidate bounces a copy with the track at unity).
pub fn bounce_song(o: &Open, s: &Song, b: &BounceOpts) -> Result<J> {
    // Plug-ins that play are printed by the headless plug-in host (rec 7, fast). --dry leaves them out.
    let use_prints = !b.dry && !dry() && !playing_plugins(s, b.print_only.as_deref()).is_empty();
    if use_prints && crate::host::host_bin().is_none() { bail!("this bounce prints plug-ins, which needs the headless plug-in host (daw-bridge-headless): build it, or bounce with --dry"); }
    let bin = render_tool()?;
    let tmp = prep_render(o, s)?;
    let mut pr: Option<crate::print::Printed> = None;
    let r = (|| -> Result<J> {
        let map = s.tempo.as_ref().expect("tempo map");
        let t2f = |t: f64| js_round(map.frame_at(t));
        let end = song_end(s);
        let from = match (b.from_tick, &b.from) { (Some(t), _) => t2f(t), (None, Some(x)) => t2f(tick(s, x)?), _ => 0.0 };
        let to = match (b.to_tick, &b.to) { (Some(t), _) => t2f(t), (None, Some(x)) => t2f(tick(s, x)?), _ => end + b.tail * RATE };
        if to <= from { bail!("nothing to bounce: {} isn't after {}", b.to.as_deref().unwrap_or("the end"), b.from.as_deref().unwrap_or("bar 1")); }
        let range = if b.from.as_deref().is_some_and(|x| !x.is_empty()) || b.to.as_deref().is_some_and(|x| !x.is_empty()) { format!(" {}-{}", bar(s, map.tick_at(from)), bar(s, map.tick_at(to))) } else { String::new() };
        let all: Vec<&Track> = s.tracks.iter().chain(s.returns.iter()).collect();
        let picked: Vec<&Track> = if b.stems { all.iter().copied().filter(|t| !togeda_project::silence::no_stem(s, t)).collect() } else if let Some(ts) = &b.tracks { ts.iter().map(|x| find_track(s, x)).collect::<Result<_>>()? } else if let Some(t) = &b.track { vec![find_track(s, t)?] } else { vec![] };
        let stem_dir = match &b.out { Some(out) if picked.len() > 1 || b.stems => resolve(out), _ => o.dir.join("Bounced Files").join(format!("{}{range} stems", o.out_name())) };
        let mut stem_args: Vec<String> = vec![];
        for t in &picked {
            let file = match &b.out { Some(out) if picked.len() == 1 && !b.stems => resolve(out), _ => stem_dir.join(format!("{} - {}.wav", o.out_name(), safe_name(&t.name))) };
            if let Some(d) = file.parent() { std::fs::create_dir_all(d)?; }
            stem_args.push("--stem".into());
            stem_args.push(format!("{}={}", all.iter().position(|x| x.id == t.id).unwrap(), file.display()));
        }
        let mix = if !picked.is_empty() { "-".to_string() } else {
            resolve(&b.out.clone().unwrap_or_else(|| o.dir.join("Bounced Files").join(format!("{}{range} - mix.wav", o.out_name())).to_string_lossy().into())).to_string_lossy().into()
        };
        if mix != "-" { if let Some(d) = std::path::Path::new(&mix).parent() { std::fs::create_dir_all(d)?; } }
        // Plug-ins printed, with Export's default Tail, Until Silent (ringOut, up to 10 s), unless --tail says.
        let mut to = to;
        pr = if use_prints { Some(crate::print::print_plugins(o, s, from, to + if b.tail_given { 0.0 } else { 10.0 * RATE }, picked.is_empty(), b.print_only.as_deref(), false)?) } else { None };
        if let Some(p) = pr.as_ref().filter(|_| !b.tail_given) {
            let prints = crate::print::read_prints(&p.dir);
            let frames = prints.values().next().map_or(0, |v| v.len() / 2);
            to += crate::print::ring_out(p.at, frames, &prints, to);
        }
        let mut args: Vec<String> = vec![tmp.join("song.esn1").to_string_lossy().into(), tmp.join("sources.tsv").to_string_lossy().into(), js_int(to - from), mix, "--from".into(), js_int(from)];
        if let Some(p) = &pr { args.extend(["--prints".into(), p.dir.to_string_lossy().into(), "--prints-at".into(), num(p.at)]); }
        args.extend(stem_args);
        if b.heard { args.push("--heard".into()); }
        let out = Command::new(&bin).args(&args).output().map_err(|e| anyhow!("{}: {e}", bin.display()))?;
        let raw = String::from_utf8_lossy(&out.stdout).to_string();
        if !out.status.success() && raw.trim().is_empty() { bail!("Command failed: {} {}\n{}", bin.display(), args.join(" "), String::from_utf8_lossy(&out.stderr)); }
        let mut named: Vec<J> = vec![];
        for line in raw.trim().split('\n') {
            let v: serde_json::Value = serde_json::from_str(line).map_err(|e| anyhow!("{e}"))?;
            let keys = crate::json::JsKeys::parse(line).keys_at(&[]);
            let m = v.as_object().ok_or_else(|| anyhow!("not an object"))?;
            let mut row: Vec<(String, J)> = vec![];
            let ti = m.get("track").and_then(|x| x.as_f64()).unwrap_or(-1.0);
            if ti >= 0.0 { row.push(("track".into(), all.get(ti as usize).map_or(J::Null, |t| J::Str(t.name.clone())))); }
            let mut missing: Vec<J> = vec![];
            for (k, x) in in_order(m, &keys) {
                if k == "track" { continue; }
                if k == "missing" {
                    if let Some(a) = x.as_array() { missing = a.iter().map(|h| { let h = h.as_str().unwrap_or(""); J::Str(s.files.iter().find(|f| f.hash == h).map_or(h.to_string(), |f| f.name.clone())) }).collect(); }
                    continue;
                }
                row.push((k.clone(), J::from_value(x)));
            }
            if !missing.is_empty() { row.push(("missing".into(), J::Arr(missing))); }
            named.push(J::Obj(row));
        }
        let mut notes: Vec<J> = vec![];
        if (b.dry || dry()) && !playing_plugins(s, None).is_empty() { notes.push(s_("plug-ins left out (--dry)")); }
        if !picked.is_empty() && !b.heard { notes.push(s_(STEMS_FOR_MIXING)); }
        let how: Vec<(String, J)> = if pr.is_some() { vec![("plugins".into(), s_("printed (plug-in host)")), ("printed".into(), J::Arr(playing_plugins(s, None).iter().map(|x| s_(x)).collect()))] } else { vec![] };
        let tail = |mut v: Vec<(String, J)>| { v.extend(how.clone()); if !notes.is_empty() { v.push(("notes".into(), J::Arr(notes.clone()))); } J::Obj(v) };
        if named.len() == 1 {
            let J::Obj(row) = named.remove(0) else { unreachable!() };
            Ok(tail(row))
        } else {
            Ok(tail(vec![("files".into(), J::Arr(named))]))
        }
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if let Some(p) = &pr { let _ = std::fs::remove_dir_all(&p.scratch); }
    r
}
/// Stems are Export's For Mixing unless --heard: the note every such bounce carries, so nobody takes them for the mix's faders.
pub const STEMS_FOR_MIXING: &str = "stems For Mixing: pre-fader and centered, as Export's default; --heard gives them with their faders, pan and Main's fader";
fn s_(t: &str) -> J { J::Str(t.into()) }
