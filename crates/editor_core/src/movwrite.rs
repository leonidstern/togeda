//! Export Video, For the Editor (port of web/src/arrange/mov.ts and movwrite.ts): a QuickTime movie with the
//! picture copied from the linked file as it is, sample for sample, and the Main mix as uncompressed PCM.
//! Every track but sound (the picture, the timecode track) is copied with its own header, only its chunk
//! offsets change; the source's own sound tracks are left out; the new sound track starts at movie time 0.
//! Works on files: only the `moov` box is read into memory, the chunks and the WAV stream through a buffered writer.

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// One box: where it starts in the buffer, its whole size, and where its contents start.
#[derive(Clone, Copy, Debug)]
struct Bx {
    ty: [u8; 4],
    at: usize,
    size: usize,
    body: usize,
}

/// A track copied from the source: its `trak` box and its chunks.
#[derive(Clone, Debug)]
struct Copied {
    trak: Bx,
    offsets: Bx,
    id: u32,
    chunks: Vec<Chunk>,
}

/// A chunk: file offset, bytes, start time in seconds.
#[derive(Clone, Copy, Debug)]
struct Chunk {
    at: u64,
    size: u64,
    t: f64,
}

/// What Export Video needs from the linked file's header.
#[derive(Clone, Debug)]
pub struct MovSource {
    /// "ProRes 422 HQ", "H.264": the picture's codec, by its sample entry.
    pub codec: String,
    /// The picture's length in seconds (its track's media duration).
    pub dur: f64,
    /// Why the picture can't be copied (the dialog says so), else None.
    pub problem: Option<String>,
    moov: Vec<u8>,
    mvhd: Option<Bx>,
    timescale: u32,
    tracks: Vec<Copied>,
}

const CODECS: &[(&str, &str)] = &[
    ("avc1", "H.264"), ("avc3", "H.264"), ("hvc1", "H.265"), ("hev1", "H.265"), ("vp09", "VP9"), ("av01", "AV1"), ("mp4v", "MPEG-4"),
    ("apch", "ProRes 422 HQ"), ("apcn", "ProRes 422"), ("apcs", "ProRes 422 LT"), ("apco", "ProRes 422 Proxy"),
    ("ap4h", "ProRes 4444"), ("ap4x", "ProRes 4444 XQ"),
    ("AVdh", "DNxHR"), ("AVdn", "DNxHD"), ("jpeg", "Photo JPEG"), ("mjpa", "Motion JPEG"),
];

// ---------- Reading ----------

fn g32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn g64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// The boxes between `from` and `to`, stopping at the first one that doesn't fit.
fn boxes(b: &[u8], from: usize, to: usize) -> Vec<Bx> {
    let mut out = Vec::new();
    let to = to.min(b.len());
    let mut at = from;
    while at + 8 <= to {
        let mut size = g32(b, at).unwrap_or(0) as usize;
        let mut body = at + 8;
        let ty = [b[at + 4], b[at + 5], b[at + 6], b[at + 7]];
        if size == 1 {
            if at + 16 > to {
                break;
            }
            size = g64(b, at + 8).unwrap_or(0) as usize;
            body = at + 16;
        } else if size == 0 {
            size = to - at;
        }
        if size < body - at || at.saturating_add(size) > to {
            break;
        }
        out.push(Bx { ty, at, size, body });
        at += size;
    }
    out
}
fn child(b: &[u8], x: &Bx, ty: &[u8; 4]) -> Option<Bx> {
    boxes(b, x.body, x.at + x.size).into_iter().find(|c| &c.ty == ty)
}
fn path(b: &[u8], x: &Bx, tys: &[&[u8; 4]]) -> Option<Bx> {
    let mut x = *x;
    for t in tys {
        x = child(b, &x, t)?;
    }
    Some(x)
}

