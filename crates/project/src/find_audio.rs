//! Find Missing Audio… (Leo 2026-12-02, deeper recs 10): a project's files that aren't in its Audio Files are found
//! in a folder the person points at, by the SHA-256 of their bytes (the project names each file by it), whatever
//! the files are called now, and copied into Audio Files. A WAV whose length can't be any missing file's is skipped
//! without reading it; the rest are hashed, the ones named as in the project first. No window here: run it off the
//! window's thread (the window's File › Find Missing Audio… and `togeda find-audio` run the same).
use crate::types::Song;
use anyhow::Result;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A file the project uses that isn't in its Audio Files.
#[derive(Clone, Debug, PartialEq)]
pub struct Want { pub hash: String, pub name: String, pub frames: f64 }

/// What a search did: the files found (hash, where it was, where it is now) and those still missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found { pub copied: Vec<(String, PathBuf, PathBuf)>, pub left: Vec<Want>, pub looked: usize, pub hashed: usize }

const AUDIO: &[&str] = &["wav", "wave", "bwf", "rf64", "w64", "aif", "aiff", "aifc", "flac", "mp3", "m4a", "caf", "ogg", "opus"];
/// Folders deeper than this under the one picked aren't looked in (a whole disk picked by mistake stays quick).
const MAX_DEPTH: usize = 12;

fn is_hash(h: &str) -> bool { h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }

/// The files in `dirs` by the SHA-256 of their bytes (hidden ones left out).
fn hashes_in(dirs: &[PathBuf]) -> HashSet<String> {
    let mut out = HashSet::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() || e.file_name().to_string_lossy().starts_with('.') { continue; }
            if let Ok((h, _)) = crate::audio::sha256_file(&p) { out.insert(h); }
        }
    }
    out
}

/// The files the project plays (arrangement and Session View clips), once each.
fn played(song: &Song) -> Vec<String> {
    let mut v: Vec<String> = song.clips.iter().filter_map(|c| c.blob.clone()).chain(song.session.clips.iter().filter_map(|c| c.blob.clone())).collect();
    v.sort();
    v.dedup();
    v
}

/// The project's files: those it plays and those listed in Project Audio, once each. Quick (no file is read), so the
/// window takes them on its own thread and hands them to `not_in` off it.
pub fn wanted(song: &Song) -> Vec<Want> {
    let mut want: Vec<Want> = vec![];
    let mut seen = HashSet::new();
    let listed = song.files.iter().filter(|f| !f.deleted).map(|f| (f.hash.clone(), f.name.clone(), f.frames));
    let played = played(song).into_iter().map(|h| {
        let f = song.files.iter().find(|f| f.hash == h);
        (h, f.map_or_else(String::new, |f| f.name.clone()), f.map_or(0.0, |f| f.frames))
    });
    for (hash, name, frames) in played.chain(listed) {
        if is_hash(&hash) && seen.insert(hash.clone()) { want.push(Want { hash, name, frames }); }
    }
    want
}

/// Of `wants`, those not in `dirs` (the project's Audio Files, and the Main's for an alternative). Hashes every file
/// in `dirs`.
pub fn not_in(wants: Vec<Want>, dirs: &[PathBuf]) -> Vec<Want> {
    let here = hashes_in(dirs);
    wants.into_iter().filter(|w| !here.contains(&w.hash)).collect()
}

/// File hashes kept by path, size and change time, so asking `not_in_kept` again reads only files that changed
/// (the window's menu bar asks it again and again: File › Find Missing Audio… shows only while audio is missing).
#[derive(Default)]
pub struct KeptHashes(HashMap<PathBuf, (u64, Option<std::time::SystemTime>, String)>);

/// `not_in`, hashing only the files in `dirs` that are new or changed since `kept` last saw them.
pub fn not_in_kept(wants: Vec<Want>, dirs: &[PathBuf], kept: &mut KeptHashes) -> Vec<Want> {
    let mut here = HashSet::new();
    let mut seen = HashMap::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') { continue; }
            let Ok(md) = std::fs::metadata(&p) else { continue };
            if !md.is_file() { continue; }
            let (len, at) = (md.len(), md.modified().ok());
            let hash = match kept.0.get(&p) {
                Some((l, a, h)) if *l == len && *a == at => h.clone(),
                _ => match crate::audio::sha256_file(&p) { Ok((h, _)) => h, Err(_) => continue },
            };
            here.insert(hash.clone());
            seen.insert(p, (len, at, hash));
        }
    }
    kept.0 = seen;
    wants.into_iter().filter(|w| !here.contains(&w.hash)).collect()
}

