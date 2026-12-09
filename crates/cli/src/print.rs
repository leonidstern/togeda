//! Plug-ins printed through the headless plug-in host (togeda.ts `printPlugins`, web/scripts/headless/printChain.mjs (deleted with the web editor)):
//! every chain that plays, in the order the audio flows, each fed its input from togeda-render (with the prints made
//! before it), streamed through the host in blocks and kept as a print (a planar f32 file) for togeda-render's mix.
//! A chain's print is kept by its input's samples and everything about the chain (the print cache), so after an edit
//! only the chains that changed print again. Chains of one routing level print side by side on one connection.
use crate::host::{self, Host, Ws, NO_HOST};
use crate::json::*;
use crate::project::Open;
use crate::render::{prep_render, render_tool};
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use togeda_project::types::{Song, Track};

pub const RATE_N: usize = 48000;
const RENDER_BLOCK: usize = 4096;
/// As the page's prints.ts: reverbs and compressors already going.
pub const PREROLL: f64 = 2.0 * 48000.0;
/// Below this (-80 dBFS) a print has rung out (ringout.ts).
const SILENT: f32 = 1e-4;

/// The folder where a bounce says it wants the host (togeda.ts GATE_DIR): the sound map yields to these.
fn gate_dir() -> PathBuf { host::keep_dir().join("host-wanted") }
fn map_busy() -> PathBuf { host::keep_dir().join("host-map.busy") }
fn alive(pid: i64) -> bool {
    if pid <= 0 { return false; }
    #[cfg(unix)] { unsafe { libc::kill(pid as i32, 0) == 0 } }
    #[cfg(not(unix))] { true }
}
/// togeda.ts `askForHost`: a song's bounce about to use the host says so, and waits (up to a minute) for a sound map's current item.
pub fn ask_for_host() {
    if std::env::var_os("TOGEDA_MAPPER").is_some_and(|v| !v.is_empty()) { return; }
    let _ = std::fs::create_dir_all(gate_dir());
    let _ = std::fs::write(gate_dir().join(std::process::id().to_string()), "");
    for _ in 0..600 {
        let pid = std::fs::read_to_string(map_busy()).ok().and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        if pid == 0 || !alive(pid) { return; }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
pub fn host_done() {
    if std::env::var_os("TOGEDA_MAPPER").is_some_and(|v| !v.is_empty()) { return; }
    let _ = std::fs::remove_file(gate_dir().join(std::process::id().to_string()));
}

// ---------- one chain ----------

/// One chain to print: its slots as the page sends them for a render, its input and where its print goes.
pub struct Job {
    pub id: String,
    pub name: String,
    pub track_name: String,
    pub project: String,
    pub project_name: String,
    pub slots: Vec<J>,
    pub input: PathBuf,
    pub output: PathBuf,
    pub events: Option<PathBuf>,
    pub frames: usize,
    pub at: f64,
    pub bpm: f64,
    pub sig: (i32, i32),
}

fn jv(j: &J) -> Value { serde_json::from_str(&j.compact()).unwrap_or(Value::Null) }

/// The audio block of wire/Protocol.h: a 64-byte header and the left then right samples.
#[allow(clippy::too_many_arguments)]
pub fn block(stream: u16, epoch: i32, pos: i32, l: &[f32], r: &[f32], timeline: f64, bpm: f64, sig: (i32, i32), now_ms: f64) -> Vec<u8> {
    let frames = l.len();
    let mut b = vec![0u8; 64 + frames * 8];
    b[0] = 1; b[1] = 2;
    b[2..4].copy_from_slice(&stream.to_le_bytes());
    b[4..8].copy_from_slice(&epoch.to_le_bytes());
    b[8..12].copy_from_slice(&pos.to_le_bytes());
    b[12..16].copy_from_slice(&(frames as i32).to_le_bytes());
    b[16..20].copy_from_slice(&1i32.to_le_bytes());
    b[20..24].copy_from_slice(&sig.0.to_le_bytes());
    b[24..28].copy_from_slice(&sig.1.to_le_bytes());
    b[32..40].copy_from_slice(&timeline.to_le_bytes());
    b[40..48].copy_from_slice(&bpm.to_le_bytes());
    b[48..56].copy_from_slice(&now_ms.to_le_bytes());
    for (i, x) in l.iter().enumerate() { b[64 + i * 4..68 + i * 4].copy_from_slice(&x.to_le_bytes()); }
    for (i, x) in r.iter().enumerate() { let o = 64 + frames * 4 + i * 4; b[o..o + 4].copy_from_slice(&x.to_le_bytes()); }
    b
}

pub struct Out { pub stream: u16, pub pos: i32, pub frames: usize, pub left: Vec<f32>, pub right: Vec<f32> }
pub fn parse_out(b: &[u8]) -> Option<Out> {
    if b.len() < 64 { return None; }
    let i32_at = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let frames = i32_at(12).max(0) as usize;
    if b.len() < 64 + frames * 8 { return None; }
    let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    Some(Out { stream: u16::from_le_bytes([b[2], b[3]]), pos: i32_at(8), frames,
        left: (0..frames).map(|i| f(64 + i * 4)).collect(), right: (0..frames).map(|i| f(64 + frames * 4 + i * 4)).collect() })
}

/// A chain sent and waited for until every plug-in is loaded (printChain.mjs `openChain`); its answer (stream, latency).
fn open_chain(ws: &mut Ws, j: &Job) -> Result<Value> {
    // A bypassed slot plays nothing, so one that can't load here (not installed) doesn't stop the print.
    let bypassed: std::collections::HashSet<String> = j.slots.iter().filter(|s| s.get("bypass") == Some(&J::Bool(true)))
        .filter_map(|s| match s.get("key") { Some(J::Str(k)) => Some(k.clone()), _ => None }).collect();
    host::open_chain(ws, &j.id, &j.track_name, &j.project, &j.project_name, j.slots.iter().map(jv).collect())?;
    let chain = loop {
        let c = ws.next(&|x| (x["t"] == "chain" && x["track"] == j.id.as_str()) || x["t"] == "error", 120_000)?;
        if c["t"] == "error" {
            let m = c.get("message").filter(|m| !m.is_null()).or_else(|| c.get("code")).map_or("undefined".to_string(), |m| m.as_str().map_or(m.to_string(), String::from));
            bail!("{}'s plug-ins: {m}", j.name);
        }
        if let Some(bad) = chain_blocker(&c["slots"], &bypassed) {
            let key = bad["key"].as_str().unwrap_or("");
            let plugin = j.slots.iter().find(|s| s.get("key").is_some_and(|k| *k == J::Str(key.into()))).and_then(|s| match s.get("plugin") { Some(J::Str(p)) => Some(p.clone()), _ => None }).unwrap_or_else(|| key.to_string());
            let st = bad["status"].as_str().map_or("undefined".to_string(), String::from);
            bail!("{}: {plugin} didn't load ({st}{})", j.name, match bad.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) { Some(e) => format!(": {e}"), None => String::new() });
        }
        if chain_ready(&c["slots"], &bypassed) { break c; }
    };
    // Every plug-in or none: a host that takes fewer than it's sent never drops the rest quietly.
    let took = chain["slots"].as_array().map_or(0, Vec::len);
    if took < j.slots.len() { bail!("{}: the plug-in host took {took} of its {} plug-ins", j.name, j.slots.len()); }
    Ok(chain)
}

/// The first slot of a chain's answer that stops a print: one that didn't load and isn't bypassed.
fn chain_blocker<'v>(slots: &'v Value, bypassed: &std::collections::HashSet<String>) -> Option<&'v Value> {
    slots.as_array()?.iter().find(|x| x["status"] != "ok" && x["status"] != "loading" && !x["key"].as_str().is_some_and(|k| bypassed.contains(k)))
}
/// Every slot settled: loaded, or bypassed and done trying.
fn chain_ready(slots: &Value, bypassed: &std::collections::HashSet<String>) -> bool {
    slots.as_array().is_some_and(|a| a.iter().all(|x| x["status"] == "ok" || (x["status"] != "loading" && x["key"].as_str().is_some_and(|k| bypassed.contains(k)))))
}

