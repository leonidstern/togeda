//! `togeda serve` and the launcher that hands commands to it (togeda.ts `serve`, client.mjs).
//!
//! A serve listens on 127.0.0.1 and runs each request, a command line as a JSON array (or `{args, cwd, env, stdin}`
//! from the launcher), one at a time as from a shell, in this process. Its guardrails (agent guardrails rec 1):
//! the key in its 0600 note must come as X-Togeda-Key, a request with an Origin or Referer (any web page) or another
//! Host (DNS rebinding) is refused with 403 before its body is read. Every other command asks first whether a serve of
//! this same binary (path and time) and settings is up and hands its command line over; with none, it starts one in
//! the background (`serve --auto --idle 30`) for the next commands and runs here meanwhile.
use crate::args::Args;
use crate::json::*;
use crate::jsonparse::parse_ordered;
use crate::util::*;
use anyhow::{bail, Result};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Commands that never go to a serve.
const LOCAL: [&str; 4] = ["serve", "watch", "tui", "play"];
/// Settings that only name the run or change what goes to the server's own log: anything else in TOGEDA_* or DAW_*
/// must match the server's, else the command runs here.
const PASSED: [&str; 11] = ["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD", "TOGEDA_GUARD", "TOGEDA_ASK", "TOGEDA_DEBUG", "TOGEDA_HOST_LOG", "TOGEDA_NO_SERVE", "TOGEDA_AUTOSERVE", "TOGEDA_SERVE_IDLE", "TOGEDA_SERVE_OWNER"];
/// The settings a launcher hands to the server with its command.
const HANDED: [&str; 5] = ["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD", "TOGEDA_GUARD", "TOGEDA_ASK"];

fn set_in_env(k: &str) -> bool { std::env::var(k).is_ok_and(|v| !v.is_empty()) }
use crate::library::home_dir as home;
fn keep_dir() -> PathBuf { home().join(".togeda") }

/// The settings a server runs with, as one string (the same on both sides).
pub fn env_key() -> String {
    let mut kv: Vec<(String, String)> = std::env::vars().filter(|(k, _)| (k.starts_with("TOGEDA_") || k.starts_with("DAW_")) && !PASSED.contains(&k.as_str())).collect();
    kv.sort();
    let text = serde_json::to_string(&kv.iter().map(|(k, v)| [k, v]).collect::<Vec<_>>()).unwrap_or_default();
    sha1_hex(text.as_bytes())[..12].to_string()
}

/// This binary: its path and modified time (what a note names, so a rebuilt binary has no live serve).
fn bundle() -> (String, f64) {
    let exe = std::env::current_exe().unwrap_or_default();
    (exe.to_string_lossy().to_string(), crate::project::stamp(&exe).0)
}

