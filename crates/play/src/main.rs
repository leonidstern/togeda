//! `togeda-play` (Leo 2026-12-03, small player S1): a project played live through the Togeda engine, with no window.
//! The engine (native/, the app's own) starts in this process with its plug-in host, the project goes to it the way
//! the editor hands it over (`editor_core::session`), and it plays to the Mac's output: nothing is bounced or written.
//! The project file is watched: an agent's edit is heard as soon as it is saved, and new sounds in Audio Files are
//! taken in. `togeda play` and `togeda tui` start it.
//!
//!   togeda-play <project> [--from <bar>] [--solo <track>] [--json]
//!
//! Commands on stdin, one a line: `play [<bar>]`, `stop`, `solo <track>` (`solo -` ends it), `song <file.togeda>`
//! (play another file of the same project, as Before/After does; `song -` goes back), `quit`. With --json each
//! answer is a JSON line on stdout: {"t":"ready"}, {"t":"pos","bar":12.5,"playing":true}, {"t":"error","error":"…"}.
//! `TOGEDA_PLAY_NULL=1`: no sound card (a clock pulls the engine; tests); `TOGEDA_PLAY_TEST=1`: only the test
//! plug-ins.
use anyhow::{anyhow, Result};
use editor_core::session::{self, Live, Opened};
use serde_json::json;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::io::AsyncBufReadExt;

struct Args { project: PathBuf, from: Option<f64>, solo: Option<String>, json: bool }

fn parse(argv: &[String]) -> Result<Args> {
    let mut a = Args { project: PathBuf::new(), from: None, solo: None, json: false };
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--from" => { i += 1; a.from = Some(argv.get(i).and_then(|v| v.parse().ok()).ok_or_else(|| anyhow!("--from <bar>"))?); }
            "--solo" => { i += 1; a.solo = argv.get(i).cloned(); }
            "--json" => a.json = true,
            "-h" | "--help" => return Err(anyhow!("usage: togeda-play <project> [--from <bar>] [--solo <track>] [--json]")),
            p if a.project.as_os_str().is_empty() => a.project = PathBuf::from(p),
            p => return Err(anyhow!("what is {p}? usage: togeda-play <project> [--from <bar>] [--solo <track>] [--json]")),
        }
        i += 1;
    }
    if a.project.as_os_str().is_empty() { return Err(anyhow!("usage: togeda-play <project> [--from <bar>] [--solo <track>] [--json]")); }
    Ok(a)
}

fn main() {
    // This program is also the engine's helpers (plug-in scans, plug-ins in their own process) when the app's
    // Togeda Plug-ins helper isn't there.
    togeda_engine::run_helper_if_asked();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let a = match parse(&argv) { Ok(a) => a, Err(e) => { eprintln!("{e}"); std::process::exit(2) } };
    let json = a.json;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    if let Err(e) = rt.block_on(run(a)) {
        if json { println!("{}", json!({"t": "error", "error": format!("{e:#}")})); } else { eprintln!("togeda-play: {e:#}"); }
        std::process::exit(1);
    }
}

/// The player's own data folder: the app keeps its own (uploads, sessions) and a running Togeda holds that one.
/// Plug-in scans are shared by every Togeda on the computer, so nothing is scanned again.
fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("TOGEDA_PLAY_DATA") { return PathBuf::from(d); }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join(".togeda").join("player")
}

/// The Togeda app's plug-in helper: beside this program in the app (Contents/Helpers/cli/togeda-play), else an
/// installed Togeda's; None: this program.
fn plugin_helper() -> Option<PathBuf> {
    const IN: &str = "Togeda Plug-ins.app/Contents/MacOS/Togeda Plug-ins";
    let exe = std::env::current_exe().ok()?;
    let mut tries = vec![];
    if let Some(helpers) = exe.parent().and_then(Path::parent) { tries.push(helpers.join(IN)); }
    tries.push(PathBuf::from("/Applications/Togeda.app/Contents/Helpers").join(IN));
    tries.into_iter().find(|p| p.is_file())
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map_or(0, |a| a.port())
}

