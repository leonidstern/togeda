//! Audio file basics shared by the editor and the CLI: a content hash and a WAV header reader.
use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes` as 64 lowercase hex characters (how the project names a sound).
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|x| format!("{x:02x}")).collect()
}

/// A file's SHA-256 and length, read a megabyte at a time (an hour of audio never sits in memory whole).
pub fn sha256_file(path: &std::path::Path) -> std::io::Result<(String, u64)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let (mut h, mut buf, mut n) = (Sha256::new(), vec![0u8; 1 << 20], 0u64);
    loop {
        let got = f.read(&mut buf)?;
        if got == 0 { break; }
        h.update(&buf[..got]);
        n += got as u64;
    }
    Ok((h.finalize().iter().map(|x| format!("{x:02x}")).collect(), n))
}

/// A WAV file's (frames, sample rate) from its header: the data chunk's size over the block size.
/// `strict` also checks the format (PCM or float, also inside WAVE_FORMAT_EXTENSIBLE) and that the block size is
/// channels times whole bytes of a sample; otherwise any `fmt ` chunk is taken as it stands.
pub fn wav_info(b: &[u8], strict: bool) -> Option<(f64, f64)> {
    // RF64 and BW64 (a WAV past 4 GB, deeper recs 11): the data's size is the ds64 chunk's, right after WAVE.
    let rf64 = b.len() >= 12 && matches!(&b[0..4], b"RF64" | b"BW64");
    if b.len() < 12 || !(rf64 || &b[0..4] == b"RIFF") || &b[8..12] != b"WAVE" { return None; }
    let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let ds64_data = (rf64 && b.len() >= 36 && &b[12..16] == b"ds64").then(|| u64::from_le_bytes(b[28..36].try_into().unwrap_or([0; 8])));
    let (mut at, mut rate, mut block) = (12usize, 0usize, 0usize);
    while at + 8 <= b.len() {
        let (id, size) = (&b[at..at + 4], u32(at + 4));
        let body = at + 8;
        if id == b"fmt " {
            if strict {
                if size < 16 || body + size > b.len() { return None; }
                let mut format = u16(body);
                if format == 0xfffe { if size < 40 { return None; } format = u16(at + 32); }
                let (ch, r, align, bits) = (u16(at + 10), u32(at + 12), u16(at + 20), u16(at + 22));
                if (format != 1 && format != 3) || ch == 0 || r == 0 || bits == 0 || align != ch * bits.div_ceil(8) { return None; }
                (rate, block) = (r, align);
            } else if body + 14 <= b.len() {
                (rate, block) = (u32(body + 4), u16(body + 12));
            }
        } else if id == b"data" {
            if rate == 0 || block == 0 { return None; }
            // A header alone (a big file's first bytes) says the whole size; a whole file is cut to what's there.
            if let Some(d) = ds64_data.filter(|_| size == 0xFFFF_FFFF) { return Some(((d / block as u64) as f64, rate as f64)); }
            return Some(((size.min(b.len() - body) / block) as f64, rate as f64));
        }
        at = body + size + (size & 1);
    }
    None
}

/// A WAV cut to its sound (Leo 2026-12-03, lean folders rec 5): a one-shot that sits in a song-long file of silence
/// keeps only from its first sample over -80 dBFS (less 10 ms) to its last (plus `tail` seconds). The samples are
/// copied as they are (16, 24, 32-bit PCM or 32-bit float), in a plain RIFF of `fmt ` and `data`. None when the cut
/// would keep more than half the file or save under 1 MB: then the file stays as it is.
/// Returns the new bytes and the frames cut from the start (at the file's own rate).
pub fn trim_wav(b: &[u8], tail: f64) -> Option<(Vec<u8>, u64)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" { return None; }
    let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let (mut at, mut fmt, mut data) = (12usize, None, None);
    while at + 8 <= b.len() {
        let (id, size) = (&b[at..at + 4], u32(at + 4));
        let body = at + 8;
        if id == b"fmt " && size >= 16 && body + size <= b.len() { fmt = Some((body, size)); }
        if id == b"data" { data = Some((body, size.min(b.len() - body))); break; }
        at = body + size + (size & 1);
    }
    let ((fb, fsize), (db, dsize)) = (fmt?, data?);
    let mut format = u16(fb);
    if format == 0xfffe && fsize >= 26 { format = u16(fb + 24); }
    let (ch, rate, align, bits) = (u16(fb + 2), u32(fb + 4), u16(fb + 12), u16(fb + 14));
    if ch == 0 || rate == 0 || align != ch * bits.div_ceil(8) { return None; }
    let level = |o: usize| -> f64 {
        match (format, bits) {
            (1, 16) => i16::from_le_bytes([b[o], b[o + 1]]) as f64 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, b[o], b[o + 1], b[o + 2]]) >> 8) as f64 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64,
            _ => f64::NAN,
        }
    };
    // (less than one frame of data: nothing to read)
    if dsize < align || db + align > b.len() || level(db).is_nan() { return None; }
    let frames = dsize / align;
    let sounds = |f: usize| (0..ch).any(|c| level(db + f * align + c * (bits / 8)).abs() > 1e-4);
    let first = (0..frames).find(|&f| sounds(f))?;
    let last = (0..frames).rev().find(|&f| sounds(f))?;
    let from = first.saturating_sub(rate / 100);
    let to = (last + 1 + (tail * rate as f64) as usize).min(frames);
    let kept = (to - from) * align;
    if kept * 2 > dsize || dsize - kept < 1 << 20 { return None; }
    let mut out = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    out.extend((fsize as u32).to_le_bytes());
    out.extend(&b[fb..fb + fsize]);
    if fsize & 1 == 1 { out.push(0); }
    out.extend(b"data");
    out.extend((kept as u32).to_le_bytes());
    out.extend(&b[db + from * align..db + to * align]);
    let riff = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&riff.to_le_bytes());
    Some((out, from as u64))
}

/// A PCM WAV for tests: `frames` frames of `channels` at `rate`, `extra` chunks (id, body) between
/// `fmt ` and `data`, every data byte `fill(byte index)`.
pub fn pcm_wav(channels: u16, rate: u32, bits: u16, frames: u32, extra: &[(&[u8; 4], Vec<u8>)], fill: impl Fn(usize) -> u8) -> Vec<u8> {
    let align = channels * bits / 8;
    let data = frames * align as u32;
    let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(channels.to_le_bytes()); b.extend(rate.to_le_bytes());
    b.extend((rate * align as u32).to_le_bytes()); b.extend(align.to_le_bytes()); b.extend(bits.to_le_bytes());
    for (id, body) in extra { b.extend(*id); b.extend((body.len() as u32).to_le_bytes()); b.extend(body); if body.len() % 2 == 1 { b.push(0); } }
    b.extend(b"data"); b.extend(data.to_le_bytes()); b.extend((0..data as usize).map(fill));
    let riff = (b.len() - 8) as u32;
    b[4..8].copy_from_slice(&riff.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(format: u16) -> Vec<u8> {
        let mut b = pcm_wav(2, 44100, 16, 100, &[], |_| 0);
        b[20..22].copy_from_slice(&format.to_le_bytes());
        b
    }

    #[test]
    fn wav_header() {
        assert_eq!(wav_info(&wav(1), false), Some((100.0, 44100.0)));
        assert_eq!(wav_info(&wav(1), true), Some((100.0, 44100.0)));
        assert_eq!(wav_info(b"nope", false), None);
        // Another format tag: read as it stands, refused when strict.
        assert_eq!(wav_info(&wav(2), false), Some((100.0, 44100.0)));
        assert_eq!(wav_info(&wav(2), true), None);
        // An RF64 header past 4 GB (daw/wav.h): the frames come from its ds64, not the all-ones data size.
        let data = 6_000_000_000u64;
        let mut rf = b"RF64\xff\xff\xff\xffWAVEds64".to_vec();
        rf.extend(28u32.to_le_bytes()); rf.extend((data + 72).to_le_bytes()); rf.extend(data.to_le_bytes()); rf.extend((data / 4).to_le_bytes()); rf.extend(0u32.to_le_bytes());
        let plain = wav(1);
        rf.extend(&plain[12..36]); rf.extend(b"data"); rf.extend(u32::MAX.to_le_bytes());
        assert_eq!(wav_info(&rf, true), Some(((data / 4) as f64, 44100.0)));
    }

    #[test]
    fn sha256_of_abc() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_one_shot_in_a_long_silent_file_is_cut_to_its_sound() {
        // 20 s of 16-bit stereo silence with a 0.1 s click at 5 s.
        let rate = 48_000usize;
        let b = pcm_wav(2, rate as u32, 16, (20 * rate) as u32, &[], |i| { let f = i / 4; if (5 * rate..5 * rate + rate / 10).contains(&f) { 0x40 } else { 0 } });
        let (cut, lead) = trim_wav(&b, 0.5).expect("cut");
        assert_eq!(lead as usize, 5 * rate - rate / 100, "10 ms before the click");
        let (frames, r) = wav_info(&cut, true).unwrap();
        assert_eq!(r as usize, rate);
        assert_eq!(frames as usize, rate / 100 + rate / 10 + rate / 2, "the click, 10 ms before and 0.5 s after");
        assert_eq!(&cut[44 + 4 * (rate / 100)..44 + 4 * (rate / 100) + 4], &[0x40; 4], "the samples are the same");
    }

    #[test]
    fn a_full_file_or_a_small_saving_stays_as_it_is() {
        let loud = pcm_wav(2, 48_000, 16, 480_000, &[], |_| 0x40);
        assert!(trim_wav(&loud, 0.5).is_none());
        let short = pcm_wav(1, 48_000, 16, 48_000, &[], |i| if i < 100 { 0x40 } else { 0 });
        assert!(trim_wav(&short, 0.5).is_none(), "under 1 MB saved");
    }
}
