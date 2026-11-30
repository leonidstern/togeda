//! Native read side of a Togeda project (spike). Opens a `.togeda` zip, loads `song.loro`
//! with the `loro` crate and reads what a timeline needs: tracks (tree order), clips
//! (`span` {t track, s start tick, o offset, n source frames}), MIDI notes (`n:<id>` =
//! [pitch, tick, len, vel]), tempo (`meta.bpm`). Layout: web/src/arrange/songFile.ts, model.ts.
//! Not read: warp markers, Delete Time counters (`dt:`), automation, plug-ins, comments.
use anyhow::{anyhow, Context, Result};
use loro::{LoroDoc, LoroValue};
use std::{collections::HashMap, fs::File, io::Read, path::Path};

pub const PPQ: f64 = 960.0; // ticks per beat (web/src/arrange/quantize.ts)
const MIDI_BPM: f64 = 120.0; // a MIDI clip's source is a steady 120 BPM
/// Track colors by the model's color index (web/src/theme.css --color-track-N).
pub const PALETTE: [u32; 12] = [
    0xf18701, 0x7678ed, 0xf7b801, 0x3d348b, 0xf35b04, 0x2ec4b6, 0xe05780, 0x4ea8de, 0xe9c46a, 0x9d4edd, 0xb8b8ff, 0x8d99ae,
];

#[derive(Debug, Clone)]
pub struct Project { pub name: String, pub bpm: f64, pub tracks: Vec<Track> }
#[derive(Debug, Clone)]
pub struct Track { pub id: String, pub name: String, pub color: u32, pub midi: bool, pub clips: Vec<Clip> }
#[derive(Debug, Clone)]
pub struct Clip {
    pub id: String, pub name: String, pub start_beats: f64, pub len_beats: f64,
    pub hash: Option<String>,
    /// (pitch, start, len) in beats from the clip's source start (MIDI clips only).
    pub notes: Vec<(u8, f64, f64)>,
}
impl Project {
    pub fn clip_count(&self) -> usize { self.tracks.iter().map(|t| t.clips.len()).sum() }
}

fn get<'a>(v: &'a LoroValue, k: &str) -> Option<&'a LoroValue> {
    if let LoroValue::Map(m) = v { m.get(k) } else { None }
}
fn num(v: Option<&LoroValue>) -> Option<f64> {
    match v? { LoroValue::Double(d) => Some(*d), LoroValue::I64(i) => Some(*i as f64), _ => None }
}
fn string(v: Option<&LoroValue>) -> Option<String> {
    if let LoroValue::String(s) = v? { Some(s.to_string()) } else { None }
}

