//! `togeda tui` in a pseudo-terminal (100 x 30): the Rust one and, where it runs here, the Node one (TOGEDA_NODE names
//! its togeda.mjs) are fed the same keys over the same project, and the last frame each drew is compared byte for byte.
//! Notes, Plug-ins, play and bounce are not ported (their keys say so), so the keys here keep to the other views.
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
    let p = std::env::var("TOGEDA_NODE").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/scripts/headless/togeda.mjs"));
    if !p.exists() { return None; }
    let h = scratch("probe");
    let ok = Command::new("node").arg(&p).arg("help").env("HOME", &h).env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_NO_SERVE", "1").output().is_ok_and(|o| o.status.success());
    let _ = std::fs::remove_dir_all(&h);
    ok.then_some(p)
}
fn togeda(args: &[&str]) -> String {
    let r = Command::new(RS).args(args).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_AGENT", "you").output().unwrap();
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
fn frame(cmd: &str, pre: &[String], dir: &Path, keys: &[&str]) -> String {
    let home = dir.parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (mut master, mut slave) = (0, 0);
    let ws = libc::winsize { ws_row: 30, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
    assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &ws) }, 0);
    let mut c = Command::new(cmd);
    c.args(pre).arg("tui").arg(dir).env("HOME", &home).env("TERM", "xterm-256color").env("COLORTERM", "truecolor").env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_NO_SERVE", "1").env_remove("NO_COLOR").env_remove("TOGEDA_GUARD");
    unsafe {
        c.stdin(Stdio::from_raw_fd(libc::dup(slave))).stdout(Stdio::from_raw_fd(libc::dup(slave))).stderr(Stdio::from_raw_fd(libc::dup(slave)));
        c.pre_exec(|| { libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(()) });
    }
    let mut child = c.spawn().expect("spawn");
    unsafe { libc::close(slave); }
    let out = Arc::new(Mutex::new(Vec::<u8>::new()));
    let o2 = out.clone();
    let mut m = unsafe { std::fs::File::from_raw_fd(master) };
    std::thread::spawn(move || { let mut b = [0u8; 8192]; while let Ok(n) = m.read(&mut b) { if n == 0 { break; } o2.lock().unwrap().extend_from_slice(&b[..n]); } });
    let write = |s: &str| { unsafe { libc::write(master, s.as_ptr() as *const libc::c_void, s.len()); } };
    let t = Instant::now();
    while !String::from_utf8_lossy(&out.lock().unwrap()).contains("Arrangement") { assert!(t.elapsed() < Duration::from_secs(30), "no first frame"); std::thread::sleep(Duration::from_millis(50)); }
    std::thread::sleep(Duration::from_millis(400));
    for k in keys { write(k); std::thread::sleep(Duration::from_millis(700)); }
    let all = out.lock().unwrap().clone();
    write("q");
    let t = Instant::now();
    while child.try_wait().unwrap().is_none() { if t.elapsed() > Duration::from_secs(10) { let _ = child.kill(); break; } std::thread::sleep(Duration::from_millis(30)); }
    let text = String::from_utf8_lossy(&all).to_string();
    let start = text.rfind("\x1b[?2026h").expect("a frame");
    let end = text[start..].find("\x1b[?2026l").map_or(text.len(), |e| start + e);
    text[start..end].to_string()
}

fn compare(name: &str, keys: &[&str]) -> String {
    let root = scratch(name);
    let rust = frame(RS, &[], &project(&root, "rs"), keys);
    if let Some(node) = node_cli() {
        let n = frame("node", &[node.to_string_lossy().to_string()], &project(&root, "js"), keys);
        assert_eq!(rust.replace('\x1b', "ESC"), n.replace('\x1b', "ESC"), "{name}: frames differ");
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
    assert!(p.contains("Bass") && p.contains("Keys") && p.contains("│I│Ve"), "{p}");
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