/// Where a server of this bundle says where it listens, the lock a launcher takes to start one, and its log.
fn serve_paths(bundle: &str) -> (PathBuf, PathBuf, PathBuf) {
    let base = keep_dir().join(format!("serve-{}", &sha1_hex(bundle.as_bytes())[..12]));
    let with = |e: &str| PathBuf::from(format!("{}{e}", base.display()));
    (with(".json"), with(".starting"), with(".log"))
}
fn alive(pid: i64) -> bool {
    if pid <= 0 { return false; }
    unsafe { libc::kill(pid as i32, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

struct Live { port: u16, key: String, env: Option<String> }
/// This bundle's live server, or None.
fn live_serve(b: &(String, f64)) -> Option<Live> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(serve_paths(&b.0).0).ok()?).ok()?;
    if v["bundle"].as_str() != Some(&b.0) || v["mtime"].as_f64() != Some(b.1) || !alive(v["pid"].as_i64()?) { return None; }
    // A serve without a key is from before the guardrails: run here rather than talk to it.
    Some(Live { port: v["port"].as_u64()? as u16, key: v["key"].as_str()?.to_string(), env: v["env"].as_str().map(str::to_string) })
}

/// The server's answer (exit code, text), or None to run here.
pub fn via_serve(argv: &[String]) -> Option<(i32, String)> {
    if set_in_env("TOGEDA_NO_SERVE") || argv.first().is_some_and(|c| LOCAL.contains(&c.as_str())) { return None; }
    let b = bundle();
    let s = live_serve(&b)?;
    if s.env.is_some_and(|e| e != env_key()) { return None; }
    // Connect first: stdin is read only for a server that is there, so a failed connect leaves it for the run here.
    let mut sock = TcpStream::connect(("127.0.0.1", s.port)).ok()?;
    let stdin = (wants_stdin(argv) && unsafe { libc::isatty(0) } == 0).then(|| { let mut t = String::new(); let _ = std::io::stdin().read_to_string(&mut t); t });
    let env: Vec<(&str, J)> = HANDED.iter().filter(|k| set_in_env(k)).map(|k| (*k, s_of(std::env::var(k).unwrap_or_default()))).collect();
    let mut body = vec![("args", arr(argv.iter().cloned().map(J::Str).collect())), ("cwd", s_of(std::env::current_dir().unwrap_or_default().to_string_lossy().to_string())), ("env", obj(env))];
    if let Some(t) = stdin { body.push(("stdin", J::Str(t))); }
    let body = obj(body).compact();
    // write, not shutdown: a half-closed socket can drop a long command's answer
    sock.write_all(format!("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nX-Togeda-Key: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", s.key, body.len()).as_bytes()).ok()?;
    // From here the server may have run the command (an edit saved, the answer lost): never run it a second time here.
    let lost = || Some((1, "togeda: the server's answer was lost; the command may have run: check the project before running it again".to_string()));
    let mut raw = vec![];
    if sock.read_to_end(&mut raw).is_err() { return lost(); }
    let Some(cut) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return lost() };
    let head = String::from_utf8_lossy(&raw[..cut]).to_string();
    let Some(status) = head.get(9..12).and_then(|x| x.parse::<u32>().ok()) else { return lost() };
    let header = |name: &str| head.lines().find_map(|l| l.to_lowercase().strip_prefix(name).map(|v| v.trim().to_string()));
    if header("content-length:").and_then(|v| v.parse::<usize>().ok()).is_some_and(|n| raw.len() - cut - 4 < n) { return lost(); }
    let exit = if status == 200 { 0 } else { header("x-togeda-exit:").and_then(|v| v.parse().ok()).unwrap_or(1) };
    Some((exit, String::from_utf8_lossy(&raw[cut + 4..]).to_string()))
}
fn s_of(t: String) -> J { J::Str(t) }
/// A command line that reads stdin: a literal `-`, or `batch <project>` alone (its source defaults to `-`; with
/// `--lines` or a file it reads none).
fn wants_stdin(argv: &[String]) -> bool {
    argv.iter().any(|x| x == "-") || (argv.first().is_some_and(|c| c == "batch") && { let a = Args::parse(&argv[1..]); a.pos.len() == 1 && !a.flags.contains_key("lines") })
}

