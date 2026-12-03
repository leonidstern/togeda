//! Bringing audio into a project, shared by the app (editor_core/import.rs) and `togeda import`: a file is kept in
//! Audio Files whole or not at all, the same audio once, and a WAV with a BWF time stamp lands at its recorded time.
use crate::timecode::RATES;
use crate::types::Song;
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A WAV's BWF time stamp (EBU Tech 3285 `bext` chunk: the time reference is 64 bits at byte 338 of the chunk, over the
/// `fmt` rate): seconds since midnight at its first sample, or None for a file without one (web bwf.ts stampFromFile).
pub fn stamp_of(b: &[u8]) -> Option<f64> {
    if b.len() < 12 || !(&b[..4] == b"RIFF" || &b[..4] == b"RF64") || &b[8..12] != b"WAVE" { return None; }
    let (mut rate, mut reference, mut at) = (0u32, None, 12usize);
    while at + 8 <= b.len() && (rate == 0 || reference.is_none()) {
        let id = &b[at..at + 4];
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + 8;
        if id == b"fmt " && size >= 16 && body + 8 <= b.len() { rate = u32::from_le_bytes(b[body + 4..body + 8].try_into().ok()?); }
        else if id == b"bext" && size >= 346 && body + 346 <= b.len() {
            let lo = u32::from_le_bytes(b[body + 338..body + 342].try_into().ok()?) as u64;
            let hi = u32::from_le_bytes(b[body + 342..body + 346].try_into().ok()?) as u64;
            reference = Some(lo | (hi << 32));
        } else if id == b"data" && size == 0xffff_ffff { break; }
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
    (rate > 0).then_some(())?;
    reference.map(|r| r as f64 / rate as f64)
}

/// Where each dropped file lands (ENG-55, PUX-80): a stamped WAV at its recorded time counted from the project's Start
/// Timecode (`start`, seconds since midnight); stamps before the start, or an hour or more after it (Pro Tools' 01:00:00:00
/// on a project at 00:00:00:00), keep their spacing from `tick` instead. `tick_of` turns seconds from the start into
/// ticks. Files without a stamp land at `tick`. The note says what happened (empty when nothing was stamped).
pub fn stamped_places(stamps: &[Option<f64>], start: f64, tick: f64, tick_of: &dyn Fn(f64) -> f64) -> (Vec<f64>, String) {
    let known: Vec<f64> = stamps.iter().flatten().copied().collect();
    if known.is_empty() { return (vec![tick; stamps.len()], String::new()); }
    let first = known.iter().copied().fold(f64::INFINITY, f64::min);
    let in_song = first >= start - 1e-6 && first - start < 3600.0;
    let at = stamps.iter().map(|x| match x { None => tick, Some(x) if in_song => tick_of(x - start).max(0.0), Some(x) => tick + tick_of(x - first).max(0.0) }).collect();
    let (n, tc) = (known.len(), tc_text(first));
    let note = if in_song {
        format!("Placed {} at {}, from {tc}.", if n == 1 { "the file".to_string() } else { format!("{n} files") }, if n == 1 { "its time stamp" } else { "their time stamps" })
    } else {
        let (them, its) = if n == 1 { ("It", "its") } else { ("They", "their") };
        format!("{} stamped from {tc}, {} the project's start ({}). {them} keep{} {its} spacing from where you put {}. To place {} at {its} time, set Start Timecode (File › Set Start Timecode…) to {}, then choose Spot to Original Time Stamp.",
            if n == 1 { "The file is".to_string() } else { format!("{n} files are") }, if first < start { "before" } else { "an hour or more after" }, tc_text(start),
            if n == 1 { "s" } else { "" }, if n == 1 { "it" } else { "them" }, if n == 1 { "it" } else { "them" }, tc_text((first / 3600.0).floor() * 3600.0))
    };
    (at, note)
}
/// Seconds as hh:mm:ss.
fn tc_text(sec: f64) -> String { let s = sec.max(0.0).round() as u64; format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }

/// Copies `bytes` into `<folder>/Audio Files/` under the file's name, or "<name> 2" when another file has it; the
/// same audio already there under any name is used as it is (never kept twice). The bytes go to a hidden temporary
/// file first and take their name only once whole, so a crash or a full disk never leaves a cut-off sound there.
/// Returns the kept path.
pub fn keep(folder: &Path, from: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = folder.join("Audio Files");
    std::fs::create_dir_all(&dir)?;
    let stem = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Audio".into());
    let ext = from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    if let Some(same) = same_audio(&dir, bytes) { return Ok(same); }
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let tmp = dir.join(format!(".{stem}.part-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let written = (|| { use std::io::Write; let mut f = std::fs::File::create(&tmp)?; f.write_all(bytes)?; f.sync_all() })();
    if let Err(e) = written { let _ = std::fs::remove_file(&tmp); return Err(anyhow!("couldn't keep {stem}{ext} in Audio Files: {e}")); }
    let done = (|| {
        for k in 1..10_000 {
            let p = dir.join(if k == 1 { format!("{stem}{ext}") } else { format!("{stem} {k}{ext}") });
            if std::fs::symlink_metadata(&p).is_ok() { continue; }
            // A link takes the name only while nobody has it; a disk without links (exFAT) claims the name with an
            // empty file first (create_new fails when another import got there) and the rename then fills it.
            match std::fs::hard_link(&tmp, &p) {
                Ok(()) => return Ok(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                    Ok(_) => { std::fs::rename(&tmp, &p)?; return Ok(p); }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e.into()),
                },
            }
        }
        Err(anyhow!("too many files named {stem} in Audio Files"))
    })();
    let _ = std::fs::remove_file(&tmp);
    done
}

/// A file in `dir` holding exactly `bytes` (same size first, then the bytes), not hidden.
fn same_audio(dir: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut paths: Vec<PathBuf> = rd.flatten().filter(|e| {
        !e.file_name().to_string_lossy().starts_with('.') && e.metadata().is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
    }).map(|e| e.path()).collect();
    paths.sort();
    paths.into_iter().find(|p| std::fs::read(p).is_ok_and(|b| b == bytes))
}

/// Seconds since midnight at the project's start, for the files' BWF stamp (model.ts startSeconds): with a picture,
/// its first frame's timecode less where it plays in the project, else the Start Timecode (File › Set Start Timecode…).
/// Rates are the listed ones (29.97 is 30000/1001: timecode there runs slow, as Pro Tools counts it), wrapped at a day.
pub fn start_seconds(song: &Song) -> f64 {
    let nearest = |want: f64| {
        let rates = [24000.0 / 1001.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 48.0, 50.0, 60000.0 / 1001.0, 60.0];
        rates.into_iter().fold(24.0, |best: f64, r: f64| if (r - want).abs() < (best - want).abs() - 1e-9 { r } else { best })
    };
    let (frames, fps) = if let Some(v) = &song.picture.video {
        // The picture's rate: the stored one nearest a listed rate, else 23.976 (model.ts videoRate).
        let fps = song.picture.rate.as_ref().and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_f64).map_or(RATES[0].2.fps, |want| {
            RATES.iter().fold(RATES[1].2.fps, |best, (_, _, r)| if (r.fps - want).abs() < (best - want).abs() - 1e-9 { r.fps } else { best })
        });
        (v.get("tc").and_then(Value::as_f64).unwrap_or(0.0) - song.picture.at.max(0.0) * fps, fps)
    } else {
        match song.picture.start_tc.as_ref().or_else(|| song.meta_extra.get("startTc")).and_then(Value::as_array) {
            Some(a) if !a.is_empty() => (a[0].as_f64().unwrap_or(0.0), nearest(a.get(1).and_then(Value::as_f64).unwrap_or(25.0))),
            _ => (0.0, 25.0),
        }
    };
    let day = fps.round() * 86400.0;
    (((frames % day) + day) % day) / fps
}

#[cfg(test)]
mod tests {
    fn stamped_wav(reference: u64, rate: u32) -> Vec<u8> {
        let mut body = vec![0u8; 602];
        body[338..342].copy_from_slice(&(reference as u32).to_le_bytes());
        body[342..346].copy_from_slice(&((reference >> 32) as u32).to_le_bytes());
        crate::audio::pcm_wav(1, rate, 16, 2, &[(b"bext", body)], |_| 0)
    }

    #[test]
    fn a_bwf_time_stamp_is_read_and_files_land_at_it() {
        assert_eq!(super::stamp_of(&stamped_wav(48000 * 90, 48000)), Some(90.0));
        assert_eq!(super::stamp_of(&stamped_wav(48000 * 3600 * 5, 48000)), Some(18000.0), "past 32 bits too");
        assert_eq!(super::stamp_of(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(super::stamp_of(b"ID3 not a wave file at all"), None, "not a WAV");
        // Another app's WAV: an odd-sized chunk (padded) before fmt, at 44.1 kHz.
        let other = stamped_wav(44100 * 7200, 44100);
        let mut padded = other[..12].to_vec();
        padded.extend(b"JUNK"); padded.extend(3u32.to_le_bytes()); padded.extend([1u8, 2, 3, 0]);
        padded.extend(&other[12..]);
        assert_eq!(super::stamp_of(&padded), Some(7200.0), "a padded chunk before fmt");
        let mut plain = other[..36].to_vec();
        plain.extend(&other[36 + 8 + 602..]);
        assert_eq!(super::stamp_of(&plain), None, "a WAV without bext");
        let tick_of = |s: f64| s * 2.0 * 960.0; // 120 BPM
        // In the song (start 00:00:00): at their time, unstamped ones at the drop.
        let (at, note) = super::stamped_places(&[Some(10.0), None, Some(20.0)], 0.0, 480.0, &tick_of);
        assert_eq!(at, vec![19200.0, 480.0, 38400.0]);
        assert_eq!(note, "Placed 2 files at their time stamps, from 00:00:10.");
        // A Pro Tools drop at 01:00:00 on a project at 00:00:00: spacing kept from the drop position.
        let (at, note) = super::stamped_places(&[Some(3600.0), Some(3610.0)], 0.0, 960.0, &tick_of);
        assert_eq!(at, vec![960.0, 960.0 + 19200.0]);
        assert!(note.starts_with("2 files are stamped from 01:00:00, an hour or more after the project's start (00:00:00)."), "{note}");
        assert!(note.contains("set Start Timecode (File › Set Start Timecode…) to 01:00:00"));
        // The same drop on a project that starts at 01:00:00 lands at its time.
        assert_eq!(super::stamped_places(&[Some(3610.0)], 3600.0, 0.0, &tick_of).0, vec![19200.0]);
        assert_eq!(super::stamped_places(&[None], 0.0, 5.0, &tick_of), (vec![5.0], String::new()));
    }

    #[test]
    fn keep_names_new_audio_once_and_finds_the_same_audio_under_any_name() {
        let dir = std::env::temp_dir().join(format!("togeda-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = super::keep(&dir, std::path::Path::new("/x/Kick.wav"), b"one").unwrap();
        assert!(a.ends_with("Audio Files/Kick.wav"));
        let b = super::keep(&dir, std::path::Path::new("/y/Kick.wav"), b"two").unwrap();
        assert!(b.ends_with("Audio Files/Kick 2.wav"));
        assert_eq!(super::keep(&dir, std::path::Path::new("/z/Other.wav"), b"one").unwrap(), a, "the same audio isn't kept twice");
        let left: Vec<String> = std::fs::read_dir(dir.join("Audio Files")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(left.len(), 2, "no temporary files left: {left:?}");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&dir);
    }

}
