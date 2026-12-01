//! The new app's side of the user-flow tests (crates/project/parity/flows.mjs), with no window and no sound: what the
//! GPUI editor does with a project, run in code.
//!
//!   flow_tool render <project> <out.wav> [--stems <dir>] [--frames N]   the offline mix (and one WAV per track):
//!       the snapshot the app hands the engine (`session::build_snapshot`), rendered by `togeda-render` ($TOGEDA_RENDER)
//!   flow_tool edit <project> <step>...                                   gestures through `EditDoc` (what the timeline calls), saved in place
//!       steps: move:<clip>:<dbeats>:<dtracks>  copy:<clip>:<dbeats>:<dtracks>  trim:<clip>:L|R:<edge beats>
//!              split:<clip,...>:<at beats>  delete:<clip>  undo  redo   (<clip> is a clip's name)
//!   flow_tool export <project> <out dir> [--stems] [--heard]
//!       the app's own export (`Live::export` over the app link, `export::run_body`, plug-ins printed through print copies)
//!       against a headless engine ($TOGEDA_HOST = daw-bridge-headless; $DAW_BRIDGE_FORMATS says which plug-ins: test, au, ...)
//!   flow_tool record <project> <track name> <wav> <start frame> <total frames> <loop start> <loop end>
//!       a take the way the editor places one (`record::passes`, `Editor::add_takes`), the loop's frames at 48 kHz
//!   flow_tool clean <project> <out.togeda>                               Put Online's clean copy (`share::clean_song`)
//!   flow_tool plan <project>                                             Share's plan: what would go up (JSON)
//!
//! Prints one JSON line per command. Used by the flows job (.github/workflows/gpui-flows.yml).
use anyhow::{anyhow, bail, Context, Result};
use editor_core::edit::EditDoc;
use editor_core::{export, session, share};
use loro::{ExportMode, LoroDoc};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 48000;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.first().map(String::as_str) {
        Some("render") if a.len() >= 3 => render(&a[1..]),
        Some("edit") if a.len() >= 2 => edit(&a[1..]),
        Some("export") if a.len() >= 3 => export(&a[1..]),
        Some("record") if a.len() == 8 => record(&a[1..]),
        Some("clean") if a.len() == 3 => clean(&a[1], &a[2]),
        Some("plan") if a.len() == 2 => plan(&a[1]),
        _ => Err(anyhow!("usage: flow_tool render|edit|clean|plan ... (see the file's head)")),
    };
    if let Err(e) = r { eprintln!("{e:#}"); std::process::exit(1) }
}

fn safe(n: &str) -> String {
    let s: String = n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Track".into() } else { s }
}

/// The song's end in frames, as the old CLI's `songEnd`: the end of the last clip that plays.
fn song_end(song: &project::Song) -> f64 {
    let t = song.clips.iter().filter(|c| !c.mute && c.lane.is_none()).map(|c| c.end_tick).fold(0.0, f64::max);
    editor_core::export::frames_at(song, t).round()
}