/// A command that finds no server of its bundle starts one in the background (it ends after 30 idle minutes, or once
/// the binary is rebuilt) and runs here meanwhile; the next commands go through it. Not when one of another setting
/// runs, nor with TOGEDA_NO_SERVE=1 or TOGEDA_AUTOSERVE=0, nor for a command that needs no project (`device check`,
/// `test`, `blocks`: a file check would leave a server up for its idle minutes).
pub fn start_serve(argv: &[String]) {
    let Some(first) = argv.first() else { return };
    if no_project(argv) { return; }
    if set_in_env("TOGEDA_NO_SERVE") || std::env::var("TOGEDA_AUTOSERVE").is_ok_and(|v| v == "0") || LOCAL.contains(&first.as_str()) || ["help", "guide", "--help", "-h"].contains(&first.as_str()) { return; }
    let b = bundle();
    if live_serve(&b).is_some() { return; }
    let (_, starting, log) = serve_paths(&b.0);
    let _ = std::fs::create_dir_all(keep_dir());
    // One launcher starts it: the lock, unless a start 20 s ago never came up.
    if std::fs::metadata(&starting).ok().and_then(|m| m.modified().ok()).is_some_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(20))) { let _ = std::fs::remove_file(&starting); }
    let Ok(mut lock) = std::fs::OpenOptions::new().write(true).create_new(true).open(&starting) else { return };
    let _ = write!(lock, "{}", std::process::id());
    drop(lock);
    let spawned = (|| -> std::io::Result<()> {
        use std::os::unix::process::CommandExt;
        let out = std::fs::OpenOptions::new().append(true).create(true).open(&log)?;
        let mut c = std::process::Command::new(&b.0);
        c.args(["serve", "--auto", "--idle", &std::env::var("TOGEDA_SERVE_IDLE").unwrap_or_else(|_| "30".into())])
            .stdin(std::process::Stdio::null()).stdout(out.try_clone()?).stderr(out).current_dir(home()).process_group(0);
        for k in HANDED { c.env_remove(k); }
        c.spawn().map(|_| ())
    })();
    if spawned.is_err() { let _ = std::fs::remove_file(&starting); }
}

/// A command that reads a device file or prints a list, never a project.
fn no_project(argv: &[String]) -> bool {
    argv.first().is_some_and(|c| c == "device") && argv.get(1).is_some_and(|v| ["check", "test", "blocks"].contains(&v.as_str()))
}

// ---------- the server ----------

/// The process a started-by-itself serve lives for (`TOGEDA_SERVE_OWNER`, set by the Togeda app for its agents' runs).
fn owner_pid() -> Option<i64> { std::env::var("TOGEDA_SERVE_OWNER").ok().and_then(|v| v.trim().parse::<i64>().ok()).filter(|&p| p > 1) }

static SIGNALED: AtomicBool = AtomicBool::new(false);
extern "C" fn on_signal(_: libc::c_int) { SIGNALED.store(true, Ordering::SeqCst); }

struct State {
    key: String,
    port: u16,
    busy: AtomicUsize,
    stopping: AtomicBool,
    /// When the last request came or went (the idle minutes), and when the last one started.
    last_command: Mutex<Instant>,
    /// When anything last happened (a request, or a warm-up ending): a warm-up waits 300 ms after it.
    last: Mutex<Instant>,
    /// One command at a time, as from a shell.
    queue: Mutex<()>,
}

/// What a command line gave: the text (stdout, or the error's words) and its exit code.
pub struct Done { pub ok: bool, pub text: String, pub exit: i32 }

fn ct_eq(a: &[u8], b: &[u8]) -> bool { a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0 }

/// Origin or Referer (any web page), another Host (DNS rebinding) or the wrong key: refused.
fn allowed(headers: &[(String, String)], port: u16, key: &str) -> bool {
    let h = |n: &str| headers.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    if h("origin").is_some() || h("referer").is_some() { return false; }
    let host = h("host").unwrap_or("");
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") && host != "127.0.0.1" { return false; }
    ct_eq(h("x-togeda-key").unwrap_or("").as_bytes(), key.as_bytes())
}

fn reply(s: &mut TcpStream, status: &str, extra: &str, body: &str) {
    let _ = s.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: text/plain; charset=utf-8\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes());
    let _ = s.flush();
}