/// The project's files that aren't in `dirs`.
pub fn missing(song: &Song, dirs: &[PathBuf]) -> Vec<Want> { not_in(wanted(song), dirs) }

/// A WAV's frames and rate from its first bytes (RIFF or RF64), as its header says: None for anything else.
fn header_frames(b: &[u8]) -> Option<(u64, u64)> {
    if b.len() < 12 || !matches!(&b[..4], b"RIFF" | b"RF64" | b"BW64") || &b[8..12] != b"WAVE" { return None; }
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()) as u64);
    let (mut at, mut block, mut rate, mut ds64) = (12usize, 0u64, 0u64, None);
    while at + 8 <= b.len() {
        let size = u32_at(at + 4)?;
        match &b[at..at + 4] {
            b"ds64" => ds64 = b.get(at + 16..at + 24).map(|s| u64::from_le_bytes(s.try_into().unwrap())),
            b"fmt " => { rate = u32_at(at + 12)?; block = b.get(at + 20..at + 22).map(|s| u16::from_le_bytes(s.try_into().unwrap()) as u64)?; }
            b"data" => {
                let data = if size == 0xFFFF_FFFF { ds64? } else { size };
                return (block > 0 && rate > 0).then(|| (data / block, rate));
            }
            _ => {}
        }
        at = at.checked_add(8 + size as usize + (size as usize & 1))?;
    }
    None
}

/// Could a file of `frames` at `rate` be one of the missing files (their frames at the file's rate, or at 48 kHz)?
fn could_be(frames: u64, rate: u64, wants: &[Want]) -> bool {
    let at48 = (frames as f64 * 48000.0 / rate as f64).round();
    wants.iter().any(|w| w.frames <= 0.0 || (w.frames - frames as f64).abs() < 0.5 || (w.frames - at48).abs() <= 1.0)
}

/// The audio files under `folder` (hidden ones and symbolic links left out), at most MAX_DEPTH folders deep.
fn candidates(folder: &Path, skip: &[PathBuf], cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut todo = vec![(folder.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        if cancel.load(Ordering::Relaxed) { break; }
        if skip.iter().any(|s| s == &dir) { continue; }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if e.file_name().to_string_lossy().starts_with('.') { continue; }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && depth < MAX_DEPTH { todo.push((e.path(), depth + 1)); }
            else if t.is_file() && e.path().extension().is_some_and(|x| AUDIO.contains(&x.to_string_lossy().to_lowercase().as_str())) { out.push(e.path()); }
        }
    }
    out
}