/// Reads the project out of an already loaded song doc.
pub fn read_doc(doc: &LoroDoc, name: String) -> Result<Project> {
    let meta = doc.get_map("meta").get_deep_value();
    let bpm = num(get(&meta, "bpm")).filter(|b| *b > 0.0).unwrap_or(120.0);

    // Tracks: the tree in order; groups are walked into, not listed (a Logic summing stack).
    let tree = doc.get_tree("structure").get_value_with_meta();
    let mut tracks: Vec<Track> = vec![];
    let mut index: HashMap<String, usize> = HashMap::new();
    fn walk(nodes: &LoroValue, out: &mut Vec<Track>, index: &mut HashMap<String, usize>, depth: u32) {
        let LoroValue::List(l) = nodes else { return };
        for n in l.iter() {
            let m = get(n, "meta").cloned().unwrap_or(LoroValue::Null);
            if get(&m, "deleted").is_some_and(|d| !matches!(d, LoroValue::Null | LoroValue::Bool(false))) { continue; }
            let id = string(get(n, "id")).unwrap_or_default();
            if matches!(get(&m, "group"), Some(LoroValue::Bool(true))) {
                if depth < 8 { if let Some(c) = get(n, "children") { walk(c, out, index, depth + 1); } }
                continue;
            }
            if string(get(&m, "kind")).as_deref() != Some("audio") { continue; }
            let color = num(get(&m, "color")).unwrap_or(0.0).max(0.0) as usize;
            index.insert(id.clone(), out.len());
            out.push(Track {
                id, name: string(get(&m, "name")).unwrap_or_else(|| "Track".into()),
                color: PALETTE[color % 12], midi: matches!(get(&m, "midi"), Some(LoroValue::Bool(true))), clips: vec![],
            });
        }
    }
    walk(&tree, &mut tracks, &mut index, 0);

    // Clips.
    let clips = doc.get_map("clips").get_deep_value();
    if let LoroValue::Map(all) = &clips {
        let mut rows: Vec<(f64, &String, &LoroValue)> = all.iter()
            .filter(|(_, c)| string(get(c, "kind")).as_deref() == Some("audio") && matches!(get(c, "deleted"), None | Some(LoroValue::Null) | Some(LoroValue::Bool(false))))
            .map(|(id, c)| (num(get(c, "ct")).unwrap_or(0.0), id, c)).collect();
        rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(b.1))); // creation order, then id
        for (_, id, c) in rows {
            let Some(span) = get(c, "span") else { continue };
            let (Some(t), Some(s), Some(n)) = (string(get(span, "t")), num(get(span, "s")), num(get(span, "n"))) else { continue };
            let Some(&ti) = index.get(&t) else { continue };
            let midi = matches!(get(c, "midi"), Some(LoroValue::Bool(true)));
            // Source frames -> ticks at the clip's tempo (warped: its `wb`, else the song's).
            let rate = num(get(&meta, "rate")).unwrap_or(48000.0);
            let wb = if midi { MIDI_BPM } else { num(get(c, "wb")).filter(|_| get(c, "warp").is_some()).unwrap_or(bpm) };
            let frames_per_beat = 60.0 / wb * rate;
            let mut notes = vec![];
            if midi {
                if let LoroValue::Map(m) = c {
                    for (k, v) in m.iter().filter(|(k, _)| k.starts_with("n:")) {
                        let _ = k;
                        if let LoroValue::List(a) = v {
                            let f: Vec<f64> = a.iter().take(4).filter_map(|x| num(Some(x))).collect();
                            if f.len() == 4 && f[2] > 0.0 { notes.push((f[0] as u8, f[1] / PPQ, f[2] / PPQ)); }
                        }
                    }
                    notes.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(a.0.cmp(&b.0)));
                }
            }
            tracks[ti].clips.push(Clip {
                id: id.clone(), name: string(get(c, "name")).unwrap_or_default(),
                start_beats: s / PPQ, len_beats: n / frames_per_beat, hash: string(get(c, "blob")), notes,
            });
        }
    }
    for t in &mut tracks { t.clips.sort_by(|a, b| a.start_beats.partial_cmp(&b.start_beats).unwrap()); }
    Ok(Project { name, bpm, tracks })
}

/// Opens a `.togeda` (the zip with `song.loro`, or a first-version bare snapshot).
pub fn open(path: &Path) -> Result<Project> {
    let mut f = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut head = [0u8; 4];
    f.read_exact(&mut head)?;
    let (song, name) = if head == [0x50, 0x4b, 3, 4] {
        let mut z = zip::ZipArchive::new(File::open(path)?)?;
        let name = z.by_name("togeda.json").ok().and_then(|mut e| {
            let mut s = String::new(); e.read_to_string(&mut s).ok()?;
            serde_json::from_str::<serde_json::Value>(&s).ok()?.get("name")?.as_str().map(str::to_string)
        });
        let mut song = vec![];
        z.by_name("song.loro").map_err(|_| anyhow!("This .togeda has no project in it."))?.read_to_end(&mut song)?;
        (song, name)
    } else {
        (std::fs::read(path)?, None)
    };
    let doc = LoroDoc::new();
    doc.import(&song).map_err(|e| anyhow!("song.loro: {e}"))?;
    read_doc(&doc, name.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into()).unwrap_or_default()))
}

/// A made-up project (no file needed): `tracks` tracks, `clips_per_track` clips each, every tenth track MIDI.
pub fn synthetic(tracks: usize, clips_per_track: usize) -> Project {
    let mut seed = 7u32;
    let mut rnd = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f64 / (1u32 << 24) as f64 };
    let tracks = (0..tracks).map(|i| {
        let midi = i % 10 == 9;
        let clips = (0..clips_per_track).map(|j| Clip {
            id: format!("c{i}-{j}"), name: format!("Clip {}", i * clips_per_track + j),
            start_beats: j as f64 * 16.0 + (rnd() * 4.0).floor(), len_beats: if midi { 4.0 } else { 2.0 + (rnd() * 14.0).floor() },
            hash: (!midi).then(|| format!("{:064x}", (i * 31 + j) % 300)),
            notes: if midi { (0..16).map(|k| (48 + (rnd() * 24.0) as u8, k as f64 * 0.5, 0.5)).collect() } else { vec![] },
        }).collect();
        Track { id: format!("t{i}"), name: format!("Track {}", i + 1), color: PALETTE[i % 12], midi, clips }
    }).collect();
    Project { name: "Synthetic".into(), bpm: 124.0, tracks }
}

