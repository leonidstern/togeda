//! Recording audio (web main.tsx beginRecording, loopPasses, stopRecording; Leo 2026-11-10 "add it back"): which
//! track a take goes on, what it records from (the track's Input: the microphone, an interface pair, or another
//! track's output), and how a take over a loop is cut into its passes. Pure: the app's messages are in session.rs.
use project::edit::{holds_clips, TakePass};
use project::Song;

/// What a take records from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Mic,
    /// An interface input pair (0 is In 1-2, Input "hw:0").
    Pair(u32),
    /// Another track's output, after its fader.
    Track(String),
}

impl Source {
    /// How the take's lane says where it came from (its `src`).
    pub fn words(&self, song: &Song) -> String {
        match self {
            Source::Mic => "Scratch take".into(),
            Source::Pair(p) => format!("Recorded from {}", pair_name(*p)),
            Source::Track(id) => format!("Recorded from {}", song.tracks.iter().find(|t| &t.id == id).map_or("a track", |t| t.name.as_str())),
        }
    }
}

/// "In 1-2" for pair 0.
pub fn pair_name(p: u32) -> String { format!("In {}-{}", p * 2 + 1, p * 2 + 2) }

/// The interface pair an Input names ("hw:0" is In 1-2), or None.
pub fn input_pair(input: Option<&str>) -> Option<u32> {
    input?.strip_prefix("hw:")?.parse::<u32>().ok().filter(|p| *p < 16)
}

/// The track Record records on: the armed one (an audio track), else the selected track while it holds no clips,
/// so a take never replaces what another track plays. A MIDI track doesn't take audio.
pub fn target(song: &Song, armed: Option<&str>, selected: Option<&str>) -> Option<String> {
    let audio = |id: &str| song.tracks.iter().find(|t| t.id == id).filter(|t| holds_clips(Some(t)) && !t.midi);
    if let Some(t) = armed.and_then(audio) { return Some(t.id.clone()); }
    let t = selected.and_then(audio)?;
    (!song.clips.iter().any(|c| c.span.t == t.id)).then(|| t.id.clone())
}

/// What `track` records from, or why it can't (its Input is None, or names nothing there is).
pub fn source(song: &Song, track: &str) -> Result<Source, String> {
    let t = song.tracks.iter().find(|t| t.id == track).ok_or("That track is gone.")?;
    let none = || format!("{} has no Input. Pick one in its right-click menu › Input, or on its strip in Session View.", t.name);
    match t.input.as_deref() {
        None => Err(none()),
        Some("mic") => Ok(Source::Mic),
        Some(i) if i.starts_with("hw:") => input_pair(Some(i)).map(Source::Pair).ok_or_else(none),
        Some(i) if i != track && song.tracks.iter().any(|x| x.id == i) => Ok(Source::Track(i.to_string())),
        Some(_) => Err(none()),
    }
}

/// A pass of a take, in the engine's frames: where it goes in the song, where it starts in the take, how long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass { pub frame: f64, pub offset: f64, pub frames: f64, pub whole: bool }

/// A take recorded from `start` (the song's frame), `total` frames long, cut at the loop (`s`, `e` in frames): the
/// first pass ends at the loop's end, then each pass is the loop's length from its start. A last pass under a second
/// (stopped just after the loop went round) is dropped. Without a loop, or started past its end: one pass.
pub fn passes(start: f64, total: f64, lp: Option<(f64, f64)>, rate: f64) -> Vec<Pass> {
    let Some((s, e)) = lp.filter(|(s, e)| e > s && start < *e) else {
        return vec![Pass { frame: start, offset: 0.0, frames: total, whole: true }];
    };
    let len = e - s;
    let mut k = total.min(e - start);
    let mut out = vec![Pass { frame: start, offset: 0.0, frames: k, whole: k < total }];
    while k < total {
        let frames = len.min(total - k);
        if frames < rate { break; }
        out.push(Pass { frame: s, offset: k, frames, whole: frames == len });
        k += len;
    }
    out
}

/// The passes as the project takes them: ticks from the engine's frames (`tick_of`), lengths in the song's frames
/// (`scale` = song rate / engine rate), a head before the song's start trimmed.
pub fn take_passes(ps: &[Pass], scale: f64, tick_of: impl Fn(f64) -> f64) -> Vec<TakePass> {
    ps.iter().filter_map(|p| {
        let head = (-p.frame).max(0.0);
        let frames = ((p.frames - head) * scale).round();
        (frames > 0.0).then(|| TakePass { tick: tick_of(p.frame.max(0.0)), offset: ((p.offset + head) * scale).round(), frames, whole: p.whole })
    }).collect()
}

/// The take's interleaved stereo as the project keeps it: the microphone's first channel alone (mono, as the
/// browser recorded it), else both.
pub fn channels(pcm: Vec<f32>, mic: bool) -> (Vec<f32>, u32) {
    if mic { (pcm.chunks_exact(2).map(|f| f[0]).collect(), 1) } else { (pcm, 2) }
}

/// Bytes a second of recording takes on disk: the take as it records (float stereo, the app's Takes folder) and its
/// FLAC twice at most (the app's copy and Audio Files'), 24-bit.
fn bytes_per_second(rate: f64, channels: u32) -> f64 { rate * (8.0 + 2.0 * 3.0 * channels.max(1) as f64) }

