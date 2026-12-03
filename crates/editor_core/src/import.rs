//! Audio files dropped from the Finder (sessionActions.ts `itemsOf`/`placeItems`): each is kept in the project's
//! Audio Files under its own name and named by its SHA-256, as the app names it. With the app connected it hashes,
//! decodes and makes peaks (`Live::import`); without it only WAV files are read here (their length from the header).
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

/// A file ready to place: its hash, frames at the song's rate, and a name (no extension, 64 characters at most).
#[derive(Clone, Debug)]
pub struct Sound { pub hash: String, pub frames: f64, pub name: String,
    /// The WAV's BWF time stamp (`bext` time reference over its rate): seconds since midnight at its first sample.
    pub stamp: Option<f64>,
    /// The tempo in a WAV's ACID chunk (Acidized loops), for warp on import (`warp_plan::bpm_from_acid`).
    pub acid: Option<f64> }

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

/// The audio files Togeda takes: what the engine decodes (WAV, AIFF, FLAC, MP3) and what only Apple's decoders read,
/// which the app turns into FLAC first (`needs_apple`). No Ogg or Opus: nothing decodes them.
pub fn is_sound(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "wav" | "wave" | "bwf" | "flac" | "aif" | "aiff" | "aifc" | "mp3") || is_apple(p)
}
/// M4A (AAC or ALAC), AAC, CAF: read only by Apple's decoders (the app converts them, `Live::convert_audio`).
fn is_apple(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "m4a" | "aac" | "caf")
}
/// Whether a file the engine refused (`err`, from `Live::import`) is one to convert with Apple's decoders: the engine
/// doesn't know its format (its extension may lie, so any file it calls "unsupported format" is tried).
pub fn needs_apple(p: &Path, err: &anyhow::Error) -> bool {
    is_apple(p) || format!("{err:#}").contains("unsupported format")
}

/// Files over this are refused before they are read (the old app's limit; the app converts no more either).
pub const MAX_BYTES: u64 = 2_000_000_000;

/// A file's bytes for import: refused with its name when it's missing, unreadable or over 2 GB.
pub fn read_sound(p: &Path) -> Result<Vec<u8>> {
    let file = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let size = std::fs::metadata(p).map_err(|e| anyhow!("{file}: {e}"))?.len();
    if size > MAX_BYTES { return Err(anyhow!("{file} is larger than 2 GB")); }
    if size == 0 { return Err(anyhow!("{file} is empty")); }
    std::fs::read(p).map_err(|e| anyhow!("{file}: {e}"))
}

pub fn name_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().chars().take(64).collect()).unwrap_or_else(|| "Audio".into())
}

