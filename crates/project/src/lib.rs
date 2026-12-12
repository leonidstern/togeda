//! Native read side of a Togeda project. Opens a `.togeda` zip (or a doc already loaded) and reads
//! everything the TypeScript model reads (web/src/arrange/model.ts, session.ts, collab.ts) into
//! plain data: `Song` (see `types`), with an `extra` map where a key is not modeled. `Project` is
//! the small timeline view the GPUI spike draws, built from a `Song`.
//! Parity with the TypeScript model: `parity/README` in crates/project/README.md.
pub mod alt;
pub mod alt_groups;
pub mod cache;
pub mod audio;
pub mod backup;
pub mod canon;
pub mod check;
pub mod chat_images;
pub mod clean;
pub mod comment_export;
pub mod comments;
pub mod edit;
pub mod fader;
pub mod file;
pub mod find_audio;
pub mod import;
pub mod inbox;
pub mod inuse;
pub mod link;
pub mod locks;
pub mod music;
pub mod peer;
pub mod read;
pub mod schema;
pub mod silence;
pub mod smf;
pub mod tempo;
pub mod timecode;
pub mod timefmt;
pub mod transcribe;
pub mod types;
pub mod util;

pub use file::{open_song, read_parts, Parts};
pub use types::Song;

/// The first of `ids` (in their order) whose clip passes `pick`, in one walk over the clips: a selection can be every
/// clip (Select All in a 5,000-clip session), and asking each id against every clip took 25 million compares a redraw.
/// The song's clips whose ids are in `ids`, in the song's order. A few ids (a click's selection) are compared
/// directly, more (Select All) through a set: hashing every clip's id for one selected clip cost more than the rest.
pub fn clips_of<'a>(song: &'a Song, ids: &[String]) -> Vec<&'a std::sync::Arc<types::Clip>> {
    if ids.is_empty() { return vec![]; }
    if ids.len() <= 8 { return song.clips.iter().filter(|c| ids.iter().any(|i| *i == c.id)).collect(); }
    let set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    song.clips.iter().filter(|c| set.contains(c.id.as_str())).collect()
}

pub fn first_of(song: &Song, ids: &[String], pick: impl Fn(&types::Clip) -> bool) -> Option<String> {
    if ids.len() <= 4 { return ids.iter().find(|id| song.clips.iter().any(|c| &c.id == *id && pick(c))).cloned(); }
    let at: std::collections::HashMap<&str, usize> = ids.iter().enumerate().rev().map(|(i, id)| (id.as_str(), i)).collect();
    song.clips.iter().filter_map(|c| at.get(c.id.as_str()).filter(|_| pick(c)).copied()).min().map(|i| ids[i].clone())
}

use anyhow::Result;
use std::path::Path;

pub const PPQ: f64 = tempo::PPQ; // ticks per beat (crates/project/src/edit/quantize.rs)
/// Track colors by the model's color index (web/src/theme.css --color-track-N): the earthy palette (Leo 2026-12-02, P5). Slots 3 and 9 are retired (they needed
/// white label text, Leo 2026-12-01) and show as slot 1, so a stored index keeps its meaning (design/tokens.json).
pub const PALETTE: [u32; 12] = [
    0xd9a066, 0xc97b63, 0xc8b04a, 0xc97b63, 0x9fbe7a, 0x7ab8aa, 0x7fafd0, 0xaa9cd4, 0xd49bc0, 0xc97b63, 0xe4c493, 0xb3b3b3,
];
/// The slots new tracks take, in order, and the color menus offer: every slot but the retired ones.
pub const KEPT: [i64; 10] = [0, 1, 2, 4, 5, 6, 7, 8, 10, 11];
/// The color index the n-th new track takes.
pub fn next_color(n: usize) -> i64 { KEPT[n % KEPT.len()] }
/// Slot `c` (mod 12) for a new track or return, a retired slot moved on to the next kept one, so a third new track never
/// paints as the first. Other slots stay what the model gave (the TypeScript replicas' colors, crates/fixtures).
pub fn kept_color(c: usize) -> i64 { let c = (c % 12) as i64; if KEPT.contains(&c) { c } else { c + 1 } }

