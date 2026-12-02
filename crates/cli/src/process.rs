//! `process` (togeda.ts, Render with Plug-in): the clips' audio as it plays now, with 2 s handles, through one plug-in, as a
//! new step on top of the clip's `pv` (the original kept). Clips cut or copied from one recording are processed together.
use crate::args::Args;
use crate::hits::{audio_paths, pcm_of};
use crate::host::{takes_turns, Host};
use crate::json::*;
use crate::ops_core::{add_audio, Op, Out};
use crate::ops_fx::{find_plugin, is_instrument, slot, slot_state};
use crate::print::{fresh_prints, js_key_order, print_one, Job};
use crate::project::Open;
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use togeda_project::types::Clip;

const RATE: f64 = 48000.0;
const MAX_FX_STATE: usize = 240000;

pub const OPS_PROCESS: &[Op] = &[
    Op { name: "process", usage: "process <project> <#clip…> (<plug-in> [--param <id>=<0-1>…] | --like <track>/<n>)", write: true,
        help: "Render with Plug-in (Pro Tools' AudioSuite, Clip FX): the clips' audio as it plays now, with 2 s handles, through one plug-in, as a new step on top (the original kept; the window's Clip FX card changes or removes it); a plug-in by name with its default settings and --param values, or --like a track's plug-in with its settings; clips cut or copied from one recording are processed together; Mac with the plug-in host", run: process },
];

/// bwf.ts `bextChunk` for a 32-bit float stamp: the chunk with its 8-byte header, even-sized.
fn bext_chunk(at: f64, description: &str, channels: usize) -> Vec<u8> {
    let history = format!("A=PCM_FLOAT,F=48000,W=32,M={},T=Togeda\r\n", if channels == 1 { "mono" } else if channels == 2 { "stereo" } else { "multi" });
    let size = 602 + history.len() + (history.len() % 2);
    let mut out = vec![0u8; 8 + size];
    // Cut at a whole character, as the Node writer does.
    let ascii = |out: &mut Vec<u8>, at: usize, text: &str, max: usize| {
        let b = text.as_bytes();
        let mut n = b.len().min(max);
        while n > 0 && n < b.len() && (b[n] & 0xc0) == 0x80 { n -= 1; }
        out[at..at + n].copy_from_slice(&b[..n]);
    };
    // (TOGEDA_PARITY_NOW: epoch seconds, set by parity/run.mjs so both CLIs write the same time stamp)
    let secs = std::env::var("TOGEDA_PARITY_NOW").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or_else(|| (now_ms() / 1000.0).floor()) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    ascii(&mut out, 0, "bext", 4);
    out[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    ascii(&mut out, 8, description, 256);
    ascii(&mut out, 8 + 256, "Togeda", 32);
    ascii(&mut out, 8 + 320, &format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday), 10);
    ascii(&mut out, 8 + 330, &format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec), 8);
    let rf = js_round((at * RATE).max(0.0)).max(0.0);
    out[8 + 338..8 + 342].copy_from_slice(&((rf % 4294967296.0) as u32).to_le_bytes());
    out[8 + 342..8 + 346].copy_from_slice(&((rf / 4294967296.0).floor() as u32).to_le_bytes());
    out[8 + 346..8 + 348].copy_from_slice(&1u16.to_le_bytes());
    ascii(&mut out, 8 + 602, &history, history.len());
    out
}