fn opener(engine: Arc<Mutex<Option<togeda_engine::Engine>>>) -> applink::Opener {
    struct P(togeda_engine::Conn);
    impl applink::Pipe for P {
        fn send_text(&self, t: &str) { self.0.send_text(t) }
        fn send_bytes(&self, b: &[u8]) { self.0.send_bytes(b) }
    }
    Arc::new(move |window, tx| {
        let e = engine.lock().unwrap();
        let c = e.as_ref()?.connect(window, move |f| {
            let _ = tx.send(match f {
                togeda_engine::Frame::Text(t) => applink::Frame::Text(t),
                togeda_engine::Frame::Bytes(b) => applink::Frame::Bytes(b),
                togeda_engine::Frame::Closed => applink::Frame::Closed,
            });
        });
        Some(Box::new(P(c)) as Box<dyn applink::Pipe>)
    })
}

struct Out { json: bool }
impl Out {
    fn say(&self, v: serde_json::Value, words: &str) {
        let mut o = std::io::stdout();
        if self.json { let _ = writeln!(o, "{v}"); } else if !words.is_empty() { let _ = writeln!(o, "\r{words}\x1b[K"); }
        let _ = o.flush();
    }
    fn status(&self, words: &str) {
        if self.json { return; }
        let mut o = std::io::stdout();
        let _ = write!(o, "\r{words}\x1b[K");
        let _ = o.flush();
    }
}

/// `song` as heard with only `solo` (and the groups it plays into) sounding: the other tracks muted.
fn soloed(song: &project::Song, solo: Option<&str>) -> project::Song {
    let mut s = song.clone();
    if let Some(want) = solo { solo_mutes(&mut s.tracks, want); }
    s
}

/// Mutes every track but `want` (by id or name), the groups it plays into and, for a group, the tracks inside it.
fn solo_mutes(tracks: &mut [project::types::Track], want: &str) {
    let Some(t) = tracks.iter().find(|t| t.id == want || t.name.eq_ignore_ascii_case(want)) else { return };
    let (tid, group, parent) = (t.id.clone(), t.group, t.parent.clone());
    let mut keep: HashSet<String> = [tid.clone()].into();
    let mut up = parent;
    while let Some(p) = up {
        keep.insert(p.clone());
        up = tracks.iter().find(|x| x.id == p).and_then(|x| x.parent.clone());
    }
    // A group soloed keeps everything inside it.
    if group {
        let inside = |x: &project::types::Track| {
            let mut up = x.parent.clone();
            while let Some(p) = up {
                if p == tid { return true; }
                up = tracks.iter().find(|y| y.id == p).and_then(|y| y.parent.clone());
            }
            false
        };
        let more: Vec<String> = tracks.iter().filter(|x| inside(x)).map(|x| x.id.clone()).collect();
        keep.extend(more);
    }
    for x in tracks.iter_mut() { if !keep.contains(&x.id) { x.mute = true; } }
}

fn modified(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).ok()?.modified().ok() }

fn sound_names(folder: &Path) -> HashSet<PathBuf> {
    session::sound_dirs(folder).iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()
}

/// Where the project ends, in bars (1-based): its last clip's end.
fn end_bar(op: &Opened) -> f64 {
    let Some(map) = op.song.tempo.as_ref() else { return 1.0 };
    let end = op.song.clips.iter().filter(|c| !c.mute && c.lane.is_none()).fold(0.0f64, |a, c| a.max(c.end_tick));
    map.bar_at(end) + 1.0
}
fn beat_of_bar(op: &Opened, bar: f64) -> f64 {
    op.song.tempo.as_ref().map_or((bar - 1.0) * 4.0, |m| m.tick_of_bar((bar - 1.0).max(0.0)) / project::PPQ)
}
fn bar_of_beat(op: &Opened, beat: f64) -> f64 {
    op.song.tempo.as_ref().map_or(beat / 4.0 + 1.0, |m| m.bar_at(beat * project::PPQ) + 1.0)
}

