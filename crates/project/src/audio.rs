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
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" { return None; }
    let u16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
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
            return Some(((size.min(b.len() - body) / block) as f64, rate as f64));
        }
        at = body + size + (size & 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(format: u16) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(format.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(44100u32.to_le_bytes());
        b.extend((44100u32 * 4).to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend(400u32.to_le_bytes()); b.extend(vec![0u8; 400]);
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
    }

    #[test]
    fn sha256_of_abc() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
