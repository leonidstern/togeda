//! WAV and AIFF audio as an AAF holds or links it (web aaf/pcm.ts): where the samples are and how they are stored,
//! AIFF made into WAV (the project keeps WAV), and mono files joined into one interleaved WAV, so a stereo clip
//! Premiere or Media Composer keeps as one file per channel plays as one stereo clip.

pub struct Pcm { pub channels: u16, pub rate: u32, pub bits: u16, pub float: bool, pub big: bool, pub aiff: bool, pub start: usize, pub bytes: usize }

fn tag(b: &[u8], o: usize) -> &[u8] { b.get(o..o + 4).unwrap_or(&[]) }
fn u32le(b: &[u8], o: usize) -> usize { b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize) }
fn u32be(b: &[u8], o: usize) -> usize { b.get(o..o + 4).map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]) as usize) }
fn u16le(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]])) }
fn u16be(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map_or(0, |x| u16::from_be_bytes([x[0], x[1]])) }

/// An 80-bit IEEE extended float (AIFF's sample rate).
fn extended(b: &[u8], o: usize) -> u32 {
    let Some(x) = b.get(o..o + 10) else { return 0 };
    let exp = (((x[0] & 0x7f) as i32) << 8) | x[1] as i32;
    let mut mant = 0f64;
    for i in 0..8 { mant = mant * 256.0 + x[2 + i] as f64; }
    (mant * 2f64.powi(exp - 16383 - 63)).round() as u32
}

/// Where a WAV or AIFF file's samples are and how they're stored; None for anything else (or compressed audio).
pub fn pcm_of(b: &[u8]) -> Option<Pcm> {
    if b.len() < 12 { return None; }
    let riff = tag(b, 0) == b"RIFF" || tag(b, 0) == b"RF64" || tag(b, 0) == b"BW64";
    if riff && tag(b, 8) == b"WAVE" {
        let mut fmt: Option<(u16, u32, u16, bool)> = None;
        let mut o = 12;
        while o + 8 <= b.len() {
            let (id, size) = (tag(b, o), u32le(b, o + 4));
            if id == b"fmt " && size >= 16 {
                let code = u16le(b, o + 8);
                let ext = if code == 0xfffe && size >= 26 { u16le(b, o + 32) } else { code };
                if ext != 1 && ext != 3 { return None; }
                fmt = Some((u16le(b, o + 10), u32le(b, o + 12) as u32, u16le(b, o + 22), ext == 3));
            } else if id == b"data" {
                let (channels, rate, bits, float) = fmt?;
                let len = if size == 0xffff_ffff || o + 8 + size > b.len() { b.len() - o - 8 } else { size };
                return Some(Pcm { channels, rate, bits, float, big: false, aiff: false, start: o + 8, bytes: len });
            }
            o += 8 + size + (size & 1);
        }
        return None;
    }
    if tag(b, 0) == b"FORM" && (tag(b, 8) == b"AIFF" || tag(b, 8) == b"AIFC") {
        let aifc = tag(b, 8) == b"AIFC";
        let mut fmt: Option<(u16, u32, u16, bool, bool)> = None;
        let mut o = 12;
        while o + 8 <= b.len() {
            let (id, size) = (tag(b, o), u32be(b, o + 4));
            if id == b"COMM" && size >= 18 {
                let kind = if aifc && size >= 22 { tag(b, o + 26) } else { b"NONE" };
                if kind != b"NONE" && kind != b"sowt" && kind != b"fl32" && kind != b"FL32" { return None; }
                let float = kind == b"fl32" || kind == b"FL32";
                fmt = Some((u16be(b, o + 8), extended(b, o + 16), u16be(b, o + 14), float, kind != b"sowt"));
            } else if id == b"SSND" {
                let (channels, rate, bits, float, big) = fmt?;
                let skip = u32be(b, o + 8);
                let start = o + 16 + skip;
                if start > b.len() { return None; }
                return Some(Pcm { channels, rate, bits, float, big, aiff: true, start, bytes: size.saturating_sub(8 + skip).min(b.len() - start) });
            }
            o += 8 + size + (size & 1);
        }
    }
    None
}

