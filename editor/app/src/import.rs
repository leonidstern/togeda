//! Audio files dropped from the Finder (sessionActions.ts `itemsOf`/`placeItems`): each is kept in the project's
//! Audio Files under its own name and named by its SHA-256, as the app names it. With the app connected it hashes,
//! decodes and makes peaks (`Live::import`); without it only WAV files are read here (their length from the header).
use anyhow::{anyhow, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// A file ready to place: its hash, frames at the song's rate, and a name (no extension, 64 characters at most).
#[derive(Clone, Debug)]
pub struct Sound { pub hash: String, pub frames: f64, pub name: String }

pub fn is_sound(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "wav" | "flac" | "aif" | "aiff" | "mp3" | "m4a" | "caf" | "ogg" | "opus")
}

pub fn name_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().chars().take(64).collect()).unwrap_or_else(|| "Audio".into())
}

pub fn sha256(bytes: &[u8]) -> String { hex::encode(Sha256::digest(bytes)) }

/// Copies `bytes` into `<folder>/Audio Files/` under the file's name, or "<name> 2" when another file has it; a
/// file with the same bytes already there is used as it is. Returns the kept path.
pub fn keep(folder: &Path, from: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = folder.join("Audio Files");
    std::fs::create_dir_all(&dir)?;
    let stem = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Audio".into());
    let ext = from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for k in 1.. {
        let p = dir.join(if k == 1 { format!("{stem}{ext}") } else { format!("{stem} {k}{ext}") });
        match std::fs::read(&p) {
            Ok(b) if b == bytes => return Ok(p),
            Ok(_) => continue,
            Err(_) => { std::fs::write(&p, bytes)?; return Ok(p); }
        }
    }
    unreachable!()
}

/// A WAV file's (frames, rate) from its header: the data chunk's size over the block size.
pub fn wav_frames(b: &[u8]) -> Option<(f64, f64)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" { return None; }
    let (mut at, mut rate, mut block) = (12usize, 0u32, 0u16);
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + 8;
        if id == b"fmt " && body + 14 <= b.len() {
            rate = u32::from_le_bytes(b[body + 4..body + 8].try_into().ok()?);
            block = u16::from_le_bytes(b[body + 12..body + 14].try_into().ok()?);
        } else if id == b"data" {
            if rate == 0 || block == 0 { return None; }
            let n = size.min(b.len() - body) / block as usize;
            return Some((n as f64, rate as f64));
        }
        at = body + size + (size & 1);
    }
    None
}

/// Without the app: a WAV file read here. Anything else needs the app to decode it.
pub fn local(path: &Path, bytes: &[u8], song_rate: f64) -> Result<Sound> {
    let (frames, rate) = wav_frames(bytes).ok_or_else(|| anyhow!("{} needs the Togeda app to read it (only WAV without it)", name_of(path)))?;
    if frames <= 0.0 { return Err(anyhow!("{} has no audio", name_of(path))); }
    Ok(Sound { hash: sha256(bytes), frames: (frames * song_rate / rate).round(), name: name_of(path) })
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav_header() {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(44100u32.to_le_bytes());
        b.extend((44100u32 * 4).to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend(400u32.to_le_bytes()); b.extend(vec![0u8; 400]);
        assert_eq!(super::wav_frames(&b), Some((100.0, 44100.0)));
        assert_eq!(super::wav_frames(b"nope"), None);
    }
}