#[derive(Debug, Clone, Default)]
pub struct Project {
    pub name: String, pub bpm: f64, pub tracks: Vec<Track>,
    /// The return tracks (A to D), in order: rows pinned above Main at the foot of the arrangement, with no clips.
    pub returns: Vec<Track>,
}
#[derive(Debug, Clone, Default)]
pub struct Track {
    pub id: String, pub name: String, pub color: u32, pub midi: bool,
    /// A group (Logic's summing stack: its members sit under it) or a VCA (a fader for other tracks): a row with no
    /// clips of its own. `closed`: the group was made closed (tidy, Combine into Kit), so it starts folded.
    pub group: bool, pub vca: bool, pub closed: bool,
    /// The groups it sits in, outermost first.
    pub parents: Vec<String>,
    /// The track's own clips (not on a take lane), by start.
    pub clips: Vec<Clip>,
    /// Take lanes (Pro Tools' playlists), in their order, each with its clips by start.
    pub lanes: Vec<TakeLane>,
    /// What the track plays from its takes (model.ts compPieces), by start: drawn on the track's row.
    pub comp: Vec<CompPiece>,
}
#[derive(Debug, Clone)]
pub struct TakeLane { pub id: String, pub name: String, pub by: String, pub clips: Vec<Clip> }
/// A stretch of a take that plays on its track: the lane clip `clip` from `start_beats` for `len_beats`.
#[derive(Debug, Clone)]
pub struct CompPiece { pub key: String, pub clip: String, pub lane: String, pub name: String, pub start_beats: f64, pub len_beats: f64 }
/// A note's id as a number (`Clip::note_keys`): the same id gives the same key while the app runs.
pub fn note_key(id: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}
/// A comp piece's own name for drawing caches and source offsets: its take and where it starts, in ticks.
pub fn comp_key(clip: &str, s: f64) -> String { format!("{clip}@{}", s.round() as i64) }
#[derive(Debug, Clone)]
pub struct Clip {
    pub id: String, pub name: String, pub start_beats: f64, pub len_beats: f64,
    pub hash: Option<String>,
    /// (pitch, start, len) in beats from the clip's start on the timeline, as it plays them: its trimmed start skipped,
    /// its loop (`ml`) repeated, cut at its end (MIDI clips only; web main.tsx midiDraw).
    pub notes: Vec<(u8, f64, f64)>,
    /// Each note's velocity (1-127), by the same index as `notes`.
    pub vel: Vec<u8>,
    /// Each note's id as `note_key` (by the same index as `notes`): the notes selected in the piano roll show on the
    /// clip (#838) without a string a note.
    pub note_keys: Vec<u64>,
    /// Where the clip's loop starts over, in beats from the clip's start (a dotted line with notches).
    pub repeats: Vec<f64>,
    /// Its own color (Clip Color), else the track's draws it.
    pub color: Option<u32>,
    /// Clip Mute: drawn faded, not heard.
    pub mute: bool,
    /// Lock Clip (Pro Tools' Time Lock): it is drawn with a "Locked" label and stays where it is.
    pub lock: bool,
    /// Its own fades (clip key `fades`): in and out in beats, and their shapes; None for a MIDI clip.
    pub fades: Option<([f64; 2], [Shape; 2])>,
    /// Its gain line when it has points: (beats from the clip's start, dB with the clip's gain) per point.
    pub gain: Vec<(f64, f64)>,
    /// The lowest and highest pitch of every clip on its track (lanes too), for the arrangement's note pictures: one
    /// scale across the track, so a note moved up shows higher than its neighbor clip's (#843). (0, 0): its own notes.
    pub pitch: (u8, u8),
    /// The crossfade into it from the clip ending where it starts (#849), drawn over both; its own fade-in is part of
    /// it, so `fades` holds 0 there.
    pub xfade: Option<XFade>,
    /// The clip after it crossfades over its end: its fade-out is drawn as part of that crossfade (`fades` holds 0).
    pub xf_tail: bool,
}

