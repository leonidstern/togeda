//! `togeda serve` and `togeda watch` (the long-running commands), run through the built `togeda`. The Node CLI these
//! were ported from is deleted (2026-12-02); TOGEDA_NODE can still name an old checkout's togeda.mjs to compare
//! against, and without it the Rust checks run alone. The real tools are never needed: serve's warm-up is not ported, so no plug-in host is started.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RS: &str = env!("CARGO_BIN_EXE_togeda");

fn scratch(name: &str) -> PathBuf {
    // Tests run side by side in one process and each probes for Node: a counter keeps their folders apart (one
    // test's remove_dir_all under another's create_dir_all failed "File exists" on the Mac).
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("togeda-live-{name}-{}-{n}", std::process::id()));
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

/// The two CLIs to compare: (name, command, leading args).
fn sides() -> Vec<(&'static str, String, Vec<String>)> {
    let mut v = vec![("rust", RS.to_string(), vec![])];
    match node_cli() {
        Some(p) => v.push(("node", "node".to_string(), vec![p.to_string_lossy().to_string()])),
        None => eprintln!("(no Node togeda here: comparing nothing, checking the Rust one alone)"),
    }
    v
}

fn base(cmd: &str, pre: &[String], args: &[&str], home: &Path) -> Command {
    let mut c = Command::new(cmd);
    c.args(pre).args(args).env("HOME", home).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_NO_WARM", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TZ", "UTC").env_remove("TOGEDA_GUARD").env_remove("TOGEDA_AGENT").env_remove("TOGEDA_THREAD");
    c
}

/// A child's output, collected on threads: wait for a line to show up.
struct Proc { child: Child, out: Arc<Mutex<String>>, err: Arc<Mutex<String>>, readers: Vec<std::thread::JoinHandle<()>> }
impl Proc {
    fn start(mut c: Command) -> Proc {
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("spawn");
        let (out, err) = (Arc::new(Mutex::new(String::new())), Arc::new(Mutex::new(String::new())));
        let mut readers = vec![];
        for (mut r, to) in [(Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>, out.clone()), (Box::new(child.stderr.take().unwrap()), err.clone())] {
            // (the whole byte stream is decoded at the end: a character split across reads stays whole)
            readers.push(std::thread::spawn(move || { let mut all = vec![]; let mut b = [0u8; 4096]; while let Ok(n) = r.read(&mut b) { if n == 0 { break; } all.extend_from_slice(&b[..n]); *to.lock().unwrap() = String::from_utf8_lossy(&all).to_string(); } }));
        }
        Proc { child, out, err, readers }
    }
    fn out(&self) -> String { self.out.lock().unwrap().clone() }
    fn err(&self) -> String { self.err.lock().unwrap().clone() }
    fn wait_for(&self, f: impl Fn(&str) -> bool) -> String {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) { let o = self.out(); if f(&o) { return o; } std::thread::sleep(Duration::from_millis(30)); }
        panic!("timed out; stdout so far: {:?}, stderr: {:?}", self.out(), self.err());
    }
    fn finish(mut self) -> (Option<i32>, String, String) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) { if let Ok(Some(s)) = self.child.try_wait() { for h in std::mem::take(&mut self.readers) { let _ = h.join(); } return (s.code(), self.out(), self.err()); } std::thread::sleep(Duration::from_millis(30)); }
        let _ = self.child.kill();
        panic!("did not end; stdout: {:?}", self.out());
    }
}
impl Drop for Proc { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

/// A project made by the Rust CLI, copied once per side.
fn project(root: &Path, tag: &str) -> PathBuf {
    let dir = root.join(format!("{tag}-proj"));
    let _ = std::fs::remove_dir_all(&dir);
    let r = Command::new(RS).args(["new", dir.to_str().unwrap(), "--name", "Live"]).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "tester").output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    dir
}
fn togeda(args: &[&str]) -> (i32, String, String) {
    let r = Command::new(RS).args(args).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "tester").output().unwrap();
    (r.status.code().unwrap_or(-1), String::from_utf8_lossy(&r.stdout).to_string(), String::from_utf8_lossy(&r.stderr).to_string())
}

