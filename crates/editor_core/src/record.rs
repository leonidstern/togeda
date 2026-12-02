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


/// Punch In/Out (Leo 2026-12-02, rec 3; Pro Tools' QuickPunch, Logic's Autopunch): only what fell between `inp`
/// and `out` (the engine's frames) is kept of each pass; a pass wholly outside it goes.
pub fn punch_passes(ps: &[Pass], inp: f64, out: f64) -> Vec<Pass> {
    ps.iter().filter_map(|p| {
        let a = p.frame.max(inp);
        let b = (p.frame + p.frames).min(out);
        (b > a).then(|| Pass { frame: a, offset: p.offset + (a - p.frame), frames: b - a, whole: p.whole })
    }).collect()
}

/// Where a punched take starts playing, in beats: one bar before the punch-in (Pro Tools' pre-roll), not before the
/// song's start.
pub fn punch_preroll(punch_in: f64, bar_beats: f64) -> f64 { (punch_in - bar_beats.max(0.0)).max(0.0) }

/// The click and recording settings this Mac keeps (prefs `click`): Click (Pro Tools' word for the metronome) on
/// and its level and sound, only while recording, Countoff bars (0 off), Low Latency Monitoring and its limit.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClickPrefs {
    pub on: bool,
    pub only_rec: bool,
    /// dB, -40 to +6.
    pub level: f64,
    /// 0 Beep, 1 Wood.
    pub sound: u32,
    /// Countoff before Record (Pro Tools' word), `count_bars` long (1 to 8).
    pub count_in: bool,
    pub count_bars: u32,
    pub low_latency: bool,
    /// Plug-ins with more latency than this (ms) go off while recording with Low Latency Monitoring on.
    pub low_ms: f64,
}

impl Default for ClickPrefs {
    fn default() -> Self { Self { on: false, only_rec: false, level: -6.0, sound: 0, count_in: false, count_bars: 1, low_latency: false, low_ms: 5.0 } }
}

pub const CLICK_SOUNDS: [&str; 2] = ["Beep", "Wood"];
pub const COUNT_IN_BARS: [u32; 3] = [1, 2, 4];

impl ClickPrefs {
    pub fn load() -> Self {
        crate::prefs::get("click").and_then(|v| serde_json::from_value::<Self>(v).ok()).map(Self::clean).unwrap_or_default()
    }
    pub fn save(&self) { crate::prefs::set("click", serde_json::to_value(self.clone().clean()).unwrap_or_default()); }
    fn clean(mut self) -> Self {
        self.level = if self.level.is_finite() { self.level.clamp(-40.0, 6.0) } else { -6.0 };
        self.sound = self.sound.min(CLICK_SOUNDS.len() as u32 - 1);
        self.count_bars = self.count_bars.clamp(1, 8);
        self.low_ms = if self.low_ms.is_finite() { self.low_ms.clamp(0.0, 100.0) } else { 5.0 };
        self
    }
    /// Countoff bars to send with a Play that records (0: none).
    pub fn count(&self) -> u32 { if self.count_in { self.count_bars } else { 0 } }
    /// The level as a linear gain for the engine.
    pub fn gain(&self) -> f32 { 10f64.powf(self.level / 20.0) as f32 }
    /// The Low Latency limit in the engine's frames.
    pub fn low_frames(&self, rate: f64) -> i64 { (self.low_ms / 1000.0 * rate).round() as i64 }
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
    fn a_punch_keeps_only_its_range() {
        // A take from 2 s to 10 s, punched 4-6 s: 2 s of it, from 2 s into the take.
        let p = punch_passes(&passes(2.0 * R, 8.0 * R, None, R), 4.0 * R, 6.0 * R);
        assert_eq!(p, vec![Pass { frame: 4.0 * R, offset: 2.0 * R, frames: 2.0 * R, whole: true }]);
        // Stopped before the punch-in: nothing.
        assert!(punch_passes(&passes(0.0, 3.0 * R, None, R), 4.0 * R, 6.0 * R).is_empty());
        // Stopped inside it: up to the stop.
        assert_eq!(punch_passes(&passes(0.0, 5.0 * R, None, R), 4.0 * R, 6.0 * R)[0].frames, R);
        // Over a loop 0-8 s punched 2-3 s: each pass keeps its own second, at its own place in the take.
        let p = punch_passes(&passes(0.0, 20.0 * R, Some((0.0, 8.0 * R)), R), 2.0 * R, 3.0 * R);
        assert_eq!(p.iter().map(|x| (x.frame / R, x.offset / R, x.frames / R)).collect::<Vec<_>>(),
                   vec![(2.0, 2.0, 1.0), (2.0, 10.0, 1.0), (2.0, 18.0, 1.0)]);
        // Pre-roll: a bar before, never before the start.
        assert_eq!(punch_preroll(9.0, 4.0), 5.0);
        assert_eq!(punch_preroll(2.0, 4.0), 0.0);
    }
    #[test]
    fn click_prefs_clean_what_they_read() {
        let c = ClickPrefs { level: 99.0, sound: 7, count_bars: 50, low_ms: f64::NAN, ..Default::default() }.clean();
        assert_eq!((c.level, c.sound, c.count_bars, c.low_ms), (6.0, 1, 8, 5.0));
        assert_eq!(c.count(), 0);
        assert_eq!(ClickPrefs { count_in: true, count_bars: 2, ..Default::default() }.count(), 2);
        assert!((ClickPrefs::default().gain() - 0.501).abs() < 0.01);
        assert_eq!(ClickPrefs::default().low_frames(48000.0), 240);
        let back: ClickPrefs = serde_json::from_value(serde_json::json!({"on": true, "countIn": true})).unwrap();
        assert!(back.on && back.count() == 1 && back.level == -6.0);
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