struct Run<'a> {
    j: &'a Job,
    stream: u16,
    epoch: i32,
    inl: Vec<f32>,
    inr: Vec<f32>,
    ev: Vec<u8>,
    side: Option<(Vec<f32>, Vec<f32>)>,
    ei: usize,
    out: Vec<f32>,
    end: usize,
    sent: usize,
    got: usize,
    done: bool,
}

fn read_f32(b: &[u8], from: usize, n: usize) -> Vec<f32> {
    (0..n).map(|i| { let o = from + i * 4; if o + 4 <= b.len() { f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) } else { 0.0 } }).collect()
}

impl<'a> Run<'a> {
    fn new(j: &'a Job, chain: &Value) -> Result<Run<'a>> {
        let buf = std::fs::read(&j.input).map_err(|e| anyhow!("ENOENT: {}: {e}", j.input.display()))?;
        let latency = chain["latency"].as_f64().unwrap_or(0.0).max(0.0) as usize;
        let ev = j.events.as_ref().filter(|p| p.exists()).map(|p| std::fs::read(p).unwrap_or_default()).unwrap_or_default();
        Ok(Run {
            j, stream: chain["stream"].as_u64().unwrap_or(0) as u16, epoch: 1,
            inl: read_f32(&buf, 0, j.frames), inr: read_f32(&buf, j.frames * 4, j.frames), ev, ei: 0, out: vec![0.0; j.frames * 2],
            // A user device's sidechain: togeda-render writes its left and right after the track's own.
            side: (buf.len() >= j.frames * 16 && j.frames > 0).then(|| (read_f32(&buf, j.frames * 8, j.frames), read_f32(&buf, j.frames * 12, j.frames))),
            // The input goes on past the end (silence) until every frame came back: a plug-in whose latency grows while it
            // prints needs more; the cap is 10 s past the end.
            end: j.frames + latency.max(10 * RATE_N), sent: 0, got: 0, done: false,
        })
    }
    fn n_ev(&self) -> usize { self.ev.len() / 8 }
    fn ev_at(&self, i: usize) -> i32 { i32::from_le_bytes(self.ev[i * 8..i * 8 + 4].try_into().unwrap()) }
    /// Blocks out while fewer than 8 are in flight.
    fn send(&mut self, ws: &mut Ws, t0: std::time::Instant) -> Result<()> {
        let j = self.j;
        while self.sent < self.end && self.sent - self.got < 8 * RENDER_BLOCK {
            let k = RENDER_BLOCK.min(self.end - self.sent);
            let have = k.min(j.frames.saturating_sub(self.sent));
            let (mut l, mut r) = (vec![0f32; k], vec![0f32; k]);
            if have > 0 { l[..have].copy_from_slice(&self.inl[self.sent..self.sent + have]); r[..have].copy_from_slice(&self.inr[self.sent..self.sent + have]); }
            let mut b = block(self.stream, self.epoch, self.sent as i32, &l, &r, j.at + self.sent as f64, j.bpm, j.sig, t0.elapsed().as_secs_f64() * 1000.0);
            if let Some((sl, sr)) = &self.side {  // channels 4: the sidechain's left and right after the track's own
                b[1] = 4;
                for c in [sl, sr] {
                    let mut x = vec![0f32; k];
                    if have > 0 { x[..have].copy_from_slice(&c[self.sent..self.sent + have]); }
                    for v in x { b.extend_from_slice(&v.to_le_bytes()); }
                }
            }
            if self.ei < self.n_ev() && (self.ev_at(self.ei) as i64) < (self.sent + k) as i64 {
                let from = self.ei;
                while self.ei < self.n_ev() && (self.ev_at(self.ei) as i64) < (self.sent + k) as i64 && self.ei - from < 1024 { self.ei += 1; }
                let mut evs = self.ev[from * 8..self.ei * 8].to_vec();
                for x in 0..self.ei - from {
                    let f = i32::from_le_bytes(evs[x * 8..x * 8 + 4].try_into().unwrap());
                    evs[x * 8..x * 8 + 4].copy_from_slice(&(f - self.sent as i32).max(0).to_le_bytes());
                }
                b[28..32].copy_from_slice(&((self.ei - from) as i32).to_le_bytes());
                b.extend(evs);
            }
            ws.send_bin(&b)?;
            self.sent += k;
        }
        Ok(())
    }
    /// One block back. True when every frame is in.
    fn take(&mut self, r: Out) -> Result<bool> {
        let j = self.j;
        if r.pos as i64 > self.got as i64 { bail!("{}: the plug-in host skipped audio ({} to {})", j.name, self.got, r.pos); }
        let keep = (r.frames as i64).min(j.frames as i64 - r.pos as i64).max(0) as usize;
        if keep > 0 {
            let p = r.pos.max(0) as usize;
            self.out[p..p + keep].copy_from_slice(&r.left[..keep]);
            self.out[j.frames + p..j.frames + p + keep].copy_from_slice(&r.right[..keep]);
        }
        self.got = (r.pos as i64 + r.frames as i64).max(0) as usize;
        Ok(self.got >= j.frames)
    }
}

/// Chains printed side by side on one connection (printChain.mjs `printChain` for each); `done` is told as each finishes.
pub fn print_batch(ws: &mut Ws, jobs: &[&Job], done: &mut dyn FnMut(&Job)) -> Result<()> {
    let t0 = std::time::Instant::now();
    // The chains open one after another, then their audio goes through together.
    let mut runs: Vec<Run> = vec![];
    for j in jobs { let chain = open_chain(ws, j)?; runs.push(Run::new(j, &chain)?); }
    // A chain with no frames is done as soon as it is open.
    for r in runs.iter_mut() { if r.j.frames == 0 { r.done = true; } }
    let mut finished = vec![false; runs.len()];
    loop {
        for (i, r) in runs.iter_mut().enumerate() {
            if r.done && !finished[i] { finish(ws, r, done)?; finished[i] = true; }
        }
        if finished.iter().all(|f| *f) { return Ok(()); }
        for r in runs.iter_mut().filter(|r| !r.done) { r.send(ws, t0)?; }
        // The next block of any chain's stream.
        let raw = ws.next_bin(30_000).map_err(|e| if e.to_string().starts_with("timeout") { anyhow!("timeout waiting (binary)") } else { e })?;
        let Some(out) = parse_out(&raw) else { continue };
        if let Some(r) = runs.iter_mut().find(|r| r.stream == out.stream && !r.done) {
            if r.take(out)? { r.done = true; }
        }
    }
}

fn finish(ws: &mut Ws, r: &Run, done: &mut dyn FnMut(&Job)) -> Result<()> {
    let j = r.j;
    ws.send(&json!({"t": "unchain", "track": j.id}))?;
    let mut bytes = Vec::with_capacity(r.out.len() * 4);
    for x in &r.out { bytes.extend(x.to_le_bytes()); }
    std::fs::write(&j.output, bytes)?;
    let _ = std::fs::remove_file(&j.input);
    if let Some(e) = &j.events { let _ = std::fs::remove_file(e); }
    done(j);
    Ok(())
}

/// One chain on its own: printChain.mjs's whole `printChain`.
pub fn print_one(ws: &mut Ws, j: &Job) -> Result<()> { print_batch(ws, &[j], &mut |_| {}) }

// ---------- the plan of a bounce's prints ----------

pub use togeda_project::types::fx_off;
fn plays(t: &Track) -> bool { t.fx.iter().any(|s| !fx_off(t, s)) }

/// JS's own order of an object's keys: whole-number keys ascending, then the rest as they come.
pub fn js_key_order<'a>(keys: impl Iterator<Item = &'a String>) -> Vec<&'a String> {
    let idx = |k: &str| (k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() <= 10 && k.bytes().all(|c| c.is_ascii_digit()))).then(|| k.parse::<u64>().ok()).flatten().filter(|n| *n < u32::MAX as u64);
    let all: Vec<&String> = keys.collect();
    let mut ints: Vec<(u64, &String)> = all.iter().filter_map(|k| idx(k).map(|n| (n, *k))).collect();
    ints.sort_by_key(|e| e.0);
    ints.into_iter().map(|e| e.1).chain(all.iter().copied().filter(|k| idx(k).is_none())).collect()
}