fn mask(t: &str, dir: &Path) -> String {
    let t = t.replace(dir.to_str().unwrap(), "<DIR>");
    // times of day: 12:34:56
    let mut out = String::new();
    let b: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let d = |k: usize| b.get(i + k).is_some_and(|c| c.is_ascii_digit());
        if d(0) && d(1) && b.get(i + 2) == Some(&':') && d(3) && d(4) && b.get(i + 5) == Some(&':') && d(6) && d(7) && !(i > 0 && b[i - 1].is_ascii_digit()) { out.push_str("<TIME>"); i += 8; } else { out.push(b[i]); i += 1; }
    }
    out
}

/// Ids and times differ run to run: uuids, `N@N` ids and numbers of ten digits or more become placeholders.
fn mask_ids(t: &str) -> String {
    let b: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let uuid = |i: usize| b.len() >= i + 36 && b[i..i + 36].iter().enumerate().all(|(k, c)| if [8, 13, 18, 23].contains(&k) { *c == '-' } else { c.is_ascii_hexdigit() });
    while i < b.len() {
        if uuid(i) { out.push_str("<UUID>"); i += 36; continue; }
        if b[i].is_ascii_digit() && !(i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() { j += 1; }
            if j < b.len() && b[j] == '@' { let mut k = j + 1; while k < b.len() && b[k].is_ascii_digit() { k += 1; } out.push_str("<ID>"); i = k; continue; }
            if j - i >= 10 { out.push_str("<N>"); i = j; continue; }
            out.extend(&b[i..j]); i = j; continue;
        }
        out.push(b[i]); i += 1;
    }
    out
}

// ---------- watch ----------