/// A request being served: counted busy until it is dropped (after its reply), the idle minutes counted from then.
struct Admitted<'a>(&'a State);
impl<'a> Admitted<'a> {
    fn new(st: &'a State) -> Self { st.busy.fetch_add(1, Ordering::SeqCst); *st.last_command.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now(); *st.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now(); Admitted(st) }
}
impl Drop for Admitted<'_> { fn drop(&mut self) { *self.0.last_command.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now(); *self.0.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now(); self.0.busy.fetch_sub(1, Ordering::SeqCst); } }

/// Connections served at once at most (more are dropped before a thread is made for them).
const MAX_CONNECTIONS: usize = 64;

fn handle(mut s: TcpStream, st: &State) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let t0 = Instant::now();
    let mut buf: Vec<u8> = vec![];
    let cut = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break p; }
        if buf.len() > 64 * 1024 { return; }
        // (the whole head within 10 s, not each read)
        let left = Duration::from_secs(10).saturating_sub(t0.elapsed());
        if left.is_zero() { return; }
        let _ = s.set_read_timeout(Some(left));
        let mut chunk = [0u8; 4096];
        match s.read(&mut chunk) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&chunk[..n]) }
    };
    let head = String::from_utf8_lossy(&buf[..cut]).to_string();
    let headers: Vec<(String, String)> = head.lines().skip(1).filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))).collect();
    if !allowed(&headers, st.port, &st.key) { return reply(&mut s, "403 Forbidden", "", "togeda serve: send the key from ~/.togeda/serve.json as X-Togeda-Key\n"); }
    // Admitted from here: counted before the stopping check and until its reply is written, so a stop waits for it
    // (it either runs and answers, or gets the 503).
    let _admitted = Admitted::new(st);
    if st.stopping.load(Ordering::SeqCst) { return reply(&mut s, "503 Service Unavailable", "", "togeda serve is stopping\n"); }
    let want: usize = headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    if want > 256 << 20 { return reply(&mut s, "413 Payload Too Large", "", "togeda serve: that request is too big\n"); }
    // One that keeps a request open without finishing it is cut off after 10 s, so it can't hold the serve up.
    let mut body: Vec<u8> = buf[cut + 4..].to_vec();
    while body.len() < want {
        let left = Duration::from_secs(10).saturating_sub(t0.elapsed());
        if left.is_zero() { return; }
        let _ = s.set_read_timeout(Some(left));
        let mut chunk = [0u8; 65536];
        match s.read(&mut chunk) { Ok(0) | Err(_) => return, Ok(n) => body.extend_from_slice(&chunk[..n]) }
    }
    body.truncate(want);
    if st.stopping.load(Ordering::SeqCst) { return reply(&mut s, "503 Service Unavailable", "", "togeda serve is stopping\n"); }
    let (status, text, exit) = {
        let _turn = st.queue.lock().unwrap_or_else(|e| e.into_inner());
        // (a stop that came while this waited its turn: not started, so the 503 is true)
        if st.stopping.load(Ordering::SeqCst) { drop(_turn); return reply(&mut s, "503 Service Unavailable", "", "togeda serve is stopping\n"); }
        let r = answer(&String::from_utf8_lossy(&body));
        // An edit through serve (fx add) may change what plays: those projects are looked at for a warm-up again.
        crate::kept::warm_all();
        r
    };
    if status == 200 { reply(&mut s, "200 OK", "", &format!("{text}\n")); } else { reply(&mut s, "400 Bad Request", &format!("x-togeda-exit: {exit}\r\n"), &format!("{text}\n")); }
}

/// `String(x)` of a JSON value in the argument list.
fn arg_text(x: &J) -> String {
    match x { J::Str(t) => t.clone(), J::Num(v) => num(*v), J::Bool(b) => b.to_string(), J::Null => "null".into(), J::Arr(a) => a.iter().map(|e| if matches!(e, J::Null) { String::new() } else { arg_text(e) }).collect::<Vec<_>>().join(","), J::Obj(_) => "[object Object]".into() }
}