/// `fxAutomation(model, node)`: the plug-in lanes a chain plays (Read, with points), per slot: each parameter's points
/// as [timeline frame, value]; slots with none are left out.
pub fn fx_automation(s: &Song, node: &str) -> Vec<(String, Vec<(String, J)>)> {
    let map = s.tempo.as_ref().expect("tempo map");
    let mut out: Vec<(String, Vec<(String, J)>)> = vec![];
    for l in s.auto_lanes.iter().filter(|l| l.node == node && l.read && !l.pts.is_empty()) {
        let Some(rest) = l.target.strip_prefix("fx:") else { continue };
        let Some(at) = rest.find(':') else { continue };
        let (slot, param) = (rest[..at].to_string(), rest[at + 1..].replace("%2F", "/").replace("%25", "%"));
        let pts = J::Arr(l.pts.iter().map(|p| J::Arr(vec![J::Num(map.frame_at(p.tick)), J::Num(js_round(p.v * 1e5) / 1e5)])).collect());
        let i = match out.iter().position(|e| e.0 == slot) { Some(i) => i, None => { out.push((slot, vec![])); out.len() - 1 } };
        match out[i].1.iter_mut().find(|e| e.0 == param) { Some(e) => e.1 = pts, None => out[i].1.push((param, pts)) }
    }
    out
}

