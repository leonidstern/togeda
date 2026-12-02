//! The live feed for companion apps (Leo 2026-12-02, pick 5): Togeda tells the o11 app what the controller shows, as
//! the o11's Live and Bitwig scripts do, so the app's HUD and its drawn o11 follow Togeda too, and a map made in the
//! app comes back as the person's map for that plug-in. Togeda is a third DAW on the same link: the app listens on
//! 127.0.0.1:47012 (`O11_LINK_PORT` to change it), one JSON object a line (o11hq/o11 `bridge/crates/live/src/link.rs`
//! and `msg.rs`). Togeda proves it may speak there with the key the app writes for its scripts
//! (`~/.config/o11-bridge/live.key`, only the person can read it), and checks the app's proof back, so nothing else on
//! the Mac can stand in for either end. Any app can do the same: the messages are in the guide.
//!
//! Out: `hello` (with `daw` "Togeda"), `device` (the plug-in and what's on the knobs and keys), `values` (mapped
//! settings that moved), `touch`, `steps` and `bye`. In: `proof`, `hello`, `map` (the person's map for the device
//! shown), `running` (false: the o11 runs another device, so Togeda leaves its MIDI alone) and `watch` (taken, unused).
use super::core::{bars, ClipCtx, Ctx, Surface, PAGE, STEP};
use super::file::Mod;
use super::maps::{SlotMap, DEVICE_ON};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PORT: u16 = 47012;
pub const DAW: &str = "Togeda";
const SCRIPT: &str = "o11 script ";
const APP: &str = "o11 app ";

// ---------- the key and proofs ----------

pub fn hmac(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&Sha256::digest(key)); } else { k[..key.len()].copy_from_slice(key); }
    let pad = |b: u8| k.iter().map(|x| x ^ b).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 { return None; }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}
/// `what` + nonce, signed with the key, as hex.
pub fn prove(key: &[u8], what: &str, nonce: &str) -> String { hex(&hmac(key, format!("{what}{nonce}").as_bytes())) }

/// The o11 app's key file: `$XDG_CONFIG_HOME/o11-bridge/live.key`, else `~/.config/o11-bridge/live.key`.
pub fn key_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("o11-bridge").join("live.key"))
}
fn read_key(file: Option<&std::path::Path>) -> Option<Vec<u8>> { unhex(&std::fs::read_to_string(file?).ok()?).filter(|k| k.len() == 32) }

fn nonce() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = std::io::Read::read_exact(&mut f, &mut b); }
    if b == [0; 16] { b.copy_from_slice(&Sha256::digest(format!("{:?}{}", std::time::SystemTime::now(), std::process::id()))[..16]); }
    hex(&b)
}

/// The hello line, proved with `key` over `nonce`.
pub fn hello(key: &[u8], nonce: &str, version: &str) -> String {
    json!({ "t": "hello", "script": format!("togeda {version}"), "live": version, "daw": DAW, "nonce": nonce, "proof": prove(key, SCRIPT, nonce) }).to_string()
}

// ---------- what goes out ----------

/// A device as the o11 app reads it: its settings ("Device On" first, as AutoMap counts them) and what's on the
/// knobs and keys, as indexes into them.
pub fn device(id: u64, track: &str, slot_name: &str, instrument: bool, on: bool, params: &[applink::msg::Param], map: &SlotMap) -> Value {
    let mut ps = vec![json!({ "name": "Device On", "quantized": true, "min": 0.0, "max": 1.0, "items": ["Off", "On"], "enabled": true, "value": if on { 1.0 } else { 0.0 }, "text": if on { "On" } else { "Off" } })];
    ps.extend(params.iter().map(|p| {
        let max = if p.steps > 0 { p.steps as f64 } else { 1.0 };
        json!({ "name": p.name, "quantized": p.steps > 0, "min": 0.0, "max": max, "items": [], "enabled": true, "value": p.v * max, "text": p.text })
    }));
    let index = |id: &Option<String>| -> Value { match id.as_deref() { None => Value::Null, Some(DEVICE_ON) => json!(0), Some(id) => params.iter().position(|p| p.id == id).map_or(Value::Null, |i| json!(i + 1)) } };
    json!({ "t": "device", "id": id, "track": track, "name": slot_name, "kind": null, "type": if instrument { 1 } else { 2 }, "macros": null,
        "params": ps, "knobs": map.knobs.iter().map(index).collect::<Vec<_>>(), "keys": map.keys.iter().map(index).collect::<Vec<_>>(), "user": map.user })
}