/// Runs one request's command line: (status, text, exit).
fn answer(body: &str) -> (u16, String, i32) {
    let bad = |m: String| (400, m, 1);
    let j = if body.trim().is_empty() { J::Arr(vec![]) } else { match parse_ordered(body) { Some(j) => j, None => return bad(format!("Unexpected token in JSON: {}", body.chars().take(20).collect::<String>())) } };
    let args: Vec<String> = match &j {
        J::Arr(a) => a.iter().map(arg_text).collect(),
        J::Null => return bad("Cannot read properties of null (reading 'args')".into()),
        j => match j.get("args") { None | Some(J::Null) => vec![], Some(J::Arr(a)) => a.iter().map(arg_text).collect(), Some(_) => return bad("(j.args ?? []).map is not a function".into()) },
    };
    let given_env = j.get("env").filter(|e| matches!(e, J::Obj(_)));
    let cwd = match j.get("cwd") { Some(J::Str(c)) if !matches!(j, J::Arr(_)) => Some(c.clone()), _ => None };
    let stdin = match j.get("stdin") { Some(J::Str(t)) if !matches!(j, J::Arr(_)) => t.clone(), Some(x) if !matches!(j, J::Arr(_)) && !matches!(x, J::Null) => arg_text(x), _ => String::new() };
    // (set_var panics on a NUL: refused before anything changes)
    if given_env.is_some_and(|e| HANDED.iter().any(|k| matches!(e.get(k), Some(J::Str(v)) if v.contains('\0')))) { return bad("environment value contains a NUL character".into()); }
    // From the launcher: its folder, so relative paths mean what they did there, and its agent's name and guard.
    let was_cwd = std::env::current_dir().ok();
    let was_env: Vec<(&str, Option<String>)> = HANDED.iter().map(|k| (*k, std::env::var(k).ok())).collect();
    if let Some(c) = &cwd { if std::env::set_current_dir(c).is_err() { return bad(format!("ENOENT: no such file or directory, chdir '{}' -> '{c}'", was_cwd.as_ref().map_or(String::new(), |p| p.display().to_string()))); } }
    for k in HANDED { match given_env.and_then(|e| e.get(k)) { Some(J::Str(v)) => std::env::set_var(k, v), _ => std::env::remove_var(k) } }
    *STDIN_GIVEN.lock().unwrap() = Some(stdin);
    let d = crate::execute(args.clone());
    *STDIN_GIVEN.lock().unwrap() = None;
    if let Some(c) = was_cwd { let _ = std::env::set_current_dir(c); }
    for (k, v) in was_env { match v { Some(v) => std::env::set_var(k, v), None => std::env::remove_var(k) } }
    if d.ok { (200, d.text, 0) } else { (400, d.text, d.exit) }
}

static WARMING: AtomicBool = AtomicBool::new(false);
/// Per project, the plug-ins (by track) its last warm-up printed: it warms again only when they change.
static WARMED: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

/// A project's chains printed into the print cache; what it did is said in the server's log.
fn warm_one(file: &std::path::Path) {
    let Ok(o) = crate::project::open_with(&file.to_string_lossy(), false) else { return };
    let key = crate::render::playing_plugins(&o.ed.song(), None).join("\n");
    if key.is_empty() || crate::host::host_bin().is_none() { return; }
    if WARMED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|e| e.0 == file && e.1 == key) { return; }
    match crate::ops_render::warm_text(&o) {
        Ok(w) => {
            // (only a warm-up that printed counts: one that failed or found the host taken is tried again next time)
            if w.starts_with("warm:") {
                let mut ws = WARMED.lock().unwrap_or_else(|e| e.into_inner());
                match ws.iter_mut().find(|e| e.0 == file) { Some(e) => e.1 = key, None => ws.push((file.to_path_buf(), key)) }
            }
            println!("{}: {w}", o.name); let _ = std::io::stdout().flush();
        }
        Err(e) => eprintln!("{}: warm-up failed: {e}", o.name),
    }
}

