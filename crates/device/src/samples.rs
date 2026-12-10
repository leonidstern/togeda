//! Samples in devices (DEV-14): a device file names WAV files (`[samples] kick = "kick.wav"`, next to the file); their
//! audio goes into the program as 16-bit lines, so a device with samples still travels inside the project. Saving it
//! to My Devices writes the files back next to it.
use std::path::{Component, Path, PathBuf};

/// Samples a device may have, and the most audio they may hold together (values: frames × channels, about 43 s of
/// stereo at 48 kHz).
pub const MAX_SAMPLES: usize = 16;
pub const MAX_VALUES: usize = 4 * 1024 * 1024;

/// A sample's audio: 16-bit, interleaved, at its own rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio { pub rate: u32, pub channels: u16, pub pcm: Vec<i16> }
impl Audio {
    pub fn frames(&self) -> usize { self.pcm.len() / self.channels.max(1) as usize }
    pub fn seconds(&self) -> f64 { self.frames() as f64 / self.rate.max(1) as f64 }
}

/// A sample the file names: its name in exprs and options, its path, and its audio once read.
#[derive(Clone, Debug)]
pub struct Sample { pub name: String, pub path: String, pub audio: Option<Audio> }

/// A path a device may name: relative, inside its folder (no `..`, no root).
pub fn safe_path(p: &str) -> bool {
    let p = Path::new(p);
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
        && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// Reads a WAV file: 8, 16, 24 or 32-bit PCM, or 32/64-bit float; one or two channels.
pub fn read_wav(bytes: &[u8]) -> Result<Audio, String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" { return Err("not a WAV file".into()); }
    let (mut fmt, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &bytes[at + 8..(at + 8 + len).min(bytes.len())];
        if id == b"fmt " { fmt = Some(body); }
        if id == b"data" { data = Some(body); }
        at += 8 + len + (len & 1);
    }
    let (fmt, data) = (fmt.ok_or("no fmt chunk")?, data.ok_or("no audio in it")?);
    if fmt.len() < 16 { return Err("a broken fmt chunk".into()); }
    let u16_ = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
    let mut tag = u16_(0);
    let channels = u16_(2);
    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
    let bits = u16_(14);
    if tag == 0xFFFE && fmt.len() >= 26 { tag = u16_(24); } // WAVE_FORMAT_EXTENSIBLE: the sub-format's first two bytes
    if !(1..=2).contains(&channels) { return Err(format!("{channels} channels: a sample is mono or stereo")); }
    if !(8_000..=384_000).contains(&rate) { return Err(format!("a rate of {rate} Hz")); }
    let width = bits as usize / 8;
    if width == 0 || ![(1, 8), (1, 16), (1, 24), (1, 32), (3, 32), (3, 64)].contains(&(tag, bits)) {
        return Err(format!("{bits}-bit {} isn't read: save it as 16 or 24-bit PCM", if tag == 3 { "float" } else { "audio" }));
    }
    let n = data.len() / width;
    let mut pcm = Vec::with_capacity(n);
    for i in 0..n {
        let b = &data[i * width..(i + 1) * width];
        let v: f64 = match (tag, bits) {
            (1, 8) => (b[0] as f64 - 128.0) / 128.0,
            (1, 16) => i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f64 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes(b.try_into().unwrap()) as f64 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            _ => f64::from_le_bytes(b.try_into().unwrap()),
        };
        let v = if v.is_finite() { v } else { 0.0 };
        pcm.push((v * 32768.0).round().clamp(-32768.0, 32767.0) as i16); // 16-bit files come back exactly
    }
    pcm.truncate(pcm.len() - pcm.len() % channels as usize);
    if pcm.is_empty() { return Err("it holds no audio".into()); }
    if pcm.len() < 2 { return Err("it is one sample long: at least two, please".into()); }
    Ok(Audio { rate, channels, pcm })
}

/// A 16-bit WAV of a sample (Save to My Devices writes them back).
pub fn wav(a: &Audio) -> Vec<u8> {
    let data = a.pcm.len() * 2;
    let mut o = Vec::with_capacity(44 + data);
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(36 + data as u32).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&a.channels.to_le_bytes());
    o.extend_from_slice(&a.rate.to_le_bytes());
    o.extend_from_slice(&(a.rate * a.channels as u32 * 2).to_le_bytes());
    o.extend_from_slice(&(a.channels * 2).to_le_bytes());
    o.extend_from_slice(&16u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&(data as u32).to_le_bytes());
    for v in &a.pcm { o.extend_from_slice(&v.to_le_bytes()); }
    o
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub(crate) fn b64(bytes: &[u8]) -> String {
    let mut o = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { o.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); }
    }
    o
}
pub(crate) fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes() {
        if ch == b'=' { break; }
        let v = B64.iter().position(|x| *x == ch)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 { bits -= 8; o.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    Some(o)
}

/// A program's sample line: `sample <name> <rate> <channels> <base64 of 16-bit little-endian>`.
pub(crate) fn line(name: &str, a: &Audio) -> String {
    let bytes: Vec<u8> = a.pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
    format!("sample {name} {} {} {}\n", a.rate, a.channels, b64(&bytes))
}

/// The samples inside a program (saved settings), by name.
pub fn of_program(program: &str) -> Vec<(String, Audio)> {
    let body = program.split("\nsource\n").next().unwrap_or("");
    body.lines().filter_map(|l| {
        let mut w = l.strip_prefix("sample ")?.split(' ');
        let (name, rate, ch, data) = (w.next()?, w.next()?.parse().ok()?, w.next()?.parse::<u16>().ok()?, w.next()?);
        let bytes = unb64(data)?;
        let pcm = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        Some((name.to_string(), Audio { rate, channels: ch.clamp(1, 2), pcm }))
    }).collect()
}

/// Where a sample's file is for a device file in `dir`.
pub fn path_in(dir: &Path, rel: &str) -> PathBuf { dir.join(rel) }