/// A crossfade in beats from the project's start: the span the clip before fades out over, the span the clip after
/// fades in over, and the shape they share (`edit::xfade`).
#[derive(Debug, Clone, PartialEq)]
pub struct XFade { pub out: (f64, f64), pub fin: (f64, f64), pub shape: Shape }

/// A clip's gain line in dB at source frame `f` (model.ts gainLineDb): its gain plus the line through `gp` (source
/// frame, dB), straight between points and flat before the first and after the last.
pub fn gain_line_db(gain_db: f64, gp: &[(f64, f64)], f: f64) -> f64 {
    let Some(first) = gp.first() else { return gain_db };
    if f <= first.0 { return gain_db + first.1; }
    for w in gp.windows(2) {
        if f < w[1].0 { return gain_db + w[0].1 + (w[1].1 - w[0].1) * (f - w[0].0) / (w[1].0 - w[0].0); }
    }
    gain_db + gp[gp.len() - 1].1
}

/// A clip's gain line as the timeline draws it: points from the clip's start (beats), dB with the clip's gain. A left
/// trim that cut the line between points starts it with the line's value at the trim, not the earlier point's own.
pub fn clip_gain_points(song: &Song, c: &types::Clip) -> Vec<(f64, f64)> {
    let o = c.span.o;
    let mut v: Vec<(f64, f64)> = vec![];
    if c.gp.iter().any(|p| p.0 < o) { v.push((0.0, gain_line_db(c.gain_db, &c.gp, o))); }
    v.extend(c.gp.iter().filter(|p| p.0 >= o).map(|&(f, _)| (edit::src_to_ticks(song, c, f - o, o) / PPQ, gain_line_db(c.gain_db, &c.gp, f))));
    v
}

/// A fade's shape (model.ts FadeShape): straight, equal power, or bent (a number, its diamond dragged).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape { Lin, Eqp, Bend(f64) }

impl Shape {
    pub fn of(v: Option<&serde_json::Value>) -> Shape {
        match v {
            Some(serde_json::Value::String(s)) if s == "eqp" => Shape::Eqp,
            Some(serde_json::Value::Number(n)) => Shape::Bend(n.as_f64().unwrap_or(0.0)),
            _ => Shape::Lin,
        }
    }
    pub fn value(&self) -> serde_json::Value {
        match self { Shape::Lin => "lin".into(), Shape::Eqp => "eqp".into(), Shape::Bend(b) => (*b).into() }
    }
    /// How loud at `x` (0..1) of the way into a fade-in (model.ts `fadeGain`).
    pub fn gain(&self, x: f64) -> f64 {
        match self {
            Shape::Eqp => (x * std::f64::consts::PI / 2.0).sin(),
            Shape::Bend(b) if *b != 0.0 => x.powf(2f64.powf(-2.0 * b)),
            _ => x,
        }
    }
}
impl Project {
    pub fn clip_count(&self) -> usize { self.tracks.iter().map(|t| t.clips.len()).sum() }
}

