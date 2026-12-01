//! Native read side of a Togeda project. Opens a `.togeda` zip (or a doc already loaded) and reads
//! everything the TypeScript model reads (web/src/arrange/model.ts, session.ts, collab.ts) into
//! plain data: `Song` (see `types`), with an `extra` map where a key is not modeled. `Project` is
//! the small timeline view the GPUI spike draws, built from a `Song`.
//! Parity with the TypeScript model: `parity/README` in editor/project/README.md.
pub mod canon;
pub mod comments;
pub mod edit;
pub mod file;
pub mod peer;
pub mod read;
pub mod schema;
pub mod tempo;
pub mod types;
pub mod util;

pub use file::{open_song, read_parts, Parts};
pub use types::Song;

use anyhow::Result;
use loro::LoroDoc;
use std::path::Path;

pub const PPQ: f64 = tempo::PPQ; // ticks per beat (web/src/arrange/quantize.ts)
/// Track colors by the model's color index (web/src/theme.css --color-track-N). Slots 3 and 9 are retired (they needed
/// white label text, Leo 2026-12-01) and show as slot 1, so a stored index keeps its meaning (design/tokens.json).
pub const PALETTE: [u32; 12] = [
    0xf18701, 0x7678ed, 0xf7b801, 0x7678ed, 0xf35b04, 0x2ec4b6, 0xe05780, 0x4ea8de, 0xe9c46a, 0x7678ed, 0xb8b8ff, 0x8d99ae,
];
/// The slots new tracks take, in order, and the color menus offer: every slot but the retired ones.
pub const KEPT: [i64; 10] = [0, 1, 2, 4, 5, 6, 7, 8, 10, 11];
/// The color index the n-th new track takes.
pub fn next_color(n: usize) -> i64 { KEPT[n % KEPT.len()] }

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

impl Song {
    /// The timeline's view of the song: tracks that hold clips (not groups or VCAs), their arrangement clips
    /// with start and length in beats (length under the tempo map and the clip's warp), and MIDI notes.
    pub fn timeline(&self) -> Project {
        let mut tracks: Vec<Track> = vec![];
        let mut index = std::collections::HashMap::new();
        for t in self.tracks.iter().filter(|t| !t.group && !t.vca) {
            index.insert(t.id.clone(), tracks.len());
            tracks.push(Track { id: t.id.clone(), name: t.name.clone(), color: PALETTE[t.color.rem_euclid(12) as usize], midi: t.midi, clips: vec![] });
        }
        for c in &self.clips {
            let Some(&ti) = index.get(&c.span.t) else { continue };
            let notes = c.notes.iter().flatten().map(|n| (n.p as u8, n.t / PPQ, n.d / PPQ)).collect();
            tracks[ti].clips.push(Clip {
                id: c.id.clone(), name: c.name.clone(), start_beats: c.span.s / PPQ, len_beats: (c.end_tick - c.span.s) / PPQ,
                hash: c.blob.clone(), notes,
            });
        }
        for t in &mut tracks { t.clips.sort_by(|a, b| a.start_beats.partial_cmp(&b.start_beats).unwrap()); }
        Project { name: self.name.clone(), bpm: self.bpm, tracks }
    }
}

/// Reads the timeline view out of an already loaded song doc.
pub fn read_doc(doc: &LoroDoc, name: String) -> Result<Project> {
    let song = read::read_song(read::Inputs { doc, project_id: None, name_hint: name, comments: None, versions: vec![], plugins: Default::default() });
    Ok(song.timeline())
}

/// Opens a `.togeda` (the zip with `song.loro`, or a first-version bare snapshot) as the timeline view.
pub fn open(path: &Path) -> Result<Project> {
    Ok(open_song(path)?.timeline())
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
        Track { id: format!("t{i}"), name: format!("Track {}", i + 1), color: PALETTE[next_color(i) as usize], midi, clips }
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
