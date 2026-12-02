//! `bounce` and what builds on it (togeda.ts `bounce`, `prepRender`, `snapshot`): the project's ESN1 snapshot is
//! written from the full reader (the same values `Engine.fill` reads off the Model), handed to togeda-render with
//! its sources, and the rows it answers are named for the tracks. Plug-ins that play are printed by the plug-in
//! host (`printPlugins`, src/print.rs); or with `--app` by the Togeda app with no window (togeda-agent).
use crate::hits::{audio_paths, render_bin};
use crate::json::*;
use crate::kit_tracks::{instrument_of, played_in};
use crate::midi::fpt;
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use togeda_project::edit::{length_ticks, map_hash, Editor};
use togeda_project::types::{Clip, Song, Track};
use togeda_snapshot::input::*;

#[derive(Default, Clone)]
#[allow(dead_code)]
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
    pub app: bool,
}

/// What `Engine.fill` reads off the Model, from the full reader (crates/snapshot/parity/gen.ts `extract`).
pub fn snapshot_input(s: &Song) -> SnapshotInput {
    let rate = s.rate;
    let map = s.tempo.as_ref().expect("tempo map");
    let fpt = fpt(s);
    let track_in = |t: &Track, ret: bool| TrackIn {
        id: t.id.clone(), ret, vca: t.vca, off: t.off, mute: t.mute, safe: t.safe, vca_of: t.vca_of.clone(), pan: t.pan, volume_db: t.volume_db,
        sends: t.sends.iter().map(|(r, (db, pre))| (r.clone(), *db, *pre)).collect(),
        instrument: instrument_of(t),
        quiet_pitches: {
            let slot = t.fx.iter().find(|f| f.kit && !f.bypass);
            match slot.and_then(|f| f.pads.as_ref()).filter(|p| !p.mute.is_empty() || !p.solo.is_empty()) {
                Some(p) => (0..128u8).filter(|k| p.mute.contains(&(*k as i64)) || (!p.solo.is_empty() && !p.solo.contains(&(*k as i64)))).collect(),
                None => vec![],
            }
        },
    };
    let hash = map_hash(map);
    let clips = s.clips.iter().map(|c| {
        let c: &Clip = c;
        let midi = c.notes.is_some();
        let fades = c.fades.as_ref().and_then(|v| v.as_array()).filter(|a| a.len() == 4).and_then(|a| {
            Some((a[0].as_f64()?, a[1].as_f64()?, serde_json::from_value(a[2].clone()).ok()?, serde_json::from_value(a[3].clone()).ok()?))
        });
        let mut o = ClipIn {
            id: c.id.clone(), span: Span { t: c.span.t.clone(), s: c.span.s, o: c.span.o, n: c.span.n }, lane: c.lane.clone(), mute: c.mute, midi,
            warp: c.warp.as_ref().map(|w| togeda_snapshot::warp::WarpIn { on: w.on, mode: w.mode.clone(), transpose: w.transpose, formants: w.formants }),
            wb: c.wb, wm: c.wm.iter().map(|w| (w.f, w.b)).collect(),
            frame: c.tf.as_ref().filter(|a| a.0 == c.span.s && a.2 == hash).map(|a| a.1),
            blob: c.blob.clone(), ch: c.ch.map(|x| x as i32), gain_db: c.gain_db, fades, ct: c.ct, gp: c.gp.clone(), xf: c.xf,
            xs: c.xs.as_ref().and_then(|x| serde_json::from_value(serde_json::Value::String(x.clone())).ok().or_else(|| x.parse::<f64>().ok().map(Shape::Bend))),
            length_ticks: None, notes: vec![], cc: vec![],
        };
        if midi {
            let (oo, len) = (c.span.o / fpt, length_ticks(s, c));
            let (a, b) = (oo, (oo + c.span.n / fpt).min(oo + len));
            o.length_ticks = Some(len);
            o.notes = played_in(c, a, b).into_iter().map(|n| NoteIn { id: n.id, p: n.p as f64, t: n.t, d: n.d, v: n.v as f64, c: n.c, r: n.r, off: n.off }).collect();
            if let Some(cc) = &c.cc { o.cc = togeda_snapshot::cc::cc_events(cc, c.ml, a, b, 0.002 * rate / fpt); }
        }
        o
    }).collect();
    let comps = s.tracks.iter().filter(|t| !t.lanes.is_empty()).flat_map(|t| {
        Editor::comp_pieces(s, t, None).into_iter().map(|(c, a, e)| CompIn { track: t.id.clone(), clip: c.id.clone(), s: a, e })
    }).collect();
    SnapshotInput {
        rate, bpm: map.bpm0, tempo: map.points.clone(),
        tracks: s.tracks.iter().map(|t| track_in(t, false)).collect(), returns: s.returns.iter().map(|t| track_in(t, true)).collect(),
        main_id: s.master_id.clone(), routes: s.routes.iter().map(|(id, r)| (id.clone(), r.to.clone())).collect(),
        autos: togeda_snapshot::autos::autos_of(s), clips,
        files: s.files.iter().map(|f| (f.hash.clone(), f.frames)).collect(),
        solo: vec![], master_db: Some(s.main.as_ref().map_or(0.0, |m| m.volume_db)), until: None, note_seed: 0,
        launch: vec![], cuts: Default::default(), comps, links: Default::default(), main_link: None,
    }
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

/// `prepRender`: Bounced Files/.render/run-XXXX with the snapshot and its sources.
pub fn prep_render(o: &Open, s: &Song) -> Result<PathBuf> {
    let built = togeda_snapshot::build(&snapshot_input(s));
    let files = audio_paths(o);
    let recipe: HashMap<&str, &togeda_snapshot::warp::RenderSpec> = built.renders.iter().map(|r| (r.key.as_str(), r)).collect();
    let base = o.dir.join("Bounced Files").join(".render");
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
/// `bounce` of a project's song as given (Consolidate bounces a copy with the track at unity).
pub fn bounce_song(o: &Open, s: &Song, b: &BounceOpts) -> Result<J> {
    // Plug-ins that play are printed by the headless plug-in host; --dry leaves them out. (`--app`, or no host built: Node
    // prints them with the Togeda app itself, which isn't ported.)
    let use_prints = !b.dry && !playing_plugins(s, b.print_only.as_deref()).is_empty();
    if use_prints && (b.app || crate::host::host_bin().is_none()) { return bounce_in_app(o, b); }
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
        let picked: Vec<&Track> = if b.stems { all.clone() } else if let Some(ts) = &b.tracks { ts.iter().map(|x| find_track(s, x)).collect::<Result<_>>()? } else if let Some(t) = &b.track { vec![find_track(s, t)?] } else { vec![] };
        let stem_dir = match &b.out { Some(out) if picked.len() > 1 => resolve(out), _ => o.dir.join("Bounced Files").join(format!("{}{range} stems", o.name)) };
        let mut stem_args: Vec<String> = vec![];
        for t in &picked {
            let file = match &b.out { Some(out) if picked.len() == 1 => resolve(out), _ => stem_dir.join(format!("{} - {}.wav", o.name, safe_name(&t.name))) };
            if let Some(d) = file.parent() { std::fs::create_dir_all(d)?; }
            stem_args.push("--stem".into());
            stem_args.push(format!("{}={}", all.iter().position(|x| x.id == t.id).unwrap(), file.display()));
        }
        let mix = if !picked.is_empty() { "-".to_string() } else {
            resolve(&b.out.clone().unwrap_or_else(|| o.dir.join("Bounced Files").join(format!("{}{range} - mix.wav", o.name)).to_string_lossy().into())).to_string_lossy().into()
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
        if b.dry && !playing_plugins(s, None).is_empty() { notes.push(s_("plug-ins left out (--dry)")); }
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
fn s_(t: &str) -> J { J::Str(t.into()) }

// ---------- bounce --app: the Togeda app with no window prints the plug-ins ----------

/// `execFileSync(node, [cli, ...args])` with a timeout: its stdout; the child's stderr goes on to ours, and a failure
/// says "Command failed: <command>\n<stderr>" as Node's does.
fn run_with_timeout(cmd: &std::path::Path, args: &[String], ms: u64) -> Result<String> {
    use std::io::Read;
    let mut child = Command::new(cmd).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .spawn().map_err(|e| anyhow!("spawnSync {} ENOENT: {e}", cmd.display()))?;
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let ho = std::thread::spawn(move || { let mut b = vec![]; let _ = so.read_to_end(&mut b); b });
    let he = std::thread::spawn(move || { let mut b = vec![]; let _ = se.read_to_end(&mut b); b });
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let status = loop {
        if let Some(st) = child.try_wait()? { break Some(st); }
        if std::time::Instant::now() >= until { let _ = child.kill(); let _ = child.wait(); break None; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (out, err) = (String::from_utf8_lossy(&ho.join().unwrap_or_default()).to_string(), String::from_utf8_lossy(&he.join().unwrap_or_default()).to_string());
    if !err.is_empty() { eprint!("{err}"); }
    match status {
        None => bail!("spawnSync {} ETIMEDOUT", cmd.display()),
        Some(st) if !st.success() => bail!("Command failed: {} {}{}", cmd.display(), args.join(" "), if err.is_empty() { String::new() } else { format!("\n{err}") }),
        Some(_) => Ok(out),
    }
}

/// The loudness line of the app's export report: `Integrated\n−14.2 LUFS … True peak\n−1.0 dBTP`.
fn loud_of(report: &str) -> Vec<(String, J)> {
    let tok = |t: &str| -> Option<(f64, usize)> {
        let t0 = t.strip_prefix('−').map_or((t, false), |r| (r, true));
        let end = t0.0.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t0.0.len());
        if end == 0 { return None; }
        let v = js_number(&t0.0[..end]);
        let used = (t.len() - t0.0.len()) + end;
        Some((if t0.1 { -v } else { v }, used))
    };
    let mut from = 0;
    while let Some(i) = report[from..].find("Integrated\n") {
        let a = from + i + "Integrated\n".len();
        from = a;
        let Some((lufs, used)) = tok(&report[a..]) else { continue };
        let Some(rest) = report[a + used..].strip_prefix(" LUFS") else { continue };
        let mut at = 0;
        while let Some(j) = rest[at..].find("True peak\n") {
            let p = at + j + "True peak\n".len();
            at = p;
            if let Some((tp, u2)) = tok(&rest[p..]) { if rest[p + u2..].starts_with(" dBTP") { return vec![("lufs".into(), J::Num(lufs)), ("truePeak".into(), J::Num(tp))]; } }
        }
    }
    vec![]
}

/// togeda.ts `bounceInApp`: the Togeda app itself, with no window (togeda-agent), opens the file and exports it with every
/// plug-in printed, as Export does. Driven through web/scripts/agent/togeda-agent.mjs of Togeda's repo, as Node does.
fn bounce_in_app(o: &Open, b: &BounceOpts) -> Result<J> {
    if std::env::var("TOGEDA_PACKAGED").as_deref() == Ok("1") { bail!("bounce --app drives the Togeda app from Togeda's repo; from npm, bounce prints plug-ins with the headless plug-in host (no --app)"); }
    let root = resolve(&std::env::var("TOGEDA_ROOT").unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").to_string_lossy().into()));
    let cli = root.join("web/scripts/agent/togeda-agent.mjs").to_string_lossy().to_string();
    // (Node says its own absolute path, process.execPath: the first `node` on PATH here)
    let node = std::env::var("TOGEDA_NODE").map(PathBuf::from).ok().or_else(|| std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("node")).find(|f| f.is_file()))).unwrap_or_else(|| PathBuf::from("node"));
    let agent = |args: &[&str], ms: u64| -> Result<String> {
        let mut a: Vec<String> = vec![cli.clone()];
        a.extend(args.iter().map(|x| x.to_string()));
        a.extend(["--name".into(), "togeda-bounce".into()]);
        run_with_timeout(&node, &a, ms)
    };
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let live = std::fs::read_to_string(home.join(".togeda-agents").join("togeda-bounce").join("agent.json")).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["pid"].as_i64());
    #[cfg(unix)]
    let running = live.is_some_and(|pid| pid > 0 && unsafe { libc::kill(pid as i32, 0) == 0 });
    #[cfg(not(unix))]
    let running = live.is_some();
    if !running { agent(&["start", "--plugins", "au,vst3,clap", "--idle", "20"], 120_000)?; }
    // The first bounce opens the file there; later ones bring its new edits into that copy.
    agent(&["sync", &o.file.to_string_lossy()], 600_000)?;
    let from_bar = b.from.as_deref().map(|f| js_number(f.split('.').next().unwrap_or("")).trunc()).filter(|n| !n.is_nan() && *n != 0.0);
    let to_bar = b.to.as_deref().and_then(|t| {
        let mut p = t.split('.');
        let (n, beat, six) = (p.next().unwrap_or(""), p.next().unwrap_or("1"), p.next().unwrap_or("1"));
        let v = if beat == "1" && six == "1" { js_number(n) - 1.0 } else { js_number(n) };
        if v.is_nan() { None } else { Some(v.max(1.0)) }
    });
    let stems = b.stems || b.track.is_some() || b.tracks.is_some();
    let tmp = std::env::temp_dir().join(format!("togeda-bounce-{}", &uuid()[..6]));
    std::fs::create_dir_all(&tmp)?;
    let mut args: Vec<String> = vec!["bounce".into(), format!("{}/", tmp.display()), "--kind".into(), if stems { "stems" } else { "mix" }.into()];
    if let Some(f) = from_bar { args.extend(["--firstBar".into(), num(f)]); }
    if let Some(t) = to_bar { args.extend(["--lastBar".into(), num(t)]); }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let raw = agent(&refs, 15 * 60_000)?;
    let r: serde_json::Value = serde_json::from_str(raw.trim()).map_err(|e| anyhow!("{e}"))?;
    let file = r["file"].as_str().unwrap_or("").to_string();
    let loud = loud_of(r["report"].as_str().unwrap_or(""));
    let sg = o.ed.song();
    let range = if b.from.is_some() || b.to.is_some() { format!(" {}-{}", b.from.as_deref().unwrap_or("1"), b.to.as_deref().unwrap_or("end")) } else { String::new() };
    let plugins = ("plugins".to_string(), s_("printed by the Togeda app"));
    if !stems {
        let to = resolve(&b.out.clone().unwrap_or_else(|| o.dir.join("Bounced Files").join(format!("{}{range} - mix.wav", o.name)).to_string_lossy().into()));
        if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
        std::fs::copy(&file, &to).map_err(|e| anyhow!("ENOENT: {e}, copyfile '{file}' -> '{}'", to.display()))?;
        let _ = std::fs::remove_dir_all(&tmp);
        let mut v = vec![("file".to_string(), J::Str(to.to_string_lossy().into()))];
        v.extend(loud); v.push(plugins); v.push(("printed".into(), J::Arr(playing_plugins(&sg, None).iter().map(|x| s_(x)).collect())));
        return Ok(J::Obj(v));
    }
    let dir = match &b.out { Some(out) if b.track.is_none() => resolve(out), _ => o.dir.join("Bounced Files").join(format!("{}{range} stems", o.name)) };
    std::fs::create_dir_all(&dir)?;
    let un = Command::new("unzip").args(["-o", "-q", &file, "-d", &dir.to_string_lossy()]).output().map_err(|e| anyhow!("spawnSync unzip ENOENT: {e}"))?;
    if !un.status.success() { bail!("Command failed: unzip -o -q {file} -d {}\n{}", dir.display(), String::from_utf8_lossy(&un.stderr)); }
    // This export's stems: the archive's own list (an earlier export's files in the folder aren't its).
    let listed = Command::new("unzip").args(["-Z1", &file]).output().map_err(|e| anyhow!("spawnSync unzip ENOENT: {e}"))?;
    if !listed.status.success() { bail!("Command failed: unzip -Z1 {file}\n{}", String::from_utf8_lossy(&listed.stderr)); }
    let _ = std::fs::remove_dir_all(&tmp);
    let mut files: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().filter(|n| n.ends_with(".wav") && !n.contains('/')).map(String::from).collect();
    files.sort();
    if let Some(tn) = &b.track {
        let t = find_track(&sg, tn)?;
        let plain = |n: &str| { let d = n.trim_start_matches(|c: char| c.is_ascii_digit()); let d = if d.len() < n.len() && d.starts_with(' ') { &d[1..] } else { n }; d.strip_suffix(".wav").unwrap_or(d).to_string() };
        let Some(hit) = files.iter().find(|n| plain(n) == t.name) else { bail!("no stem for {} in the export ({})", t.name, files.join(", ")) };
        let to = resolve(&b.out.clone().unwrap_or_else(|| o.dir.join("Bounced Files").join(format!("{} - {}.wav", o.name, t.name)).to_string_lossy().into()));
        if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
        std::fs::copy(dir.join(hit), &to)?;
        return Ok(J::Obj(vec![("track".into(), J::Str(t.name.clone())), ("file".into(), J::Str(to.to_string_lossy().into())), plugins]));
    }
    let mut v = vec![("files".to_string(), J::Arr(files.iter().map(|n| J::Str(dir.join(n).to_string_lossy().into())).collect()))];
    v.extend(loud); v.push(plugins);
    Ok(J::Obj(v))
}