/// No plug-in selected (`name` null).
pub fn no_device(id: u64, track: Option<&str>) -> Value {
    json!({ "t": "device", "id": id, "track": track, "name": null, "kind": null, "params": [], "knobs": [], "keys": [], "user": false })
}

/// The steps as the o11's HUD shows them (its `ClipSteps`); lengths in sixths of a step.
pub fn steps(s: &Surface, track: Option<&str>, clip_name: &str, c: &ClipCtx, playing: bool, tempo: f64) -> Value {
    let all = bars(c.len);
    let shown_end = ((c.len / STEP).ceil() as i64 - (s.bar * PAGE) as i64).clamp(0, PAGE as i64);
    let ctx = Ctx { device: None, clip: Some(ClipCtx { id: c.id, notes: c.notes, start: c.start, len: c.len, playhead: c.playhead }) };
    let cols = s.colours(&ctx);
    let steps: Vec<Value> = (0..PAGE).map(|k| {
        let t0 = c.start + ((s.bar * PAGE + k) as f64) * STEP;
        if k as i64 >= shown_end || cols.get(k).copied() == Some(0) { return Value::Null; }
        let ns: Vec<_> = c.notes.iter().filter(|n| !n.off && n.t >= t0 - 1e-6 && n.t < t0 + STEP - 1e-6).collect();
        if ns.is_empty() { return Value::Null; }
        let (vs, ds): (Vec<i64>, Vec<i64>) = ns.iter().map(|n| (n.v, (n.d / (STEP / 6.0)).round() as i64)).unzip();
        json!({ "pitches": ns.iter().map(|n| n.p).collect::<Vec<_>>(), "velocity": [vs.iter().min(), vs.iter().max()], "length": [ds.iter().min().map(|d| (*d).min(255)), ds.iter().max().map(|d| (*d).min(255))] })
    }).collect();
    let playhead = c.playhead.and_then(|t| { let i = ((t - c.start) / STEP).floor() as i64 - (s.bar * PAGE) as i64; (0..PAGE as i64).contains(&i).then_some(i) });
    let held = if s.holding(Mod::Shift) && s.holding(Mod::Alt) { json!("end") } else if s.holding(Mod::Tab) && s.holding(Mod::Shift) { json!("bar") } else if s.holding(Mod::Tab) { json!("shred") } else if s.holding(Mod::Ctrl) { json!("ctrl") } else if s.holding(Mod::Alt) { json!("alt") } else { Value::Null };
    json!({ "t": "steps", "on": true, "place": "clip", "track": track, "scene": null, "clip": clip_name, "colour": null, "bar": s.bar, "bars": all,
        "end": shown_end, "playing": playing, "playhead": playhead, "tempo": tempo, "held": held, "steps": steps, "focus": null })
}

// ---------- what comes in ----------

/// A line from the o11 app.
#[derive(Clone, Debug, PartialEq)]
pub enum FromApp {
    /// The person's map for the device `id` (indexes as [`device`] sent them).
    Map { id: u64, knobs: Vec<Option<usize>>, keys: Vec<Option<usize>>, user: bool },
    /// Whether the o11 runs its DAW device (None: the app doesn't know).
    Running(Option<bool>),
    Hello { automap: bool },
}

pub fn parse(line: &str) -> Option<FromApp> {
    let v: Value = serde_json::from_str(line).ok()?;
    let idx = |k: &str| -> Vec<Option<usize>> { v.get(k).and_then(Value::as_array).map(|a| a.iter().take(64).map(|x| x.as_u64().map(|i| i as usize)).collect()).unwrap_or_default() };
    match v.get("t")?.as_str()? {
        "map" => Some(FromApp::Map { id: v.get("id")?.as_u64()?, knobs: idx("knobs"), keys: idx("keys"), user: v.get("user").and_then(Value::as_bool).unwrap_or(true) }),
        "running" => Some(FromApp::Running(v.get("daw").and_then(Value::as_bool))),
        "hello" => Some(FromApp::Hello { automap: v.get("automap").and_then(Value::as_bool).unwrap_or(false) }),
        _ => None,
    }
}

/// A map from the app in ids: index 0 is the plug-in's on/off, i + 1 its parameter i.
pub fn map_ids(params: &[applink::msg::Param], knobs: &[Option<usize>], keys: &[Option<usize>]) -> SlotMap {
    let id = |i: &Option<usize>| i.and_then(|i| if i == 0 { Some(DEVICE_ON.to_string()) } else { params.get(i - 1).map(|p| p.id.clone()) });
    SlotMap { knobs: knobs.iter().map(id).collect(), keys: keys.iter().map(id).collect(), user: true }
}