/// A WAV header for `bytes` of little-endian PCM (`float`: IEEE float samples); RF64 past a WAV's 4 GB (deeper recs 11).
pub fn wav_header(bytes: usize, channels: u16, rate: u32, bits: u16, float: bool) -> Vec<u8> {
    let block = channels as u32 * (bits as u32).div_ceil(8);
    let riff = 36 + bytes as u64;
    let big = riff > u32::MAX as u64;
    let mut h = Vec::with_capacity(80);
    let size = |v: u64| (if big { u32::MAX } else { v as u32 }).to_le_bytes();
    h.extend(if big { b"RF64" } else { b"RIFF" }); h.extend(size(riff)); h.extend(b"WAVE");
    if big {
        h.extend(b"ds64"); h.extend(28u32.to_le_bytes()); h.extend((riff + 36).to_le_bytes()); h.extend((bytes as u64).to_le_bytes());
        h.extend((bytes as u64 / block.max(1) as u64).to_le_bytes()); h.extend(0u32.to_le_bytes());
    }
    h.extend(b"fmt ");
    h.extend(16u32.to_le_bytes()); h.extend((if float { 3u16 } else { 1u16 }).to_le_bytes()); h.extend(channels.to_le_bytes()); h.extend(rate.to_le_bytes());
    h.extend((rate * block).to_le_bytes()); h.extend((block as u16).to_le_bytes()); h.extend(bits.to_le_bytes());
    h.extend(b"data"); h.extend(size(bytes as u64));
    h
}

/// The file as a WAV: a WAV stays as it is, an AIFF is turned into little-endian samples. None for other audio.
pub fn to_wav(b: &[u8]) -> Option<Vec<u8>> {
    let p = pcm_of(b)?;
    if tag(b, 0) != b"FORM" { return Some(b.to_vec()); }
    let size = (p.bits as usize).div_ceil(8).max(1);
    let data = &b[p.start..p.start + p.bytes / size * size];
    let mut out = wav_header(data.len(), p.channels, p.rate, p.bits, p.float);
    let head = out.len();
    if p.big { for s in data.chunks_exact(size) { out.extend(s.iter().rev()); } } else { out.extend(data); }
    if p.aiff && p.bits <= 8 { for b in &mut out[head..] { *b ^= 0x80; } } // AIFF's 8-bit samples are signed, WAV's unsigned
    Some(out)
}