/// togeda.ts `floatWav`: 32-bit float at 48 kHz with `chunk` before the data.
fn float_wav(chs: &[Vec<f32>], chunk: &[u8]) -> Vec<u8> {
    let (k, n) = (chs.len(), chs[0].len());
    let data = n * 4 * k;
    let mut b = Vec::with_capacity(44 + chunk.len() + data);
    b.extend(b"RIFF"); b.extend(((4 + 24 + chunk.len() + 8 + data) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend((k as u16).to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend((48000u32 * 4 * k as u32).to_le_bytes()); b.extend((4 * k as u16).to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(chunk);
    b.extend(b"data"); b.extend((data as u32).to_le_bytes());
    for i in 0..n { for c in chs { b.extend(c[i].to_le_bytes()); } }
    b
}

/// model.ts `startSeconds`: seconds since midnight at the project's start (a BWF time stamp's clock).
fn start_seconds(s: &togeda_project::types::Song) -> Result<f64> {
    // timecode.ts nearestRate: the listed rate nearest to `want`
    let nearest = |want: f64| {
        let rates = [24000.0 / 1001.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 50.0, 60000.0 / 1001.0, 60.0];
        let mut best = 24.0;
        for r in rates { if (r - want).abs() < (best - want).abs() - 1e-9 { best = r; } }
        best
    };
    let (frames, fps) = if let Some(v) = &s.picture.video {
        // With a picture: its first frame's timecode, less where it plays in the project (model.ts startTc).
        let fps = s.picture.rate.as_ref().and_then(Value::as_array).and_then(|r| r.first()).and_then(Value::as_f64).map_or(24000.0 / 1001.0, nearest);
        (v.get("tc").and_then(Value::as_f64).unwrap_or(f64::NAN) - s.picture.at.max(0.0) * fps, fps)
    } else {
        match s.picture.start_tc.as_ref().and_then(Value::as_array) {
            Some(v) => (v.first().and_then(Value::as_f64).unwrap_or(0.0), nearest(v.get(1).and_then(Value::as_f64).unwrap_or(25.0))),
            None => (0.0, 25.0),
        }
    };
    let day = fps.round() * 86400.0;
    Ok((((frames % day) + day) % day) / fps)
}

fn proc_at(pv: Option<&Value>) -> f64 {
    pv.and_then(|p| { let on = p["on"].as_f64()?; if on > 0.0 { p["steps"].get(on as usize - 1)?["at"].as_f64() } else { None } }).unwrap_or(0.0)
}

fn pcm_for(o: &Open, hash: &str, only: Option<usize>, who: &str) -> Result<Vec<Vec<f32>>> {
    let path = audio_paths(o).get(hash).cloned().ok_or_else(|| anyhow!("{who}: its audio isn't in Audio Files"))?;
    let all = pcm_of(&path)?;
    Ok(match only { Some(i) => vec![all.get(i).unwrap_or(&all[0]).clone()], None => all.into_iter().take(2).collect() })
}

fn process(o: &mut Open, a: &Args) -> Result<Out> {
    let refs: Vec<&String> = a.pos.iter().filter(|p| p.starts_with('#')).collect();
    let words: Vec<&String> = a.pos.iter().filter(|p| !p.starts_with('#')).collect();
    if refs.is_empty() { bail!("process: which clips (#id)"); }
    let sg = song(o);
    // The plug-in and its settings: one on a track (--like Bass/2), else by name with its defaults.
    let (plugin, state, mut params): ((String, String, String, String), Option<String>, Vec<(String, f64)>);
    if let Some(spec) = a.str("like") {
        let cut = spec.rfind('/').filter(|c| *c > 0).ok_or_else(|| anyhow!("--like {spec}: <track>/<plug-in>, like Bass/2 or \"Vocals/Pro-Q 3\""))?;
        let t = find_track(&sg, &spec[..cut])?;
        let sl = slot(t, &spec[cut + 1..])?;
        plugin = (sl.plugin.clone(), sl.name.clone(), sl.vendor.clone(), sl.format.clone());
        state = slot_state(o, sl)?;
        params = js_key_order(sl.params.keys()).into_iter().map(|k| (k.clone(), sl.params[k])).collect();
    } else {
        if words.is_empty() { bail!("process: which plug-in (a name, or --like <track>/<n>)"); }
        let p = find_plugin(&words.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" "))?;
        if is_instrument(&p) { bail!("{} is an instrument: Render with Plug-in takes an effect", p.name); }
        plugin = (p.id, p.name, p.vendor, p.format);
        state = None;
        params = vec![];
    }
    for (k, v) in &a.order {
        if k != "param" { continue; }
        let x = v.clone().unwrap_or_else(|| "true".into());
        let mut it = x.splitn(3, '=');
        let (key, val) = (it.next().unwrap_or(""), it.next());
        let Some(val) = val else { bail!("--param {x}: <id>=<0-1>") };
        let val = num_of(val.split('=').next().unwrap_or(val), "param")?.clamp(0.0, 1.0);
        match params.iter_mut().find(|p| p.0 == key) { Some(e) => e.1 = val, None => params.push((key.to_string(), val)) }
    }
    let ordered: Vec<String> = { let keys: Vec<String> = params.iter().map(|p| p.0.clone()).collect(); js_key_order(keys.iter()).into_iter().cloned().collect() };
    let params_j = J::Obj(ordered.iter().map(|k| (k.clone(), n(params.iter().find(|p| &p.0 == k).unwrap().1))).collect());
    let params_v: Value = serde_json::from_str(&params_j.compact()).unwrap_or(Value::Null);

    const HANDLE: usize = 2 * 48000;
    const TAIL: usize = 10 * 48000;
    const END_FADE: usize = 96;
    const SILENT: f32 = 1e-5;
    let mut done: Vec<String> = vec![];
    let mut said: Vec<String> = vec![];
    let mut host: Option<Host> = None;
    let cache = o.dir.join("Bounced Files").join(".render").join("print-cache");
    let r = (|| -> Result<()> {
        for rf in &refs {
            let sg = song(o);
            let c = find_clip(&sg, &rf[1..])?.clone();
            if done.contains(&c.id) { continue; }
            if c.notes.is_some() || c.blob.is_none() { bail!("{}: Render with Plug-in is for audio clips", c.name); }
            // The clips that play the same audio with the same steps (split pieces, copies): processed together.
            let same = |x: &Clip| x.blob == c.blob && x.ch == c.ch && x.pv == c.pv;
            let clips: Vec<Clip> = std::iter::once(c.clone()).chain(sg.clips.iter().map(|x| &**x).filter(|x| x.id != c.id && same(x)).cloned()).collect();
            for x in &clips { done.push(x.id.clone()); }
            let pv = c.pv.clone();
            let ob = pv.as_ref().and_then(|p| p["ob"].as_str().map(String::from)).unwrap_or_else(|| c.blob.clone().unwrap());
            let ch: Option<i64> = match &pv { Some(p) => p["ch"].as_i64(), None => c.ch };
            let on = pv.as_ref().and_then(|p| p["on"].as_f64()).unwrap_or(0.0);
            let (input, at, orig_len): (Vec<Vec<f32>>, f64, usize);
            if pv.is_none() || on == 0.0 {
                let orig = pcm_for(o, &ob, ch.map(|x| x as usize), &c.name)?;
                orig_len = orig[0].len();
                let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
                for x in &clips { lo = lo.min(x.span.o); hi = hi.max(x.span.o + x.span.n); }
                let lo = (lo - HANDLE as f64).max(0.0);
                let hi = (hi + HANDLE as f64).min(orig_len as f64);
                at = lo;
                input = orig.iter().map(|x| { let (a, b) = (lo as usize, (hi as usize).min(x.len())); x[a.min(b)..b].to_vec() }).collect();
            } else {
                let p = pv.as_ref().unwrap();
                let top = &p["steps"][on as usize - 1];
                input = pcm_for(o, top["b"].as_str().unwrap_or(""), None, &c.name)?;
                at = top["at"].as_f64().unwrap_or(0.0);
                orig_len = pcm_for(o, &ob, ch.map(|x| x as usize), &c.name)?[0].len();
            }
            // Through the plug-in host, as the page's render does: at the file's end the plug-in rings out over silence.
            let len = input[0].len();
            let tail = at + len as f64 >= orig_len as f64;
            let frames = len + if tail { TAIL } else { 0 };
            let dir = std::env::temp_dir().join(format!("togeda-process-{}", &uuid().replace('-', "")[..6]));
            std::fs::create_dir_all(&dir)?;
            let res = (|| -> Result<(Vec<f32>, Vec<f32>)> {
                let mut inb = vec![0f32; frames * 2];
                inb[..len].copy_from_slice(&input[0]);
                let r0 = input.get(1).unwrap_or(&input[0]);
                inb[frames..frames + len].copy_from_slice(r0);
                let bytes: Vec<u8> = inb.iter().flat_map(|x| x.to_le_bytes()).collect();
                std::fs::write(dir.join("in.f32"), &bytes)?;
                let map = sg.tempo.as_ref().expect("tempo map");
                let (bpm, (sig_n, sig_d)) = (map.bpm_at(c.span.s), map.sig_at(c.span.s));
                let head = J::Arr(vec![s("process"), s(&plugin.0), params_j.clone(), state.clone().map_or(J::Null, J::Str), n(frames as f64), n(bpm), n(sig_n as f64), n(sig_d as f64)]).compact();
                let mut h = Sha256::new();
                h.update(head.as_bytes());
                h.update(&bytes);
                let key: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
                let kept = cache.join(format!("{key}.f32"));
                if !fresh_prints() && kept.exists() { std::fs::copy(&kept, dir.join("out.f32"))?; }
                else {
                    if host.is_none() { host = Some(Host::open(takes_turns(&plugin.0, &plugin.1, &plugin.2))?); }
                    let id = format!("render:process:{}", &uuid()[..8]);
                    let slot_j = obj(vec![("key", s("p")), ("plugin", s(&plugin.0)), ("bypass", J::Bool(false)), ("by", s("")), ("params", params_j.clone()), ("auto", J::Obj(vec![])), ("state", state.clone().map_or(J::Null, J::Str))]);
                    let job = Job { id, name: c.name.clone(), track_name: format!("{} (Render with Plug-in)", c.name), project: o.project.clone(), project_name: o.name.clone(),
                        slots: vec![slot_j], input: dir.join("in.f32"), output: dir.join("out.f32"), events: None, frames, at: 0.0, bpm, sig: (sig_n as i32, sig_d as i32) };
                    print_one(&mut host.as_mut().unwrap().ws, &job)?;
                    if std::fs::create_dir_all(&cache).is_ok() { let _ = std::fs::copy(dir.join("out.f32"), &kept); }
                }
                let b = std::fs::read(dir.join("out.f32"))?;
                let f = |i: usize| { let q = i * 4; if q + 4 <= b.len() { f32::from_le_bytes([b[q], b[q + 1], b[q + 2], b[q + 3]]) } else { 0.0 } };
                Ok(((0..frames).map(f).collect(), (frames..frames * 2).map(f).collect()))
            })();
            let _ = std::fs::remove_dir_all(&dir);
            let (mut l, mut r) = res?;
            let mut nn = frames;
            if tail {
                while nn > len && l[nn - 1].abs() < SILENT && r[nn - 1].abs() < SILENT { nn -= 1; }
                let f = END_FADE.min(nn);
                for i in 0..f { let g = i as f64 / f as f64; l[nn - 1 - i] = (l[nn - 1 - i] as f64 * g) as f32; r[nn - 1 - i] = (r[nn - 1 - i] as f64 * g) as f32; }
            }
            let out: Vec<Vec<f32>> = if input.len() == 2 { vec![l[..nn].to_vec(), r[..nn].to_vec()] } else { vec![(0..nn).map(|i| ((l[i] as f64 + r[i] as f64) / 2.0) as f32).collect()] };
            // A 32-bit float WAV, time stamped where its first frame plays in the project (bwf.ts), into Audio Files.
            let map = sg.tempo.as_ref().expect("tempo map");
            let frames_at = js_round(map.frame_at(c.span.s));
            let stamp = (start_seconds(&sg)? + (frames_at - (c.span.o + proc_at(pv.as_ref()) - at)) / RATE).max(0.0);
            let name = slice_chars(&sanitize(&format!("{} {}", c.name, plugin.1)), 60);
            let file = std::env::temp_dir().join(format!("{name} {}.wav", &uuid().replace('-', "")[..6]));
            std::fs::write(&file, float_wav(&out, &bext_chunk(stamp, &name, out.len())))?;
            let added = add_audio(o, &file.to_string_lossy());
            let _ = std::fs::remove_file(&file);
            let added = added?;
            // Its settings with the project, as the window keeps them (by hash when large).
            let (mut sh, mut st): (Option<String>, Option<String>) = (None, None);
            if let Some(state) = &state {
                if state.len() <= MAX_FX_STATE { st = Some(state.clone()); }
                else {
                    let bytes = crate::host::b64_decode(state).unwrap_or_default();
                    let hash = sha256_hex(&bytes);
                    o.plugins.insert(hash.clone(), state.clone().into_bytes());
                    o.parts_changed = true;
                    sh = Some(hash);
                }
            }
            let step = json!({ "b": added.hash, "at": at, "n": out[0].len(), "p": { "id": plugin.0, "name": plugin.1, "vendor": plugin.2, "format": plugin.3 },
                "sh": sh, "st": st, "v": params_v, "by": format!("agent:{}", by(a, o)), "t": now_ms() });
            let mut steps: Vec<Value> = match &pv { Some(p) => p["steps"].as_array().cloned().unwrap_or_default().into_iter().take(on as usize).collect(), None => vec![] };
            steps.push(step);
            let next = json!({ "ob": ob, "ch": ch, "on": steps.len(), "steps": steps });
            o.ed.set_file_stamp(&added.hash, stamp, false);
            let ids: Vec<String> = clips.iter().map(|x| x.id.clone()).collect();
            o.ed.set_clip_audio(&ids, &added.hash, proc_at(pv.as_ref()) - proc_at(Some(&next)), Some(&next), None);
            said.push(format!("{} through {} (step {})", if clips.len() == 1 { c.name.clone() } else { format!("{} and {} more from the same recording", c.name, clips.len() - 1) }, plugin.1, steps_len(&next)));
        }
        Ok(())
    })();
    if let Some(h) = host { h.close(); }
    r?;
    Ok(Out::Text(format!("rendered {}", said.join("; "))))
}

fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }
fn slice_chars(n: &str, k: usize) -> String { let u: Vec<u16> = n.encode_utf16().take(k).collect(); String::from_utf16_lossy(&u) }

fn steps_len(v: &Value) -> usize { v["steps"].as_array().map_or(0, Vec::len) }

/// `.replace(/[\\/:*?"<>|]+/g, " ")`
fn sanitize(t: &str) -> String {
    let mut out = String::new();
    let mut run = false;
    for c in t.chars() {
        if "\\/:*?\"<>|".contains(c) { if !run { out.push(' '); run = true; } } else { out.push(c); run = false; }
    }
    out
}

fn by(a: &Args, o: &Open) -> String { a.str("by").or_else(|| a.str("agent")).unwrap_or_else(|| o.agent.clone()) }
