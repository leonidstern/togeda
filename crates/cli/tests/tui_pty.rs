//! `togeda tui` in a pseudo-terminal (100 x 30): the Rust one and, when TOGEDA_NODE names an old checkout's
//! togeda.mjs (the Node CLI is deleted, 2026-12-02), the Node one are fed the same keys over the same project, and the
//! last frame each drew is compared byte for byte.
//! The five views, play (togeda-render is tests/fake-render's stand-in and afplay a script that sleeps), Keep/Revert and the
//! tint of an open agent edit are each compared; `b` (bounce and measure) needs `analyze`, which is not in this tree.
use std::io::Read;
use std::os::fd::FromRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RS: &str = env!("CARGO_BIN_EXE_togeda");

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("togeda-tui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn node_cli() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var("TOGEDA_NODE").ok()?);
    if !p.exists() { return None; }
    let h = scratch("probe");
    let ok = Command::new("node").arg(&p).arg("help").env("HOME", &h).env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").output().is_ok_and(|o| o.status.success());
    let _ = std::fs::remove_dir_all(&h);
    ok.then_some(p)
}
fn togeda(args: &[&str]) -> String {
    let r = Command::new(RS).args(args).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_AGENT", "you").output().unwrap();
    assert!(r.status.success(), "{args:?}: {}", String::from_utf8_lossy(&r.stderr));
    String::from_utf8_lossy(&r.stdout).to_string()
}

/// The project: two tracks, a MIDI track with notes, sections, an open comment.
fn project(root: &Path, tag: &str) -> PathBuf {
    let dir = root.join(tag);
    let d = dir.to_str().unwrap();
    togeda(&["new", d, "--name", "Frame"]);
    togeda(&["track", d, "Bass"]);
    togeda(&["midi-track", d, "Keys"]);
    togeda(&["midi", d, "Keys", "--at", "1", "--bars", "4", "--notes", r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":4,"length":1},{"pitch":"G3","at":5,"length":1},{"pitch":"C3","at":8,"length":1}]"#]);
    togeda(&["section", d, "1", "Intro"]);
    togeda(&["section", d, "3", "Verse"]);
    togeda(&["mix", d, "Bass", "--volume", "-7.5", "--pan", "-0.3"]);
    togeda(&["comment", d, "Is the bass too loud?", "--track", "Bass", "--at", "1"]);
    dir
}

/// Runs a tui in a terminal of 100 x 30, sends the keys (pausing after each), quits, and gives the last frame.
fn frame(cmd: &str, pre: &[String], dir: &Path, keys: &[&str]) -> String { frame_env(cmd, pre, dir, keys, &[]) }
/// `frame` with more environment (after the defaults).
fn frame_env(cmd: &str, pre: &[String], dir: &Path, keys: &[&str], env: &[(&str, String)]) -> String {
    let home = dir.parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (mut master, mut slave) = (0, 0);
    let ws = libc::winsize { ws_row: 30, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
    // (`as _`: Linux takes const pointers for the last two, macOS mutable ones)
    assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut::<libc::termios>() as _, &ws as *const libc::winsize as _) }, 0);
    // The terminal's side stays with the test: a tui holding it too would never see its terminal close.
    unsafe { libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC); }
    let mut c = Command::new(cmd);
    // A stand-in togeda-render, and an afplay that only waits (the bounce is real, the sound is not).
    let bin = dir.parent().unwrap().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("afplay"), "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(bin.join("afplay"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let render = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-render/fake-render.sh");
    c.env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default())).env("TOGEDA_RENDER", render).env("TOGEDA_PLAY", "0"); // (the bounce path: no live player here)
    c.args(pre).arg("tui").arg(dir).env("HOME", &home).env("TERM", "xterm-256color").env("COLORTERM", "truecolor").env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env_remove("NO_COLOR").env_remove("TOGEDA_GUARD");
    for (k, v) in env { c.env(k, v); }
    unsafe {
        c.stdin(Stdio::from_raw_fd(libc::dup(slave))).stdout(Stdio::from_raw_fd(libc::dup(slave))).stderr(Stdio::from_raw_fd(libc::dup(slave)));
        c.pre_exec(|| { libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(()) });
    }
    let mut child = c.spawn().expect("spawn");
    // A failed assert below still ends the tui and what it started (its own session: the whole group).
    struct EndOnDrop(i32);
    impl Drop for EndOnDrop { fn drop(&mut self) { if std::thread::panicking() { unsafe { libc::kill(-self.0, libc::SIGKILL); } } } }
    let _end = EndOnDrop(child.id() as i32);
    unsafe { libc::close(slave); }
    let out = Arc::new(Mutex::new(Vec::<u8>::new()));
    let o2 = out.clone();
    let mut m = unsafe { std::fs::File::from_raw_fd(master) };
    std::thread::spawn(move || { let mut b = [0u8; 8192]; while let Ok(n) = m.read(&mut b) { if n == 0 { break; } o2.lock().unwrap().extend_from_slice(&b[..n]); } });
    let write = |s: &str| { unsafe { libc::write(master, s.as_ptr() as *const libc::c_void, s.len()); } };
    let t = Instant::now();
    while !String::from_utf8_lossy(&out.lock().unwrap()).contains("Arrangement") { assert!(t.elapsed() < Duration::from_secs(30), "no first frame"); std::thread::sleep(Duration::from_millis(50)); }
    // After the first frame and each key: at least `min`, then until nothing new is drawn for 500 ms (a busy machine, as
    // the Mac Studio running five jobs, can take longer than a fixed pause to draw a key's frame; at most a second more, so playing stays inside bar 1).
    let settle = |min: u64| {
        std::thread::sleep(Duration::from_millis(min));
        let (t, mut n, mut quiet) = (Instant::now(), out.lock().unwrap().len(), Instant::now());
        while quiet.elapsed() < Duration::from_millis(500) && t.elapsed() < Duration::from_millis(1000) {
            std::thread::sleep(Duration::from_millis(50));
            let m = out.lock().unwrap().len();
            if m != n { n = m; quiet = Instant::now(); }
        }
    };
    settle(400);
    for k in keys { write(k); settle(700); }
    let all = out.lock().unwrap().clone();
    write("q");
    let t = Instant::now();
    while child.try_wait().unwrap().is_none() { if t.elapsed() > Duration::from_secs(10) { let _ = child.kill(); break; } std::thread::sleep(Duration::from_millis(30)); }
    let text = String::from_utf8_lossy(&all).to_string();
    let start = text.rfind("\x1b[?2026h").expect("a frame");
    let end = text[start..].find("\x1b[?2026l").map_or(text.len(), |e| start + e);
    text[start..end].to_string()
}