/// Mono files of one format as one interleaved little-endian WAV; None when they don't match.
pub fn interleave(files: &[&[u8]]) -> Option<Vec<u8>> {
    let pcms: Vec<Pcm> = files.iter().map(|f| pcm_of(f)).collect::<Option<_>>()?;
    let a = pcms.first()?;
    if pcms.iter().any(|p| p.channels != 1 || p.rate != a.rate || p.bits != a.bits || p.float != a.float) { return None; }
    let size = (a.bits as usize).div_ceil(8).max(1);
    let frames = pcms.iter().map(|p| p.bytes / size).min()?;
    let n = pcms.len();
    let mut out = wav_header(frames * size * n, n as u16, a.rate, a.bits, a.float);
    for f in 0..frames {
        for (i, p) in pcms.iter().enumerate() {
            let s = &files[i][p.start + f * size..p.start + (f + 1) * size];
            if p.big { out.extend(s.iter().rev()); } else { out.extend(s); }
            if p.aiff && p.bits <= 8 { let n = out.len(); out[n - 1] ^= 0x80; }
        }
    }
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn wav_of(frames: usize, rate: u32, bits: u16, f: impl Fn(usize) -> i32) -> Vec<u8> {
        let size = bits as usize / 8;
        let mut b = wav_header(frames * size, 1, rate, bits, false);
        for i in 0..frames { b.extend(&f(i).to_le_bytes()[..size]); }
        b
    }
    pub fn aiff_of(frames: usize, rate: u32, bits: u16, f: impl Fn(usize) -> i32) -> Vec<u8> {
        let size = bits as usize / 8;
        let mut b = b"FORM\0\0\0\0AIFFCOMM".to_vec();
        b.extend(18u32.to_be_bytes()); b.extend(1u16.to_be_bytes()); b.extend((frames as u32).to_be_bytes()); b.extend(bits.to_be_bytes());
        // 80-bit extended rate.
        let exp = 63 - (rate as u64).leading_zeros() as u16;
        b.extend((16383 + exp).to_be_bytes()); b.extend(((rate as u64) << (63 - exp)).to_be_bytes());
        b.extend(b"SSND"); b.extend(((frames * size + 8) as u32).to_be_bytes()); b.extend([0u8; 8]);
        for i in 0..frames { b.extend(&f(i).to_be_bytes()[4 - size..]); }
        b
    }

    #[test]
    fn a_wav_is_read_where_its_samples_are() {
        let p = pcm_of(&wav_of(100, 48000, 16, |i| i as i32)).unwrap();
        assert_eq!((p.channels, p.rate, p.bits, p.bytes, p.start), (1, 48000, 16, 200, 44));
    }

    #[test]
    fn an_aiff_becomes_a_little_endian_wav() {
        let a = aiff_of(50, 44100, 24, |i| i as i32 * 1000 - 20000);
        let p = pcm_of(&a).unwrap();
        assert_eq!((p.channels, p.rate, p.bits, p.big, p.bytes), (1, 44100, 24, true, 150));
        let w = to_wav(&a).unwrap();
        let big = wav_header(5_000_000_001, 2, 48000, 24, false);
        assert_eq!((&big[..4], &big[12..16], big.len(), &big[76..80]), (&b"RF64"[..], &b"ds64"[..], 80, &u32::MAX.to_le_bytes()[..]), "past 4 GB: RF64");
        assert_eq!(wav_header(150, 1, 44100, 24, false).len(), 44, "under it: the plain header");
        assert_eq!(w, { let mut x = wav_header(150, 1, 44100, 24, false); for i in 0..50i32 { x.extend(&(i * 1000 - 20000).to_le_bytes()[..3]); } x });
    }

    #[test]
    fn an_8_bit_aiff_gets_wavs_unsigned_samples() {
        let a = aiff_of(4, 8000, 8, |i| [0, 1, -1, -128][i] & 0xff);
        assert_eq!(&to_wav(&a).unwrap()[44..], [0x80, 0x81, 0x7f, 0x00], "silence is 0x80 in a WAV");
        let w = wav_of(4, 8000, 8, |i| [0x80, 0x90, 0x70, 0x00][i]);
        assert_eq!(&interleave(&[&a, &w]).unwrap()[44..], [0x80, 0x80, 0x81, 0x90, 0x7f, 0x70, 0x00, 0x00]);
    }

    #[test]
    fn two_mono_files_join_and_unlike_ones_do_not() {
        let l = wav_of(70000, 48000, 16, |i| (i % 30000) as i32);
        let r = aiff_of(70000, 48000, 16, |i| -((i % 30000) as i32));
        let s = interleave(&[&l, &r]).unwrap();
        let p = pcm_of(&s).unwrap();
        assert_eq!((p.channels, p.bytes), (2, 70000 * 4));
        for f in [0usize, 1, 65535, 69999] {
            let at = p.start + f * 4;
            assert_eq!(i16::from_le_bytes([s[at], s[at + 1]]) as i32, (f % 30000) as i32);
            assert_eq!(i16::from_le_bytes([s[at + 2], s[at + 3]]) as i32, -((f % 30000) as i32));
        }
        assert!(interleave(&[&l, &wav_of(10, 48000, 24, |_| 0)]).is_none());
    }
}