// ---------- the connection ----------

/// The window's end of the link. It connects (again every 2 s while the app isn't there) on a thread of its own;
/// [`Link::send`] never waits for the app, and [`Link::take`] hands over what came in.
pub struct Link {
    out: Arc<Mutex<Option<TcpStream>>>,
    rx: Receiver<Event>,
    pub linked: bool,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Debug)]
pub enum Event { Linked, Message(FromApp), Gone }

impl Link {
    pub fn start(version: &str) -> Link {
        let port = std::env::var("O11_LINK_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT);
        Link::start_at(port, key_path(), version)
    }
    pub fn start_at(port: u16, key_file: Option<PathBuf>, version: &str) -> Link {
        let (tx, rx) = channel();
        let out = Arc::new(Mutex::new(None));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (o, s, v) = (out.clone(), stop.clone(), version.to_string());
        std::thread::Builder::new().name("o11-link".into()).spawn(move || run(port, key_file, &v, o, tx, s)).ok();
        Link { out, rx, linked: false, stop }
    }
    pub fn send(&self, v: &Value) {
        let mut g = self.out.lock().unwrap();
        let Some(s) = g.as_mut() else { return };
        let line = format!("{v}\n");
        if s.write_all(line.as_bytes()).is_err() { let _ = s.shutdown(std::net::Shutdown::Both); *g = None; }
    }
    pub fn take(&mut self) -> Vec<Event> {
        let evs: Vec<Event> = self.rx.try_iter().collect();
        for e in &evs { match e { Event::Linked => self.linked = true, Event::Gone => self.linked = false, _ => {} } }
        evs
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.send(&json!({ "t": "bye" }));
        if let Some(s) = self.out.lock().unwrap().take() { let _ = s.shutdown(std::net::Shutdown::Both); }
    }
}

fn run(port: u16, key_file: Option<PathBuf>, version: &str, out: Arc<Mutex<Option<TcpStream>>>, tx: Sender<Event>, stop: Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering::Relaxed;
    while !stop.load(Relaxed) {
        if let Some(key) = read_key(key_file.as_deref())
            && let Ok(s) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)) {
            let _ = s.set_write_timeout(Some(Duration::from_millis(200)));
            let n = nonce();
            let mut w = s.try_clone().ok();
            let ok = w.as_mut().is_some_and(|w| w.write_all(format!("{}\n", hello(&key, &n, version)).as_bytes()).is_ok());
            let mut lines = BufReader::new(s.try_clone().expect("a socket clones")).lines();
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            // The app's first line proves it knows the key too; anything else is let go.
            let proved = ok && lines.next().and_then(Result::ok).and_then(|l| serde_json::from_str::<Value>(&l).ok())
                .is_some_and(|v| v.get("t").and_then(Value::as_str) == Some("proof") && v.get("proof").and_then(Value::as_str) == Some(prove(&key, APP, &n).as_str()));
            if proved {
                let _ = s.set_read_timeout(None);
                *out.lock().unwrap() = w;
                let _ = tx.send(Event::Linked);
                for line in lines {
                    let Ok(line) = line else { break };
                    if line.len() > 4 << 20 { break; }
                    if let Some(m) = parse(&line) && tx.send(Event::Message(m)).is_err() { return; }
                    if stop.load(Relaxed) { break; }
                }
                *out.lock().unwrap() = None;
                if tx.send(Event::Gone).is_err() { return; }
            }
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        for _ in 0..20 { if stop.load(Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::file::{Controller, O11};
    use project::types::Note;
    use crate::surface::core::Layout;

    #[test]
    fn hmac_matches_rfc_4231() {
        // RFC 4231 test case 2.
        assert_eq!(hex(&hmac(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(unhex("00ff10"), Some(vec![0, 255, 16]));
        assert_eq!(unhex("0"), None);
    }

    #[test]
    fn the_hello_proves_the_key_as_the_o11_app_checks_it() {
        let key = [7u8; 32];
        let v: Value = serde_json::from_str(&hello(&key, "00112233445566778899aabbccddeeff", "1.2")).unwrap();
        assert_eq!((v["t"].as_str(), v["daw"].as_str(), v["nonce"].as_str()), (Some("hello"), Some("Togeda"), Some("00112233445566778899aabbccddeeff")));
        assert_eq!(v["proof"].as_str().unwrap(), prove(&key, "o11 script ", "00112233445566778899aabbccddeeff"));
        assert_ne!(prove(&key, SCRIPT, "a"), prove(&key, APP, "a"));
    }

    fn p(id: &str, name: &str, v: f64, steps: i64) -> applink::msg::Param { applink::msg::Param { i: 0, id: id.into(), name: name.into(), unit: String::new(), v, text: "x".into(), steps, def: None } }

    #[test]
    fn a_device_goes_out_as_the_o11_app_reads_it_and_its_map_comes_back() {
        let params = vec![p("cut", "Cutoff", 0.25, 0), p("oct", "Octave", 0.5, 4)];
        let map = SlotMap { knobs: vec![Some("oct".into()), Some("cut".into()), None], keys: vec![Some(DEVICE_ON.into())], user: false };
        let d = device(3, "Bass", "Diva", true, true, &params, &map);
        assert_eq!(d["params"].as_array().unwrap().len(), 3);
        assert_eq!((d["params"][2]["max"].as_f64(), d["params"][2]["value"].as_f64()), (Some(4.0), Some(2.0)));
        assert_eq!(d["knobs"], json!([2, 1, null]));
        assert_eq!(d["keys"], json!([0]));
        assert_eq!(d["type"], json!(1));
        let back = parse(r#"{"t":"map","id":3,"knobs":[1,null,2],"keys":[0],"ranges":[],"presses":[],"user":true}"#).unwrap();
        let FromApp::Map { id, knobs, keys, user } = back else { panic!() };
        assert_eq!((id, user), (3, true));
        let m = map_ids(&params, &knobs, &keys);
        assert_eq!((m.knobs, m.keys), (vec![Some("cut".into()), None, Some("oct".into())], vec![Some(DEVICE_ON.into())]));
        assert_eq!(parse(r#"{"t":"running","daw":false}"#), Some(FromApp::Running(Some(false))));
        assert_eq!(parse(r#"{"t":"running","daw":null}"#), Some(FromApp::Running(None)));
        assert_eq!(parse(r#"{"t":"watch","parts":[]}"#), None);
        assert_eq!(no_device(4, None)["name"], Value::Null);
    }

    #[test]
    fn steps_go_out_as_the_huds_clip_steps() {
        let mut s = Surface::new(Controller::parse(O11, None).unwrap(), "o11");
        let notes = vec![Note { id: "a".into(), p: 60, t: 240.0, d: 120.0, v: 90, lk: false, c: None, r: None, off: false, op: None }];
        let c = ClipCtx { id: "c", notes: &notes, start: 0.0, len: 3840.0 * 1.5, playhead: Some(250.0) };
        s.set_layout(Layout::Steps, &Ctx::default());
        let v = steps(&s, Some("Bass"), "Beat", &c, true, 120.0);
        assert_eq!((v["bars"].as_u64(), v["end"].as_i64(), v["playhead"].as_i64()), (Some(2), Some(16), Some(1)));
        assert_eq!(v["steps"][1], json!({ "pitches": [60], "velocity": [90, 90], "length": [3, 3] }));
        assert_eq!(v["steps"][0], Value::Null);
        s.bar = 1;
        let v = steps(&s, Some("Bass"), "Beat", &c, true, 120.0);
        assert_eq!((v["end"].as_i64(), v["playhead"].as_i64()), (Some(8), None));
    }

    #[test]
    fn the_link_speaks_to_a_stand_in_app() {
        let d = tempfile::tempdir().unwrap();
        let key = [9u8; 32];
        std::fs::create_dir_all(d.path().join("o11-bridge")).unwrap();
        std::fs::write(d.path().join("o11-bridge/live.key"), hex(&key)).unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let mut link = Link::start_at(port, Some(d.path().join("o11-bridge/live.key")), "1.0");
        let (s, _) = l.accept().unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        let h: Value = serde_json::from_str(&line).unwrap();
        let n = h["nonce"].as_str().unwrap().to_string();
        assert_eq!(h["proof"].as_str().unwrap(), prove(&key, SCRIPT, &n));
        let mut w = s.try_clone().unwrap();
        writeln!(w, "{}", json!({ "t": "proof", "proof": prove(&key, APP, &n) })).unwrap();
        writeln!(w, r#"{{"t":"running","daw":true}}"#).unwrap();
        let mut got = vec![];
        for _ in 0..50 { got.extend(link.take()); if got.len() >= 2 { break; } std::thread::sleep(Duration::from_millis(20)); }
        assert!(matches!(got[..], [Event::Linked, Event::Message(FromApp::Running(Some(true)))]), "{got:?}");
        link.send(&json!({ "t": "touch", "id": 1, "knob": 0, "on": true }));
        line.clear();
        r.read_line(&mut line).unwrap();
        assert!(line.contains("\"touch\""));
    }
}