/// Waveform summary (peaks-v1, "PKS1", little-endian; engine/include/daw/media.h).
#[derive(Debug, Clone)]
pub struct Peaks {
    pub rate: u32, pub channels: u32, pub frames: u64,
    /// Coarse to fine: (source frames per peak, data). Data is `count * channels` pairs of
    /// (min, max) as sample * 127, channel-interleaved per peak.
    pub levels: Vec<PeakLevel>,
}
#[derive(Debug, Clone)]
pub struct PeakLevel { pub frames_per_peak: u32, pub count: u32, pub data: Vec<(i8, i8)> }
impl Peaks {
    /// Picks the coarsest level still at least as fine as `frames_per_px` and returns
    /// `(min, max)` in -1..1 for channel 0 across `[from_frame, from_frame + px * frames_per_px)`, one per pixel.
    pub fn columns(&self, from_frame: u64, frames_per_px: f64, px: usize) -> Vec<(f32, f32)> {
        let lv = self.levels.iter().rev().find(|l| l.frames_per_peak as f64 <= frames_per_px.max(1.0)).unwrap_or(&self.levels[0]);
        let per = lv.frames_per_peak as f64;
        (0..px).map(|i| {
            let a = ((from_frame as f64 + i as f64 * frames_per_px) / per) as usize;
            let b = (((from_frame as f64 + (i + 1) as f64 * frames_per_px) / per).ceil() as usize).max(a + 1);
            let (mut lo, mut hi) = (127i16, -127i16);
            for p in a..b.min(lv.count as usize) {
                let (l, h) = lv.data[p * self.channels as usize];
                lo = lo.min(l as i16); hi = hi.max(h as i16);
            }
            if lo > hi { (0.0, 0.0) } else { (lo as f32 / 127.0, hi as f32 / 127.0) }
        }).collect()
    }
}

/// Reads `<media_root>/cache/<hash>.peaks-v1`; None if missing or malformed.
pub fn peaks(media_root: &Path, hash: &str) -> Option<Peaks> {
    if !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let b = std::fs::read(media_root.join("cache").join(format!("{hash}.peaks-v1"))).ok()?;
    let u32at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if b.get(0..4)? != b"PKS1" { return None; }
    let (rate, channels) = (u32at(4)?, u32at(8)?);
    let frames = u64::from_le_bytes(b.get(12..20)?.try_into().ok()?);
    let n = u32at(20)? as usize;
    if channels == 0 || n == 0 || n > 8 { return None; }
    let mut heads = vec![];
    for i in 0..n { heads.push((u32at(24 + i * 8)?, u32at(28 + i * 8)?)); }
    let mut off = 24 + n * 8;
    let mut levels = vec![];
    for (fpp, count) in heads {
        let len = count as usize * channels as usize * 2;
        let raw = b.get(off..off + len)?;
        levels.push(PeakLevel { frames_per_peak: fpp, count, data: raw.chunks(2).map(|p| (p[0] as i8, p[1] as i8)).collect() });
        off += len;
    }
    Some(Peaks { rate, channels, frames, levels })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda") }

    #[test]
    fn opens_fixture() {
        if !fixture().exists() { eprintln!("no fixture: run make-fixture.mjs"); return; }
        let p = open(&fixture()).unwrap();
        assert_eq!(p.tracks.len(), 100);
        assert_eq!(p.clip_count(), 5000);
        assert_eq!(p.bpm, 124.0);
        assert!(p.tracks[9].midi && !p.tracks[9].clips[0].notes.is_empty());
        assert!(p.tracks[0].clips[0].hash.is_some());
        assert!(p.tracks[0].clips.iter().all(|c| c.len_beats > 0.0));
    }
    #[test]
    fn reads_peaks() {
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/media");
        if !media.exists() { return; }
        let h = std::fs::read_dir(media.join("cache")).unwrap().next().unwrap().unwrap().file_name().to_string_lossy().replace(".peaks-v1", "");
        let pk = peaks(&media, &h).unwrap();
        assert_eq!((pk.rate, pk.channels, pk.levels.len()), (48000, 2, 4));
        assert_eq!(pk.columns(0, 512.0, 100).len(), 100);
        assert!(peaks(&media, "nothex!").is_none());
    }
    #[test]
    fn synthetic_shape() {
        let p = synthetic(10, 20);
        assert_eq!((p.tracks.len(), p.clip_count()), (10, 200));
    }
}