/// A plug-in on the first track with a few parameters (there is no plug-in host here): its slot and parameter list written
/// straight into the project's file.
fn add_plugin(dir: &Path) {
    use togeda_project::edit::{fx::{FxParam, NewFx}, Editor, Env};
    let file = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "togeda")).unwrap();
    let parts = togeda_project::file::read_parts(&file).unwrap();
    let mut ed = Editor::open(&file, "agent", Env::real()).unwrap();
    let bass = ed.song().tracks[0].id.clone();
    ed.add_fx(&bass, &NewFx { key: "p1".into(), plugin: "Test:Eq:1".into(), name: "Test EQ".into(), vendor: "Togeda".into(), format: "AU".into(), inst: false }, true);
    let ps = |v: &[(&str, &str, &str, &str)]| v.iter().map(|(id, n, u, t)| FxParam { id: id.to_string(), name: n.to_string(), unit: u.to_string(), text: t.to_string(), steps: 0, v: 0.5 }).collect::<Vec<_>>();
    ed.set_fx_state(&bass, "p1", "Test:Eq:1", "state", &ps(&[("0", "Low Gain", "dB", "-3.5"), ("1", "Mid Freq", "Hz", "1200"), ("2", "Output", "", "0 dB"), ("3", "Bypass", "", "Off")]));
    ed.set_fx_param(&bass, "p1", "0", 0.25, true);
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or("Frame"), 1.0, parts.plugins, parts.versions).unwrap();
}
/// An agent's edit: Claude writes a two-bar MIDI clip on Keys (bars 5-6), as a named run.
fn agent_edit(dir: &Path) {
    let d = dir.to_str().unwrap();
    togeda(&["midi", d, "Keys", "--at", "5", "--bars", "2", "--notes", r#"[{"pitch":"D3","at":0,"length":1},{"pitch":"F3","at":4,"length":2}]"#, "--agent", "Claude"]);
}

fn compare(name: &str, keys: &[&str]) -> String { compare_with(name, keys, &|_| {}) }
fn compare_with(name: &str, keys: &[&str], prep: &dyn Fn(&Path)) -> String {
    let root = scratch(name);
    let rs = project(&root, "rs");
    prep(&rs);
    let rust = frame(RS, &[], &rs, keys);
    // (the Arrangement stretches its bars since 2026-12-03 and the old Node one doesn't: its frames are checked alone)
    let arrangement = rust.contains("\x1b[7m 1 Arrangement ");
    if let Some(node) = node_cli().filter(|_| !arrangement) {
        let js = project(&root, "js");
        prep(&js);
        let n = frame("node", &[node.to_string_lossy().to_string()], &js, keys);
        if rust != n { panic!("{name}: frames differ\n--- rust\n{}\n--- node\n{}\n--- raw rust\n{}\n--- raw node\n{}", plain(&rust), plain(&n), rust.replace('\x1b', "ESC"), n.replace('\x1b', "ESC")); }
    } else { eprintln!("(no Node togeda here: the Rust frame is checked alone)"); }
    rust
}

fn plain(f: &str) -> String {
    let mut out = String::new();
    let mut it = f.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' { if it.peek() == Some(&'[') { it.next(); for x in it.by_ref() { if x.is_ascii_alphabetic() { break; } } } continue; }
        out.push(c);
    }
    out
}

#[test]
fn arrangement_frame() {
    let f = compare("arr", &[]);
    let p = plain(&f);
    assert!(p.contains("togeda · Frame · 120 BPM · 4/4"), "{p}");
    assert!(p.contains("Bass") && p.contains("Keys") && p.contains("│Intro") && p.contains("│Verse"), "{p}");
}

/// A short song's bars stretch across the window (16 columns a bar at most) with its beats on the ruler; a song too long
/// for that keeps one column a bar and scrolls.
#[test]
fn arrangement_fills_the_width() {
    // 4 bars in 100 columns: 64 columns for the bars, 16 a bar
    let p = plain(&compare("fill", &[]));
    let ruler = p.lines().find(|l| l.starts_with(" bar")).unwrap_or_default().to_string();
    assert!(ruler.starts_with(" bar       1   ·   ·   ·   2   ·   ·   ·   3   ·   ·   ·   4   ·   ·   ·"), "{p}");
    // a note starts in a column (█) and is held through the next ones (─)
    let keys = p.lines().find(|l| l.starts_with(" Keys")).unwrap_or_default();
    assert!(keys.starts_with(" Keys      █───····"), "{p}");
    // 200 bars: one column a bar, numbers every 4 bars
    let long = compare_with("fill-long", &[], &|d: &Path| { togeda(&["midi", d.to_str().unwrap(), "Keys", "--at", "199", "--bars", "2", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]); });
    let lp = plain(&long);
    assert!(lp.lines().any(|l| l.starts_with(" bar       1   5   9   13  17")), "{lp}");
}

#[test]
fn mix_and_help_and_comments_frames() {
    compare("mix", &["2"]);
    compare("mix-move", &["2", "\x1b[B", "-", "["]);
    let c = compare("talk", &["3"]);
    assert!(plain(&c).contains("Is the bass too loud?"));
    let h = compare("help", &["?"]);
    assert!(plain(&h).contains("togeda tui · keys"));
}

#[test]
fn arrangement_keys() {
    // track down, mute, scroll right and back, tab through the views
    compare("arr-keys", &["\x1b[B", "m", "\x1b[C", "\x1b[D", "\t", "\t"]);
}

#[test]
fn comment_typed_in_the_arrangement() {
    compare("typed", &["c", "hi there"]);
}

#[test]
fn notes_view() {
    // on an audio track, then a MIDI track, a bar on, back, and from the arrangement with enter
    let a = compare("notes-audio", &["4"]);
    assert!(plain(&a).contains("Pick a MIDI track"));
    let n = compare("notes-midi", &["\x1b[B", "\x1b[B", "4"]);
    assert!(plain(&n).contains("Keys"), "{}", plain(&n));
    compare("notes-bar", &["\x1b[B", "\x1b[B", "4", "\x1b[C", "\x1b[C", "\x1b[D"]);
    compare("notes-enter", &["\x1b[B", "\x1b[B", "\r"]);
    compare("notes-tab", &["\t", "\t", "\t"]);
}

#[test]
fn plugins_view() {
    let e = compare("fx-empty", &["5"]);
    assert!(plain(&e).contains("No plug-ins"));
    compare("fx-find", &["5", "a", "eq"]);
    compare("fx-find-cancel", &["5", "a", "x", "\x1b"]);
    let add = |d: &Path| add_plugin(d);
    let f = compare_with("fx-chain", &["5"], &add);
    assert!(plain(&f).contains("Test EQ"), "{}", plain(&f));
    compare_with("fx-params", &["5", "\r"], &add);
    compare_with("fx-param-down", &["5", "\r", "\x1b[B", "\x1b[B"], &add);
    compare_with("fx-param-filter", &["5", "\r", "/", "fre"], &add);
    compare_with("fx-param-filter-done", &["5", "\r", "/", "fre", "\r"], &add);
    compare_with("fx-param-back", &["5", "\r", "\x1b"], &add);
    compare_with("fx-param-value", &["5", "\r", "\r"], &add);
    compare_with("fx-bypass", &["5", " "], &add);
    compare_with("fx-track", &["5", "\x1b[C"], &add);
    compare_with("fx-mix", &["2"], &add);
}

#[test]
fn play_and_pause() {
    // the bounce is the stand-in render tool's, the player an afplay that waits
    let p = compare("play", &[" "]);
    assert!(plain(&p).contains("▶ bar 1"), "{}", plain(&p));
    let q = compare("play-pause", &[" ", " "]);
    assert!(plain(&q).contains("❚❚ bar 1"), "{}", plain(&q));
    compare("play-stop", &[" ", "s"]);
    compare("play-jump", &[" ", "\x1b[C"]);
    compare("play-jump-back", &[" ", "\x1b[C", "\x1b[D"]);
}

#[test]
fn keep_and_revert() {
    // (the commands made from here are "you"'s runs too: Keep takes the last one)
    let none = compare("keep-you", &["3", "k"]);
    assert!(plain(&none).contains("kept you: "), "{}", plain(&none));
    // a second Keep takes the one before, and a third has nothing left once every run is decided
    compare("keep-twice", &["3", "k", "k"]);
    compare_with("keep", &["3", "k"], &agent_edit);
    compare_with("revert", &["r"], &agent_edit);
}

#[test]
fn agent_edit_tint() {
    let f = compare_with("tint", &[], &agent_edit);
    assert!(f.contains("48;2;58;47;107"), "the purple ground: {f}");
    compare_with("tint-mix", &["2"], &agent_edit);
}

/// Space plays through the live player (togeda-play; here a script that answers as it does and logs what it's told),
/// S solos the track, l listens to the agent's edit, [ and ] switch Before and After, / asks Claude about the track.
#[test]
fn live_player_and_ask_here() {
    let root = scratch("live");
    let dir = project(&root, "rs");
    agent_edit(&dir);
    let bin = root.join("live-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = root.join("player.log");
    let player = bin.join("togeda-play");
    std::fs::write(&player, format!("#!/bin/sh\necho '{{\"t\":\"ready\",\"name\":\"Frame\",\"bars\":8}}'\nwhile read l; do echo \"$l\" >> '{}'; case \"$l\" in play*) echo '{{\"t\":\"pos\",\"bar\":1.5,\"playing\":true}}';; quit) exit 0;; esac; done\n", log.display())).unwrap();
    std::fs::write(bin.join("claude"), "#!/bin/sh\nexit 0\n").unwrap();
    for f in ["togeda-play", "claude"] { std::fs::set_permissions(bin.join(f), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap(); }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let f = frame_env(RS, &[], &dir, &[" ", "S", "3", "l", "[", "]", "1", "/", "too loud?", "\r"], &[("TOGEDA_PLAY", player.display().to_string()), ("PATH", path)]);
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.first(), Some(&"play 1"), "{said}");
    assert!(lines.contains(&"solo Audio 1"), "{said}");
    assert!(lines.iter().any(|l| l.starts_with("play 5")), "l plays from the edit's first bar: {said}");
    assert!(lines.iter().any(|l| l.starts_with("song ") && l.ends_with("-before.togeda")), "{said}");
    assert!(lines.contains(&"song -"), "{said}");
    assert!(plain(&f).contains("asked Claude") || plain(&f).contains("Claude answered"), "{}", plain(&f));
    let c = Command::new(RS).args(["comments", dir.to_str().unwrap()]).env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").output().unwrap();
    let c = String::from_utf8_lossy(&c.stdout);
    assert!(c.contains("too loud?") && c.contains("Audio 1"), "{c}");
}

#[test]
fn a_closed_terminal_ends_the_tui_and_its_player() {
    let root = scratch("hangup");
    let dir = project(&root, "rs");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let bin = root.join("live-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let pid_file = root.join("player.pid");
    let player = bin.join("togeda-play");
    // A player that says it's ready, keeps its pid and stays until told to quit.
    std::fs::write(&player, format!("#!/bin/sh\necho $$ > '{}'\necho '{{\"t\":\"ready\",\"name\":\"Frame\",\"bars\":8}}'\nwhile read l; do case \"$l\" in quit) exit 0;; esac; done\n", pid_file.display())).unwrap();
    std::fs::set_permissions(&player, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let (mut master, mut slave) = (0, 0);
    let ws = libc::winsize { ws_row: 30, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
    assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut::<libc::termios>() as _, &ws as *const libc::winsize as _) }, 0);
    // The terminal's side stays with the test: a tui holding it too would never see its terminal close.
    unsafe { libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC); }
    let mut c = Command::new(RS);
    c.arg("tui").arg(&dir).env("HOME", &home).env("TERM", "xterm-256color").env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_PLAY", &player).env_remove("TOGEDA_GUARD");
    unsafe {
        c.stdin(Stdio::from_raw_fd(libc::dup(slave))).stdout(Stdio::from_raw_fd(libc::dup(slave))).stderr(Stdio::from_raw_fd(libc::dup(slave)));
        // As under a runner started with nohup: a hang-up doesn't end it by itself.
        c.pre_exec(|| { libc::signal(libc::SIGHUP, libc::SIG_IGN); libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(()) });
    }
    let mut child = c.spawn().expect("spawn");
    struct EndOnDrop(i32);
    impl Drop for EndOnDrop { fn drop(&mut self) { unsafe { libc::kill(-self.0, libc::SIGKILL); } } }
    let _end = EndOnDrop(child.id() as i32);
    unsafe { libc::close(slave); }
    // The terminal's side: read everything the tui draws (a full pty would stall it) until told to close.
    let out = Arc::new(Mutex::new(Vec::<u8>::new()));
    let close = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (o2, c2) = (out.clone(), close.clone());
    let reader = std::thread::spawn(move || {
        let mut m = unsafe { std::fs::File::from_raw_fd(master) };
        while !c2.load(std::sync::atomic::Ordering::SeqCst) {
            let mut p = libc::pollfd { fd: master, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, 50) } <= 0 { continue; }
            let mut b = [0u8; 8192];
            match m.read(&mut b) { Ok(n) if n > 0 => o2.lock().unwrap().extend_from_slice(&b[..n]), _ => break }
        }
        drop(m); // the terminal window closes
    });
    let t = Instant::now();
    while !String::from_utf8_lossy(&out.lock().unwrap()).contains("Arrangement") { assert!(t.elapsed() < Duration::from_secs(30), "no first frame"); std::thread::sleep(Duration::from_millis(50)); }
    std::thread::sleep(Duration::from_millis(300));
    unsafe { libc::write(master, " ".as_ptr() as *const libc::c_void, 1); }
    let t = Instant::now();
    while !pid_file.exists() { assert!(t.elapsed() < Duration::from_secs(10), "the player never started"); std::thread::sleep(Duration::from_millis(30)); }
    std::thread::sleep(Duration::from_millis(300));
    let player_pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    close.store(true, std::sync::atomic::Ordering::SeqCst);
    reader.join().unwrap();
    let t = Instant::now();
    while child.try_wait().unwrap().is_none() { assert!(t.elapsed() < Duration::from_secs(5), "togeda tui kept running after its terminal closed"); std::thread::sleep(Duration::from_millis(30)); }
    let t = Instant::now();
    while unsafe { libc::kill(player_pid, 0) } == 0 { assert!(t.elapsed() < Duration::from_secs(3), "its togeda-play kept running"); std::thread::sleep(Duration::from_millis(30)); }
}