/// `bytes` kept in `folder`'s Audio Files under `from`'s name (" 2" and on when another file has it; the same bytes
/// there already: that file).
fn keep(folder: &Path, from: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = folder.join("Audio Files");
    std::fs::create_dir_all(&dir)?;
    let stem = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Audio".into());
    let ext = from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for k in 1..10_000 {
        let p = dir.join(if k == 1 { format!("{stem}{ext}") } else { format!("{stem} {k}{ext}") });
        if p.exists() {
            if std::fs::read(&p).is_ok_and(|b| b == bytes) { return Ok(p); }
            continue;
        }
        let tmp = dir.join(format!(".{stem}.part-{}", std::process::id()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &p)?;
        crate::file::sync_dir(&p);
        return Ok(p);
    }
    anyhow::bail!("no free name for {stem}{ext} in Audio Files")
}

/// Where under `folder` each of `wants` is, by the bytes (Collect All and Save looks without copying): (hash, file)
/// once a hash, and how many files were looked at and read. `skip`: folders never looked in.
pub fn locate(wants: &[Want], folder: &Path, skip: &[PathBuf], cancel: &AtomicBool) -> (Vec<(String, PathBuf)>, usize, usize) {
    let mut left: HashMap<&str, &Want> = wants.iter().map(|w| (w.hash.as_str(), w)).collect();
    let mut files = candidates(folder, skip, cancel);
    let names: HashSet<String> = wants.iter().map(|w| w.name.to_lowercase()).collect();
    files.sort_by_key(|p| !p.file_name().is_some_and(|n| names.contains(&n.to_string_lossy().to_lowercase())));
    let (mut out, mut hashed) = (vec![], 0);
    for f in &files {
        if left.is_empty() || cancel.load(Ordering::Relaxed) { break; }
        let mut head = [0u8; 4096];
        let n = std::fs::File::open(f).and_then(|mut h| std::io::Read::read(&mut h, &mut head)).unwrap_or(0);
        let still: Vec<Want> = left.values().map(|w| (*w).clone()).collect();
        if header_frames(&head[..n]).is_some_and(|(frames, rate)| !could_be(frames, rate, &still)) { continue; }
        let Ok((hash, _)) = crate::audio::sha256_file(f) else { continue };
        hashed += 1;
        if left.remove(hash.as_str()).is_some() { out.push((hash, f.clone())); }
    }
    (out, files.len(), hashed)
}

/// Looks under `folder` for `wants` and copies each one found into `project_folder`'s Audio Files. `cancel` stops it
/// between files (what was copied stays). `progress(done, of)` after each file looked at.
pub fn find(wants: &[Want], folder: &Path, project_folder: &Path, cancel: &AtomicBool, progress: &dyn Fn(usize, usize)) -> Result<Found> {
    let mut left: HashMap<&str, &Want> = wants.iter().map(|w| (w.hash.as_str(), w)).collect();
    let mut found = Found::default();
    // The project's own Audio Files are what's missing them: never looked in again.
    let mut files = candidates(folder, &[project_folder.join("Audio Files")], cancel);
    // Named as in the project first: a moved folder usually keeps its names, so the search ends early.
    let names: HashSet<String> = wants.iter().map(|w| w.name.to_lowercase()).collect();
    files.sort_by_key(|p| !p.file_name().is_some_and(|n| names.contains(&n.to_string_lossy().to_lowercase())));
    found.looked = files.len();
    for (i, f) in files.iter().enumerate() {
        if left.is_empty() || cancel.load(Ordering::Relaxed) { break; }
        progress(i, files.len());
        // The length prefilter: a WAV whose header says a length no missing file has isn't read.
        let mut head = [0u8; 4096];
        let n = std::fs::File::open(f).and_then(|mut h| std::io::Read::read(&mut h, &mut head)).unwrap_or(0);
        let still: Vec<Want> = left.values().map(|w| (*w).clone()).collect();
        if header_frames(&head[..n]).is_some_and(|(frames, rate)| !could_be(frames, rate, &still)) { continue; }
        let Ok((hash, _)) = crate::audio::sha256_file(f) else { continue };
        found.hashed += 1;
        if left.remove(hash.as_str()).is_none() { continue; }
        let bytes = std::fs::read(f)?;
        // The bytes read now are the ones checked: a file changed since its hash isn't copied.
        if crate::audio::sha256_hex(&bytes) != hash {
            if let Some(w) = wants.iter().find(|w| w.hash == hash) { left.insert(w.hash.as_str(), w); }
            continue;
        }
        let to = keep(project_folder, f, &bytes)?;
        found.copied.push((hash, f.clone(), to));
    }
    found.left = wants.iter().filter(|w| left.contains_key(w.hash.as_str())).cloned().collect();
    Ok(found)
}

fn files(n: usize) -> String { if n == 1 { "1 file".into() } else { format!("{n} files") } }

/// The line after a search: how many were found and copied, and what is still missing.
pub fn found_line(f: &Found, folder: &str) -> String {
    let left = f.left.len();
    match (f.copied.len(), left) {
        (0, 0) => "Nothing is missing: every file is in Audio Files.".into(),
        (0, _) => format!("None of the {} missing were in {folder} ({} looked at).", files(left), files(f.looked)),
        (n, 0) => format!("Found {} in {folder} and copied {} into Audio Files.", files(n), if n == 1 { "it" } else { "them" }),
        (n, _) => format!("Found {} in {folder} and copied {} into Audio Files. {} still missing.", files(n), if n == 1 { "it" } else { "them" }, files(left)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(frames: u32, tone: u8) -> Vec<u8> {
        crate::audio::pcm_wav(2, 48000, 16, frames, &[], |i| (i as u8).wrapping_mul(tone))
    }

    #[test]
    fn a_file_that_leaves_audio_files_counts_as_missing_on_the_next_look() {
        let dir = std::env::temp_dir().join(format!("togeda-kept-hashes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = wav(1000, 3);
        std::fs::write(dir.join("Kick.wav"), &a).unwrap();
        let wants = vec![Want { hash: crate::audio::sha256_hex(&a), name: "Kick.wav".into(), frames: 1000.0 }];
        let mut kept = KeptHashes::default();
        assert!(not_in_kept(wants.clone(), &[dir.clone()], &mut kept).is_empty());
        std::fs::remove_file(dir.join("Kick.wav")).unwrap();
        assert_eq!(not_in_kept(wants.clone(), &[dir.clone()], &mut kept).len(), 1, "the kept hash doesn't hide it");
        std::fs::write(dir.join("Renamed.wav"), &a).unwrap();
        assert!(not_in_kept(wants, &[dir.clone()], &mut kept).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_files_are_found_by_their_bytes_whatever_their_names() {
        let root = std::env::temp_dir().join(format!("togeda-find-audio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("Song");
        std::fs::create_dir_all(project.join("Audio Files")).unwrap();
        let (a, b, c) = (wav(1000, 3), wav(2000, 5), wav(1000, 7));
        let h = |x: &[u8]| crate::audio::sha256_hex(x);
        let wants = vec![
            Want { hash: h(&a), name: "Kick.wav".into(), frames: 1000.0 },
            Want { hash: h(&b), name: "Bass.wav".into(), frames: 2000.0 },
            Want { hash: "f".repeat(64), name: "Gone.wav".into(), frames: 1500.0 },
        ];
        // Moved and renamed, one folder down; a decoy of the right length with other bytes, and one of a length
        // no missing file has (the prefilter skips it unread).
        let moved = root.join("Moved").join("Day 2");
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(moved.join("take 7.wav"), &b).unwrap();
        std::fs::write(moved.join("Kick.wav"), &c).unwrap();
        std::fs::write(root.join("Moved").join("kick final.WAV"), &a).unwrap();
        std::fs::write(root.join("Moved").join("long.wav"), wav(3000, 9)).unwrap();
        std::fs::write(root.join("Moved").join("notes.txt"), b"x").unwrap();
        let stop = AtomicBool::new(false);
        let f = find(&wants, &root.join("Moved"), &project, &stop, &|_, _| {}).unwrap();
        assert_eq!(f.copied.len(), 2);
        assert_eq!(f.left.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), vec!["Gone.wav"]);
        assert_eq!(f.looked, 4, "audio files only");
        assert_eq!(f.hashed, 3, "the one of another length isn't read");
        for (hash, _, to) in &f.copied {
            assert!(to.starts_with(project.join("Audio Files")));
            assert_eq!(&h(&std::fs::read(to).unwrap()), hash, "the copy is the project's file");
        }
        assert_eq!(found_line(&f, "Moved"), "Found 2 files in Moved and copied them into Audio Files. 1 file still missing.");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_length_prefilter_reads_riff_and_rf64_headers() {
        assert_eq!(header_frames(&wav(500, 1)[..60]), Some((500, 48000)), "the header's own size, not the bytes read");
        let mut rf = b"RF64\xff\xff\xff\xffWAVEds64".to_vec();
        rf.extend(28u32.to_le_bytes()); rf.extend(0u64.to_le_bytes()); rf.extend(8_000_000_000u64.to_le_bytes()); rf.extend(0u64.to_le_bytes()); rf.extend(0u32.to_le_bytes());
        rf.extend(&wav(1, 1)[12..36]); rf.extend(b"data"); rf.extend(u32::MAX.to_le_bytes());
        assert_eq!(header_frames(&rf), Some((2_000_000_000, 48000)));
        assert_eq!(header_frames(b"fLaC...."), None);
        let w = |frames: f64| vec![Want { hash: String::new(), name: String::new(), frames }];
        assert!(could_be(1000, 48000, &w(1000.0)) && could_be(441, 44100, &w(480.0)) && !could_be(990, 48000, &w(1000.0)) && could_be(5, 48000, &w(0.0)));
    }
}