fn watch_run(side: &(&'static str, String, Vec<String>), root: &Path, extra: &[&str], edit: &[&[&str]]) -> (Option<i32>, String, String) {
    let dir = project(root, side.0);
    let home = root.join(format!("{}-home", side.0));
    std::fs::create_dir_all(&home).unwrap();
    let mut args = vec!["watch", dir.to_str().unwrap()];
    args.extend_from_slice(extra);
    let p = Proc::start(base(&side.1, &side.2, &args, &home));
    if !extra.contains(&"--once") || !extra.contains(&"--json") { std::thread::sleep(Duration::from_millis(100)); }
    // let it take its first look
    std::thread::sleep(Duration::from_millis(900));
    for e in edit {
        let mut a: Vec<String> = e.iter().map(|x| x.replace("<P>", dir.to_str().unwrap())).collect();
        a.push("--agent".into()); a.push("tester".into());
        let (code, _, err) = togeda(&a.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(code, 0, "{err}");
        std::thread::sleep(Duration::from_millis(1100));
    }
    let (code, out, err) = p.finish();
    (code, mask(&out, &dir), mask(&err, &dir))
}

#[test]
fn watch_once_matches_node() {
    let root = scratch("watch1");
    let mut seen: Vec<(Option<i32>, String, String)> = vec![];
    for side in sides() {
        let r = watch_run(&side, &root, &["--once"], &[&["mix", "<P>", "Audio 1", "--volume", "-6"]]);
        eprintln!("{}: {:?}", side.0, r);
        seen.push(r);
    }
    assert_eq!(seen[0].0, Some(0));
    assert!(seen[0].1.contains("<TIME>  tester\n  ~ "), "{:?}", seen[0]);
    assert!(seen[0].1.contains("Audio 1"), "{:?}", seen[0]);
    if seen.len() > 1 { assert_eq!(seen[0], seen[1]); }
}

#[test]
fn watch_json_and_timeout_match_node() {
    let root = scratch("watch2");
    let mut seen = vec![];
    for side in sides() {
        let r = watch_run(&side, &root, &["--json", "--once"], &[&["tempo", "<P>", "100"]]);
        eprintln!("{}: {:?}", side.0, r);
        seen.push(r);
    }
    assert!(seen[0].1.starts_with("{\"at\":\"<TIME>\",\"by\":[\"tester\"],\"runs\":["), "{:?}", seen[0]);
    if seen.len() > 1 { assert_eq!(seen[0], seen[1]); }
    let root = scratch("watch3");
    let mut seen = vec![];
    for side in sides() { seen.push(watch_run(&side, &root, &["--timeout", "1", "--json"], &[])); }
    assert_eq!(seen[0].1, "{\"ok\":true,\"timeout\":true}\n");
    if seen.len() > 1 { assert_eq!(seen[0], seen[1]); }
    let mut seen = vec![];
    for side in sides() { seen.push(watch_run(&side, &root, &["--timeout", "1"], &[])); }
    assert_eq!(seen[0].1, "watching <DIR>/rust-proj.togeda\nno change\n");
    if seen.len() > 1 { assert_eq!(seen[0].1.replace("rust-proj", "X"), seen[1].1.replace("node-proj", "X")); }
}

#[test]
fn watch_usage_matches_node() {
    let root = scratch("watch4");
    let mut seen = vec![];
    for side in sides() {
        let r = base(&side.1, &side.2, &["watch"], &root).output().unwrap();
        seen.push((r.status.code(), String::from_utf8_lossy(&r.stdout).to_string(), String::from_utf8_lossy(&r.stderr).to_string()));
        let r = base(&side.1, &side.2, &["watch", "/no/such/project", "--once"], &root).output().unwrap();
        seen.push((r.status.code(), String::from_utf8_lossy(&r.stdout).to_string(), String::from_utf8_lossy(&r.stderr).to_string()));
    }
    assert_eq!(seen[0].0, Some(1));
    assert_eq!(seen[0].2, "usage: togeda watch <project> [--once] [--timeout s] [--json] [--window]\n");
    assert_eq!(seen[1].2, "no project at /no/such/project (a project folder or a .togeda file)\n");
    if seen.len() > 2 { assert_eq!(seen[0], seen[2]); assert_eq!(seen[1], seen[3]); }
}

const EVENTS: &str = concat!(
    r#"{"t":"edit","what":"Undo Split","at":1764600000000}"#, "\n",
    r#"{"t":"select","tracks":["kick","Sub"],"range":{"from":"2","to":"4.2"},"clips":3,"at":1764600001000}"#, "\n",
    r#"{"t":"select","tracks":[],"at":1764600002000}"#, "\n",
    "\n",
    r#"{"t":"play","bar":3,"at":1764600003000}"#, "\n",
    r#"{"t":"position","bar":3.5,"at":1764600004000}"#, "\n",
    r#"{"t":"stop","bar":4,"at":1764600005000}"#, "\n",
    r#"{"t":"comment","at":1764600006000}"#, "\n",
    "not json\n",
    r#"{"b":1,"2":true,"a":[null,"é"],"1":{},"at":1764600007000,"t":"zap"}"#, "\n",
);

#[test]
fn watch_window_matches_node() {
    for json in [false, true] {
        let root = scratch(if json { "win-json" } else { "win" });
        let mut seen = vec![];
        for side in sides() {
            let dir = project(&root, side.0);
            let home = root.join(format!("{}-home", side.0));
            std::fs::create_dir_all(&home).unwrap();
            let events = dir.join(".togeda-events.jsonl");
            // older lines are skipped: it starts from the end of the file
            std::fs::write(&events, "{\"t\":\"edit\",\"what\":\"old\"}\n").unwrap();
            let mut args = vec!["watch", dir.to_str().unwrap(), "--window", "--timeout", "3"];
            if json { args.push("--json"); }
            let p = Proc::start(base(&side.1, &side.2, &args, &home));
            std::thread::sleep(Duration::from_millis(1200));
            let mut f = std::fs::OpenOptions::new().append(true).open(&events).unwrap();
            // a line in two writes: only whole lines come out
            let (a, b) = EVENTS.split_at(EVENTS.len() - 20);
            f.write_all(a.as_bytes()).unwrap(); f.flush().unwrap();
            std::thread::sleep(Duration::from_millis(400));
            f.write_all(b.as_bytes()).unwrap(); f.flush().unwrap();
            let (code, out, err) = p.finish();
            seen.push((code, mask(&out, &dir), mask(&err, &dir)));
        }
        eprintln!("{:?}", seen[0]);
        assert_eq!(seen[0].0, Some(0));
        assert_eq!(seen[0].2, "the project isn't open in the Togeda app here yet: events start when it is\n");
        let lines = seen[0].1.lines().count();
        assert_eq!(lines, 8, "{:?}", seen[0].1); // 8 lines parse (the blank and "not json" are skipped)
        if !json { assert!(seen[0].1.starts_with("<TIME>  edit: Undo Split\n<TIME>  selected: kick, Sub · 2-4.2 · 3 clips\n<TIME>  selected: nothing\n<TIME>  play from bar 3\n")); }
        if seen.len() > 1 { assert_eq!(seen[0], seen[1]); }
    }
}

#[test]
fn watch_window_once() {
    let root = scratch("win-once");
    for side in sides() {
        let dir = project(&root, side.0);
        let home = root.join(format!("{}-home", side.0));
        std::fs::create_dir_all(&home).unwrap();
        let p = Proc::start(base(&side.1, &side.2, &["watch", dir.to_str().unwrap(), "--window", "--once"], &home));
        std::thread::sleep(Duration::from_millis(1000));
        std::fs::write(dir.join(".togeda-events.jsonl"), "{\"t\":\"stop\",\"bar\":2,\"at\":1764600000000}\n{\"t\":\"play\",\"bar\":1}\n").unwrap();
        let (code, out, _) = p.finish();
        assert_eq!(code, Some(0));
        assert_eq!(mask(&out, &dir), "<TIME>  stop at bar 2\n", "{}", side.0);
    }
}

// ---------- serve ----------

struct Server { p: Proc, port: u16, key: String, home: PathBuf }
fn start_serve(side: &(&'static str, String, Vec<String>), home: &Path, extra: &[&str]) -> Server {
    std::fs::create_dir_all(home).unwrap();
    let mut args = vec!["serve", "--port", "0"];
    args.extend_from_slice(extra);
    let mut c = base(&side.1, &side.2, &args, home);
    c.env_remove("TOGEDA_NO_SERVE");
    let p = Proc::start(c);
    let first = p.wait_for(|o| o.contains('\n'));
    let line = first.lines().next().unwrap().to_string();
    let port: u16 = line.split("http://127.0.0.1:").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let note = std::fs::read_to_string(home.join(".togeda/serve.json")).expect("serve.json");
    let key = note.split("\"key\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    Server { p, port, key, home: home.to_path_buf() }
}

/// One HTTP request, raw: (status, headers lowercased, body).
fn http(port: u16, headers: &[(&str, &str)], body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut req = format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers { req.push_str(&format!("{k}: {v}\r\n")); }
    req.push_str("Connection: close\r\n\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = vec![];
    let _ = s.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status: u16 = head[9..12].parse().unwrap();
    let exit = head.to_lowercase().lines().find_map(|l| l.strip_prefix("x-togeda-exit: ").map(str::to_string)).unwrap_or_default();
    // chunked (Node): join the chunks
    let body = if head.to_lowercase().contains("transfer-encoding: chunked") {
        let (mut rest, mut out) = (body.to_string(), String::new());
        while let Some((n, after)) = rest.split_once("\r\n") { let n = usize::from_str_radix(n.trim(), 16).unwrap_or(0); if n == 0 { break; } out.push_str(&after[..n]); rest = after[n + 2..].to_string(); }
        out
    } else { body.to_string() };
    (status, exit, body)
}
fn ask(sv: &Server, body: &str) -> (u16, String, String) {
    http(sv.port, &[("Host", &format!("127.0.0.1:{}", sv.port)), ("X-Togeda-Key", &sv.key)], body)
}

#[test]
fn serve_guardrails_and_answers_match_node() {
    let root = scratch("serve");
    let mut seen: Vec<Vec<(u16, String, String)>> = vec![];
    let mut first_lines = vec![];
    for side in sides() {
        let dir = project(&root, side.0);
        let d = dir.to_str().unwrap();
        let sv = start_serve(&side, &root.join(format!("{}-home", side.0)), &[]);
        first_lines.push(sv.p.out().lines().next().unwrap().replace(&sv.port.to_string(), "<PORT>"));
        // the note is the person's alone
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(sv.home.join(".togeda/serve.json")).unwrap().permissions()) & 0o777;
        assert_eq!(mode, 0o600, "{}", side.0);
        let host = format!("127.0.0.1:{}", sv.port);
        let mut got = vec![];
        // refused before the body is read: no key, a wrong key, a page's Origin or Referer, another Host
        got.push(http(sv.port, &[("Host", &host)], "[\"help\"]"));
        got.push(http(sv.port, &[("Host", &host), ("X-Togeda-Key", "wrong")], "[\"help\"]"));
        got.push(http(sv.port, &[("Host", &host), ("X-Togeda-Key", &sv.key), ("Origin", "https://evil.test")], "[\"help\"]"));
        got.push(http(sv.port, &[("Host", &host), ("X-Togeda-Key", &sv.key), ("Referer", "https://evil.test/")], "[\"help\"]"));
        got.push(http(sv.port, &[("Host", "evil.test"), ("X-Togeda-Key", &sv.key)], "[\"help\"]"));
        got.push(http(sv.port, &[("Host", &format!("localhost:{}", sv.port)), ("X-Togeda-Key", &sv.key)], "[\"help\",\"info\"]"));
        // commands
        for b in [
            format!("[\"info\",\"{d}\"]"),
            format!("{{\"args\":[\"versions\",\"{d}\"],\"cwd\":\"/\"}}"),
            format!("[\"info\",\"{d}\",\"--json\"]"),
            "[\"info\",\"/no/such\"]".to_string(),
            "[\"info\",\"/no/such\",\"--json\"]".to_string(),
            "[\"info\"]".to_string(),
            "[\"nonsense\"]".to_string(),
            "[\"help\",\"mix\"]".to_string(),
            format!("{{\"args\":[\"batch\",\"{d}\",\"-\"],\"stdin\":\"# nothing\\nmix \\\"Audio 1\\\" --volume -3\\n\"}}"),
            format!("[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-3\"]"),
            format!("[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-4\",\"--dry-run\"]"),
            format!("{{\"args\":[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-5\"],\"env\":{{\"TOGEDA_AGENT\":\"viaserve\"}}}}"),
            format!("[\"history\",\"{d}\",\"--json\"]"),
        ] { got.push(ask(&sv, &b)); }
        // a relative path means what it did where the launcher was
        got.push(ask(&sv, &format!("{{\"args\":[\"info\",\"{}\"],\"cwd\":\"{}\"}}", dir.file_name().unwrap().to_str().unwrap(), root.display())));
        seen.push(got.into_iter().map(|(s, x, b)| (s, x, mask_ids(&mask(&b, &dir)).replace(&format!("{}-proj", side.0), "P"))).collect());
    }
    let r = &seen[0];
    assert_eq!(r[0].0, 403); assert_eq!(r[0].2, "togeda serve: send the key from ~/.togeda/serve.json as X-Togeda-Key\n");
    for (i, x) in r.iter().enumerate().take(5).skip(1) { assert_eq!(x.0, 403, "{i}"); }
    assert_eq!(r[5].0, 200);
    assert!(r[6].0 == 200 && r[6].2.contains("Live"), "{:?}", r[6]);
    assert!(r[7].0 == 200, "{:?}", r[7]);
    assert!(r[9].0 == 400 && r[9].1 == "3", "{:?}", r[9]);
    assert!(r[10].0 == 400 && r[10].2.starts_with("{\"ok\":false"), "{:?}", r[10]);
    assert_eq!(first_lines[0], "togeda serve on http://127.0.0.1:<PORT>  (curl -s 127.0.0.1:<PORT> -H \"X-Togeda-Key: $(node -p 'require(os.homedir()+\"/.togeda/serve.json\").key')\" -d '[\"info\",\"<project>\"]')");
    if seen.len() > 1 {
        assert_eq!(first_lines[0], first_lines[1]);
        assert_eq!(seen[0].len(), seen[1].len());
        for (i, (a, b)) in seen[0].iter().zip(&seen[1]).enumerate() { assert_eq!(a, b, "request {i}"); }
    }
}

#[test]
fn serve_runs_one_command_at_a_time_and_keeps_options_apart() {
    // --alt, --json and --dry-run of one request don't reach the next
    let root = scratch("serve-state");
    let side = ("rust", RS.to_string(), vec![]);
    let dir = project(&root, "rust");
    let d = dir.to_str().unwrap();
    let sv = start_serve(&side, &root.join("home"), &[]);
    let a = ask(&sv, &format!("[\"info\",\"{d}\",\"--json\"]"));
    let b = ask(&sv, &format!("[\"info\",\"{d}\"]"));
    assert!(a.2.starts_with('{') && !b.2.starts_with('{'), "{a:?} {b:?}");
    let c = ask(&sv, &format!("[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-2\",\"--dry-run\"]"));
    let e = ask(&sv, &format!("[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-2\"]"));
    assert!(c.2.contains("would change") && !e.2.contains("would change"), "{c:?} {e:?}");
    // concurrent requests are queued, each answered whole
    let port = sv.port;
    let key = sv.key.clone();
    let hs: Vec<_> = (0..6).map(|i| { let key = key.clone(); let d = d.to_string(); std::thread::spawn(move || http(port, &[("Host", &format!("127.0.0.1:{port}")), ("X-Togeda-Key", &key)], &format!("[\"mix\",\"{d}\",\"Audio 1\",\"--volume\",\"-{}\"]", 10 + i))) }).collect();
    for h in hs { assert_eq!(h.join().unwrap().0, 200); }
    let (code, out, _) = togeda(&["history", d]);
    assert_eq!(code, 0);
    assert!(out.matches("mix").count() >= 7, "{out}");
}

#[test]
fn launcher_hands_commands_to_a_serve_and_a_stopped_one_is_left_alone() {
    // (the real path: on macOS /var is /private/var, and a relative path is read from the working folder's real path)
    let root = std::fs::canonicalize(scratch("launcher")).unwrap();
    let side = ("rust", RS.to_string(), vec![]);
    let dir = project(&root, "rust");
    let d = dir.to_str().unwrap();
    let home = root.join("home");
    let sv = start_serve(&side, &home, &[]);
    let run = |args: &[&str]| { let mut c = base(RS, &[], args, &home); c.env_remove("TOGEDA_NO_SERVE"); c };
    // handed over: the answer is the same, with a relative path from another folder
    let direct = base(RS, &[], &["info", d], &home).output().unwrap();
    let mut c = run(&["info", "rust-proj"]);
    c.current_dir(&root);
    let via = c.output().unwrap();
    assert_eq!(String::from_utf8_lossy(&via.stdout), String::from_utf8_lossy(&direct.stdout));
    // a failing command: its words on stderr and its code (3: not found), as run alone
    let bad = run(&["info", "/no/such"]).output().unwrap();
    assert_eq!(bad.status.code(), Some(3));
    assert_eq!(String::from_utf8_lossy(&bad.stderr), "no project at /no/such (a project folder or a .togeda file)\n");
    let bad = run(&["info", "/no/such", "--json"]).output().unwrap();
    assert_eq!(bad.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&bad.stdout).starts_with("{\"ok\":false"));
    // a request really goes to the server: with it stopped (SIGSTOP) the launcher waits
    unsafe { libc::kill(sv.p.child.id() as i32, libc::SIGSTOP); }
    let mut waiting = run(&["info", d]).stdout(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    assert!(waiting.try_wait().unwrap().is_none(), "answered without the serve");
    unsafe { libc::kill(sv.p.child.id() as i32, libc::SIGCONT); }
    let t = Instant::now();
    while waiting.try_wait().unwrap().is_none() { assert!(t.elapsed() < Duration::from_secs(20)); std::thread::sleep(Duration::from_millis(30)); }
    let mut text = String::new();
    waiting.stdout.take().unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(text, String::from_utf8_lossy(&direct.stdout));
    // other settings (a test's): the command runs here, no hand-over
    unsafe { libc::kill(sv.p.child.id() as i32, libc::SIGSTOP); }
    let other = run(&["info", d]).env("TOGEDA_PATTERNS", "/x").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&other.stdout), String::from_utf8_lossy(&direct.stdout));
    unsafe { libc::kill(sv.p.child.id() as i32, libc::SIGCONT); }
    // a serve ends on SIGTERM and takes its note along
    unsafe { libc::kill(sv.p.child.id() as i32, libc::SIGTERM); }
    let t = Instant::now();
    let mut sv = sv;
    while sv.p.child.try_wait().unwrap().is_none() { assert!(t.elapsed() < Duration::from_secs(10), "serve didn't end"); std::thread::sleep(Duration::from_millis(30)); }
    let notes: Vec<_> = std::fs::read_dir(home.join(".togeda")).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("serve-") && n.ends_with(".json")).collect();
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn autoserve_starts_one_and_it_ends_when_idle() {
    let root = scratch("auto");
    let dir = project(&root, "rust");
    let d = dir.to_str().unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut c = Command::new(RS);
    c.args(["info", d]).env("HOME", &home).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_SERVE_IDLE", "0.03").env("TOGEDA_PLUGIN_FORMATS", "test").env_remove("TOGEDA_NO_SERVE").env_remove("TOGEDA_AUTOSERVE");
    let r = c.output().unwrap();
    assert!(r.status.success());
    // a server is up for the next commands...
    let t = Instant::now();
    let note = loop {
        let n = std::fs::read_dir(home.join(".togeda")).ok().into_iter().flatten().filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("serve-") && n.to_string_lossy().ends_with(".json")));
        if let Some(n) = n { break n; }
        assert!(t.elapsed() < Duration::from_secs(10), "no serve started");
        std::thread::sleep(Duration::from_millis(50));
    };
    let text = std::fs::read_to_string(&note).unwrap();
    assert!(text.contains("\"auto\":true"));
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&note).unwrap().permissions()) & 0o777;
    assert_eq!(mode, 0o600);
    let pid: i32 = text.split("\"pid\":").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    // ...and it ends by itself after its idle minutes (about 2 s here), taking its note
    let t = Instant::now();
    while note.exists() { assert!(t.elapsed() < Duration::from_secs(20), "the serve stayed"); std::thread::sleep(Duration::from_millis(100)); }
    std::thread::sleep(Duration::from_millis(300));
    // (it must be gone, or a zombie waiting to be reaped: a process that still runs fails the test)
    let gone = |pid: i32| unsafe { libc::kill(pid, 0) } != 0 || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.rsplit(')').next().is_some_and(|r| r.trim_start().starts_with('Z')));
    let t = Instant::now();
    while !gone(pid) { assert!(t.elapsed() < Duration::from_secs(10), "the serve's process is still running"); std::thread::sleep(Duration::from_millis(100)); }
}

