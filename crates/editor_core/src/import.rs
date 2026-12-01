//! Audio files dropped from the Finder (sessionActions.ts `itemsOf`/`placeItems`): each is kept in the project's
//! Audio Files under its own name and named by its SHA-256, as the app names it. With the app connected it hashes,
//! decodes and makes peaks (`Live::import`); without it only WAV files are read here (their length from the header).
use anyhow::{anyhow, Result};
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

pub fn sha256(bytes: &[u8]) -> String { project::audio::sha256_hex(bytes) }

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
pub fn wav_frames(b: &[u8]) -> Option<(f64, f64)> { project::audio::wav_info(b, false) }

/// Without the app: a WAV file read here. Anything else needs the app to decode it.
pub fn local(path: &Path, bytes: &[u8], song_rate: f64) -> Result<Sound> {
    let (frames, rate) = wav_frames(bytes).ok_or_else(|| anyhow!("{} needs the Togeda app to read it (only WAV without it)", name_of(path)))?;
    if frames <= 0.0 { return Err(anyhow!("{} has no audio", name_of(path))); }
    Ok(Sound { hash: sha256(bytes), frames: (frames * song_rate / rate).round(), name: name_of(path) })
}

/// What `place_audio` made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed { pub clips: Vec<String>, pub tracks: Vec<String> }

/// Files onto `onto` (else new tracks) at `tick` (web `importAt`): the first file goes on `onto` when that is an
/// audio track a clip can go on, every other file gets a new track right under it (Logic), in order, named by the
/// file; with no target the new tracks go after `after` (else at the end). An empty "Audio 3" nobody named takes
/// its file's name. A paste clears the audio under what it puts down, as Paste does. Call inside one write step.
pub fn place_audio(e: &mut project::edit::Editor, items: &[(String, f64, String)], onto: Option<&str>, after: Option<&str>, tick: f64, paste: bool) -> Placed {
    let mut out = Placed::default();
    let song = e.song();
    let fits = |id: &str| project::edit::holds_clips(project::edit::find_track(&song, id)) && !project::edit::find_track(&song, id).is_some_and(|t| t.midi);
    let mut onto = onto.filter(|t| fits(t) && !e.shut(t)).map(str::to_string);
    let mut after = onto.clone().or_else(|| after.map(str::to_string));
    for (hash, frames, name) in items {
        if *frames <= 0.0 { continue; }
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
        if paste { let end = tick + frames_to_ticks(e, *frames); e.clear_range(std::slice::from_ref(&track), tick, end); }
        let id = e.add_clip(project::edit::NewClip { track, tick: tick.max(0.0), blob: Some(hash.clone()), frames: *frames, name, offset: 0.0, lane: None, ch: None }, false);
        out.clips.push(id);
    }
    e.commit();
    out
}
fn is_audio_n(n: &str) -> bool { n.strip_prefix("Audio ").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())) }
fn frames_to_ticks(e: &mut project::edit::Editor, frames: f64) -> f64 {
    // At the song's first tempo, as the page's framesToTicks does for a clip's end.
    let s = e.song();
    let bpm = s.tempo.as_ref().map(|m| m.bpm_at(0.0)).filter(|b| *b > 0.0).unwrap_or(120.0);
    frames / (if s.rate > 0.0 { s.rate } else { 48000.0 }) * bpm / 60.0 * project::PPQ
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