impl Song {
    /// The timeline's view of the song: every track's row in the song's order (groups and VCAs too, with no clips of
    /// their own), their arrangement clips with start and length in beats (length under the tempo map and the clip's
    /// warp), and MIDI notes.
    pub fn timeline(&self) -> Project {
        let mut tracks: Vec<Track> = vec![];
        let mut index = std::collections::HashMap::new();
        let by_id: std::collections::HashMap<&str, &types::Track> = self.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
        for t in &self.tracks {
            let mut parents = vec![];
            let mut up = t.parent.as_deref();
            while let Some(p) = up.and_then(|p| by_id.get(p)) {
                if parents.len() >= 16 || parents.contains(&p.id) { break; }
                parents.insert(0, p.id.clone());
                up = p.parent.as_deref();
            }
            if t.group || t.vca {
                tracks.push(Track { id: t.id.clone(), name: t.name.clone(), color: PALETTE[t.color.rem_euclid(12) as usize], group: t.group, vca: t.vca, closed: t.closed, parents, ..Default::default() });
                continue;
            }
            index.insert(t.id.clone(), tracks.len());
            let lanes = t.lanes.iter().map(|l| TakeLane { id: l.id.clone(), name: l.name.clone(), by: l.by.clone(), clips: vec![] }).collect();
            let comp = edit::Editor::comp_pieces(self, t, None).into_iter().map(|(c, s, e)| {
                let lane = c.lane.clone().unwrap_or_default();
                // Named by its take, as the web draws it ("Take 2 · Anna").
                let name = t.lanes.iter().find(|l| l.id == lane).map_or_else(|| c.name.clone(), |l| if l.by.is_empty() { l.name.clone() } else { format!("{} \u{b7} {}", l.name, l.by) });
                CompPiece { key: comp_key(&c.id, s), clip: c.id.clone(), lane, name, start_beats: s / PPQ, len_beats: (e - s) / PPQ }
            }).collect();
            tracks.push(Track { id: t.id.clone(), name: t.name.clone(), color: PALETTE[t.color.rem_euclid(12) as usize], midi: t.midi, clips: vec![], lanes, comp, parents, ..Default::default() });
        }
        let crosses = edit::crossfades(self);
        let into: std::collections::HashMap<&str, &edit::Cross> = crosses.iter().map(|(_, b, x)| (b.as_str(), x)).collect();
        let tails: std::collections::HashSet<&str> = crosses.iter().map(|(a, _, _)| a.as_str()).collect();
        for c in &self.clips {
            let Some(&ti) = index.get(&c.span.t) else { continue };
            // web main.tsx midiDraw: the notes heard in the clip's span (source ticks [o, end)), on the timeline.
            let (notes, vel, note_keys, repeats) = match &c.notes {
                Some(ns) => {
                    let fpt = 60.0 / 120.0 / PPQ * self.rate;
                    let (o, end) = (c.span.o / fpt, (c.span.o + c.span.n) / fpt);
                    // At most 20,000 drawn notes a clip: a long loop of a dense pattern stays cheap to read and draw.
                    let played: Vec<_> = edit::notes_in_max(ns, c.ml, o, end, 20_000).into_iter().filter(|n| !n.off).collect();
                    let notes = played.iter().map(|n| (n.p.clamp(0, 127) as u8, (n.t.max(o) - o) / PPQ, ((n.t + n.d).min(end) - n.t.max(o)) / PPQ)).collect();
                    let vel = played.iter().map(|n| n.v.clamp(1, 127) as u8).collect();
                    let keys = played.iter().map(|n| note_key(&n.id)).collect();
                    let mut repeats = vec![];
                    if let Some((ls, ll)) = c.ml.filter(|m| m.1 > 0.0) {
                        let mut t = ls + (((o - ls) / ll).floor() + 1.0).max(1.0) * ll;
                        while t < end && repeats.len() < 4096 { if t > o { repeats.push((t - o) / PPQ); } t += ll; }
                    }
                    (notes, vel, keys, repeats)
                }
                None => {
                    // A looping audio clip: where each pass starts again (its offset's pass ends first).
                    let mut repeats = vec![];
                    if let (false, Some((a, len))) = (c.midi, c.ml.filter(|m| m.1 > 0.0)) {
                        let o = c.span.o;
                        let mut d = len - (o - a).rem_euclid(len);
                        while d < c.span.n - 0.5 && repeats.len() < 4096 { repeats.push(edit::src_to_ticks(self, c, d, o) / PPQ); d += len; }
                    }
                    (vec![], vec![], vec![], repeats)
                }
            };
            // Audio clips always carry their fades (0 without), so the handles are there to drag one out.
            let fades = (!c.midi && c.notes.is_none() && self.tempo.is_some()).then(|| {
                let a = match &c.fades { Some(serde_json::Value::Array(a)) => a.clone(), _ => vec![] };
                let n = |i: usize| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, c.span.n);
                let fin = if n(0) > 0.0 { edit::src_to_ticks(self, c, n(0), c.span.o) / PPQ } else { 0.0 };
                let fout = if n(1) > 0.0 { edit::src_to_ticks(self, c, n(1), c.span.o + c.span.n - n(1)) / PPQ } else { 0.0 };
                ([fin, fout], [Shape::of(a.get(2)), Shape::of(a.get(3))])
            });
            let xfade = into.get(c.id.as_str()).map(|x| XFade { out: (x.out.0 / PPQ, x.out.1 / PPQ), fin: (x.fin.0 / PPQ, x.fin.1 / PPQ), shape: x.shape.clone() });
            let xf_tail = tails.contains(c.id.as_str());
            let fades = fades.map(|(mut l, sh)| { if xfade.is_some() { l[0] = 0.0; } if xf_tail { l[1] = 0.0; } (l, sh) });
            let gain = clip_gain_points(self, c);
            let clip = Clip {
                id: c.id.clone(), name: c.name.clone(), start_beats: c.span.s / PPQ, len_beats: (c.end_tick - c.span.s) / PPQ,
                hash: c.blob.clone(), notes, vel, note_keys, repeats,
                color: c.color.map(|i| PALETTE[i.rem_euclid(12) as usize]), mute: c.mute, lock: c.lock, fades, gain, pitch: (0, 0), xfade, xf_tail,
            };
            match &c.lane {
                None => tracks[ti].clips.push(clip),
                // A take on a lane the track no longer lists plays nowhere and shows nowhere (model.ts: lane rows only).
                Some(l) => if let Some(lane) = tracks[ti].lanes.iter_mut().find(|x| &x.id == l) { lane.clips.push(clip) },
            }
        }
        let by_start = |a: &Clip, b: &Clip| a.start_beats.partial_cmp(&b.start_beats).unwrap();
        for t in &mut tracks {
            t.clips.sort_by(by_start);
            for l in &mut t.lanes { l.clips.sort_by(by_start); }
            // One pitch scale for the track's note pictures (#843).
            let all = t.clips.iter().chain(t.lanes.iter().flat_map(|l| l.clips.iter())).flat_map(|c| c.notes.iter().map(|n| n.0));
            let (lo, hi) = all.fold((127u8, 0u8), |(l, h), p| (l.min(p), h.max(p)));
            if lo <= hi {
                for c in t.clips.iter_mut().chain(t.lanes.iter_mut().flat_map(|l| l.clips.iter_mut())) { c.pitch = (lo, hi); }
            }
        }
        let returns = self.returns.iter().map(|t| Track { id: t.id.clone(), name: t.name.clone(), color: PALETTE[t.color.rem_euclid(12) as usize], ..Default::default() }).collect();
        Project { name: self.name.clone(), bpm: self.bpm, tracks, returns }
    }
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
            notes: if midi { (0..16).map(|k| (48 + (rnd() * 24.0) as u8, k as f64 * 0.5, 0.5)).collect() } else { vec![] }, vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![],
            color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false,
        }).collect();
        Track { id: format!("t{i}"), name: format!("Track {}", i + 1), color: PALETTE[i % 12], midi, clips, lanes: vec![], comp: vec![], ..Default::default() }
    }).collect();
    Project { name: "Synthetic".into(), bpm: 124.0, tracks, returns: vec![] }
}