pub fn sha256(bytes: &[u8]) -> String { project::audio::sha256_hex(bytes) }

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
            // A link takes the name only while nobody has it; a disk without links (exFAT) gets a rename.
            match std::fs::hard_link(&tmp, &p) {
                Ok(()) => return Ok(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => { std::fs::rename(&tmp, &p)?; return Ok(p); }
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

/// A WAV file's (frames, rate) from its header: the data chunk's size over the block size.
pub fn wav_frames(b: &[u8]) -> Option<(f64, f64)> { project::audio::wav_info(b, false) }

/// Without the app: a WAV file read here. Anything else needs the app to decode it.
pub fn local(path: &Path, bytes: &[u8], song_rate: f64) -> Result<Sound> {
    let (frames, rate) = wav_frames(bytes).ok_or_else(|| anyhow!("{} needs the Togeda app to read it (only WAV without it)", name_of(path)))?;
    if frames <= 0.0 { return Err(anyhow!("{} has no audio", name_of(path))); }
    Ok(Sound { hash: sha256(bytes), frames: (frames * song_rate / rate).round(), name: name_of(path), stamp: stamp_of(bytes), acid: crate::warp_plan::bpm_from_acid(bytes) })
}

/// What `place_audio` made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed { pub clips: Vec<String>, pub tracks: Vec<String> }

/// Files onto `onto` (else new tracks) at `tick` (web `importAt`): the first file goes on `onto` when that is an
/// audio track a clip can go on, every other file gets a new track right under it (Logic), in order, named by the
/// file; with no target the new tracks go after `after` (else at the end). An empty "Audio 3" nobody named takes
/// its file's name. A paste clears the audio under what it puts down, as Paste does. Call inside one write step.
pub fn place_audio(e: &mut project::edit::Editor, items: &[(String, f64, String)], onto: Option<&str>, after: Option<&str>, tick: f64, paste: bool) -> Placed {
    place_audio_at(e, items, onto, after, &vec![tick; items.len()], paste)
}

/// `place_audio` with a time of its own for each file (stamped WAVs land at their time: `stamped_places`).
pub fn place_audio_at(e: &mut project::edit::Editor, items: &[(String, f64, String)], onto: Option<&str>, after: Option<&str>, ticks: &[f64], paste: bool) -> Placed {
    let mut out = Placed::default();
    let song = e.song();
    let fits = |id: &str| project::edit::holds_clips(project::edit::find_track(&song, id)) && !project::edit::find_track(&song, id).is_some_and(|t| t.midi);
    // A MIDI or protected track put on: the new track goes right under it.
    let mut after = onto.filter(|t| project::edit::find_track(&song, t).is_some()).or(after).map(str::to_string);
    let mut onto = onto.filter(|t| fits(t) && !e.shut(t)).map(str::to_string);
    for (i, (hash, frames, name)) in items.iter().enumerate() {
        if *frames <= 0.0 { continue; }
        let tick = ticks.get(i).copied().unwrap_or(0.0);
        let name: String = name.chars().take(64).collect();
        e.add_file(hash, &name, *frames, None, false);
        let track = match onto.take() {
            Some(t) => {
                let now = e.song();
                let blank = project::edit::find_track(&now, &t).is_some_and(|x| is_audio_n(&x.name)) && !now.clips.iter().any(|c| c.span.t == t);
                if blank { e.set_track(&t, project::edit::TrackFields { name: Some(name.clone()), ..Default::default() }); }
                t
            }
            None => { let t = e.add_track(&name, None, after.as_deref()); out.tracks.push(t.clone()); t }
        };
        after = Some(track.clone());
        if paste { let end = end_tick(e, tick, *frames); e.clear_range(std::slice::from_ref(&track), tick, end); }
        let id = e.add_clip(project::edit::NewClip { track, tick: tick.max(0.0), blob: Some(hash.clone()), frames: *frames, name, offset: 0.0, lane: None, ch: None }, false);
        out.clips.push(id);
    }
    e.commit();
    out
}
fn is_audio_n(n: &str) -> bool { n.strip_prefix("Audio ").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())) }
/// Where a plain (unwarped) clip of `frames` placed at `tick` ends, through the tempo map from that place on.
fn end_tick(e: &mut project::edit::Editor, tick: f64, frames: f64) -> f64 {
    let s = e.song();
    let m = project::edit::map_of(&s);
    m.tick_at(m.frame_at(tick.max(0.0)) + frames)
}

