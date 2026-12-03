//! The headless plug-in host (daw-bridge-headless) as togeda.ts `openHost` and client.mjs / native/tests/ws.mjs use it:
//! started on a port of its own, paired over a plain WebSocket on loopback (zero mask: the audio is all local), asked
//! with JSON messages. A small std-only WebSocket client; the pure parts (frames, base64, the one-at-a-time turn for
//! Spectrasonics plug-ins) are unit-tested, the live host can only be run where daw-bridge-headless is built.
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const NO_HOST: &str = "no plug-in host: cmake --build build-bridge --target daw-bridge-headless (docs/dev/agents.md)";

/// TOGEDA_PLUGIN_HOST, else daw-bridge-headless beside this program or in the repo's builds (togeda.ts `hostBin`).
pub fn host_bin() -> Option<PathBuf> { crate::util::find_tool("TOGEDA_PLUGIN_HOST", "daw-bridge-headless") }

/// ~/.togeda
pub fn keep_dir() -> PathBuf { std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default().join(".togeda") }

/// The Togeda app's data folder (togeda.ts `appData`).
pub fn app_data() -> PathBuf {
    if let Ok(p) = std::env::var("TOGEDA_APP_DATA") { if !p.is_empty() { return PathBuf::from(p); } }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) { return std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData").join("Local")).join("Togeda Bridge"); }
    if cfg!(target_os = "macos") { return home.join("Library").join("Application Support").join("DAW Bridge"); }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| home.join(".local").join("share")).join("daw-bridge")
}

// ---------- WebSocket ----------

pub use togeda_project::util::{b64_decode, b64_encode as base64};

/// A client frame with a zero mask (allowed: a mask only guards proxies).
pub fn frame(payload: &[u8], binary: bool) -> Vec<u8> {
    let len = payload.len();
    let mut f = vec![if binary { 0x82 } else { 0x81 }];
    if len < 126 { f.push(0x80 | len as u8); } else if len < 65536 { f.push(0x80 | 126); f.extend((len as u16).to_be_bytes()); } else { f.push(0x80 | 127); f.extend((len as u64).to_be_bytes()); }
    f.extend([0u8; 4]);
    f.extend(payload);
    f
}

/// One frame (opcode, payload) from the front of `buf`, or None while it is not all there.
pub fn parse_frame(buf: &[u8]) -> Option<(u8, Vec<u8>, usize)> {
    if buf.len() < 2 { return None; }
    let op = buf[0] & 15;
    let (mut len, mut hl) = ((buf[1] & 127) as usize, 2usize);
    if len == 126 { if buf.len() < 4 { return None; } len = u16::from_be_bytes([buf[2], buf[3]]) as usize; hl = 4; }
    else if len == 127 { if buf.len() < 10 { return None; } len = usize::try_from(u64::from_be_bytes(buf[2..10].try_into().ok()?)).ok()?; hl = 10; }
    // (a length that can't be a frame is just never complete: no overflow, no slice panic)
    let end = hl.checked_add(len)?;
    if buf.len() < end { return None; }
    Some((op, buf[hl..end].to_vec(), end))
}

/// SHA-1 (for the WebSocket handshake's accept value only).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend(((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | (!b & d), 0x5A827999u32), 20..=39 => (b ^ c ^ d, 0x6ED9EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC), _ => (b ^ c ^ d, 0xCA62C1D6) };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) { *x = x.wrapping_add(y); }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() { out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes()); }
    out
}

pub struct Ws { sock: TcpStream, buf: Vec<u8>, texts: Vec<Value>, bins: Vec<Vec<u8>>, pub closed: bool }