fn render(a: &[String]) -> Result<()> {
    let (proj, out) = (&a[0], &a[1]);
    let mut stems: Option<PathBuf> = None;
    let mut frames: Option<f64> = None;
    let mut i = 2;
    while i < a.len() {
        match a[i].as_str() {
            "--stems" => { stems = Some(a[i + 1].clone().into()); i += 1 }
            "--frames" => { frames = Some(a[i + 1].parse()?); i += 1 }
            x => bail!("unknown {x}"),
        }
        i += 1;
    }
    let op = session::open(Path::new(proj))?;
    let index = share::audio_index(&[op.folder.join("Audio Files")]);
    let frames_of: HashMap<String, f64> = index.iter().filter_map(|(h, (p, _))| {
        let b = std::fs::read(p).ok()?;
        project::audio::wav_info(&b, false).map(|(f, _)| (h.clone(), f))
    }).collect();
    let mut built = session::build_snapshot(&op.song, &op.tl, RATE, &frames_of);
    // Diagnosis only (FLOW_RENDER_FRAMES=1): tell the writer how long each warp render is, as the old app's media
    // does (web/scripts/headless/togeda.ts `renderFrames`), to see whether that alone closes a warp difference.
    if std::env::var_os("FLOW_RENDER_FRAMES").is_some() {
        let lens: Vec<(String, f64)> = built.renders.iter().filter_map(|r| Some((r.key.clone(), (r.map.get(r.map.len().checked_sub(2)?)? - r.map.first()?).round()))).collect();
        built = session::build_snapshot_with(&op.song, &op.tl, RATE, &frames_of, |i| { for (k, f) in &lens { i.files.insert(k.clone(), *f); } });
    }
    let file_of = |h: &str| index.get(h).map(|(p, _)| p.display().to_string()).unwrap_or_default();
    let scratch = tempfile::tempdir()?;
    std::fs::write(scratch.path().join("song.esn1"), &built.bytes)?;
    let mut tsv = String::new();
    for (i, h) in &built.sources {
        match built.renders.iter().find(|r| &r.key == h) {
            // A warped clip's render: its file, then how to make it (mode, transpose, formants, the map's pairs).
            Some(r) => tsv += &format!("{i}\t{h}\t{}\trender\t{}\t{}\t{}\t{}\n", file_of(&r.blob), r.mode, r.transpose, u8::from(r.formants),
                r.map.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")),
            None => tsv += &format!("{i}\t{h}\t{}\n", file_of(h)),
        }
    }
    std::fs::write(scratch.path().join("sources.tsv"), tsv)?;
    let n = frames.unwrap_or_else(|| song_end(&op.song));
    let bin = std::env::var("TOGEDA_RENDER").context("TOGEDA_RENDER: the path of togeda-render")?;
    let mut cmd = Command::new(bin);
    cmd.arg(scratch.path().join("song.esn1")).arg(scratch.path().join("sources.tsv")).arg(format!("{}", n as i64)).arg(out).args(["--from", "0"]);
    let ids = session::snapshot_track_ids(&op.song, &op.tl);
    if let Some(dir) = &stems {
        std::fs::create_dir_all(dir)?;
        for (i, id) in ids.iter().enumerate() {
            let name = op.song.tracks.iter().chain(op.song.returns.iter()).find(|t| &t.id == id).map_or("Track".to_string(), |t| t.name.clone());
            cmd.arg("--stem").arg(format!("{i}={}", dir.join(format!("{}.wav", safe(&name))).display()));
        }
    }
    let o = cmd.output()?;
    // togeda-render prints one JSON row per file; the exit code is non-zero when a file is missing.
    println!("{}", json!({ "frames": n, "tracks": ids.len(), "render": String::from_utf8_lossy(&o.stdout).trim(), "ok": o.status.success() }));
    if !o.status.success() { bail!("togeda-render failed: {}", String::from_utf8_lossy(&o.stderr)); }
    Ok(())
}

fn edit(a: &[String]) -> Result<()> {
    let found = session::find_togeda(Path::new(&a[0]))?;
    let mut doc = EditDoc::open_with(&found, "u1", project::edit::Env::fixed_from(1_700_000_000_000.0, 1_000_000))?;
    let by_name = |doc: &EditDoc, n: &str| -> Result<Vec<String>> {
        let v: Vec<String> = doc.song().clips.iter().filter(|c| c.name == n).map(|c| c.id.clone()).collect();
        if v.is_empty() { bail!("no clip named {n}") } else { Ok(v) }
    };
    let mut log = vec![];
    for step in &a[1..] {
        let p: Vec<&str> = step.split(':').collect();
        match p[0] {
            "move" | "copy" => { let ids = by_name(&doc, p[1])?; let r = doc.move_clips(&ids, p[2].parse()?, p[3].parse()?, p[0] == "copy"); log.push(json!([step, r.len()])); }
            "trim" => { let ids = by_name(&doc, p[1])?; let ok = doc.trim(&ids[0], p[2] == "L", p[3].parse()?); log.push(json!([step, ok])); }
            "split" => { let mut ids = vec![]; for n in p[1].split(',') { ids.extend(by_name(&doc, n)?); } let r = doc.split(&ids, p[2].parse()?); log.push(json!([step, r.len()])); }
            "delete" => { let ids = by_name(&doc, p[1])?; let r = doc.delete(&ids); log.push(json!([step, r.len()])); }
            "undo" => log.push(json!([step, doc.undo()])),
            "redo" => log.push(json!([step, doc.redo()])),
            x => bail!("unknown step {x}"),
        }
    }
    doc.save()?;
    println!("{}", json!({ "steps": log }));
    Ok(())
}

fn clean(proj: &str, out: &str) -> Result<()> {
    let parts = project::file::read_parts(&session::find_togeda(Path::new(proj))?)?;
    let src = LoroDoc::new();
    src.import(&parts.song)?;
    let played = share::played_audio(&share::clean_song(&src, |_| true)?.0);
    let (copy, ids) = share::clean_song(&src, |h| played.contains(h))?;
    let bytes = copy.export(ExportMode::Snapshot)?;
    let p = project::Parts { project: Some("00000000-0000-4000-8000-0000000000c1".into()), name: parts.name.clone(), song: bytes, ..Default::default() };
    project::file::write_parts(Path::new(out), &p, 0.0)?;
    println!("{}", json!({ "tracks": ids.len(), "played": played.len() }));
    Ok(())
}

fn plan(proj: &str) -> Result<()> {
    let found = session::find_togeda(Path::new(proj))?;
    let parts = project::file::read_parts(&found)?;
    let src = LoroDoc::new();
    src.import(&parts.song)?;
    let folder = found.parent().map(Path::to_path_buf).unwrap_or_default();
    let index = share::audio_index(&[folder.join("Audio Files")]);
    let p = share::plan(&src, parts.versions.len(), &index).map_err(|e| anyhow!(e))?;
    let names = |v: &[share::ShareFile]| v.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    println!("{}", json!({ "versions": p.versions, "used": names(&p.used), "unused": names(&p.unused), "missing": p.missing().len() }));
    Ok(())
}

fn record(a: &[String]) -> Result<()> {
    let found = session::find_togeda(Path::new(&a[0]))?;
    let mut doc = EditDoc::open_with(&found, "u1", project::edit::Env::fixed_from(1_700_000_000_000.0, 1_000_000))?;
    let song = doc.song();
    let track = song.tracks.iter().find(|t| t.name == a[1]).map(|t| t.id.clone()).ok_or_else(|| anyhow!("no track {}", a[1]))?;
    let bytes = std::fs::read(&a[2])?;
    let hash = project::audio::sha256_hex(&bytes);
    let (start, total, ls, le): (f64, f64, f64, f64) = (a[3].parse()?, a[4].parse()?, a[5].parse()?, a[6].parse()?);
    let ps = editor_core::record::passes(start, total, Some((ls, le)), RATE as f64);
    let tick_of = |f: f64| (f / (RATE as f64 * 60.0 / song.bpm) * project::PPQ).round();
    let takes = editor_core::record::take_passes(&ps, song.rate / RATE as f64, tick_of);
    let src = editor_core::record::Source::Mic.words(&song);
    let lanes = doc.ed.add_takes(&track, &hash, &format!("{} take 1", a[1]), "u1", &src, &takes, true);
    doc.dirty = true;
    doc.save()?;
    println!("{}", json!({ "lanes": lanes.len(), "passes": ps.len() }));
    Ok(())
}

/// The app's export: the same steps as the window's (app/shell.rs `run_export`), against the headless engine.
fn export(a: &[String]) -> Result<()> {
    use editor_core::export::{Format, Job};
    let (proj, out) = (&a[0], PathBuf::from(&a[1]));
    let (stems, heard) = (a.iter().any(|x| x == "--stems"), a.iter().any(|x| x == "--heard"));
    let op = session::open(Path::new(proj))?;
    let host = std::env::var("TOGEDA_HOST").context("TOGEDA_HOST: the path of daw-bridge-headless")?;
    let scratch = tempfile::tempdir()?;
    let data = scratch.path().join("data");
    std::fs::create_dir_all(&data)?;
    let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    struct Kill(std::process::Child);
    impl Drop for Kill { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
    let _host = Kill(Command::new(host)
        .env("DAW_BRIDGE_DATA", &data).env("DAW_BRIDGE_PORT", port.to_string())
        .env("DAW_BRIDGE_FORMATS", std::env::var("DAW_BRIDGE_FORMATS").unwrap_or_else(|_| "test".into()))
        .env("DAW_BRIDGE_APP_ORIGIN", "http://127.0.0.1:47801").env("DAW_BRIDGE_SONGS", scratch.path().join("Music").join("Togeda"))
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().context("starts the headless plug-in host")?);
    let rt = tokio::runtime::Runtime::new()?;
    let (done, written) = rt.block_on(async {
        let live = std::sync::Arc::new(session::connect(&op, &data, 256).await?);
        let song = op.song.clone();
        let tl = &op.tl;
        // The app's snapshot, as `Live` sent it (its frames are the app's own reading of each file).
        let built = session::build_snapshot(&song, tl, live.rate, &live.frames.lock().unwrap());
        let ids = session::snapshot_track_ids(&song, tl);
        let end = song.clips.iter().filter(|c| !c.mute && c.lane.is_none()).map(|c| c.end_tick).fold(0.0, f64::max);
        let stem_list: Vec<(String, String)> = song.tracks.iter().chain(song.returns.iter()).filter(|t| !t.vca && !t.off).map(|t| (t.id.clone(), t.name.clone())).collect();
        let mut job = Job { stems, range: None, heard, format: Format::Int24, rate: 48000, m4a: false, name: "flow".into(),
            tracks: stem_list.iter().map(|(i, _)| i.clone()).collect(), project: op.song.name.clone(), prints: vec![], tail: 0.0, until_silent: false };
        let main = song.main.as_ref().map(|m| m.id.clone());
        let mut loaded = vec![];
        for t in editor_core::chains::print_tracks(&song) {
            let index = if main.as_ref() == Some(&t) { -1 } else { match ids.iter().position(|x| x == &t) { Some(i) => i as i64, None => continue } };
            let id = live.load_print(&song, &t).map_err(|e| anyhow!(e))?;
            let waited = std::time::Instant::now();
            loop {
                if let Some(r) = live.print_ready(&id) { r.map_err(|e| anyhow!(e))?; break; }
                if waited.elapsed() > std::time::Duration::from_secs(120) { bail!("the plug-ins took too long to load"); }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            loaded.push(id.clone());
            job.prints.push((index, id));
        }
        let body = export::run_body(&song, &job, &live.project, &built.bytes, &built.sources, &|id| ids.iter().position(|t| t == id), &stem_list, end).map_err(|e| anyhow!(e))?;
        let done = live.clone().export(body, |_| {}, Default::default()).await.map_err(|e| anyhow!(e))?;
        for id in &loaded { live.unload_print(id); }
        // The files the app wrote are in its song folder's Bounced Files (`Done.dir`).
        let mut written = vec![];
        std::fs::create_dir_all(&out)?;
        let mut stack = vec![scratch.path().join("Music")];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d)?.flatten() {
                let p = e.path();
                if p.is_dir() { stack.push(p); }
                else if p.extension().is_some_and(|x| x == "wav") && p.to_string_lossy().contains("Bounced Files") {
                    let n = p.file_name().unwrap().to_string_lossy().to_string();
                    std::fs::copy(&p, out.join(&n))?;
                    written.push(n);
                }
            }
        }
        written.sort();
        Ok::<_, anyhow::Error>((done, written))
    })?;
    println!("{}", json!({ "frames": done.frames, "files": written, "lufs": done.lufs, "prints": op.song.tracks.iter().filter(|t| !t.fx.is_empty()).count() }));
    Ok(())
}