#[test]
fn serve_and_tui_refuse_a_guarded_run() {
    for c in ["serve", "tui"] {
        let r = Command::new(RS).args([c, "x"]).env("TOGEDA_GUARD", "/somewhere").output().unwrap();
        assert_eq!(r.status.code(), Some(1));
        assert_eq!(String::from_utf8_lossy(&r.stderr), format!("This run was asked from a comment, so it keeps to the asked project: `togeda {c}` isn't available here.\n"));
    }
}

#[allow(dead_code)]
fn _unused(_: BufReader<std::io::Empty>) { let _ = std::io::empty().lines(); }

#[test]
fn a_section_added_inside_a_locked_section_is_refused() {
    let root = scratch("section-lock");
    let p = project(&root, "lock");
    let p = p.to_str().unwrap();
    for args in [&[p, "1", "Intro"][..], &[p, "9", "Verse"], &[p, "Verse", "lock"]] {
        let mut a = vec!["section"]; a.extend_from_slice(args);
        let (code, _, err) = togeda(&a);
        assert_eq!(code, 0, "{err}");
    }
    let (code, _, err) = togeda(&["section", p, "17", "Bridge"]);
    assert_eq!(code, 4, "a new section would end the Verse's lock at bar 16: {err}");
    let (code, list, err) = togeda(&["section", p, "list"]);
    assert_eq!(code, 0, "{err}");
    assert!(!list.contains("Bridge"), "nothing saved: {list}");
}

#[test]
fn a_lock_range_starting_before_the_first_section_is_refused() {
    let root = scratch("plan-lock-lead");
    let p = project(&root, "lead");
    let p = p.to_str().unwrap();
    let (code, _, err) = togeda(&["section", p, "5", "Verse"]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = togeda(&["plan", p, "--lock", "1-8"]);
    assert_ne!(code, 0, "bars 1-4 have no section to lock");
    assert!(err.contains("before the first section"), "{err}");
    let (code, list, err) = togeda(&["section", p, "list"]);
    assert_eq!(code, 0, "{err}");
    assert!(!list.contains("locked from Claude"), "nothing locked: {list}");
}