/// The file's moov box, found by reading only the top-level box headers (seeking past `mdat`).
fn read_moov(f: &mut File, len: u64) -> Result<Option<Vec<u8>>, String> {
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut h = vec![0u8; 16.min((len - at) as usize)];
        f.read_exact(&mut h).map_err(|e| e.to_string())?;
        let mut size = g32(&h, 0).unwrap_or(0) as u64;
        if size == 1 && h.len() >= 16 {
            size = g64(&h, 8).unwrap_or(0);
        } else if size == 0 {
            size = len - at;
        }
        // A box past the file's end (or one whose size would wrap the offset) ends the search.
        if size < 8 || size > len - at {
            return Ok(None);
        }
        if &h[4..8] == b"moov" {
            if size > 256 << 20 || at + size > len {
                return Ok(None);
            }
            f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
            let mut b = vec![0u8; size as usize];
            f.read_exact(&mut b).map_err(|e| e.to_string())?;
            return Ok(Some(b));
        }
        at += size;
    }
    Ok(None)
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn fail(problem: String) -> MovSource {
    MovSource { codec: String::new(), dur: 0.0, problem: Some(problem), moov: Vec::new(), mvhd: None, timescale: 0, tracks: Vec::new() }
}

/// Reads what Export Video needs from the linked file's header. An unreadable or unsuitable file is
/// `Ok` with `problem` set (as the dialog shows it); `Err` is only an I/O failure.
pub fn probe(path: &Path) -> Result<MovSource, String> {
    let name = name_of(path);
    let mut f = File::open(path).map_err(|e| format!("{name}: {e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let Some(b) = read_moov(&mut f, len)? else { return Ok(fail(format!("Togeda can't read {name}'s header."))) };
    Ok(match parse(b, &name, len) {
        Some(Ok(s)) => s,
        Some(Err(problem)) => fail(problem),
        None => fail(format!("Togeda can't read {name}'s header.")),
    })
}

/// `None`: the header runs past its own bytes. `Some(Err)`: a problem to tell the person.
fn parse(b: Vec<u8>, name: &str, file_len: u64) -> Option<Result<MovSource, String>> {
    // The root's own header: 8 bytes, or 16 with a 64-bit size.
    let root = *boxes(&b, 0, b.len()).first()?;
    if child(&b, &root, b"mvex").is_some() {
        return Some(Err(format!("{name} is a fragmented MP4, which can't be copied yet. Export an ordinary MP4 or MOV from the editing app.")));
    }
    let Some(mvhd) = child(&b, &root, b"mvhd") else { return Some(Err(format!("{name} has no movie header."))) };
    let timescale = g32(&b, mvhd.body + if *b.get(mvhd.body)? == 1 { 20 } else { 12 })?;
    let mut tracks = Vec::new();
    let (mut codec, mut dur) = (String::new(), 0.0);
    for trak in boxes(&b, root.body, b.len()) {
        if &trak.ty != b"trak" {
            continue;
        }
        let hdlr = path(&b, &trak, &[b"mdia", b"hdlr"]);
        let kind: [u8; 4] = match hdlr {
            Some(h) => b.get(h.body + 8..h.body + 12)?.try_into().ok()?,
            None => [0; 4],
        };
        if &kind == b"soun" {
            continue; // the video's own sound: replaced by the mix
        }
        let (Some(tkhd), Some(mdhd), Some(stbl)) =
            (child(&b, &trak, b"tkhd"), path(&b, &trak, &[b"mdia", b"mdhd"]), path(&b, &trak, &[b"mdia", b"minf", b"stbl"]))
        else {
            continue;
        };
        let id = g32(&b, tkhd.body + if *b.get(tkhd.body)? == 1 { 20 } else { 12 })?;
        let v1 = *b.get(mdhd.body)? == 1;
        let scale = g32(&b, mdhd.body + if v1 { 20 } else { 12 })?;
        let media_dur = if v1 { g64(&b, mdhd.body + 24)? as f64 } else { g32(&b, mdhd.body + 16)? as f64 };
        if let Some(dref) = path(&b, &trak, &[b"mdia", b"minf", b"dinf", b"dref"]) {
            for e in boxes(&b, dref.body + 8, dref.at + dref.size) {
                if g32(&b, e.body)? & 1 == 0 {
                    return Some(Err(format!("{name} plays its picture from other files (a reference movie). Export a self-contained movie from the editing app.")));
                }
            }
        }
        let offsets = child(&b, &stbl, b"stco").or_else(|| child(&b, &stbl, b"co64"));
        let (stsc, stsz, stts) = (child(&b, &stbl, b"stsc"), child(&b, &stbl, b"stsz"), child(&b, &stbl, b"stts"));
        let (Some(offsets), Some(stsc), Some(stts), Some(stsz)) = (offsets, stsc, stts, stsz) else {
            if &kind == b"vide" {
                return Some(Err(format!("Togeda can't read where {name}'s frames are.")));
            }
            continue;
        };
        // Sample sizes, decode times, and samples per chunk.
        let n = g32(&b, stsz.body + 8)? as usize;
        let fixed = g32(&b, stsz.body + 4)? as u64;
        let size = |i: usize| -> Option<u64> { if fixed != 0 { Some(fixed) } else { Some(g32(&b, stsz.body + 12 + i * 4)? as u64) } };
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for i in 0..g32(&b, stsc.body + 4)? as usize {
            runs.push((g32(&b, stsc.body + 8 + i * 12)?, g32(&b, stsc.body + 12 + i * 12)?));
        }
        let mut deltas: Vec<(u32, u32)> = Vec::new();
        for i in 0..g32(&b, stts.body + 4)? as usize {
            deltas.push((g32(&b, stts.body + 8 + i * 8)?, g32(&b, stts.body + 12 + i * 8)?));
        }
        let wide = &offsets.ty == b"co64";
        let count = g32(&b, offsets.body + 4)? as usize;
        let mut chunks = Vec::new();
        let (mut r, mut sample, mut d) = (0usize, 0usize, 0usize);
        let mut left = deltas.first().map_or(0, |x| x.0 as i64);
        let mut time = 0u64;
        let mut c = 0usize;
        while c < count && sample < n {
            while r + 1 < runs.len() && runs[r + 1].0 as usize <= c + 1 {
                r += 1;
            }
            let at = if wide { g64(&b, offsets.body + 8 + c * 8)? } else { g32(&b, offsets.body + 8 + c * 4)? as u64 };
            let mut bytes = 0u64;
            let t = if scale == 0 { 0.0 } else { time as f64 / scale as f64 };
            let per = runs.get(r).map_or(0, |x| x.1);
            let mut k = 0;
            while k < per && sample < n {
                bytes += size(sample)?;
                while left == 0 && d + 1 < deltas.len() {
                    d += 1;
                    left = deltas[d].0 as i64;
                }
                time += deltas.get(d).map_or(0, |x| x.1 as u64);
                left -= 1;
                k += 1;
                sample += 1;
            }
            if at + bytes > file_len {
                return Some(Err(format!("{name} is shorter than its header says: it may still be copying, or be damaged.")));
            }
            chunks.push(Chunk { at, size: bytes, t });
            c += 1;
        }
        if &kind == b"vide" && codec.is_empty() {
            let entry = child(&b, &stbl, b"stsd").and_then(|s| boxes(&b, s.body + 8, s.at + s.size).into_iter().next());
            codec = match entry {
                Some(e) => {
                    let ty = String::from_utf8_lossy(&e.ty).into_owned();
                    CODECS.iter().find(|(k, _)| *k == ty).map_or_else(|| ty.trim().to_string(), |(_, v)| v.to_string())
                }
                None => "video".to_string(),
            };
            dur = if scale != 0 { media_dur / scale as f64 } else { 0.0 };
        }
        tracks.push(Copied { trak, offsets, id, chunks });
    }
    if codec.is_empty() {
        return Some(Err(format!("{name} has no picture track.")));
    }
    Some(Ok(MovSource { codec, dur, problem: None, moov: b, mvhd: Some(mvhd), timescale, tracks }))
}

// ---------- Writing ----------

fn u16b(v: u16) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}
fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn u64b(v: u64) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}
fn u64s(v: &[u64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn pascal(s: &str) -> Vec<u8> {
    let mut o = vec![s.len() as u8];
    o.extend_from_slice(s.as_bytes());
    o
}
fn bx(ty: &str, parts: &[&[u8]]) -> Vec<u8> {
    let n = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut o = Vec::with_capacity(n);
    o.extend_from_slice(&(n as u32).to_be_bytes());
    o.extend_from_slice(ty.as_bytes());
    for p in parts {
        o.extend_from_slice(p);
    }
    o
}
fn full(ty: &str, version: u32, flags: u32, parts: &[&[u8]]) -> Vec<u8> {
    let head = u32s(&[((version & 255) << 24) | (flags & 0xff_ffff)]);
    let mut all: Vec<&[u8]> = vec![&head];
    all.extend_from_slice(parts);
    bx(ty, &all)
}

/// A copy of `b`'s box with the box at `swap_at` replaced, rebuilding the containers around it.
fn rebuild(b: &[u8], x: &Bx, swap_at: usize, swap: &[u8]) -> Vec<u8> {
    if x.at == swap_at {
        return swap.to_vec();
    }
    if ![b"trak", b"mdia", b"minf", b"stbl"].iter().any(|t| **t == x.ty) {
        return b[x.at..x.at + x.size].to_vec();
    }
    let kids: Vec<Vec<u8>> = boxes(b, x.body, x.at + x.size).iter().map(|c| rebuild(b, c, swap_at, swap)).collect();
    let refs: Vec<&[u8]> = kids.iter().map(|k| k.as_slice()).collect();
    bx(&String::from_utf8_lossy(&x.ty), &refs)
}

fn identity() -> Vec<u8> {
    u32s(&[0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000])
}

struct Sound {
    rate: u32,
    ch: u32,
    bits: u32,
    frames: u64,
    chunk_frames: u64,
}

/// The Main mix's track: `lpcm` (sound description version 2), little-endian signed integers.
fn sound_trak(id: u32, movie_scale: u32, s: &Sound, offsets: &[u64]) -> Vec<u8> {
    let (rate, ch, bits, frames) = (s.rate, s.ch, s.bits, s.frames);
    let frame = ch * (bits / 8);
    let movie_dur = ((frames as f64 / rate as f64) * movie_scale as f64).round() as u64;
    let long = frames > 0xffff_ffff || movie_dur > 0xffff_ffff;
    let t = |v: u64| if long { u64b(v) } else { u32s(&[v as u32]) };
    let zero = t(0);
    let tkhd = full(
        "tkhd", long as u32, 0x7,
        &[&zero, &zero, &u32s(&[id, 0]), &t(movie_dur), &u32s(&[0, 0]), &u16b(0), &u16b(0), &u16b(0x0100), &u16b(0), &identity(), &u32s(&[0, 0])],
    );
    let mdhd = full("mdhd", long as u32, 0, &[&zero, &zero, &u32s(&[rate]), &t(frames), &u16b(0x55c4), &u16b(0)]); // "und"
    let hdlr = full("hdlr", 0, 0, &[b"mhlr", b"soun", &u32s(&[0, 0, 0]), &pascal("Main")]);
    let entry = bx(
        "lpcm",
        &[
            &[0u8; 6], &u16b(1), // reserved, data reference 1
            &u16b(2), &u16b(0), &u32s(&[0]), // version 2, revision, vendor
            &u16b(3), &u16b(16), &u16b(0xfffe), &u16b(0), &u32s(&[0x0001_0000, 72]), // the version 2 constants, size of the struct
            &(rate as f64).to_be_bytes(), &u32s(&[ch, 0x7f00_0000, bits, 4 | 8, frame, 1]), // signed, packed, little-endian
        ],
    );
    let chunks = offsets.len() as u64;
    let last = frames - (chunks - 1) * s.chunk_frames;
    let stsc = if last == s.chunk_frames || chunks == 1 {
        full("stsc", 0, 0, &[&u32s(&[1, 1, if chunks == 1 { frames as u32 } else { s.chunk_frames as u32 }, 1])])
    } else {
        full("stsc", 0, 0, &[&u32s(&[2, 1, s.chunk_frames as u32, 1, chunks as u32, last as u32, 1])])
    };
    let stbl = bx(
        "stbl",
        &[
            &full("stsd", 0, 0, &[&u32s(&[1]), &entry]),
            &full("stts", 0, 0, &[&u32s(&[1, frames as u32, 1])]),
            &stsc,
            &full("stsz", 0, 0, &[&u32s(&[frame, frames as u32])]),
            &full("co64", 0, 0, &[&u32s(&[chunks as u32]), &u64s(offsets)]),
        ],
    );
    let minf = bx(
        "minf",
        &[
            &full("smhd", 0, 0, &[&u16b(0), &u16b(0)]),
            &full("hdlr", 0, 0, &[b"dhlr", b"alis", &u32s(&[0, 0, 0]), &pascal("")]),
            &bx("dinf", &[&full("dref", 0, 0, &[&u32s(&[1]), &full("alis", 0, 1, &[])])]),
            &stbl,
        ],
    );
    bx("trak", &[&tkhd, &bx("mdia", &[&mdhd, &hdlr, &minf])])
}

/// A WAV's format and where its sample data starts and how many bytes it has.
struct Wav {
    ch: u16,
    rate: u32,
    bits: u16,
    at: u64,
    size: u64,
}

fn read_wav(f: &mut File, name: &str) -> Result<Wav, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut h = [0u8; 12];
    f.read_exact(&mut h).map_err(|_| format!("{name} is not a WAV file"))?;
    if &h[0..4] != b"RIFF" || &h[8..12] != b"WAVE" {
        return Err(format!("{name} is not a WAV file"));
    }
    let mut fmt: Option<(u16, u32, u16)> = None;
    let mut at = 12u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut c = [0u8; 8];
        f.read_exact(&mut c).map_err(|e| e.to_string())?;
        let size = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u64;
        if &c[0..4] == b"fmt " && size >= 16 {
            let mut b = vec![0u8; size.min(40) as usize];
            f.read_exact(&mut b).map_err(|e| e.to_string())?;
            let tag = u16::from_le_bytes([b[0], b[1]]);
            let sub = if tag == 0xFFFE && b.len() >= 26 { u16::from_le_bytes([b[24], b[25]]) } else { tag };
            if sub != 1 {
                return Err("the rendered mix is not PCM".into());
            }
            fmt = Some((u16::from_le_bytes([b[2], b[3]]), u32::from_le_bytes([b[4], b[5], b[6], b[7]]), u16::from_le_bytes([b[14], b[15]])));
        } else if &c[0..4] == b"data" {
            let Some((ch, rate, bits)) = fmt else { return Err("the rendered mix has no format".into()) };
            return Ok(Wav { ch, rate, bits, at: at + 8, size: size.min(len - at - 8) });
        }
        at += 8 + size + (size & 1);
    }
    Err("the rendered mix has no sound data".into())
}