#[cfg(test)]
mod tests {
    fn stamped_wav(reference: u64, rate: u32) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"bext"); b.extend(602u32.to_le_bytes());
        let mut body = vec![0u8; 602];
        body[338..342].copy_from_slice(&(reference as u32).to_le_bytes());
        body[342..346].copy_from_slice(&((reference >> 32) as u32).to_le_bytes());
        b.extend(body);
        b.extend(b"data"); b.extend(4u32.to_le_bytes()); b.extend([0u8; 4]);
        b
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
        let dir = tempfile::tempdir().unwrap();
        let a = super::keep(dir.path(), std::path::Path::new("/x/Kick.wav"), b"one").unwrap();
        assert!(a.ends_with("Audio Files/Kick.wav"));
        let b = super::keep(dir.path(), std::path::Path::new("/y/Kick.wav"), b"two").unwrap();
        assert!(b.ends_with("Audio Files/Kick 2.wav"));
        assert_eq!(super::keep(dir.path(), std::path::Path::new("/z/Other.wav"), b"one").unwrap(), a, "the same audio isn't kept twice");
        let left: Vec<String> = std::fs::read_dir(dir.path().join("Audio Files")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(left.len(), 2, "no temporary files left: {left:?}");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
    }

    #[test]
    fn read_sound_refuses_empty_and_missing_files_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Empty.wav");
        std::fs::write(&p, b"").unwrap();
        assert_eq!(format!("{:#}", super::read_sound(&p).unwrap_err()), "Empty.wav is empty");
        assert!(format!("{:#}", super::read_sound(&dir.path().join("Gone.wav")).unwrap_err()).starts_with("Gone.wav: "));
        assert!(super::is_sound(std::path::Path::new("a.AIFC")) && super::is_sound(std::path::Path::new("a.bwf")) && super::is_sound(std::path::Path::new("a.wave")));
        assert!(!super::is_sound(std::path::Path::new("a.ogg")) && !super::is_sound(std::path::Path::new("a.opus")));
        assert!(super::needs_apple(std::path::Path::new("a.m4a"), &anyhow::anyhow!("x")));
        assert!(super::needs_apple(std::path::Path::new("a.wav"), &anyhow::anyhow!("a: unsupported format")));
        assert!(!super::needs_apple(std::path::Path::new("a.wav"), &anyhow::anyhow!("a: corrupt or unsupported encoding")));
    }

    #[test]
    fn audio_dropped_on_a_midi_track_lands_on_a_new_track_right_under_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = open(dir.path());
        let before = d.song();
        let i = before.tracks.iter().position(|t| t.midi).unwrap();
        let midi = before.tracks[i].id.clone();
        let got = d.ed.tx("Import Audio", |e| super::place_audio(e, &items(1), Some(&midi), None, 0.0, false));
        assert_eq!(got.tracks.len(), 1);
        assert_eq!(d.song().tracks[i + 1].id, got.tracks[0]);
    }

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

    use crate::edit::EditDoc;

    fn open(dir: &std::path::Path) -> EditDoc {
        let f = crate::fixture::make_project(dir, "P").unwrap().togeda;
        EditDoc::open(&f, "t").unwrap()
    }
    fn items(n: usize) -> Vec<(String, f64, String)> { (0..n).map(|i| (format!("h{i}"), 48000.0, format!("Take {i}"))).collect() }

    #[test]
    fn first_file_on_the_track_the_rest_under_it_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = open(dir.path());
        let before = d.song();
        let onto = before.tracks[1].id.clone();
        let got = d.ed.tx("Import Audio", |e| super::place_audio(e, &items(3), Some(&onto), None, 1920.0, false));
        assert_eq!(got.clips.len(), 3);
        assert_eq!(got.tracks.len(), 2, "two new tracks");
        let s = d.song();
        assert_eq!(s.tracks.len(), before.tracks.len() + 2);
        // Right under the target, in order.
        assert_eq!(s.tracks[2].name, "Take 1");
        assert_eq!(s.tracks[3].name, "Take 2");
        assert!(s.clips.iter().any(|c| c.span.t == onto && c.name == "Take 0" && c.span.s == 1920.0));
        assert!(s.files.iter().any(|f| f.hash == "h2"));
        assert!(d.undo().is_some());
        assert_eq!(d.song().tracks.len(), before.tracks.len());
    }

    #[test]
    fn no_target_makes_a_track_after_the_given_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = open(dir.path());
        let first = d.song().tracks[0].id.clone();
        let got = d.ed.tx("Import Audio", |e| super::place_audio(e, &items(1), None, Some(&first), 0.0, false));
        assert_eq!(got.tracks.len(), 1);
        assert_eq!(d.song().tracks[1].name, "Take 0");
    }

    #[test]
    fn a_midi_track_is_never_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = open(dir.path());
        let midi = d.song().tracks.iter().find(|t| t.midi).unwrap().id.clone();
        let got = d.ed.tx("Import Audio", |e| super::place_audio(e, &items(1), Some(&midi), None, 0.0, false));
        assert_eq!(got.tracks.len(), 1);
        assert!(!d.song().clips.iter().any(|c| c.span.t == midi && c.name == "Take 0"));
    }
}