impl Ws {
    pub fn connect(port: u16, origin: &str) -> Result<Ws> {
        let mut sock = TcpStream::connect(("127.0.0.1", port))?;
        sock.set_nodelay(true).ok();
        // (a host that stops reading must not hold a write for ever: the command fails and closes the host)
        sock.set_write_timeout(Some(Duration::from_secs(60))).ok();
        let mut k = [0u8; 16];
        getrandom::getrandom(&mut k).map_err(|e| anyhow!("{e}"))?;
        let key = base64(&k);
        write!(sock, "GET /v1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nOrigin: {origin}\r\n\r\n")?;
        let mut head = Vec::new();
        let mut one = [0u8; 1];
        sock.set_read_timeout(Some(Duration::from_secs(10)))?;
        let by = Instant::now() + Duration::from_secs(10);
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 16384 || Instant::now() > by { bail!("the plug-in host refused: no complete answer"); }
            if sock.read(&mut one)? == 0 { bail!("the plug-in host refused: closed"); }
            head.push(one[0]);
        }
        let line = String::from_utf8_lossy(&head).lines().next().unwrap_or("").to_string();
        if !line.starts_with("HTTP/1.1 101") { bail!("the plug-in host refused: {line}"); }
        // The upgrade's answer must carry the accept value of the key sent (RFC 6455 4.2.2), as a WebSocket library checks.
        let want = base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()));
        let ok = String::from_utf8_lossy(&head).lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == want));
        if !ok { bail!("the plug-in host refused: no valid Sec-WebSocket-Accept"); }
        Ok(Ws { sock, buf: vec![], texts: vec![], bins: vec![], closed: false })
    }
    pub fn send(&mut self, v: &Value) -> Result<()> { self.sock.write_all(&frame(v.to_string().as_bytes(), false))?; Ok(()) }
    pub fn send_bin(&mut self, b: &[u8]) -> Result<()> { self.sock.write_all(&frame(b, true))?; Ok(()) }
    fn pump(&mut self, wait: Duration) -> Result<()> {
        self.sock.set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        let mut chunk = vec![0u8; 1 << 16];
        match self.sock.read(&mut chunk) {
            Ok(0) => { self.closed = true; }
            Ok(n) => self.buf.extend(&chunk[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => { self.closed = true; }
        }
        while let Some((op, p, used)) = parse_frame(&self.buf) {
            self.buf.drain(..used);
            match op {
                1 => { if let Ok(v) = serde_json::from_slice(&p) { self.texts.push(v); } }
                2 => self.bins.push(p),
                8 => self.closed = true,
                _ => {}
            }
        }
        Ok(())
    }
    /// The first message that fits (the earlier ones kept for later asks), or an error after `ms`.
    pub fn next(&mut self, pred: &dyn Fn(&Value) -> bool, ms: u64) -> Result<Value> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            if let Some(i) = self.texts.iter().position(|m| pred(m)) { return Ok(self.texts.remove(i)); }
            if self.closed { bail!("the plug-in host closed"); }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { bail!("timeout waiting"); }
            self.pump(left.min(Duration::from_millis(200)))?;
        }
    }
    pub fn next_bin(&mut self, ms: u64) -> Result<Vec<u8>> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            if !self.bins.is_empty() { return Ok(self.bins.remove(0)); }
            if self.closed { bail!("the plug-in host closed"); }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { bail!("timeout waiting (binary)"); }
            self.pump(left.min(Duration::from_millis(200)))?;
        }
    }
    /// `ws.msg(t)`: message `t` or an error.
    pub fn msg(&mut self, t: &str, ms: u64) -> Result<Value> { self.next(&|m| m["t"] == t || m["t"] == "error", ms) }
}

// ---------- one Omnisphere host at a time (hostQueue.ts) ----------

/// Plug-ins that take turns: Spectrasonics' (Omnisphere, Keyscape, Trilian, Stylus RMX).
pub fn takes_turns(plugin: &str, name: &str, vendor: &str) -> bool {
    let low = |s: &str| s.to_lowercase();
    low(vendor).contains("spectrasonics") || {
        let h = low(&format!("{name} {plugin}"));
        ["omnisphere", "keyscape", "trilian", "stylusrmx", "stylus rmx"].iter().any(|w| h.contains(w))
    }
}