/// Where a chunk's bytes come from.
#[derive(Clone, Copy)]
enum Origin {
    Source(u64),
    Wav(u64),
}
struct Item {
    t: f64,
    order: usize,
    size: u64,
    from: Origin,
    /// Index into the copied tracks, or None for the new sound track.
    track: Option<usize>,
    chunk: usize,
}

const BUF: usize = 1 << 20;

/// The movie: `src`'s picture (and timecode) with the WAV's sound, chunks of each interleaved by time, one second
/// of sound per chunk. `progress` gets 0..1; `cancel` set removes `out` and gives Err("cancelled").
pub fn write_mov(src_path: &Path, src: &MovSource, wav: &Path, bits: u16, out: &Path, progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<(), String> {
    if let Some(p) = &src.problem {
        return Err(p.clone());
    }
    if bits != 16 && bits != 24 {
        return Err("the mix must be 16 or 24-bit".into());
    }
    let mut wf = File::open(wav).map_err(|e| format!("{}: {e}", name_of(wav)))?;
    let w = read_wav(&mut wf, &name_of(wav))?;
    if w.bits != bits || w.ch == 0 {
        return Err(format!("the rendered mix is {}-bit, not {bits}-bit", w.bits));
    }
    let mut sf = File::open(src_path).map_err(|e| format!("{}: {e}", name_of(src_path)))?;
    let res = write_inner(src, &mut sf, &mut wf, &w, out, progress, cancel);
    if res.is_err() {
        let _ = std::fs::remove_file(out);
    }
    res
}

fn write_inner(src: &MovSource, sf: &mut File, wf: &mut File, w: &Wav, out: &Path, progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<(), String> {
    let frame = w.ch as u64 * (w.bits as u64 / 8);
    let frames = w.size / frame;
    let per = w.rate as u64; // frames in a chunk: one second
    let mut items: Vec<Item> = Vec::new();
    for (ti, tr) in src.tracks.iter().enumerate() {
        for (ci, c) in tr.chunks.iter().enumerate() {
            items.push(Item { t: c.t, order: ti, size: c.size, from: Origin::Source(c.at), track: Some(ti), chunk: ci });
        }
    }
    let sounds = frames.div_ceil(per).max(1) as usize;
    for i in 0..sounds {
        let n = per.min(frames - i as u64 * per) * frame;
        items.push(Item { t: i as f64, order: src.tracks.len(), size: n, from: Origin::Wav(w.at + i as u64 * per * frame), track: None, chunk: i });
    }
    items.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.order.cmp(&b.order)).then(a.chunk.cmp(&b.chunk)));

    let ftyp = bx("ftyp", &[b"qt  ", &u32s(&[0x2005_0300]), b"qt  "]);
    let mut at = ftyp.len() as u64 + 16; // after the mdat's 64-bit header
    let mut moved: Vec<Vec<u64>> = src.tracks.iter().map(|t| vec![0; t.chunks.len()]).collect();
    let mut sound_at = vec![0u64; sounds];
    for it in &items {
        match it.track {
            None => sound_at[it.chunk] = at,
            Some(t) => moved[t][it.chunk] = at,
        }
        at += it.size;
    }
    let total = at - ftyp.len() as u64;
    let mut mdat = Vec::with_capacity(16);
    mdat.extend_from_slice(&1u32.to_be_bytes());
    mdat.extend_from_slice(b"mdat");
    mdat.extend_from_slice(&total.to_be_bytes());

    let b = &src.moov;
    let id = src.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let mv = src.mvhd.ok_or("no movie header")?;
    let mut mvhd = b[mv.at..mv.at + mv.size].to_vec();
    let l = mvhd.len();
    mvhd[l - 4..].copy_from_slice(&(id + 1).to_be_bytes()); // next track id
    let traks: Vec<Vec<u8>> = src
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| rebuild(b, &t.trak, t.offsets.at, &full("co64", 0, 0, &[&u32s(&[moved[i].len() as u32]), &u64s(&moved[i])])))
        .collect();
    let snd = sound_trak(id, src.timescale, &Sound { rate: w.rate, ch: w.ch as u32, bits: w.bits as u32, frames, chunk_frames: per }, &sound_at);
    let mut parts: Vec<&[u8]> = vec![&mvhd];
    parts.extend(traks.iter().map(|t| t.as_slice()));
    parts.push(&snd);
    let moov_box = bx("moov", &parts);

    let file = File::create(out).map_err(|e| format!("{}: {e}", name_of(out)))?;
    let mut o = BufWriter::with_capacity(BUF, file);
    let io = |e: std::io::Error| e.to_string();
    o.write_all(&ftyp).map_err(io)?;
    o.write_all(&mdat).map_err(io)?;
    let mut buf = vec![0u8; BUF];
    let (mut done, all) = (0u64, total.max(1));
    progress(0.0);
    for it in &items {
        let (f, from) = match it.from {
            Origin::Source(a) => (&mut *sf, a),
            Origin::Wav(a) => (&mut *wf, a),
        };
        f.seek(SeekFrom::Start(from)).map_err(io)?;
        let mut left = it.size;
        while left > 0 {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let n = left.min(BUF as u64) as usize;
            f.read_exact(&mut buf[..n]).map_err(io)?;
            o.write_all(&buf[..n]).map_err(io)?;
            left -= n as u64;
            done += n as u64;
            progress((done as f64 / all as f64).min(1.0));
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    o.write_all(&moov_box).map_err(io)?;
    o.flush().map_err(io)?;
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fullv(ty: &str, parts: &[&[u8]]) -> Vec<u8> {
        full(ty, 0, 0, parts)
    }
    fn hdlr(kind: &str) -> Vec<u8> {
        fullv("hdlr", &[&u32s(&[0]), kind.as_bytes(), &u32s(&[0, 0, 0]), &pascal("x")])
    }
    /// A trak with one sample entry type, chunks of `per` samples of `sizes`, at `offs`.
    fn trak(kind: &str, entry: &str, id: u32, scale: u32, delta: u32, sizes: &[u32], per: u32, offs: &[u32]) -> Vec<u8> {
        let n = sizes.len() as u32;
        let tkhd = fullv("tkhd", &[&u32s(&[0, 0, id]), &[0u8; 68]]);
        let mdhd = fullv("mdhd", &[&u32s(&[0, 0, scale, n * delta, 0])]);
        let stbl = bx("stbl", &[
            &fullv("stsd", &[&u32s(&[1]), &bx(entry, &[&[0u8; 20]])]),
            &fullv("stts", &[&u32s(&[1, n, delta])]),
            &fullv("stsc", &[&u32s(&[1, 1, per, 1])]),
            &fullv("stsz", &[&u32s(&[0, n]), &u32s(sizes)]),
            &fullv("stco", &[&u32s(&[offs.len() as u32]), &u32s(offs)]),
        ]);
        let minf = bx("minf", &[&bx("dinf", &[&fullv("dref", &[&u32s(&[1]), &full("url ", 0, 1, &[])])]), &stbl]);
        bx("trak", &[&tkhd, &bx("mdia", &[&mdhd, &hdlr(kind), &minf])])
    }

    /// ftyp, mdat (video samples 10, 20, 30 bytes in chunks of 2 and 1, the source's own sound of 8 bytes,
    /// a 4-byte timecode sample), moov with vide, soun and tmcd traks. Returns the video samples.
    fn make_source(path: &Path, entry: &str) -> Vec<u8> {
        let ftyp = bx("ftyp", &[b"qt  ", &u32s(&[0]), b"qt  "]);
        let mut data = Vec::new();
        let vid: Vec<u8> = (0..60u8).map(|i| i + 1).collect();
        let start = ftyp.len() as u32 + 8;
        data.extend_from_slice(&vid[..30]); // chunk 1: samples 10 + 20
        data.extend_from_slice(&[0xAA; 8]); // the sound
        data.extend_from_slice(&vid[30..]); // chunk 2: sample 30
        data.extend_from_slice(&[0, 0, 0, 24]); // timecode sample
        let mdat = bx("mdat", &[&data]);
        let mvhd = fullv("mvhd", &[&u32s(&[0, 0, 600, 60]), &[0u8; 80]]);
        let moov = bx("moov", &[
            &mvhd,
            &trak("vide", entry, 1, 600, 20, &[10, 20, 30], 2, &[start, start + 38]),
            &trak("soun", "twos", 2, 48000, 1, &[8], 1, &[start + 30]),
            &trak("tmcd", "tmcd", 3, 600, 60, &[4], 1, &[start + 68]),
        ]);
        let mut f = ftyp;
        f.extend_from_slice(&mdat);
        f.extend_from_slice(&moov);
        std::fs::write(path, f).unwrap();
        vid
    }

    fn make_wav(path: &Path, bits: u16, frames: u32, ext: bool) -> Vec<u8> {
        let frame = 2 * (bits as u32 / 8);
        let data: Vec<u8> = (0..frames * frame).map(|i| (i % 251) as u8).collect();
        let fmt_len: u32 = if ext { 40 } else { 16 };
        let mut f = Vec::new();
        f.extend_from_slice(b"RIFF");
        f.extend_from_slice(&(4 + 8 + fmt_len + 8 + data.len() as u32).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        f.extend_from_slice(&fmt_len.to_le_bytes());
        f.extend_from_slice(&(if ext { 0xFFFEu16 } else { 1 }).to_le_bytes());
        f.extend_from_slice(&2u16.to_le_bytes());
        f.extend_from_slice(&48000u32.to_le_bytes());
        f.extend_from_slice(&(48000 * frame).to_le_bytes());
        f.extend_from_slice(&(frame as u16).to_le_bytes());
        f.extend_from_slice(&bits.to_le_bytes());
        if ext {
            f.extend_from_slice(&22u16.to_le_bytes());
            f.extend_from_slice(&bits.to_le_bytes());
            f.extend_from_slice(&3u32.to_le_bytes());
            f.extend_from_slice(&1u16.to_le_bytes());
            f.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
        }
        f.extend_from_slice(b"LIST");
        f.extend_from_slice(&0u32.to_le_bytes());
        f.extend_from_slice(b"data");
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(&data);
        std::fs::write(path, f).unwrap();
        data
    }

    fn run(bits: u16, frames: u32, ext: bool) {
        let dir = tempfile::tempdir().unwrap();
        let (src, wav, out) = (dir.path().join("a.mov"), dir.path().join("a.wav"), dir.path().join("out.mov"));
        let vid = make_source(&src, "apch");
        let pcm = make_wav(&wav, bits, frames, ext);
        let s = probe(&src).unwrap();
        assert_eq!(s.problem, None);
        assert_eq!(s.codec, "ProRes 422 HQ");
        assert!((s.dur - 0.1).abs() < 1e-9);
        assert_eq!(s.tracks.len(), 2); // picture and timecode, not the sound
        let mut last = 0.0;
        write_mov(&src, &s, &wav, bits, &out, &mut |p| last = p, &AtomicBool::new(false)).unwrap();
        assert_eq!(last, 1.0);

        let o = probe(&out).unwrap();
        assert_eq!(o.problem, None);
        assert_eq!(o.codec, "ProRes 422 HQ");
        assert!((o.dur - 0.1).abs() < 1e-9);
        assert_eq!(o.tracks.len(), 2);
        let bytes = std::fs::read(&out).unwrap();
        // video samples identical at their new offsets
        let v: Vec<u8> = o.tracks[0].chunks.iter().flat_map(|c| bytes[c.at as usize..(c.at + c.size) as usize].to_vec()).collect();
        assert_eq!(v, vid);
        let tc = &o.tracks[1].chunks[0];
        assert_eq!(&bytes[tc.at as usize..(tc.at + tc.size) as usize], &[0, 0, 0, 24]);
        // the sound tracks of the output
        let m = &o.moov;
        let root = Bx { ty: *b"moov", at: 0, size: m.len(), body: 8 };
        let sounds: Vec<Bx> = boxes(m, 8, m.len())
            .into_iter()
            .filter(|t| &t.ty == b"trak" && path(m, t, &[b"mdia", b"hdlr"]).is_some_and(|h| &m[h.body + 8..h.body + 12] == b"soun"))
            .collect();
        assert_eq!(sounds.len(), 1);
        let st = path(m, &sounds[0], &[b"mdia", b"minf", b"stbl"]).unwrap();
        let stsz = child(m, &st, b"stsz").unwrap();
        assert_eq!(g32(m, stsz.body + 4), Some(2 * (bits as u32 / 8)));
        assert_eq!(g32(m, stsz.body + 8), Some(frames));
        let entry = boxes(m, child(m, &st, b"stsd").unwrap().body + 8, m.len())[0];
        assert_eq!(&entry.ty, b"lpcm");
        assert_eq!(g32(m, entry.at + 56), Some(bits as u32));
        let co = child(m, &st, b"co64").unwrap();
        let n = g32(m, co.body + 4).unwrap() as usize;
        assert_eq!(n, (frames as usize).div_ceil(48000).max(1));
        let mut got = Vec::new();
        for i in 0..n {
            let at = g64(m, co.body + 8 + i * 8).unwrap() as usize;
            let len = (frames as usize - i * 48000).min(48000) * 2 * (bits as usize / 8);
            got.extend_from_slice(&bytes[at..at + len]);
        }
        assert_eq!(got, pcm);
        // next track id: the highest is 3, the sound is 4, the next 5
        let mvhd = child(m, &root, b"mvhd").unwrap();
        assert_eq!(g32(m, mvhd.at + mvhd.size - 4), Some(5));
    }

    #[test]
    fn writes_24_bit() {
        run(24, 100, false);
    }
    #[test]
    fn writes_16_bit_extensible_two_chunks() {
        run(16, 48000 + 500, true);
    }
    #[test]
    fn long_sound_interleaves_by_time() {
        run(24, 3 * 48000 + 7, false);
    }

    #[test]
    fn unknown_codec_and_problems() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("b.mov");
        make_source(&src, "zzzz");
        assert_eq!(probe(&src).unwrap().codec, "zzzz");
        std::fs::write(&src, b"not a movie at all").unwrap();
        assert_eq!(probe(&src).unwrap().problem.as_deref(), Some("Togeda can't read b.mov's header."));
        // a file shorter than its header says
        make_source(&src, "avc1");
        let mut f = std::fs::read(&src).unwrap();
        let mdat = 24; // ftyp is 20 bytes, then mdat's header; cut inside the mdat's data but keep moov whole
        f.drain(mdat..mdat + 20);
        std::fs::write(&src, f).unwrap();
        // the mdat's size no longer matches, so the reader loses the moov or the chunks run past the end
        assert!(probe(&src).unwrap().problem.is_some());
    }

    #[test]
    fn wrong_depth_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let (src, wav, out) = (dir.path().join("a.mov"), dir.path().join("a.wav"), dir.path().join("out.mov"));
        make_source(&src, "apch");
        make_wav(&wav, 16, 100, false);
        let s = probe(&src).unwrap();
        assert!(write_mov(&src, &s, &wav, 24, &out, &mut |_| {}, &AtomicBool::new(false)).is_err());
        assert!(!out.exists());
        let r = write_mov(&src, &s, &wav, 16, &out, &mut |_| {}, &AtomicBool::new(true));
        assert_eq!(r, Err("cancelled".to_string()));
        assert!(!out.exists());
    }
}
