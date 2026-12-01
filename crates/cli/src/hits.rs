//! `split --hits` (Separate Clip at Transients): the hits in tracks' audio as the window finds them, through
//! togeda-render's `onsets` (daw::media::findHits), each with its attack's level, then the cuts they make. The same
//! steps as togeda.ts `hitsIn` and web/src/arrange/quantize.ts `cuts` / cutting.ts `editHits`, so both CLIs cut in
//! the same places.
use crate::project::Open;
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use togeda_project::audio::sha256_hex;
use togeda_project::edit::{js_round, length_ticks, map_of, src_to_ticks};
use togeda_project::types::Clip;
use togeda_project::Song;

/// The project's rate: hits and levels are in 48 kHz frames.
pub const RATE: f64 = 48000.0;
/// A cut sits this far ahead of its hit, so no attack is cut into (cutting.ts PRE_HIT, 2 ms).
pub const PRE_HIT: f64 = 96.0;

/// A hit in a track's audio: where it is heard (ticks) and how loud its attack is (dB).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub track: String, pub tick: f64, pub db: f64 }

/// How loud a hit at source frame f is: the peak of its first 10 ms, in dB (quantize.ts hitDb).
pub fn hit_db(channels: &[Vec<f32>], f: f64, rate: f64) -> f64 {
    let len = channels.first().map_or(0, Vec::len) as f64;
    let end = (f + (rate * 0.01).round()).min(len);
    let mut peak = 0f32;
    for ch in channels {
        let mut i = f.max(0.0);
        while i < end { peak = peak.max(ch[i as usize].abs()); i += 1.0; }
    }
    if peak > 0.0 { 20.0 * (peak as f64).log10() } else { -120.0 }
}

/// The cuts: the lead's hits (or every track's), the quiet ones left out by the sensitivity (0 keeps hits within
/// 6 dB of the loudest, 1 within 48 dB), and hits closer than `merge` ticks to the one before joined into it.
pub fn cuts(hits: &[Hit], lead: Option<&str>, sensitivity: f64, merge: f64, s: f64, e: f64) -> Vec<f64> {
    let mine: Vec<&Hit> = hits.iter().filter(|h| lead.is_none_or(|l| h.track == l) && h.tick > s && h.tick < e).collect();
    if mine.is_empty() { return vec![]; }
    let loud = mine.iter().fold(f64::NEG_INFINITY, |m, h| m.max(h.db));
    let floor = loud - 6.0 - 42.0 * sensitivity.clamp(0.0, 1.0);
    let mut ts: Vec<f64> = mine.iter().filter(|h| h.db >= floor).map(|h| h.tick).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = vec![];
    for t in ts { if out.last().is_none_or(|l| t - l >= merge) { out.push(js_round(t)); } }
    out
}

/// Hits fixed by hand (Beat Detective's Edit): `remove` takes out found hits within `tol` ticks, `add` puts hits in.
pub fn edit_hits(found: Vec<f64>, add: &[f64], remove: &[f64], tol: f64) -> Vec<f64> {
    if add.is_empty() && remove.is_empty() { return found; }
    let mut all: Vec<f64> = found.into_iter().filter(|t| !remove.iter().any(|r| (r - t).abs() <= tol)).chain(add.iter().copied()).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = vec![];
    for t in all { if out.last().is_none_or(|l| t - l > tol) { out.push(js_round(t)); } }
    out
}

/// Ticks spanning `frames` from tick s (model.ts ticksFor).
pub fn ticks_for(sg: &Song, s: f64, frames: f64) -> f64 { let m = map_of(sg); m.tick_at(m.frame_at(s) + frames) - s }

// ---------- togeda-render ----------

/// togeda-render: TOGEDA_RENDER, else beside this program (a package), else the repo's own builds (build-bridge/ on a
/// Mac, build/ as CI and Linux make it), as togeda.ts `renderBin`.
pub fn render_bin() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("TOGEDA_RENDER") { return Ok(PathBuf::from(p)); }
    let name = if cfg!(windows) { "togeda-render.exe" } else { "togeda-render" };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut look: Vec<PathBuf> = vec![];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) { look.push(d.join(name)); }
    look.extend([root.join("build-bridge").join(name), root.join("build").join(name), root.join("build/Release").join(name)]);
    look.iter().find(|p| p.is_file()).cloned().ok_or_else(|| anyhow!("no togeda-render: cmake --build build-bridge --target togeda-render (docs/dev/agents.md), or TOGEDA_RENDER=<path>"))
}