/// The chain as the page sends it for a render (bridge render chains: every block processed).
/// `upto` (analyze --at): only the slots up to it play, each as the project has it; with its `force` the slot `upto`
/// itself plays even when it's off in the project.
pub fn slots_of(o: &Open, s: &Song, t: &Track, upto: Option<(usize, bool)>) -> Result<Vec<J>> {
    let auto = fx_automation(s, &t.id);
    t.fx.iter().enumerate().map(|(i, sl)| {
        let bypass = match upto { Some((u, force)) => i > u || ((i < u || !force) && fx_off(t, sl)), None => fx_off(t, sl) };
        let a = auto.iter().find(|e| e.0 == sl.key).map_or(J::Obj(vec![]), |e| J::Obj(e.1.clone()));
        let params = J::Obj(js_key_order(sl.params.keys()).into_iter().map(|k| (k.clone(), J::Num(sl.params[k]))).collect());
        let mut fields = vec![("key", s_(&sl.key)), ("plugin", s_(&sl.plugin)), ("bypass", J::Bool(bypass)), ("by", s_(&sl.by)), ("params", params), ("auto", a),
            ("state", crate::ops_fx::slot_state(o, sl)?.map_or(J::Null, J::Str))];
        // A device's modulation (DEV-13), as the editor sends it (chains.rs `mods_of`); left out when none.
        let mods: Vec<J> = togeda_project::edit::mod_maps(sl).into_iter().filter_map(|m| {
            let to = t.fx.iter().find(|x| x.key == m.slot)?;
            let mut f = vec![("output", s_(&m.output)), ("to", s_(&m.slot)), ("param", s_(&m.param)), ("depth", J::Num(m.depth))];
            if let Some(b) = to.params.get(&m.param) { f.push(("base", J::Num(*b))); }
            Some(obj(f))
        }).collect();
        if !mods.is_empty() { fields.push(("mods", J::Arr(mods))); }
        Ok(obj(fields))
    }).collect()
}
fn s_(t: &str) -> J { J::Str(t.into()) }

pub struct Printed { pub dir: PathBuf, pub at: f64, pub scratch: PathBuf }

/// The print cache's key: the chain's slots and range, its input's samples, and its MIDI events.
pub fn key_of(j: &Job) -> Result<String> {
    let head = J::Arr(vec![J::Arr(j.slots.clone()), n(j.frames as f64), n(j.at), n(j.bpm), n(j.sig.0 as f64), n(j.sig.1 as f64)]).compact();
    let mut h = Sha256::new();
    h.update(head.as_bytes());
    h.update(std::fs::read(&j.input)?);
    if let Some(e) = j.events.as_ref().filter(|p| p.exists()) { h.update(b"events"); h.update(std::fs::read(e)?); }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn fresh_prints() -> bool { std::env::var_os("TOGEDA_FRESH_PRINTS").is_some_and(|v| !v.is_empty()) }

/// The shared print cache keeps its newest prints up to `cache::PRINTS_MAX` (every project's together).
pub fn trim_cache(cache: &Path) { togeda_project::cache::trim(cache, togeda_project::cache::PRINTS_MAX); }

/// What happens when the Omnisphere host is taken: a warm-up stops, nothing printed (togeda.ts `HostTaken`).
#[derive(Debug)]
pub struct HostTaken;
impl std::fmt::Display for HostTaken { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("the Omnisphere host is taken") } }
impl std::error::Error for HostTaken {}