struct State { main: PathBuf, playing_file: PathBuf, op: Opened, solo: Option<String>, seen: HashSet<PathBuf>, stamp: Option<SystemTime> }

impl State {
    /// The file again (an agent saved, or `song` picked another): its plug-in settings and new sounds in, then the
    /// song to the engine. Playing goes on where it is.
    async fn reload(&mut self, live: &Arc<Live>, file: &Path) -> Result<()> {
        let op = session::open(file)?;
        if let Ok(parts) = project::read_parts(&op.path) { for (h, b) in parts.plugins { live.keep_state(h, b); } }
        let now = sound_names(&self.op.folder);
        let rate = live.rate as f64;
        for f in now.difference(&self.seen) {
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Ok(bytes) = editor_core::import::read_sound(f) { let _ = live.clone().import(name, bytes, rate).await; }
        }
        self.seen = now;
        let folder = self.op.folder.clone();
        self.op = op;
        self.op.folder = folder; // a Before file in a temporary folder still plays the project's sounds
        self.playing_file = file.to_path_buf();
        self.send(live)
    }
    fn send(&self, live: &Live) -> Result<()> {
        let song = soloed(&self.op.song, self.solo.as_deref());
        let tl = song.timeline();
        live.resend(&song, &tl)?;
        Ok(())
    }
}