/// One togeda-render command's JSON answer.
fn render_json(args: &[&str]) -> Result<serde_json::Value> {
    let bin = render_bin()?;
    let out = Command::new(&bin).args(args).output().with_context(|| format!("can't run {}", bin.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(text.trim()).map_err(|_| anyhow!("togeda-render {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) { bail!("togeda-render {}: {e}", args[0]); }
    Ok(v)
}

/// The project's Audio Files by SHA-256: their paths.
pub fn audio_paths(o: &Open) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(o.dir.join("Audio Files")) else { return out };
    for e in rd.filter_map(|e| e.ok()) {
        if e.file_name().to_string_lossy().starts_with('.') || !e.path().is_file() { continue; }
        if let Ok(b) = std::fs::read(e.path()) { out.insert(sha256_hex(&b), e.path()); }
    }
    out
}

/// A WAV's samples as float channels (wav.ts wavSamples): PCM 8/16/24/32 or float 32/64, with its rate; None otherwise.
pub fn wav_samples(b: &[u8]) -> Option<(f64, Vec<Vec<f32>>)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" { return None; }
    let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let (mut at, mut fmt) = (12usize, None::<(usize, usize, usize, usize)>);
    while at + 8 <= b.len() {
        let (id, size, body) = (&b[at..at + 4], u32(at + 4), at + 8);
        if id == b"fmt " {
            if size < 16 || body + size > b.len() { return None; }
            let mut format = u16(body);
            if format == 0xfffe { if size < 40 { return None; } format = u16(at + 32); }
            let (ch, rate, align, bits) = (u16(body + 2), u32(body + 4), u16(body + 12), u16(body + 14));
            if (format != 1 && format != 3) || ch == 0 || rate == 0 || bits == 0 || align != ch * bits.div_ceil(8) { return None; }
            fmt = Some((format, ch, rate, bits));
        }
        if id == b"data" {
            let (format, ch, rate, bits) = fmt?;
            let float = format == 3;
            if !(if float { bits == 32 || bits == 64 } else { matches!(bits, 8 | 16 | 24 | 32) }) { return None; }
            let bytes = bits / 8;
            let frames = size.min(b.len() - body) / (ch * bytes);
            let mut out = vec![Vec::with_capacity(frames); ch];
            let mut q = body;
            for _ in 0..frames {
                for o in out.iter_mut() {
                    let s = &b[q..q + bytes];
                    o.push(match (float, bits) {
                        (true, 64) => f64::from_le_bytes(s.try_into().unwrap()) as f32,
                        (true, _) => f32::from_le_bytes(s.try_into().unwrap()),
                        (false, 8) => (s[0] as f32 - 128.0) / 128.0,
                        (false, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                        (false, 24) => (((s[0] as i32) | ((s[1] as i32) << 8) | ((s[2] as i32) << 16)) << 8 >> 8) as f32 / 8388608.0,
                        _ => i32::from_le_bytes(s.try_into().unwrap()) as f32 / 2147483648.0,
                    });
                    q += bytes;
                }
            }
            return Some((rate as f64, out));
        }
        at = body + size + (size & 1);
    }
    None
}

/// A file's audio as 48 kHz float channels: a 48 kHz WAV read here, anything else decoded by togeda-render.
fn pcm_of(path: &Path) -> Result<Vec<Vec<f32>>> {
    let b = std::fs::read(path)?;
    if let Some((rate, ch)) = wav_samples(&b) { if rate == RATE { return Ok(ch); } }
    let tmp = std::env::temp_dir().join(format!("togeda-pcm-{}-{}.f32", std::process::id(), crate::util::uuid()));
    let p = path.to_string_lossy().to_string();
    let info = render_json(&["decode", &p, &tmp.to_string_lossy()]);
    let raw = std::fs::read(&tmp);
    let _ = std::fs::remove_file(&tmp);
    let (info, raw) = (info?, raw?);
    let (frames, chs) = (info["frames"].as_u64().unwrap_or(0) as usize, info["channels"].as_u64().unwrap_or(0) as usize);
    let all: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    Ok((0..chs).map(|c| all.get(c * frames..(c + 1) * frames).map_or_else(Vec::new, <[f32]>::to_vec)).collect())
}

/// The hits in tracks' audio between ticks s and e: each unmuted audio clip on these tracks (takes left out), its
/// file's onsets inside the clip, at its place on the timeline, with each attack's level.
pub fn hits_in(o: &Open, sg: &Song, tracks: &[String], s: f64, e: f64) -> Result<Vec<Hit>> {
    let files = audio_paths(o);
    let mut hits = vec![];
    let mut read: HashMap<String, (Vec<f64>, Vec<Vec<f32>>)> = HashMap::new();
    for c in &sg.clips {
        if c.lane.as_deref().is_some_and(|l| !l.is_empty()) || c.mute || c.notes.is_some() || !tracks.contains(&c.span.t) { continue; }
        let Some(blob) = c.blob.as_ref() else { continue };
        let (c0, c1) = (c.span.s, c.span.s + length_ticks(sg, c));
        if c1 <= s || c0 >= e { continue; }
        let path = files.get(blob).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?;
        if !read.contains_key(blob) {
            let on = render_json(&["onsets", &path.to_string_lossy()])?;
            let onsets: Vec<f64> = on["onsets"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
            read.insert(blob.clone(), (onsets, pcm_of(path)?));
        }
        let (onsets, pcm) = &read[blob];
        for &f in onsets {
            if f >= c.span.o && f < c.span.o + c.span.n { hits.push(hit_at(sg, c, f, pcm)); }
        }
    }
    Ok(hits)
}

fn hit_at(sg: &Song, c: &Clip, f: f64, pcm: &[Vec<f32>]) -> Hit {
    Hit { track: c.span.t.clone(), tick: c.span.s + src_to_ticks(sg, c, f - c.span.o, c.span.o), db: hit_db(pcm, f, RATE) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn h(t: &str, tick: f64, db: f64) -> Hit { Hit { track: t.into(), tick, db } }

    #[test]
    fn cuts_drop_quiet_and_join_close_hits() {
        let hits = [h("a", 100.0, -3.0), h("a", 110.0, -4.0), h("a", 960.0, -60.0), h("a", 1920.0, -20.0), h("b", 500.0, 0.0)];
        // Sensitivity 0.5: floor = loudest - 27 dB. a's -60 dB hit is out, 110 joins 100 (merge 30).
        assert_eq!(cuts(&hits, Some("a"), 0.5, 30.0, 0.0, 1e9), vec![100.0, 1920.0]);
        // All tracks: b's 0 dB is the loudest, so the floor is -27 dB.
        assert_eq!(cuts(&hits, None, 0.5, 30.0, 0.0, 1e9), vec![100.0, 500.0, 1920.0]);
        // The range is open at both ends: only 110 is inside (100, 1920), and it is the loudest left.
        assert_eq!(cuts(&hits, Some("a"), 1.0, 30.0, 100.0, 1920.0), vec![110.0]);
        // Sensitivity 1 keeps hits within 48 dB (-51 here: -60 is still out); merge 1 keeps 110 apart from 100.
        assert_eq!(cuts(&hits, Some("a"), 1.0, 1.0, 0.0, 1e9), vec![100.0, 110.0, 1920.0]);
    }

    #[test]
    fn edits_add_and_remove_hits() {
        assert_eq!(edit_hits(vec![100.0, 500.0, 900.0], &[], &[], 10.0), vec![100.0, 500.0, 900.0]);
        assert_eq!(edit_hits(vec![100.0, 500.0, 900.0], &[700.0, 905.0], &[495.0], 10.0), vec![100.0, 700.0, 900.0]);
    }

    #[test]
    fn hit_level_is_the_first_10_ms_peak() {
        let mut ch = vec![0f32; 2000];
        ch[1000] = 0.5;
        ch[1600] = 1.0; // past 10 ms (480 frames) from 1000
        assert!((hit_db(&[ch.clone()], 1000.0, RATE) - 20.0 * 0.5f64.log10()).abs() < 1e-9);
        assert_eq!(hit_db(&[vec![0f32; 10]], 0.0, RATE), -120.0);
        assert_eq!(hit_db(&[ch], 1990.0, RATE), -120.0);
    }

    #[test]
    fn wav_formats_read_back() {
        fn wav(format: u16, bits: u16, data: &[u8]) -> Vec<u8> {
            let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            b.extend(16u32.to_le_bytes()); b.extend(format.to_le_bytes()); b.extend(1u16.to_le_bytes());
            b.extend(48000u32.to_le_bytes()); b.extend((48000 * bits as u32 / 8).to_le_bytes());
            b.extend((bits / 8).to_le_bytes()); b.extend(bits.to_le_bytes());
            b.extend(b"data"); b.extend((data.len() as u32).to_le_bytes()); b.extend(data);
            b
        }
        let (r, ch) = wav_samples(&wav(1, 16, &[0x00, 0x40, 0x00, 0xc0])).unwrap();
        assert_eq!((r, ch[0].clone()), (48000.0, vec![0.5, -0.5]));
        let (_, ch) = wav_samples(&wav(1, 24, &[0, 0, 0x40, 0, 0, 0xc0])).unwrap();
        assert_eq!(ch[0], vec![0.5, -0.5]);
        let (_, ch) = wav_samples(&wav(3, 32, &[0.25f32.to_le_bytes(), (-1f32).to_le_bytes()].concat())).unwrap();
        assert_eq!(ch[0], vec![0.25, -1.0]);
        assert!(wav_samples(b"not a wav at all").is_none());
    }
}