/// Waveform summary (peaks-v1, "PKS1", little-endian; native/include/daw/media.h).
#[derive(Debug, Clone)]
pub struct Peaks {
    pub rate: u32, pub channels: u32, pub frames: u64,
    /// (source frames per peak, data), in the file's order: peaks-v1 writes them fine to coarse (64, 512, 4096,
    /// 32768; native/include/daw/media.h), the guide's and lab's made-up peaks coarse to fine. Read them through
    /// `finest` and `level_for`, which go by size, never by place. Data is `count * channels` pairs of
    /// (min, max) as sample * 127, channel-interleaved per peak.
    pub levels: Vec<PeakLevel>,
}
#[derive(Debug, Clone)]
pub struct PeakLevel { pub frames_per_peak: u32, pub count: u32, pub data: Vec<(i8, i8)> }
impl Peaks {
    /// The finest level (fewest frames a peak), whichever order the levels came in. The timeline drew a file's own
    /// samples once a pixel covered under half of `levels.last()`, which in a real peaks-v1 file is the coarsest
    /// (32768): nearly every zoom read samples, more chunks than the store keeps, and each frame some clips fell back
    /// to peaks and the next drew samples again (the waveforms flickered at some zooms, Leo 2026-12-07).
    pub fn finest(&self) -> Option<&PeakLevel> {
        self.levels.iter().min_by_key(|l| l.frames_per_peak)
    }
    /// The coarsest level still at least as fine as `frames_per_col` (else the finest), by size, not by place.
    pub fn level_for(&self, frames_per_col: f64) -> &PeakLevel {
        let w = frames_per_col.max(1.0);
        self.levels.iter().filter(|l| l.frames_per_peak as f64 <= w).max_by_key(|l| l.frames_per_peak)
            .or_else(|| self.finest())
            .unwrap_or(&self.levels[0])
    }
    /// Picks the coarsest level still at least as fine as `frames_per_px` and returns
    /// `(min, max)` in -1..1 for channel 0 across `[from_frame, from_frame + px * frames_per_px)`, one per pixel.
    pub fn columns(&self, from_frame: u64, frames_per_px: f64, px: usize) -> Vec<(f32, f32)> {
        self.columns_at(from_frame as f64, frames_per_px, px)
    }
    /// As `columns`, from a frame that may be fractional or before the file (those columns are silent): the timeline
    /// asks for columns tied to the file's frame 0 (editor_core::samples::Grid), so scrolling never re-cuts them.
    /// Columns `k0..k0+n` of a grid `frames_per_col` wide from frame 0 (column k covers k·w to (k+1)·w): the same
    /// values whichever range is asked for, so a range kept from one frame matches what the next would read.
    pub fn columns_k(&self, k0: i64, frames_per_col: f64, n: usize) -> Vec<(f32, f32)> {
        let lv = self.level_for(frames_per_col);
        (0..n).map(|i| { let k = k0 + i as i64; self.column_of(lv, k as f64 * frames_per_col, (k + 1) as f64 * frames_per_col) }).collect()
    }
    fn column_of(&self, lv: &PeakLevel, fa: f64, fb: f64) -> (f32, f32) {
        if fb <= 0.0 { return (0.0, 0.0); }
        let per = lv.frames_per_peak as f64;
        let a = (fa.max(0.0) / per) as usize;
        let b = ((fb / per).ceil() as usize).max(a + 1);
        let (mut lo, mut hi) = (127i16, -127i16);
        for p in a..b.min(lv.count as usize) {
            let (l, h) = lv.data[p * self.channels as usize];
            lo = lo.min(l as i16); hi = hi.max(h as i16);
        }
        if lo > hi { (0.0, 0.0) } else { (lo as f32 / 127.0, hi as f32 / 127.0) }
    }
    pub fn columns_at(&self, from_frame: f64, frames_per_px: f64, px: usize) -> Vec<(f32, f32)> {
        let lv = self.level_for(frames_per_px);
        let per = lv.frames_per_peak as f64;
        (0..px).map(|i| {
            let (fa, fb) = (from_frame + i as f64 * frames_per_px, from_frame + (i + 1) as f64 * frames_per_px);
            if fb <= 0.0 { return (0.0, 0.0); }
            let a = (fa.max(0.0) / per) as usize;
            let b = ((fb / per).ceil() as usize).max(a + 1);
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
    peaks_from(&std::fs::read(media_root.join("cache").join(format!("{hash}.peaks-v1"))).ok()?)
}

/// Reads peaks-v1 bytes (a cache file, or what the app sends with a file it made); None if malformed.
pub fn peaks_from(b: &[u8]) -> Option<Peaks> {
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
    fn clips_of_finds_the_same_clips_for_few_and_many_ids() {
        let song = crate::file::open_song(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/midi.togeda")).unwrap();
        let all: Vec<String> = song.clips.iter().map(|c| c.id.clone()).collect();
        for n in [0, 1, 3, 8, 9, all.len()] {
            let ids: Vec<String> = all.iter().rev().take(n).cloned().chain(["nope".to_string()]).collect();
            let got: Vec<&str> = clips_of(&song, &ids).iter().map(|c| c.id.as_str()).collect();
            let want: Vec<&str> = song.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| c.id.as_str()).collect();
            assert_eq!(got, want, "{n} ids");
        }
    }

    #[test]
    fn first_of_keeps_the_selections_order_for_any_size() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/midi.togeda");
        let song = crate::file::open_song(&path).unwrap();
        let mut ids: Vec<String> = song.clips.iter().map(|c| c.id.clone()).rev().collect();
        let naive = |ids: &[String], pick: &dyn Fn(&types::Clip) -> bool| ids.iter().find(|id| song.clips.iter().any(|c| &c.id == *id && pick(c))).cloned();
        let midi = |c: &types::Clip| c.notes.is_some();
        let audio = |c: &types::Clip| c.notes.is_none();
        // Padded past the small-selection shortcut with ids no clip has, as a stale selection can.
        ids.extend((0..10).map(|i| format!("gone{i}")));
        for n in 1..=ids.len() {
            assert_eq!(first_of(&song, &ids[..n], midi), naive(&ids[..n], &midi), "midi, first {n}");
            assert_eq!(first_of(&song, &ids[..n], audio), naive(&ids[..n], &audio), "audio, first {n}");
        }
        assert_eq!(first_of(&song, &[], midi), None);
    }
    #[test]
    fn midi_clips_draw_what_they_play() {
        // A MIDI clip trimmed at its start and looping: its notes start at its start, repeat each loop, end at its end.
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/midi.togeda");
        let mut song = crate::file::open_song(&path).unwrap();
        let i = song.clips.iter().position(|c| c.notes.as_ref().is_some_and(|n| !n.is_empty())).unwrap();
        let fpt = 60.0 / 120.0 / PPQ * song.rate;
        let c = std::sync::Arc::make_mut(&mut song.clips[i]);
        let ns = c.notes.as_mut().unwrap();
        ns.truncate(1);
        ns[0].t = 0.0; ns[0].d = PPQ / 2.0; ns[0].v = 127; ns[0].off = false; ns[0].op = None;
        c.ml = Some((0.0, PPQ)); // a one-beat loop
        c.span.o = PPQ / 2.0 * fpt; // starts half a beat in
        c.span.n = 4.0 * PPQ * fpt; // four beats long
        let id = c.id.clone();
        let p = song.timeline();
        let clip = p.tracks.iter().flat_map(|t| &t.clips).find(|x| x.id == id).unwrap();
        let starts: Vec<f64> = clip.notes.iter().map(|n| n.1).collect();
        assert_eq!(starts, vec![0.5, 1.5, 2.5, 3.5], "the first pass's note is before the trimmed start");
        assert!(clip.notes.iter().all(|n| (n.2 - 0.5).abs() < 1e-9));
        assert_eq!(clip.vel, vec![127; 4]);
        assert_eq!(clip.repeats, vec![0.5, 1.5, 2.5, 3.5]);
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
    fn levels_go_by_size_not_place() {
        // peaks-v1 as the media store writes it: fine to coarse (64, 512, 4096, 32768); the made-up peaks coarse to fine.
        let lv = |per: u32| PeakLevel { frames_per_peak: per, count: 1, data: vec![(-1, 1)] };
        let real = Peaks { rate: 48000, channels: 1, frames: 64, levels: [64, 512, 4096, 32768].map(lv).to_vec() };
        let made = Peaks { rate: 48000, channels: 1, frames: 64, levels: [32768, 4096, 512, 64].map(lv).to_vec() };
        for pk in [&real, &made] {
            assert_eq!(pk.finest().unwrap().frames_per_peak, 64, "the finest, whichever order");
            assert_eq!(pk.level_for(10.0).frames_per_peak, 64);
            assert_eq!(pk.level_for(600.0).frames_per_peak, 512);
            assert_eq!(pk.level_for(5000.0).frames_per_peak, 4096);
            assert_eq!(pk.level_for(1e9).frames_per_peak, 32768);
        }
    }
    #[test]
    fn synthetic_shape() {
        let p = synthetic(10, 20);
        assert_eq!((p.tracks.len(), p.clip_count()), (10, 200));
    }
}