/// togeda.ts `printPlugins`: every chain that plays printed, from frame `from` to `to`; the folder of prints and the
/// frame they start at, for togeda-render's mix. `main`: Main's chain too. `only`: just these tracks' chains.
pub fn print_plugins(o: &Open, s: &Song, from: f64, to: f64, main: bool, only: Option<&[String]>, warm_up: bool) -> Result<Printed> {
    if host::host_bin().is_none() { bail!(NO_HOST); }
    // One print at a time in this process: under serve a warm-up prints beside the commands, and a bounce that comes
    // meanwhile waits its turn (togeda.ts printPlugins).
    static PRINTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = PRINTING.lock().unwrap_or_else(|e| e.into_inner());
    ask_for_host();
    let mut opened: Option<Host> = None;
    let r = print_now(o, s, from, to, main, only, warm_up, &mut opened);
    if let Some(h) = opened { h.close(); }
    host_done();
    r
}

#[allow(clippy::too_many_arguments)]
fn print_now(o: &Open, s: &Song, from: f64, to: f64, main: bool, only: Option<&[String]>, warm_up: bool, opened: &mut Option<Host>) -> Result<Printed> {
    let render = render_tool()?;
    let tmp = prep_render(o, s)?;
    let map = s.tempo.as_ref().expect("tempo map");
    let all: Vec<&Track> = s.tracks.iter().chain(s.returns.iter()).collect();
    let at = (from - PREROLL).max(0.0);
    let frames = js_round(to - at);
    let dir = tmp.join("prints");
    std::fs::create_dir_all(&dir)?;
    let order: Value = serde_json::from_str(run_render(&render, &[tmp.join("song.esn1").to_string_lossy().into(), tmp.join("sources.tsv").to_string_lossy().into(), "0".into(), "-".into(), "--order".into()])?.trim()).map_err(|e| anyhow!("{e}"))?;
    let order_list: Vec<i64> = order["order"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let levels: Option<Vec<f64>> = order["levels"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect());
    let mut jobs: Vec<(i64, &Track)> = order_list.iter().filter_map(|&i| all.get(i as usize).map(|t| (i, *t))).filter(|(_, t)| plays(t) && only.is_none_or(|ids| ids.contains(&t.id))).collect();
    if main { if let Some(m) = s.main.as_ref().filter(|m| plays(m)) { jobs.push((-1, m)); } }

    let cache = togeda_project::cache::prints();
    let fresh = fresh_prints();
    let started = std::time::Instant::now();
    let mut said = Said::default();
    // Print less P2: a print made for the whole project (a bounce, warm) is indexed by the song's snapshot and every
    // chain's slots; with nothing changed since, any range is cut from it, nothing printed.
    let whole_frames = js_round(crate::render::song_end(s) + 10.0 * RATE_N as f64);
    let whole_id = whole_id(&tmp, &jobs, o, s)?;
    let is_whole = at == 0.0 && frames == whole_frames;
    if !fresh && !is_whole {
        if let Some(keys) = whole_index(&cache, &whole_id) {
            if jobs.iter().all(|(i, _)| keys.get(i).is_some_and(|k| cache.join(format!("{k}.f32")).exists())) {
                for (i, _) in &jobs {
                    let out = dir.join(if *i < 0 { "main.f32".to_string() } else { format!("t{i}.f32") });
                    cut_print(&cache.join(format!("{}.f32", keys[i])), whole_frames as usize, at as usize, frames as usize, &out)?;
                }
                said.cut = jobs.len();
                said.tell(started);
                return Ok(Printed { dir, at, scratch: tmp });
            }
        }
    }
    let mut made: BTreeMap<i64, String> = BTreeMap::new();
    let run = uuid()[..8].to_string();
    let at_tick = map.tick_at(at);
    let (bpm, sig) = (map.bpm_at(at_tick), map.sig_at(at_tick));
    let level_of = |i: i64| if i < 0 { f64::INFINITY } else { levels.as_ref().and_then(|l| l.get(i as usize)).copied().unwrap_or(0.0) };
    let mut lvs: Vec<f64> = vec![];
    for (i, _) in &jobs { let l = level_of(*i); if !lvs.contains(&l) { lvs.push(l); } }
    lvs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let max_chains = std::env::var("TOGEDA_MAX_CHAINS").ok().and_then(|v| v.parse::<f64>().ok()).filter(|n| *n >= 1.0).map_or(8, |n| n as usize);
    const MAX_PLUGINS: usize = 192;
    let mut n_job = 0usize;
    for lv in lvs {
        let group: Vec<&(i64, &Track)> = jobs.iter().filter(|(i, _)| level_of(*i) == lv).collect();
        let (song, src) = (tmp.join("song.esn1").to_string_lossy().to_string(), tmp.join("sources.tsv").to_string_lossy().to_string());
        let mut args: Vec<String> = vec![song, src, num(frames), "-".into(), "--from".into(), num(at), "--prints".into(), dir.to_string_lossy().into(), "--prints-at".into(), num(at)];
        if group[0].0 < 0 { args.extend(["--print-input".into(), "-1".into(), dir.join("input.f32").to_string_lossy().into()]); }
        else { args.extend(["--print-inputs".into(), group.iter().map(|(i, _)| i.to_string()).collect::<Vec<_>>().join(","), dir.to_string_lossy().into()]); }
        run_render(&render, &args)?;
        let mut list: Vec<(Job, bool)> = vec![];
        for (index, t) in group.iter().map(|g| **g) {
            let nth = n_job; n_job += 1;
            let ev = (index >= 0).then(|| dir.join(format!("ev{index}.bin")));
            list.push((Job {
                id: format!("render:{run}:{nth}:{}", t.id), name: t.name.clone(), track_name: format!("{} (render)", t.name), project: o.project.clone(), project_name: o.name.clone(),
                slots: slots_of(o, s, t, None)?,
                input: dir.join(if index < 0 { "input.f32".to_string() } else { format!("in{index}.f32") }),
                output: dir.join(if index < 0 { "main.f32".to_string() } else { format!("t{index}.f32") }),
                events: ev, frames: frames as usize, at, bpm, sig: (sig.0 as i32, sig.1 as i32),
            }, t.fx.iter().any(|sl| !fx_off(t, sl) && host::takes_turns(&sl.plugin, &sl.name, &sl.vendor))));
        }
        let mut keys: Vec<Option<String>> = vec![];
        let mut queue: Vec<usize> = vec![];
        for (i, (j, _)) in list.iter().enumerate() {
            let k = if fresh { None } else { Some(key_of(j)?) };
            let hit = k.as_ref().map(|k| cache.join(format!("{k}.f32")));
            if let Some(k) = &k { made.insert(group[i].0, k.clone()); }
            keys.push(k);
            match hit.filter(|h| h.exists()) {
                Some(h) => { std::fs::copy(h, &j.output)?; said.cached += 1; }
                // Print less P1: a chain fed only silence, with no notes and no automation, plays silence.
                None if silent_in(j) && fx_automation(s, &group[i].1.id).is_empty() => {
                    std::fs::write(&j.output, vec![0u8; j.frames * 8])?;
                    // (kept like a print, so a whole-project index names only files that are there)
                    if let Some(Some(k)) = keys.last() { keep_print(&cache, k, &j.output); }
                    said.silent += 1;
                }
                None => queue.push(i),
            }
        }
        said.printed += queue.len();
        if let Some(d) = dump_dir() { for (j, _) in &list { dump_in(&d, j); } }
        if queue.is_empty() { if let Some(d) = dump_dir() { for (j, _) in &list { dump_out(&d, j, true); } } continue; }
        // The host only when a chain isn't in the print cache.
        if opened.is_none() { *opened = Some(Host::open(false)?); }
        let h = opened.as_mut().unwrap();
        if queue.iter().any(|i| list[*i].1) && !h.claim(!warm_up)? { return Err(HostTaken.into()); }
        let mut pending: std::collections::VecDeque<usize> = queue.into();
        while !pending.is_empty() {
            let (mut batch, mut busy) = (vec![], 0usize);
            while let Some(&i) = pending.front() {
                if !(batch.len() < max_chains && (batch.is_empty() || busy + list[i].0.slots.len() <= MAX_PLUGINS)) { break; }
                busy += list[i].0.slots.len().max(1);
                batch.push(i);
                pending.pop_front();
            }
            let refs: Vec<&Job> = batch.iter().map(|i| &list[*i].0).collect();
            print_batch(&mut h.ws, &refs, &mut |j| {
                if let Some(d) = dump_dir() { dump_out(&d, j, false); }
                let k = list.iter().position(|(x, _)| std::ptr::eq(x, j)).and_then(|p| keys[p].clone());
                if let Some(k) = k { keep_print(&cache, &k, &j.output); }
            })?;
        }
    }
    let _ = std::fs::remove_file(dir.join("input.f32"));
    if is_whole && !fresh && made.len() == jobs.len() { keep_whole_index(&cache, &whole_id, &made); }
    trim_cache(&cache);
    said.tell(started);
    Ok(Printed { dir, at, scratch: tmp })
}

/// Puts a print in the cache under its key whole or not at all: copied under a temporary name, then renamed, so another
/// process looking at the same time sees no file or the finished one.
pub fn keep_print(cache: &Path, key: &str, from: &Path) {
    if std::fs::create_dir_all(cache).is_err() { return; }
    let part = cache.join(format!(".{key}.{}.part", std::process::id()));
    if std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, cache.join(format!("{key}.f32")))).is_err() { let _ = std::fs::remove_file(&part); }
}