/// Before a take starts (recs 17): a line when the disk holds less than about 10 minutes of it, None with room.
pub fn space_warning(free: u64, rate: f64, channels: u32) -> Option<String> {
    let minutes = free as f64 / bytes_per_second(rate, channels) / 60.0;
    if minutes >= 10.0 { return None; }
    Some(if minutes < 1.0 { "The disk is almost full: less than a minute of recording fits".into() }
         else { format!("The disk is almost full: about {} minute{} of recording fit{}", minutes.floor(), if minutes < 2.0 { "" } else { "s" }, if minutes < 2.0 { "s" } else { "" }) })
}

/// The free bytes on the disk holding `path` (None where it can't be read).
pub fn free_bytes(path: &std::path::Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut p = path;
        while !p.exists() { p = p.parent()?; }
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a NUL-terminated path and `st` a zeroed statvfs the call fills.
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 { return None; }
        Some(st.f_bavail as u64 * st.f_frsize as u64)
    }
    #[cfg(not(unix))]
    { let _ = path; None }
}

/// Why a take didn't reach Audio Files (after "Recording not saved: "), and where it is safe meanwhile: the app wrote
/// it to disk as it recorded (`file`, "" with none), `seconds` long.
pub fn not_kept(error: &str, file: &str, seconds: f64) -> String {
    let full = error.contains("No space left") || error.contains("os error 28") || error.contains("disk is full");
    let why = if full { "the disk is full".to_string() } else { error.to_string() };
    if file.is_empty() { return why; }
    let s = seconds.max(0.0).round() as u64;
    format!("{why}. The take ({}:{:02}) is safe in {file}: make room, then import it", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: f64 = 48000.0;
    #[test]
    fn a_disk_with_less_than_ten_minutes_of_room_is_said_before_recording() {
        let per_minute = (bytes_per_second(R, 2) * 60.0) as u64;
        assert_eq!(space_warning(per_minute * 11, R, 2), None);
        assert_eq!(space_warning(per_minute * 4 + 5, R, 2).as_deref(), Some("The disk is almost full: about 4 minutes of recording fit"));
        assert_eq!(space_warning(per_minute + 5, R, 2).as_deref(), Some("The disk is almost full: about 1 minute of recording fits"));
        assert_eq!(space_warning(per_minute / 2, R, 2).as_deref(), Some("The disk is almost full: less than a minute of recording fits"));
        // A mono microphone take fits longer in the same room.
        assert!(space_warning(per_minute * 9, R, 1).is_none());
        assert!(free_bytes(&std::env::temp_dir()).is_some_and(|b| b > 0));
    }
    #[test]
    fn a_take_that_isnt_kept_says_where_it_is_safe() {
        assert_eq!(not_kept("keep Bass take 1: No space left on device (os error 28)", "/T/Takes/Take 1.wav", 133.0),
                   "the disk is full. The take (2:13) is safe in /T/Takes/Take 1.wav: make room, then import it");
        assert_eq!(not_kept("the project's folder is closed", "", 3.0), "the project's folder is closed");
    }
    #[test]
    fn a_take_without_a_loop_is_one_pass() {
        assert_eq!(passes(R, 5.0 * R, None, R), vec![Pass { frame: R, offset: 0.0, frames: 5.0 * R, whole: true }]);
        // Started after the loop's end: plays straight on.
        assert_eq!(passes(9.0 * R, 2.0 * R, Some((0.0, 4.0 * R)), R).len(), 1);
    }
    #[test]
    fn a_loop_take_is_cut_into_passes() {
        // Loop 0-4 s, started at 1 s, stopped after 12.5 s: 3 s, then 4, 4, and 1.5 s.
        let p = passes(R, 12.5 * R, Some((0.0, 4.0 * R)), R);
        assert_eq!(p, vec![
            Pass { frame: R, offset: 0.0, frames: 3.0 * R, whole: true },
            Pass { frame: 0.0, offset: 3.0 * R, frames: 4.0 * R, whole: true },
            Pass { frame: 0.0, offset: 7.0 * R, frames: 4.0 * R, whole: true },
            Pass { frame: 0.0, offset: 11.0 * R, frames: 1.5 * R, whole: false },
        ]);
        // A last pass under a second is dropped.
        assert_eq!(passes(0.0, 8.5 * R, Some((0.0, 4.0 * R)), R).len(), 2);
    }
    #[test]
    fn a_head_before_the_song_is_trimmed() {
        let t = take_passes(&[Pass { frame: -100.0, offset: 0.0, frames: 1000.0, whole: true }], 1.0, |f| f);
        assert_eq!(t, vec![TakePass { tick: 0.0, offset: 100.0, frames: 900.0, whole: true }]);
    }
    #[test]
    fn inputs_name_pairs() {
        assert_eq!(input_pair(Some("hw:1")), Some(1));
        assert_eq!(input_pair(Some("hw:x")), None);
        assert_eq!(pair_name(1), "In 3-4");
        assert_eq!(channels(vec![1.0, 2.0, 3.0, 4.0], true), (vec![1.0, 3.0], 1));
    }
}

/// Input Monitoring on this Mac (on unless turned off in the Audio menu).
pub fn monitoring() -> bool { crate::prefs::get_bool("inputMonitor").unwrap_or(true) }
pub fn set_monitoring(on: bool) { crate::prefs::set("inputMonitor", serde_json::Value::Bool(on)); }