/// `togeda serve [--port <n>] [--idle <minutes>] [--auto]`.
pub fn serve_cmd(rest: &[String]) -> Result<()> {
    let a = Args::parse(rest);
    let port: u16 = match a.flags.get("port") { Some(Some(p)) => p.trim().parse().unwrap_or(0), Some(None) => 1, None => 47870 };
    let idle_min: f64 = match a.flags.get("idle") { Some(Some(p)) => p.trim().parse().unwrap_or(f64::NAN), Some(None) => 1.0, None => 0.0 };
    let auto = a.has("auto");
    SERVING.store(true, Ordering::Relaxed);
    let b = bundle();
    let (mine, starting, _) = serve_paths(&b.0);
    let listen = |p: u16| TcpListener::bind(("127.0.0.1", p));
    let listener = match listen(port) {
        Ok(l) => l,
        Err(e) if auto && e.kind() == std::io::ErrorKind::AddrInUse => listen(0)?,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => bail!("listen EADDRINUSE: address already in use 127.0.0.1:{port}"),
        Err(e) => bail!("listen {e}"),
    };
    let at = listener.local_addr()?.port();
    let mut kb = [0u8; 24];
    getrandom::getrandom(&mut kb).map_err(|e| anyhow::anyhow!("random: {e}"))?;
    let key: String = kb.iter().map(|x| format!("{x:02x}")).collect();
    let st = Arc::new(State { key: key.clone(), port: at, busy: AtomicUsize::new(0), stopping: AtomicBool::new(false), last_command: Mutex::new(Instant::now()), last: Mutex::new(Instant::now()), queue: Mutex::new(()) });
    unsafe { libc::signal(libc::SIGTERM, on_signal as *const () as usize); libc::signal(libc::SIGINT, on_signal as *const () as usize); }
    // The bundle it runs and the settings it runs with: launchers on the same bundle and settings hand their commands over.
    let me = obj(vec![("port", n(at as f64)), ("pid", n(std::process::id() as f64)), ("bundle", s(b.0.clone())), ("mtime", n(b.1)), ("env", s(env_key())), ("auto", J::Bool(auto)), ("key", s(key.clone()))]).compact();
    // A relative plug-in host is the one in the folder serve started in: a warm-up runs beside a request that has moved
    // into its launcher's folder. (after the note's settings, which launchers compare as they were given)
    if let Ok(h) = std::env::var("TOGEDA_PLUGIN_HOST") {
        if !h.is_empty() && std::path::Path::new(&h).is_relative() { std::env::set_var("TOGEDA_PLUGIN_HOST", crate::util::resolve(&h)); }
    }
    // Readable by the person only (it holds the key); chmod too, for a note an older serve left readable.
    // (written to a new file that is 0600 from the start, then moved over the old note: the key is never in a readable file)
    let note = |f: &PathBuf| -> Result<()> {
        let tmp = PathBuf::from(format!("{}.{}.tmp", f.display(), std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let made = (|| -> std::io::Result<()> { let mut w = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?; w.write_all(me.as_bytes())?; w.flush() })();
        if let Err(e) = made { let _ = std::fs::remove_file(&tmp); return Err(e.into()); }
        std::fs::rename(&tmp, f).map_err(|e| { let _ = std::fs::remove_file(&tmp); e })?;
        Ok(())
    };
    std::fs::create_dir_all(keep_dir())?;
    for f in [keep_dir().join("serve.json"), mine.clone()] { note(&f)?; }
    let _ = std::fs::remove_file(&starting);
    println!("togeda serve on http://127.0.0.1:{at}  (curl -s 127.0.0.1:{at} -H \"X-Togeda-Key: $(node -p 'require(os.homedir()+\"/.togeda/serve.json\").key')\" -d '[\"info\",\"<project>\"]')");
    let _ = std::io::stdout().flush();
    let acc = st.clone();
    std::thread::spawn(move || {
        let open = Arc::new(AtomicUsize::new(0));
        for conn in listener.incoming().flatten() {
            if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS { open.fetch_sub(1, Ordering::SeqCst); continue; }
            let (st, open2) = (acc.clone(), open.clone());
            // (a thread that can't be made drops the connection; the accept loop goes on)
            let made = std::thread::Builder::new().spawn(move || { handle(conn, &st); open2.fetch_sub(1, Ordering::SeqCst); });
            if made.is_err() { open.fetch_sub(1, Ordering::SeqCst); }
        }
    });
    // Started under the Togeda app (an Ask Agent run): it ends when the app does, not 30 idle minutes later (Leo
    // 2026-12-07, "when quit stop running in backgroud what ever u run").
    let owner = owner_pid();
    let idle = if idle_min.is_finite() && idle_min > 0.0 { Duration::try_from_secs_f64(idle_min * 60.0).unwrap_or(Duration::MAX) } else { Duration::ZERO };
    let started = Instant::now();
    let mut next_look = started + Duration::from_secs(1);
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let busy = st.busy.load(Ordering::SeqCst);
        let mut stop = SIGNALED.load(Ordering::SeqCst);
        // An idle serve prints the plug-in chains of a project it saw (togeda.ts warmUp): once nothing ran for 300 ms, one
        // project at a time, only when its plug-ins changed since its last warm-up. TOGEDA_NO_WARM=1 leaves it out.
        if busy == 0 && !WARMING.load(Ordering::SeqCst) && !stop && crate::kept::warm_pending() && st.last.lock().unwrap_or_else(|e| e.into_inner()).elapsed() > Duration::from_millis(300) && !set_in_env("TOGEDA_NO_WARM") {
            if let Some(file) = crate::kept::next_warm() {
                WARMING.store(true, Ordering::SeqCst);
                let st2 = st.clone();
                let made = std::thread::Builder::new().spawn(move || { warm_one(&file); *st2.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now(); WARMING.store(false, Ordering::SeqCst); });
                if made.is_err() { WARMING.store(false, Ordering::SeqCst); }
            }
        }
        if Instant::now() >= next_look {
            next_look += Duration::from_secs(1);
            // A started-by-itself serve ends once no launcher can reach it: its binary was rebuilt, another serve's
            // note took its place, or no command came for its idle minutes. Only a command still running holds it.
            if auto && busy == 0 {
                let rebuilt = bundle().1 != b.1;
                let replaced = std::fs::read_to_string(&mine).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["pid"].as_i64()) != Some(std::process::id() as i64);
                if rebuilt || replaced || (!idle.is_zero() && st.last_command.lock().unwrap().elapsed() > idle) { stop = true; }
            }
            if auto && owner.is_some_and(|p| !alive(p)) { stop = true; }
        }
        if stop {
            // No new work; a request on its way gets 503; one running gets up to 3 s.
            st.stopping.store(true, Ordering::SeqCst);
            if std::fs::read_to_string(&mine).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["pid"].as_i64()) == Some(std::process::id() as i64) { let _ = std::fs::remove_file(&mine); }
            let t0 = Instant::now();
            while st.busy.load(Ordering::SeqCst) > 0 && t0.elapsed() < Duration::from_secs(3) { std::thread::sleep(Duration::from_millis(50)); }
            std::process::exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_serve_knows_when_its_owner_is_gone() {
        assert!(alive(std::process::id() as i64), "this process is there");
        let mut c = std::process::Command::new("true").spawn().unwrap();
        let gone = c.id() as i64;
        c.wait().unwrap();
        assert!(!alive(gone), "an ended process is gone");
    }

    #[test]
    fn host_and_key_checks() {
        let h = |p: &[(&str, &str)]| p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert!(allowed(&h(&[("host", "127.0.0.1:9"), ("x-togeda-key", "k")]), 9, "k"));
        assert!(allowed(&h(&[("host", "localhost:9"), ("x-togeda-key", "k")]), 9, "k"));
        assert!(!allowed(&h(&[("host", "127.0.0.1:9"), ("x-togeda-key", "j")]), 9, "k"));
        assert!(!allowed(&h(&[("host", "evil.test"), ("x-togeda-key", "k")]), 9, "k"));
        assert!(!allowed(&h(&[("host", "127.0.0.1:9"), ("x-togeda-key", "k"), ("origin", "https://x")]), 9, "k"));
        assert!(!allowed(&h(&[("host", "127.0.0.1:9"), ("x-togeda-key", "k"), ("referer", "https://x")]), 9, "k"));
    }
    #[test]
    fn argument_words() {
        assert_eq!(arg_text(&J::Num(2.0)), "2"); assert_eq!(arg_text(&J::Null), "null"); assert_eq!(arg_text(&J::Bool(true)), "true");
    }
}