/// What a print run did, on stderr (print less P3): "prints: 2 printed, 12 from the cache, 1 silent (3.1 s)".
#[derive(Default)]
struct Said { printed: usize, cached: usize, silent: usize, cut: usize }
impl Said {
    fn tell(&self, started: std::time::Instant) {
        let mut parts = vec![];
        if self.cut > 0 { parts.push(format!("{} cut from the whole project's prints", self.cut)); }
        if self.printed > 0 || parts.is_empty() { parts.push(format!("{} printed", self.printed)); }
        if self.cached > 0 { parts.push(format!("{} from the cache", self.cached)); }
        if self.silent > 0 { parts.push(format!("{} silent, not printed", self.silent)); }
        eprintln!("prints: {} ({:.1} s)", parts.join(", "), started.elapsed().as_secs_f64());
    }
}

/// Every sample of a chain's input is silence and no MIDI event goes in.
fn silent_in(j: &Job) -> bool {
    if j.events.as_ref().is_some_and(|e| std::fs::metadata(e).is_ok_and(|m| m.len() > 0)) { return false; }
    std::fs::read(&j.input).is_ok_and(|b| b.chunks_exact(4).all(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) == 0.0))
}

/// The song as the engine plays it (snapshot and sources) and every chain's slots: the same id, the same whole prints.
fn whole_id(tmp: &Path, jobs: &[(i64, &Track)], o: &Open, s: &Song) -> Result<String> {
    let mut h = Sha256::new();
    h.update(b"whole-v1");
    for f in ["song.esn1", "sources.tsv"] { h.update(std::fs::read(tmp.join(f)).unwrap_or_default()); }
    for (i, t) in jobs {
        h.update(i.to_le_bytes());
        h.update(J::Arr(slots_of(o, s, t, None)?).compact().as_bytes());
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn whole_index(cache: &Path, id: &str) -> Option<BTreeMap<i64, String>> {
    serde_json::from_slice(&std::fs::read(cache.join("whole").join(format!("{id}.json"))).ok()?).ok()
}
fn keep_whole_index(cache: &Path, id: &str, keys: &BTreeMap<i64, String>) {
    let d = cache.join("whole");
    let _ = std::fs::create_dir_all(&d);
    if let Ok(t) = serde_json::to_vec(keys) { let _ = std::fs::write(d.join(format!("{id}.json")), t); }
    // An index whose prints were trimmed away is no use: keep the newest 200.
    let mut all: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in all.into_iter().skip(200) { let _ = std::fs::remove_file(p); }
}
/// Frames `at`..`at + frames` of a planar stereo print `whole_frames` long, as its own planar print (silence past its end).
fn cut_print(whole: &Path, whole_frames: usize, at: usize, frames: usize, out: &Path) -> Result<()> {
    let b = std::fs::read(whole)?;
    let mut o = vec![0u8; frames * 8];
    for ch in 0..2 {
        let n = frames.min(whole_frames.saturating_sub(at));
        let src = (ch * whole_frames + at) * 4;
        let dst = ch * frames * 4;
        if n > 0 && src + n * 4 <= b.len() { o[dst..dst + n * 4].copy_from_slice(&b[src..src + n * 4]); }
    }
    std::fs::write(out, o)?;
    Ok(())
}

// ---------- TOGEDA_PRINT_DUMP=<folder>: what each chain was sent and gave back, to compare two prints ----------

fn dump_dir() -> Option<PathBuf> { std::env::var_os("TOGEDA_PRINT_DUMP").filter(|v| !v.is_empty()).map(PathBuf::from) }
fn dump_name(d: &Path, j: &Job) -> PathBuf { d.join(format!("{}.txt", safe_file(&j.name))) }
fn safe_file(n: &str) -> String { n.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect() }
fn level(b: &[u8], frames: usize) -> String {
    let x: Vec<f32> = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let peak = x.iter().fold(0f32, |a, v| a.max(v.abs()));
    let rms = (x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len().max(1) as f64).sqrt();
    format!("{} frames ({} expected), peak {:.1} dBFS, rms {:.1} dBFS", x.len() / 2, frames, 20.0 * (peak as f64).max(1e-9).log10(), 20.0 * rms.max(1e-9).log10())
}
fn dump_in(d: &Path, j: &Job) {
    let _ = std::fs::create_dir_all(d);
    let slots: Vec<Value> = j.slots.iter().map(|s| {
        let mut v = jv(s);
        if let Some(st) = v.get("state").and_then(Value::as_str).map(str::to_string) {
            let h: String = Sha256::digest(st.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
            v["state"] = json!(format!("{} chars, sha256 {h}", st.len()));
        }
        v
    }).collect();
    let mut t = format!("{}\nat {} bpm {} sig {}/{}\nslots {}\n", j.name, j.at, j.bpm, j.sig.0, j.sig.1, serde_json::to_string_pretty(&slots).unwrap_or_default());
    match std::fs::read(&j.input) { Ok(b) => t += &format!("input: {}\n", level(&b, j.frames)), Err(e) => t += &format!("input: {e}\n") }
    match j.events.as_ref().map(std::fs::read) {
        Some(Ok(b)) => {
            let ev: Vec<String> = b.chunks_exact(8).map(|c| format!("{} {:02x} {} {}", i32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4], c[5], c[6])).collect();
            t += &format!("events: {} (frame status data1 data2), first 40:\n{}\n", ev.len(), ev.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
        }
        Some(Err(_)) => t += "events: no file\n",
        None => t += "events: none (not an instrument track)\n",
    }
    let _ = std::fs::write(dump_name(d, j), t);
}
fn dump_out(d: &Path, j: &Job, cached: bool) {
    let line = match std::fs::read(&j.output) { Ok(b) => format!("output{}: {}\n", if cached { " (print cache)" } else { "" }, level(&b, j.frames)), Err(e) => format!("output: {e}\n") };
    let p = dump_name(d, j);
    let _ = std::fs::write(&p, std::fs::read_to_string(&p).unwrap_or_default() + &line);
}

/// `execFileSync(tool, args)`: its stdout, or "Command failed: ..." with its stderr.
pub fn run_render(bin: &Path, args: &[String]) -> Result<String> {
    let out = std::process::Command::new(bin).args(args).output().map_err(|e| anyhow!("spawnSync {} ENOENT: {e}", bin.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("Command failed: {} {}{}", bin.display(), args.join(" "), if err.is_empty() { String::new() } else { format!("\n{err}") });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// The prints in a folder (t<i>.f32, main.f32 as -1), by track index.
pub fn read_prints(dir: &Path) -> BTreeMap<i64, Vec<f32>> {
    let mut m = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return m };
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".f32") { continue; }
        let idx = if name == "main.f32" { -1 } else { name[1..name.len() - 4].parse::<f64>().map_or(i64::MIN, |x| x as i64) };
        if idx == i64::MIN { continue; }
        if let Ok(b) = std::fs::read(e.path()) { m.insert(idx, read_f32(&b, 0, b.len() / 4)); }
    }
    m
}

/// ringout.ts: frames after `end` until every print has fallen silent (at most the tail printed).
pub fn ring_out(at: f64, frames: usize, prints: &BTreeMap<i64, Vec<f32>>, end: f64) -> f64 {
    let from = end - at;
    let mut last = from - 1.0;
    for p in prints.values() {
        let mut i = frames as f64 - 1.0;
        while i > last {
            let k = i as usize;
            if p.get(k).is_some_and(|x| x.abs() >= SILENT) || p.get(frames + k).is_some_and(|x| x.abs() >= SILENT) { last = i; break; }
            i -= 1.0;
        }
    }
    (last + 1.0 - from).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_round_trip() {
        let b = block(7, 2, 4096, &[0.5, 0.25], &[-0.5, 1.0], 12.0, 120.0, (3, 4), 1.5);
        assert_eq!(b.len(), 64 + 16);
        assert_eq!(i32::from_le_bytes(b[20..24].try_into().unwrap()), 3);
        let o = parse_out(&b).unwrap();
        assert_eq!((o.stream, o.pos, o.frames), (7, 4096, 2));
        assert_eq!(o.left, vec![0.5, 0.25]);
        assert_eq!(o.right, vec![-0.5, 1.0]);
    }
    #[test]
    fn a_range_is_cut_from_a_whole_print_channel_by_channel() {
        let d = std::env::temp_dir().join(format!("togeda-cut-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // 6 frames: left 0..6, right 10..16.
        let whole: Vec<u8> = (0..6).chain(10..16).flat_map(|v| (v as f32).to_le_bytes()).collect();
        std::fs::write(d.join("w.f32"), whole).unwrap();
        cut_print(&d.join("w.f32"), 6, 4, 3, &d.join("o.f32")).unwrap();
        let b = std::fs::read(d.join("o.f32")).unwrap();
        assert_eq!(read_f32(&b, 0, 6), vec![4.0, 5.0, 0.0, 14.0, 15.0, 0.0], "past the whole print's end is silence");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn rings_out() {
        // 100 frames printed from frame 1000; the print is loud until frame 40 of it
        let mut p = vec![0f32; 200];
        p[40] = 0.5; p[100 + 10] = 0.3;
        let m: BTreeMap<i64, Vec<f32>> = [(0, p)].into();
        assert_eq!(ring_out(1000.0, 100, &m, 1020.0), 21.0); // from = 20; last loud 40 -> 41 - 20
        assert_eq!(ring_out(1000.0, 100, &m, 1060.0), 0.0);
        assert_eq!(ring_out(1000.0, 100, &BTreeMap::new(), 1020.0), 0.0);
    }
    #[test]
    fn js_order() {
        let k: Vec<String> = ["b", "10", "2", "a", "01"].iter().map(|s| s.to_string()).collect();
        let o: Vec<&str> = js_key_order(k.iter()).into_iter().map(|s| s.as_str()).collect();
        assert_eq!(o, vec!["2", "10", "b", "a", "01"]);
    }
}

#[cfg(test)]
mod chain_tests {
    use super::*;
    #[test]
    fn a_bypassed_plug_in_that_isnt_installed_doesnt_stop_a_print() {
        let slots = json!([{"key": "a", "status": "ok"}, {"key": "b", "status": "missing"}]);
        let by: std::collections::HashSet<String> = ["b".to_string()].into();
        assert!(chain_blocker(&slots, &by).is_none());
        assert!(chain_ready(&slots, &by));
        let none = std::collections::HashSet::new();
        assert_eq!(chain_blocker(&slots, &none).unwrap()["key"], "b");
        assert!(!chain_ready(&slots, &none));
        let loading = json!([{"key": "b", "status": "loading"}]);
        assert!(!chain_ready(&loading, &by));
    }
}