async fn run(a: Args) -> Result<()> {
    let out = Out { json: a.json };
    let op = session::open(&a.project)?;
    let name = op.song.name.clone();
    out.status(&format!("Starting the engine for {name}…"));
    let data = data_dir();
    let mut cfg = togeda_engine::Config::app();
    cfg.data_dir = data.clone();
    cfg.port = free_port(); // beside a running Togeda, which holds 47800
    cfg.own_thread = true; // no Mac main queue runs here; plug-ins play in their helpers, no windows open
    // Linux plays through ALSA too; with no output there the engine falls back to its null clock by itself.
    cfg.null_out = std::env::var_os("TOGEDA_PLAY_NULL").is_some_and(|v| !v.is_empty());
    cfg.plugin_helper = plugin_helper();
    if std::env::var_os("TOGEDA_PLAY_TEST").is_some_and(|v| !v.is_empty()) { cfg.formats = "test".into(); }
    applink::conn::expect_local();
    let engine = Arc::new(Mutex::new(Some(togeda_engine::Engine::start(cfg).map_err(|e| anyhow!("the engine didn't start: {e}"))?)));
    applink::conn::set_local(Some(opener(engine.clone())));

    out.status(&format!("Loading {name}: sounds and plug-ins…"));
    let live = Arc::new(session::connect(&op, &data, 256).await?);
    let seen = sound_names(&op.folder);
    let main = op.path.clone();
    let mut st = State { stamp: modified(&main), playing_file: main.clone(), main, op, solo: a.solo.clone(), seen };
    if st.solo.is_some() { st.send(&live)?; }
    let end = end_bar(&st.op);
    out.say(json!({"t": "ready", "name": name, "bars": end.ceil()}), &format!("{name}: ready ({} bars). Space or `play` plays, `stop`, `solo <track>`, `quit`.", end.ceil() as i64));
    if let Some(bar) = a.from { live.play_from(beat_of_bar(&st.op, bar))?; }

    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    let mut n = 0u64;
    let mut stdin_open = true;
    loop {
        tokio::select! {
            line = lines.next_line(), if stdin_open => {
                let Ok(Some(line)) = line else {
                    stdin_open = false;
                    // A pipe that closed (the tui went away) ends the player; a terminal's Ctrl-D only stops reading.
                    if a.json { break; } else { continue; }
                };
                let mut w = line.trim().splitn(2, ' ');
                let (cmd, arg) = (w.next().unwrap_or(""), w.next().map(str::trim).filter(|s| !s.is_empty()));
                let r: Result<()> = match cmd {
                    "" | "play" | " " => {
                        let bar = match arg { Some(b) => b.parse::<f64>().map_err(|_| anyhow!("play <bar>"))?, None if live.transport().playing => { live.stop()?; continue } None => bar_of_beat(&st.op, live.beat_of_frame(live.heard_frame())) };
                        live.play_from(beat_of_bar(&st.op, bar))
                    }
                    "stop" => live.stop(),
                    "solo" => { st.solo = arg.filter(|s| *s != "-").map(String::from); st.send(&live) }
                    "song" => { let f = match arg { Some("-") | None => st.main.clone(), Some(p) => PathBuf::from(p) }; st.reload(&live, &f).await }
                    "quit" | "q" => break,
                    other => Err(anyhow!("what is {other}? play [<bar>], stop, solo <track>, song <file>, quit")),
                };
                if let Err(e) = r { out.say(json!({"t": "error", "error": format!("{e:#}")}), &format!("! {e:#}")); }
            }
            _ = tick.tick() => {
                n += 1;
                // Every 300 ms: an edit saved to the project file (an agent, the app's window) is heard now.
                if n % 3 == 0 {
                    let now = modified(&st.main);
                    if now != st.stamp {
                        st.stamp = now;
                        if st.playing_file == st.main {
                            match st.reload(&live, &st.main.clone()).await {
                                Ok(()) => out.say(json!({"t": "edit"}), ""),
                                Err(e) => out.say(json!({"t": "error", "error": format!("{e:#}")}), &format!("! {e:#}")),
                            }
                        }
                    }
                }
                let t = live.transport();
                let bar = bar_of_beat(&st.op, live.beat_of_frame(live.heard_frame()));
                if t.playing {
                    if bar > end_bar(&st.op) + 1.0 { live.stop()?; out.say(json!({"t": "pos", "bar": bar, "playing": false, "ended": true}), "At the end."); continue; }
                    out.say(json!({"t": "pos", "bar": (bar * 100.0).round() / 100.0, "playing": true}), "");
                    out.status(&format!("▶ {name} · bar {}{}", bar.floor() as i64, st.solo.as_deref().map(|s| format!(" · solo {s}")).unwrap_or_default()));
                }
            }
        }
    }
    let _ = live.stop();
    drop(live);
    if let Some(e) = engine.lock().unwrap().take() { drop(e); }
    applink::conn::set_local(None);
    out.status("");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, name: &str, parent: Option<&str>, group: bool) -> project::types::Track {
        project::types::Track { id: id.into(), name: name.into(), parent: parent.map(String::from), group, ..Default::default() }
    }

    #[test]
    fn a_solo_mutes_every_other_track_but_not_the_groups_it_plays_into() {
        let all = vec![track("g", "Drums", None, true), track("k", "Kick", Some("g"), false), track("s", "Snare", Some("g"), false), track("b", "Bass", None, false)];
        let mut heard = all.clone();
        solo_mutes(&mut heard, "kick");
        let muted: Vec<(&str, bool)> = heard.iter().map(|t| (t.name.as_str(), t.mute)).collect();
        assert_eq!(muted, [("Drums", false), ("Kick", false), ("Snare", true), ("Bass", true)]);
        let mut none = all.clone();
        solo_mutes(&mut none, "Nobody");
        assert!(none.iter().all(|t| !t.mute), "a name no track has changes nothing");
    }

    #[test]
    fn a_soloed_group_keeps_its_tracks() {
        let mut tracks = vec![track("g", "Drums", None, true), track("k", "Kick", Some("g"), false), track("b", "Bass", None, false)];
        solo_mutes(&mut tracks, "Drums");
        let muted: Vec<bool> = tracks.iter().map(|t| t.mute).collect();
        assert_eq!(muted, [false, false, true]);
    }

    #[test]
    fn arguments_read_like_the_cli() {
        let a = parse(&["My Song".into(), "--from".into(), "9".into(), "--solo".into(), "Bass".into(), "--json".into()]).unwrap();
        assert_eq!((a.project, a.from, a.solo.as_deref(), a.json), (PathBuf::from("My Song"), Some(9.0), Some("Bass"), true));
        assert!(parse(&[]).is_err());
    }
}
