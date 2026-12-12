//! Audio files dropped from the Finder (sessionActions.ts `itemsOf`/`placeItems`): each is kept in the project's
//! Audio Files under its own name and named by its SHA-256, as the app names it. With the app connected it hashes,
//! decodes and makes peaks (`Live::import`); without it only WAV files are read here (their length from the header).
use anyhow::{anyhow, Result};
use std::path::Path;

/// A file ready to place: its hash, frames at the song's rate, and a name (no extension, 64 characters at most).
#[derive(Clone, Debug)]
pub struct Sound { pub hash: String, pub frames: f64, pub name: String,
    /// The WAV's BWF time stamp (`bext` time reference over its rate): seconds since midnight at its first sample.
    pub stamp: Option<f64>,
    /// The tempo in a WAV's ACID chunk (Acidized loops), for warp on import (`warp_plan::bpm_from_acid`).
    pub acid: Option<f64> }

pub use project::import::{keep, stamp_of, stamped_places};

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
    // A MIDI track put on: the new track goes right under it.
    let mut after = onto.filter(|t| project::edit::find_track(&song, t).is_some()).or(after).map(str::to_string);
    let mut onto = onto.filter(|t| fits(t)).map(str::to_string);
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
    // New audio clips start and end with short fades (#847).
    let rows = crate::clipverbs::micro_fades(&e.song(), &out.clips);
    if !rows.is_empty() { e.set_fades(&rows.into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect::<Vec<_>>()); }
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
        // #847: a new audio clip starts and ends with short fades of its own.
        let c = d.song().clips.iter().find(|c| c.id == got.clips[0]).unwrap().clone();
        let f = c.fades.clone().expect("its own fades");
        let d4 = crate::clipprops::DEFAULT_FADE_FRAMES.min((c.span.n / 2.0).floor());
        assert_eq!((f[0].as_f64(), f[1].as_f64()), (Some(d4), Some(d4)), "{f}");
    }

    #[test]
    fn wav_header() {
        let b = project::audio::pcm_wav(2, 44100, 16, 100, &[], |_| 0);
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