fn alive(pid: i64) -> bool {
    if pid <= 0 { return false; }
    #[cfg(unix)] { let r = unsafe { libc::kill(pid as i32, 0) }; r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
    #[cfg(not(unix))] { true }
}
fn pid_in(p: &Path) -> i64 { std::fs::read_to_string(p).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0) }

/// The thread of this process that has the turn: a serve's warm-up and a request are threads of one pid, so the
/// pid in host.busy alone can't keep them apart.
static HELD: std::sync::Mutex<Option<std::thread::ThreadId>> = std::sync::Mutex::new(None);
fn held() -> std::sync::MutexGuard<'static, Option<std::thread::ThreadId>> { HELD.lock().unwrap_or_else(|e| e.into_inner()) }

/// hostQueue.ts `takeTurn` (waits for whoever has the turn; says once on stderr what it waits for; 15 minutes at most).
pub fn take_turn() -> Result<()> { take_turn_wait(true).map(|_| ()) }
/// `wait: false` gives up at once when someone else has it (warm-ups never queue): Ok(false).
pub fn take_turn_wait(wait: bool) -> Result<bool> {
    let me_t = std::thread::current().id();
    if *held() == Some(me_t) { return Ok(true); }
    let keep = keep_dir();
    let (wanted, map_busy, busy) = (keep.join("host-wanted"), keep.join("host-map.busy"), keep.join("host.busy"));
    std::fs::create_dir_all(&wanted)?;
    let me = std::process::id() as i64;
    let mine = wanted.join(me.to_string());
    std::fs::write(&mine, "")?;
    let until = Instant::now() + Duration::from_secs(15 * 60);
    let mut told = String::new();
    loop {
        let m = pid_in(&map_busy);
        let o = pid_in(&busy);
        let inner = held().is_some(); // another thread of this process has it
        let who = if inner { Some("this togeda's other work".to_string()) } else if m != 0 && m != me && alive(m) { Some(format!("the sound map (pid {m})")) } else if o != 0 && o != me && alive(o) { Some(format!("another togeda (pid {o})")) } else { None };
        match who {
            None => {
                if busy.exists() && !alive(pid_in(&busy)) { let _ = std::fs::remove_file(&busy); }
                let mut h = held();
                if h.is_some() { drop(h); std::thread::sleep(Duration::from_millis(200)); continue; }
                if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(&busy) {
                    let _ = write!(f, "{me}");
                    *h = Some(me_t);
                    if !told.is_empty() { eprintln!("the plug-in host is free: going on"); }
                    return Ok(true);
                }
                // (host.busy can't be made and nobody has it: the same deadline, not a wait for ever)
                if Instant::now() > until { let _ = std::fs::remove_file(&mine); return Err(crate::ops_project::CliError("busy", format!("the plug-in host's turn can't be taken (is {} writable?): try again later", keep.display())).into()); }
            }
            Some(w) => {
                if !wait { let _ = std::fs::remove_file(&mine); return Ok(false); }
                if w != told { eprintln!("waiting for the plug-in host: {w} has Omnisphere (one at a time)"); told = w.clone(); }
                if Instant::now() > until { let _ = std::fs::remove_file(&mine); return Err(crate::ops_project::CliError("busy", format!("the plug-in host is still taken by {w}: try again later")).into()); }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
pub fn release_turn() {
    let mut h = held();
    if *h != Some(std::thread::current().id()) { return; } // not this thread's turn to give back
    let keep = keep_dir();
    let me = std::process::id() as i64;
    if pid_in(&keep.join("host.busy")) == me { let _ = std::fs::remove_file(keep.join("host.busy")); }
    let _ = std::fs::remove_file(keep.join("host-wanted").join(me.to_string()));
    *h = None;
}

// ---------- the host process ----------

pub struct Host { pub ws: Ws, child: Child, turned: bool }

impl Host {
    /// togeda.ts `openHost`: the host started on a port of its own with this Mac's plug-in scan, paired.
    pub fn open(turn: bool) -> Result<Host> {
        let bin = host_bin().ok_or_else(|| anyhow!(NO_HOST))?;
        let turned = if turn { take_turn()?; true } else { false };
        let r = Host::start(&bin);
        match r {
            Ok(mut h) => { h.turned = turned; Ok(h) }
            Err(e) => { if turned { release_turn(); } Err(e) }
        }
    }
    fn start(bin: &Path) -> Result<Host> {
        let data = keep_dir().join("plugin-host");
        std::fs::create_dir_all(&data)?;
        // The app's scan only when it is newer than the host's own (iLok asks for a licence again otherwise).
        for f in ["vst3-cache.json", "clap-cache.json"] {
            let (src, to) = (app_data().join(f), data.join(f));
            let newer = |a: &Path, b: &Path| match (std::fs::metadata(a).and_then(|m| m.modified()), std::fs::metadata(b).and_then(|m| m.modified())) { (Ok(x), Ok(y)) => x > y, _ => false };
            if src.exists() && (!to.exists() || newer(&src, &to)) { let _ = std::fs::copy(&src, &to); }
        }
        // Only the newest 8 of our pairings stay.
        if let Ok(t) = std::fs::read_to_string(data.join("pairings.json")) {
            if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&t) {
                let mut ours: Vec<&Value> = list.iter().filter(|x| x["origin"] == "http://togeda-agent").collect();
                ours.sort_by(|a, b| b["created"].as_f64().unwrap_or(0.0).total_cmp(&a["created"].as_f64().unwrap_or(0.0)));
                if ours.len() > 8 {
                    let drop: Vec<&Value> = ours[8..].to_vec();
                    let keep: Vec<&Value> = list.iter().filter(|x| !drop.contains(x)).collect();
                    let _ = std::fs::write(data.join("pairings.json"), serde_json::to_string(&keep)?);
                }
            }
        }
        let port = { let l = TcpListener::bind(("127.0.0.1", 0))?; l.local_addr()?.port() };
        let (code, origin) = ("735193", "http://togeda-agent");
        let rt = if std::env::var("TOGEDA_PRINT_RT").as_deref() == Ok("1") { "1" } else { "background" };
        let formats = std::env::var("TOGEDA_PLUGIN_FORMATS").unwrap_or_else(|_| if cfg!(target_os = "macos") { "au,vst3,clap,test".into() } else { "vst3,clap,test".into() });
        let mut child = Command::new(bin).env("DAW_BRIDGE_RT", rt).env("DAW_BRIDGE_DATA", &data).env("DAW_BRIDGE_PORT", port.to_string())
            .env("DAW_BRIDGE_CODE", code).env("DAW_BRIDGE_ORIGINS", origin).env("DAW_BRIDGE_FORMATS", formats)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // Ready the moment it says "listening" (10 s at most).
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)].into_iter().flatten() {
            let tx = tx.clone();
            // (reads to the end of the pipe: once the host is ready nobody takes the messages, but its output still goes to the log)
            std::thread::spawn(move || { let mut p = pipe; let mut b = [0u8; 4096]; let mut tx = Some(tx); while let Ok(n) = p.read(&mut b) { if n == 0 { break; } let s = String::from_utf8_lossy(&b[..n]).to_string(); if std::env::var_os("TOGEDA_HOST_LOG").is_some() { eprint!("[host] {s}"); } if tx.as_ref().is_some_and(|t| t.send(s).is_err()) { tx = None; } } });
        }
        let mut log = String::new();
        let until = Instant::now() + Duration::from_secs(10);
        while !log.contains("listening") {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { break; }
            match rx.recv_timeout(left) { Ok(s) => log.push_str(&s), Err(_) => break }
        }
        if !log.contains("listening") {
            let _ = child.kill();
            let _ = child.wait();
            let tail: String = log.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
            bail!("the plug-in host didn't start: {tail}");
        }
        let paired = (|| -> Result<Ws> {
            let mut ws = Ws::connect(port, origin)?;
            ws.msg("hello", 10_000)?;
            ws.send(&json!({"t": "pair", "code": code, "name": "togeda"}))?;
            let p = ws.msg("paired", 15_000)?;
            if let Some(c) = p.get("code").filter(|c| !c.is_null()) { bail!("the plug-in host didn't pair: {}", c.as_str().map_or(c.to_string(), String::from)); }
            Ok(ws)
        })();
        match paired { Ok(ws) => Ok(Host { ws, child, turned: false }), Err(e) => { let _ = child.kill(); let _ = child.wait(); Err(e) } }
    }
    /// A host opened without the turn takes it later (a next print has Omnisphere); false when someone else has it and `wait` is off.
    pub fn claim(&mut self, wait: bool) -> Result<bool> {
        if self.turned { return Ok(true); }
        if !take_turn_wait(wait)? { return Ok(false); }
        self.turned = true;
        Ok(true)
    }
    pub fn close(mut self) {
        self.ws.closed = true;
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.turned { release_turn(); }
    }
}

// ---------- the chain messages the commands use ----------

/// A chain of one print or a look at parameters: sent, waited for until every plug-in is loaded (togeda.ts learnParams,
/// setParamShown, pluginPresets: they differ in their error words, so the caller gives them).
pub fn open_chain(ws: &mut Ws, id: &str, track_name: &str, project: &str, project_name: &str, slots: Vec<Value>) -> Result<()> {
    ws.send(&json!({"t": "chain", "track": id, "trackName": track_name, "project": project, "projectName": project_name, "rate": 48000, "slots": slots}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// A serve's warm-up and a request are two threads of one process: only one of them has the turn.
    #[test]
    fn two_threads_of_one_process_never_both_have_the_plug_in_hosts_turn() {
        if !super::take_turn_wait(false).unwrap() { return; } // someone on this computer has it: nothing to learn here
        let other = std::thread::spawn(|| super::take_turn_wait(false).unwrap()).join().unwrap();
        assert!(!other, "the other thread waits its turn");
        assert!(super::take_turn_wait(false).unwrap(), "the holder takes it again");
        std::thread::spawn(super::release_turn).join().unwrap(); // not the holder: gives nothing back
        assert!(!std::thread::spawn(|| super::take_turn_wait(false).unwrap()).join().unwrap());
        super::release_turn();
    }
    use super::*;
    #[test]
    fn base64_and_frames() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"ab"), "YWI=");
        let f = frame(b"{\"t\":1}", false);
        assert_eq!(&f[..2], &[0x81, 0x80 | 7]);
        assert_eq!(&f[2..6], &[0; 4]);
        let big = frame(&vec![7u8; 70_000], true);
        assert_eq!(big[1], 0x80 | 127);
        // server frames carry no mask
        let mut s = vec![0x81, 3]; s.extend(b"abc");
        assert_eq!(parse_frame(&s), Some((1, b"abc".to_vec(), 5)));
        assert_eq!(parse_frame(&s[..4]), None);
        let mut m = vec![0x82, 126, 1, 0]; m.extend(vec![0u8; 256]);
        assert_eq!(parse_frame(&m).map(|x| x.2), Some(260));
    }
    #[test]
    fn handshake_accept() {
        // RFC 6455's example: key dGhlIHNhbXBsZSBub25jZQ== gives s3pPLMBiTxaQ9kYGzzhZRbK+xOo=
        assert_eq!(base64(&sha1(b"dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11")), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }
    #[test]
    fn turns() {
        assert!(takes_turns("AU:aumu:Ambr:GOSW", "Omnisphere", "Spectrasonics"));
        assert!(takes_turns("x", "Stylus RMX", ""));
        assert!(!takes_turns("AU:aufx:dely:appl", "AUDelay", "Apple"));
    }
}
