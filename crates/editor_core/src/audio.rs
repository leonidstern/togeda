//! What the Audio menu and Settings show of the Togeda app (web ui/Audio.tsx, the app's Settings window): the
//! output in Native (Buffer Size, latency, device), the dropouts heard while playing, the plug-ins found, the MIDI
//! controllers and the Hardware Interface. The connection's reader folds each message in (`take`); the menu reads a
//! copy. Nothing here draws.
use applink::msg::{HwDevice, MidiPort, NativeOutInfo, ServerMsg};

/// The Buffer Size choices (Leo 2026-11-09: 64 to 2048, no 32).
pub const BUFFER_SIZES: [u32; 6] = [64, 128, 256, 512, 1024, 2048];
/// Where a project starts when this Mac has no saved Buffer Size.
pub const DEFAULT_BUFFER: u32 = 256;
/// Over this the output is likely Bluetooth (web Audio.tsx HIGH_LATENCY_MS).
pub const HIGH_LATENCY_MS: f64 = 80.0;

/// The Buffer Size this Mac keeps (prefs "buffer"), one of `BUFFER_SIZES`.
pub fn saved_buffer() -> u32 {
    crate::prefs::get_f64("buffer").map(|v| v as u32).filter(|v| BUFFER_SIZES.contains(v)).unwrap_or(DEFAULT_BUFFER)
}
pub fn save_buffer(frames: u32) {
    crate::prefs::set("buffer", frames.into());
}

/// The Output Device this Mac keeps (prefs "outputDevice", a Core Audio UID); None follows System Settings.
pub fn saved_device() -> Option<String> {
    crate::prefs::get_str("outputDevice").filter(|u| !u.is_empty())
}
/// The kept Output Device's name, for when it isn't connected.
pub fn saved_device_name() -> String {
    crate::prefs::get_str("outputDeviceName").unwrap_or_default()
}
pub fn save_device(uid: &str, name: &str) {
    crate::prefs::set("outputDevice", uid.into());
    crate::prefs::set("outputDeviceName", name.into());
}

/// What follows the system's own output: "" on a Mac (System Settings' output); on Linux the playing sound system's
/// id ("pw:", "jack:", "alsa:"), which picks that system's default output.
pub fn default_id(out: &NativeOutInfo) -> String {
    if out.systems.is_empty() { String::new() } else { out.system.clone() }
}
/// The Output Device menu's value: the pick, or the default's id when it follows the system's output.
pub fn picked_option(out: &NativeOutInfo) -> String {
    if out.picked.is_empty() { default_id(out) } else { out.picked.clone() }
}
fn follows_default(out: &NativeOutInfo) -> bool {
    out.picked.is_empty() || (!out.systems.is_empty() && out.systems.iter().any(|s| s.uid == out.picked))
}

/// The Output Device menu's choices: System Output (naming what it plays now) first, then every output; a kept
/// device that isn't connected stays listed so the pick still reads.
pub fn device_options(out: &NativeOutInfo) -> Vec<(String, String)> {
    let system = if follows_default(out) && !out.device.is_empty() { format!("System Output ({})", out.device) } else { "System Output".to_string() };
    let mut v = vec![(default_id(out), system)];
    v.extend(out.devices.iter().map(|d| (d.uid.clone(), d.name.clone())));
    if !follows_default(out) && !out.devices.iter().any(|d| d.uid == out.picked) {
        let name = saved_device_name();
        v.push((out.picked.clone(), if name.is_empty() { "Picked output".into() } else { name }));
    }
    v
}

/// Said under the Output Device menu when the picked one isn't the one playing (unplugged).
pub fn device_line(out: &NativeOutInfo) -> Option<String> {
    if follows_default(out) || out.uid == out.picked || out.devices.is_empty() { return None; }
    let name = out.devices.iter().find(|d| d.uid == out.picked).map(|d| d.name.clone()).unwrap_or_else(saved_device_name);
    let name = if name.is_empty() { "The picked output".to_string() } else { name };
    Some(format!("{name} isn't connected: playing {}.", if out.device.is_empty() { "the system's output" } else { &out.device }))
}

/// Linux's Sound System choices (io/LinuxAudio.h): each system's id and name, None on a Mac.
pub fn system_options(out: &NativeOutInfo) -> Option<Vec<(String, String)>> {
    (!out.systems.is_empty()).then(|| out.systems.iter().map(|s| (s.uid.clone(), s.name.clone())).collect())
}

/// The Engine Rate choices (Leo 2026-12-02, Ableton's way: a setting of this Mac, not of the project). The engine,
/// plug-ins and interface run at it; files and the project's own frames are converted to it.
pub const ENGINE_RATES: [u32; 4] = [44100, 48000, 88200, 96000];
pub const DEFAULT_RATE: u32 = 48000;
/// The Engine Rate this Mac keeps (prefs "engineRate"), one of `ENGINE_RATES`.
pub fn saved_rate() -> u32 {
    crate::prefs::get_f64("engineRate").map(|v| v as u32).filter(|v| ENGINE_RATES.contains(v)).unwrap_or(DEFAULT_RATE)
}
pub fn save_rate(rate: u32) {
    if ENGINE_RATES.contains(&rate) { crate::prefs::set("engineRate", rate.into()); }
}

// ---- Cue (Leo 2026-12-04, "do recs" G1 and G3 of the cue options; Live's Solo/Cue) ----

/// The Solo/Cue switch, this person's (prefs "soloCue"): true is Cue (each track's S cues it into Cue Out).
pub fn solo_cue() -> bool { crate::prefs::get_bool("soloCue").unwrap_or(false) }
pub fn save_solo_cue(cue: bool) { crate::prefs::set("soloCue", cue.into()); }
/// Cue volume on Main's strip, this Mac's (prefs "cueDb"), -60 (off) to +6 dB, as a fader.
pub fn cue_db() -> f64 { crate::prefs::get_f64("cueDb").unwrap_or(0.0).clamp(CUE_DB_MIN, CUE_DB_MAX) }
pub fn save_cue_db(db: f64) { crate::prefs::set("cueDb", db.clamp(CUE_DB_MIN, CUE_DB_MAX).into()); }
pub const CUE_DB_MIN: f64 = -60.0;
pub const CUE_DB_MAX: f64 = 6.0;
/// Cue Out: the output pair the cue plays on, this Mac's (prefs "cueOut"): 1 is outputs 3/4, 0 Off (the default).
pub fn cue_pair() -> u32 { crate::prefs::get_f64("cueOut").map_or(0, |v| v.clamp(0.0, 15.0) as u32) }
pub fn save_cue_pair(pair: u32) { crate::prefs::set("cueOut", pair.into()); }
/// Preview to Cue and Click to Cue (the Audio menu's ticks): previews and sound surfing, and the Click, go to Cue Out
/// only while it plays.
pub fn preview_to_cue() -> bool { crate::prefs::get_bool("previewToCue").unwrap_or(false) }
pub fn save_preview_to_cue(on: bool) { crate::prefs::set("previewToCue", on.into()); }
pub fn click_to_cue() -> bool { crate::prefs::get_bool("clickToCue").unwrap_or(false) }
pub fn save_click_to_cue(on: bool) { crate::prefs::set("clickToCue", on.into()); }

/// "3/4" for pair 1: the output channels a pair is.
pub fn pair_name(pair: u32) -> String { format!("{}/{}", 2 * pair + 1, 2 * pair + 2) }
/// Cue Out's choices on this output: Off, then each pair after Main's (1/2). Empty past Off on a 2-out device: the
/// menu is off there and says `CUE_NEEDS_PAIR`.
pub fn cue_options(out: &NativeOutInfo) -> Vec<(u32, String)> {
    let pairs = (out.channels.max(2) / 2) as u32;
    let mut v = vec![(0, "Off".to_string())];
    v.extend((1..pairs.min(16)).map(|p| (p, pair_name(p))));
    v
}
pub const CUE_NEEDS_PAIR: &str = "needs a second output pair";
/// Whether the output plays Cue Out now (the pair asked for and the device took it).
pub fn cue_live(out: Option<&NativeOutInfo>) -> bool { out.is_some_and(|o| o.cue_pair > 0) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub devices: Vec<HwDevice>,
    pub picked: String,
    pub open: bool,
    pub device: Option<HwDevice>,
    pub error: Option<String>,
    /// Frames a take from the interface's inputs moves back by, the app's own number per interface and buffer.
    pub round_trip: Option<f64>,
    /// Calibrate measured it (else the app estimates it).
    pub measured: bool,
    /// The MIDI output ports a Hardware Instrument can pick.
    pub midi: Vec<String>,
}

/// Calibrate (the Audio menu's Recording section) while it runs and how the last one ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Calibration { #[default] Idle, Running, Failed(String) }

/// One line of the dropout list: where (the playhead's frame at the app's rate), why (0 the Mac was busy, 1 plug-ins
/// late, 2 the disk), how many it stands for and when the last was heard (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct DropLine { pub frame: f64, pub cause: usize, pub n: u64, pub at_ms: u64, pub who: Option<String> }

/// Where the play strip marks dropouts (web canvas.ts `drops`, Ardour's xrun markers): each line's beat through
/// `beat_of` (the app's frame to the song's beat), in order, one mark per spot.
pub fn drop_marks(log: &[DropLine], beat_of: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut v: Vec<f64> = log.iter().map(|l| beat_of(l.frame)).filter(|b| b.is_finite() && *b >= 0.0).collect();
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    v
}

/// Dropouts of one cause this close together are one line.
/// Peaks a second in a recording take's `rec_peaks` (the app's kRecPeakPerSecond, motion rec 26).
pub const REC_PEAKS_PER_SECOND: f64 = 50.0;
pub const DROP_MERGE_MS: u64 = 3000;
const DROP_LOG_MAX: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStatus {
    pub calibration: Calibration,
    /// An audio take is starting, recording or being saved (set by the editor): Calibrate waits.
    pub recording: bool,
    /// The app ended the take because the disk filled up (recs 17): the editor stops and keeps it.
    pub rec_full: bool,
    /// The take recording's peaks so far (motion rec 26): the loudest sample per 20 ms, 0-255, from its first.
    /// Cleared when a take starts.
    pub rec_peaks: Vec<u8>,
    pub out: Option<NativeOutInfo>,
    /// Dropouts heard while playing since the project opened (or Clear): the Mac's overloads, plug-ins late, disk.
    pub drops: [u64; 3],
    /// Each dropout heard while playing, oldest first: where on the timeline, and why (Ardour's xrun markers).
    pub drop_log: Vec<DropLine>,
    pub plugins: usize,
    pub scanning: bool,
    pub midi_ins: Vec<MidiPort>,
    pub midi_outs: Vec<MidiPort>,
    /// None until the app answered (an app without outboard gear never does).
    pub hardware: Option<Hardware>,
    /// Settings › Plug-ins: None until the app answered `settings`.
    pub settings: Option<PluginSettings>,
    /// The app's upload queue (`uploads`): every project's files still going up and those done.
    pub uploads: Vec<Upload>,
    /// Why Native isn't playing, from the app's last engine error (output gone, device refused); cleared when an
    /// output answers (web `nativeWhy`).
    pub why: Option<String>,
    /// Lines for the info bar not said yet (an engine error, files the app doesn't have); `take_notes` drains them.
    pub notes: Vec<String>,
    /// Files the app said it doesn't have, so each is said once.
    pub said_missing: Vec<String>,
    /// Of those, the ones not said yet: one line for all of them at `take_notes` (states come 20 times a second).
    pub missing_new: usize,
    /// The plug-ins Low Latency Monitoring has switched off now (recs 4; the app's `nativeLowLatency` answer).
    pub low_off: Vec<String>,
    /// The cue bus's newest peak (linear, after the cue volume), for the Cue meter on Main's strip; 0 with nothing
    /// cued. Read with the meters, so it doesn't count as a change.
    pub cue_peak: f64,
    /// Counts every change, so a view redraws only when something it shows moved.
    pub stamp: u64,
}

/// One file of the app's upload queue (native/services/Uploads.h `UploadJob`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upload { pub project: String, pub hash: String, pub state: String, pub sent: f64, pub size: f64 }
impl Upload {
    fn of(v: &serde_json::Value) -> Upload {
        let s = |k: &str| v.get(k).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let n = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0).max(0.0);
        Upload { project: s("project"), hash: s("hash"), state: s("state"), sent: n("sent"), size: n("size") }
    }
}

/// The info bar's upload line for a project (web InfoBar.tsx `AudioLoadInfo`): "Uploading 2 files, 40%" while any of
/// its files waits or goes up, the share being the bytes sent of theirs.
pub fn upload_line(items: &[Upload], project: &str) -> Option<String> {
    let going: Vec<&Upload> = items.iter().filter(|u| u.project == project && matches!(u.state.as_str(), "waiting" | "sending")).collect();
    if going.is_empty() { return None; }
    let (sent, size) = going.iter().fold((0.0, 0.0), |(a, b), u| (a + u.sent.min(u.size), b + u.size));
    let pct = if size > 0.0 { (sent / size * 100.0).round() } else { 0.0 };
    Some(format!("Uploading {}, {pct}%", files(going.len())))
}

/// The info bar's line while the project's audio comes in (web "Loading audio: 3 of 12 files"): None once all is here.
pub fn loading_line(here: usize, total: usize) -> Option<String> {
    (here < total).then(|| format!("Loading audio: {here} of {}", files(total)))
}
fn files(n: usize) -> String { if n == 1 { "1 file".into() } else { format!("{n} files") } }

/// The formats this computer hosts, those the picker leaves out, and plug-in windows kept in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginSettings { pub formats: Vec<String>, pub hidden: Vec<String>, pub in_front: bool }

impl PluginSettings {
    pub fn shown(&self, format: &str) -> bool { !self.hidden.iter().any(|f| f == format) }
}

impl AudioStatus {
    /// Folds one message from the app in; true when something the menu shows changed.
    pub fn take(&mut self, msg: &ServerMsg) -> bool {
        if let ServerMsg::NativeState { missing, rec_full, cue, rec, .. } = msg {
            self.cue_peak = cue.unwrap_or(0.0);
            if self.recording { self.rec_peaks.extend_from_slice(rec); }
            self.note_missing(missing);
            if *rec_full { self.rec_full = true; self.stamp += 1; }
        }
        let changed = match msg {
            ServerMsg::NativeLowLatency { off } => {
                if *off == self.low_off { return false; }
                if !off.is_empty() { self.notes.push(format!("Low Latency Monitoring: {} off while recording", off.join(", "))); }
                self.low_off = off.clone();
                true
            }
            ServerMsg::Native { out: Some(out), .. } | ServerMsg::NativeOut { out } => {
                let c = self.out.as_ref() != Some(out) || self.why.is_some();
                // Back after the output went away (recs 24): where it plays now, once.
                if self.why.as_deref().is_some_and(|w| w.starts_with("The sound output went away")) && !out.device.is_empty() {
                    self.notes.push(format!("Now playing through {}", out.device));
                }
                self.out = Some(out.clone());
                self.why = None;
                c
            }
            ServerMsg::Error { code, message, for_, .. } if for_.as_deref().is_some_and(|f| f.starts_with("native")) => {
                let text = message.clone().filter(|m| !m.is_empty()).or_else(|| code.clone()).unwrap_or_else(|| "the engine stopped".into());
                self.note_error(&text)
            }
            ServerMsg::NativeState { pos, drops: Some(d), .. } => {
                let add = [d.over, d.plugins, d.disk].map(|v| v.max(0.0).round() as u64);
                if add.iter().all(|&n| n == 0) { return false; }
                for (a, b) in self.drops.iter_mut().zip(add) { *a += b; }
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                for (cause, n) in add.into_iter().enumerate() {
                    // The plug-in behind it (recs 19): "Bass: Omnisphere".
                    let tag = match cause { 0 => "over", 1 => "plugins", _ => "" };
                    let who = d.who.iter().find(|w| w.cause == tag && !w.plugin.is_empty())
                        .map(|w| format!("{}: {}", if w.name.is_empty() { &w.track } else { &w.name }, w.plugin));
                    self.log_drop_by(*pos, cause, n, at, who);
                }
                true
            }
            ServerMsg::Plugins { list, scanning, .. } => {
                let (n, s) = (list.len(), scanning.unwrap_or(false));
                let c = n != self.plugins || s != self.scanning;
                self.plugins = n;
                self.scanning = s;
                c
            }
            ServerMsg::MidiPorts { ins, outs } => {
                let c = &self.midi_ins != ins || &self.midi_outs != outs;
                self.midi_ins = ins.clone();
                self.midi_outs = outs.clone();
                c
            }
            ServerMsg::HwStatus { devices, picked, open, device, error, round_trip, measured, midi, .. } => {
                let hw = Hardware { devices: devices.clone(), picked: picked.clone(), open: *open, device: device.clone(), error: error.clone(),
                    round_trip: *round_trip, measured: *measured, midi: midi.clone() };
                let c = self.hardware.as_ref() != Some(&hw);
                self.hardware = Some(hw);
                c
            }
            ServerMsg::Settings { formats, hidden, in_front } => {
                let st = PluginSettings { formats: formats.clone(), hidden: hidden.clone(), in_front: *in_front };
                let c = self.settings.as_ref() != Some(&st);
                self.settings = Some(st);
                c
            }
            ServerMsg::Unknown(v) if v.get("t").and_then(serde_json::Value::as_str) == Some("uploads") => {
                let items: Vec<Upload> = v.get("items").and_then(serde_json::Value::as_array).map(|a| a.iter().map(Upload::of).collect()).unwrap_or_default();
                let c = items != self.uploads;
                self.uploads = items;
                c
            }
            _ => false,
        };
        if changed { self.stamp += 1; }
        changed
    }
    /// The engine failed: the reason for the Audio menu and one line for the info bar (the same text twice says nothing new).
    pub fn note_error(&mut self, text: &str) -> bool {
        if self.why.as_deref() == Some(text) { return false; }
        self.why = Some(text.to_string());
        self.notes.push(text.to_string());
        self.stamp += 1;
        true
    }
    /// Files of the project the app doesn't have (it plays them silent): one line the first time each shows.
    pub fn note_missing(&mut self, hashes: &[String]) {
        let fresh: Vec<&String> = hashes.iter().filter(|h| !self.said_missing.contains(h)).collect();
        if fresh.is_empty() { return; }
        self.missing_new += fresh.len();
        self.said_missing.extend(fresh.into_iter().cloned());
    }
    /// The lines waiting for the info bar, oldest first, each said once (the same error again, files counted together).
    pub fn take_notes(&mut self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for l in std::mem::take(&mut self.notes) { if !out.contains(&l) { out.push(l); } }
        if self.missing_new > 0 { out.push(missing_line(std::mem::take(&mut self.missing_new))); }
        out
    }
    /// Calibrate starts (false when one already runs).
    pub fn calibrate_begin(&mut self) -> bool {
        if self.calibration == Calibration::Running { return false; }
        self.calibration = Calibration::Running;
        self.stamp += 1;
        true
    }
    /// Calibrate ended: `Err` is the words to show.
    pub fn calibrate_end(&mut self, r: Result<(), String>) {
        self.calibration = match r { Ok(()) => Calibration::Idle, Err(e) => Calibration::Failed(e) };
        self.stamp += 1;
    }
    /// Calibrate through the interface (its round trip goes to the interface and buffer) when the open one has
    /// inputs, else through the Mac's microphone.
    pub fn calibrates_interface(&self) -> bool {
        self.hardware.as_ref().and_then(|h| h.device.as_ref()).is_some_and(|d| d.ins > 0 && d.outs > 0)
    }
    pub fn drop_total(&self) -> u64 { self.drops.iter().sum() }
    /// Notes `n` dropouts of `cause` at the playhead `frame`: one line with the last of the same cause heard a moment ago.
    pub fn log_drop(&mut self, frame: f64, cause: usize, n: u64, at_ms: u64) { self.log_drop_by(frame, cause, n, at_ms, None) }
    /// The same, naming the plug-in behind it ("Bass: Omnisphere"); a line merges only with one naming the same.
    pub fn log_drop_by(&mut self, frame: f64, cause: usize, n: u64, at_ms: u64, who: Option<String>) {
        if n == 0 { return; }
        if let Some(l) = self.drop_log.iter_mut().rev().find(|l| l.cause == cause) {
            if at_ms.saturating_sub(l.at_ms) < DROP_MERGE_MS && (who.is_none() || l.who.is_none() || l.who == who) {
                l.n += n;
                l.at_ms = at_ms;
                if l.who.is_none() { l.who = who; }
                return;
            }
        }
        self.drop_log.push(DropLine { frame, cause, n, at_ms, who });
        if self.drop_log.len() > DROP_LOG_MAX { self.drop_log.remove(0); }
    }
    pub fn clear_drops(&mut self) {
        self.drop_log.clear();
        self.drops = [0; 3];
        self.stamp += 1;
    }
    /// The controllers by name, each with its input and its output port when it has one.
    pub fn controllers(&self) -> Vec<(String, Option<&MidiPort>, Option<&MidiPort>)> {
        let mut names: Vec<&str> = vec![];
        for p in self.midi_ins.iter().chain(self.midi_outs.iter()) {
            if !names.contains(&p.name.as_str()) { names.push(&p.name); }
        }
        names.into_iter().map(|n| (n.to_string(), self.midi_ins.iter().find(|p| p.name == n), self.midi_outs.iter().find(|p| p.name == n))).collect()
    }
}

/// Clips whose files the app doesn't have yet play silent (the web's words).
pub fn missing_line(n: usize) -> String {
    format!("{} in its folder yet, so {} silent in Native. Togeda copies them there within a minute.",
        if n == 1 { "A file of this project isn't".to_string() } else { format!("{n} files of this project aren't") },
        if n == 1 { "it plays" } else { "they play" })
}
/// The buffer's own time in ms.
pub fn buffer_ms(out: &NativeOutInfo) -> f64 { out.buffer as f64 * 1000.0 / out.rate.max(1.0) }
/// What you hear late: the buffer plus the device's own.
pub fn output_ms(out: &NativeOutInfo) -> f64 { buffer_ms(out) + out.device_ms }
/// "48 kHz", "44.1 kHz".
pub fn khz(rate: f64) -> String {
    let k = rate / 1000.0;
    if (k - k.round()).abs() < 0.05 { format!("{} kHz", k.round()) } else { format!("{k:.1} kHz") }
}
/// The dropouts line: "None while playing", "3 while playing".
pub fn drops_line(s: &AudioStatus) -> String {
    match s.drop_total() { 0 => "None while playing".into(), n => format!("{n} while playing") }
}
/// Why they happened, in words, only the kinds that did.
pub fn drop_kinds(s: &AudioStatus) -> Vec<String> {
    let [over, plugins, disk] = s.drops;
    let mut out = vec![];
    if over > 0 { out.push(format!("The Mac was too busy {over} time{}: try a larger Buffer Size.", if over == 1 { "" } else { "s" })); }
    if plugins > 0 { out.push(format!("Plug-ins came back late {plugins} time{}.", if plugins == 1 { "" } else { "s" })); }
    if disk > 0 { out.push(format!("Audio wasn't read from disk in time {disk} time{}.", if disk == 1 { "" } else { "s" })); }
    out
}
/// Main's loudness in one line (web MainChecks.tsx): "−14.2 short · −15.1 int LUFS · −1.0 TP"; −∞ before there is any.
pub fn loud_line(l: [f64; 4]) -> String {
    let f = |v: f64| if v.is_finite() && v > -120.0 { format!("{v:.1}").replace('-', "\u{2212}") } else { "\u{2212}\u{221e}".to_string() };
    format!("{} short \u{b7} {} int LUFS \u{b7} {} TP", f(l[1]), f(l[2]), f(l[3]))
}
/// A line of the Dropouts list: "Dropout · Bass: Omnisphere" when the app named the plug-in behind it, else why;
/// " · 3 times" when it stands for more than one.
pub fn drop_text(l: &DropLine) -> String {
    let what = match &l.who { Some(w) => format!("Dropout \u{b7} {w}"), None => drop_words(l.cause).to_string() };
    if l.n > 1 { format!("{what} \u{b7} {} times", l.n) } else { what }
}
/// What a dropout line says.
pub fn drop_words(cause: usize) -> &'static str {
    match cause { 0 => "The computer was too busy to keep up", 1 => "Plug-ins came back late", _ => "Audio wasn't read from disk in time" }
}
/// The Hardware Interface choices: Automatic, each interface, and the picked one when it isn't connected.
pub fn hardware_options(hw: &Hardware) -> Vec<(String, String)> {
    let mut o = vec![(String::new(), "Automatic".to_string())];
    o.extend(hw.devices.iter().map(|d| (d.id.clone(), format!("{} ({} in, {} out)", d.name, d.ins, d.outs))));
    if !hw.picked.is_empty() && !hw.devices.iter().any(|d| d.id == hw.picked) { o.push((hw.picked.clone(), "Not connected".into())); }
    o
}
/// Frames at the engine's rate as milliseconds.
pub fn frames_ms(frames: f64, rate: f64) -> f64 { if rate > 0.0 { frames * 1000.0 / rate } else { 0.0 } }
/// "Takes move back 5.2 ms, measured." (the Recording section; None until the app told a round trip).
pub fn takes_line(hw: &Hardware, rate: f64) -> Option<String> {
    let f = hw.round_trip?;
    Some(format!("Takes move back {:.1} ms, {}.", frames_ms(f, rate), if hw.measured { "measured" } else { "estimated" }))
}
/// What Calibrate needs, one line under its button.
pub fn calibrate_hint(interface: bool) -> &'static str {
    if interface { "To calibrate, cable Out 1-2 to In 1-2 and turn your speakers down." }
    else { "To calibrate, turn your speakers up or cable the output to the input." }
}
/// The line under the Hardware Interface; it runs at the engine's `rate`.
pub fn hardware_line(hw: &Hardware, rate: f64) -> String {
    if let Some(e) = &hw.error { return e.clone(); }
    match (&hw.device, hw.open) {
        (Some(d), true) => format!("{} is open at {}, buffer {}.", d.name, khz(rate), d.buffer.unwrap_or(0)),
        _ if hw.devices.is_empty() => "No interface connected.".into(),
        _ => "Opens with a Hardware Insert or Instrument.".into(),
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use applink::msg::OutDevice;

    #[test]
    fn an_engine_error_gives_the_why_and_one_line_until_an_output_answers() {
        let err = |m: &str| ServerMsg::Error { code: None, message: Some(m.into()), for_: Some("nativeOn".into()), req: None, track: None, key: None };
        let mut st = AudioStatus::default();
        assert!(st.take(&err("The output device is gone")));
        assert_eq!(st.why.as_deref(), Some("The output device is gone"));
        assert!(!st.take(&err("The output device is gone")), "the same words again change nothing");
        assert_eq!(st.take_notes(), vec!["The output device is gone".to_string()]);
        assert!(st.take_notes().is_empty());
        // An error not about the engine says nothing here.
        let mut other = AudioStatus::default();
        other.take(&ServerMsg::Error { code: None, message: Some("x".into()), for_: Some("scan".into()), req: None, track: None, key: None });
        assert!(other.why.is_none());
    }

    #[test]
    fn an_output_that_went_away_and_came_back_says_where_it_plays() {
        let mut st = AudioStatus::default();
        st.take(&ServerMsg::Error { code: Some("native".into()), message: Some("The sound output went away. Togeda waits where it was.".into()),
            for_: Some("nativeOut".into()), req: None, track: None, key: None });
        assert_eq!(st.take_notes(), vec!["The sound output went away. Togeda waits where it was.".to_string()]);
        let out = NativeOutInfo { device: "USB Interface".into(), ..out(64) };
        assert!(st.take(&ServerMsg::NativeOut { out: out.clone() }));
        assert_eq!(st.take_notes(), vec!["Now playing through USB Interface".to_string()]);
        assert!(st.why.is_none());
        st.take(&ServerMsg::NativeOut { out });
        assert!(st.take_notes().is_empty(), "said once");
    }

    #[test]
    fn files_the_app_lacks_are_said_once_each_in_the_webs_words() {
        let state = |m: &[&str]| ServerMsg::NativeState { playing: false, pos: 0.0, peaks: vec![], missing: m.iter().map(|s| s.to_string()).collect(), loud: None, drops: None, heard: None, rec_full: false, cue: None, rec: vec![] };
        let mut st = AudioStatus::default();
        st.take(&state(&["h1"]));
        st.take(&state(&["h1"]));
        assert_eq!(st.take_notes(), vec!["A file of this project isn't in its folder yet, so it plays silent in Native. Togeda copies them there within a minute.".to_string()]);
        st.take(&state(&["h1", "h2", "h3"]));
        assert_eq!(st.take_notes(), vec!["2 files of this project aren't in its folder yet, so they play silent in Native. Togeda copies them there within a minute.".to_string()]);
        // Files coming in one state at a time, and an error said again after another: one line each.
        for h in ["h4", "h5", "h6", "h7"] { st.take(&state(&[h])); }
        st.notes.extend(["Gone".to_string(), "Back".to_string(), "Gone".to_string()]);
        assert_eq!(st.take_notes(), vec!["Gone".to_string(), "Back".to_string(),
            "4 files of this project aren't in its folder yet, so they play silent in Native. Togeda copies them there within a minute.".to_string()]);
    }

    #[test]
    fn the_info_bar_counts_uploads_and_audio_still_loading() {
        let mut st = AudioStatus::default();
        let msg = ServerMsg::Unknown(serde_json::json!({ "t": "uploads", "items": [
            { "project": "p", "hash": "a", "state": "sending", "sent": 300, "size": 1000 },
            { "project": "p", "hash": "b", "state": "waiting", "sent": 0, "size": 0 },
            { "project": "p", "hash": "c", "state": "done", "sent": 50, "size": 50 },
            { "project": "q", "hash": "d", "state": "sending", "sent": 0, "size": 9000 } ] }));
        assert!(st.take(&msg));
        assert!(!st.take(&msg), "the same list again changes nothing");
        assert_eq!(upload_line(&st.uploads, "p").as_deref(), Some("Uploading 2 files, 30%"));
        assert_eq!(upload_line(&st.uploads, "q").as_deref(), Some("Uploading 1 file, 0%"));
        assert_eq!(upload_line(&st.uploads, "z"), None);
        assert_eq!(loading_line(3, 12).as_deref(), Some("Loading audio: 3 of 12 files"));
        assert_eq!(loading_line(0, 1).as_deref(), Some("Loading audio: 0 of 1 file"));
        assert_eq!(loading_line(12, 12), None);
    }

    #[test]
    fn linux_sound_systems_pick_their_default_output() {
        let sys = |u: &str, n: &str| OutDevice { uid: u.into(), name: n.into() };
        let linux = NativeOutInfo {
            systems: vec![sys("pw:", "PipeWire"), sys("jack:", "JACK"), sys("alsa:", "ALSA")],
            system: "pw:".into(),
            devices: vec![sys("pw:usb", "USB Interface")],
            uid: "pw:speakers".into(),
            ..out(256)
        };
        assert_eq!(system_options(&linux).unwrap().len(), 3);
        assert_eq!(picked_option(&linux), "pw:", "nothing picked: the playing system's default");
        assert_eq!(device_options(&linux)[0].0, "pw:");
        assert!(device_options(&linux)[0].1.starts_with("System Output ("));
        let picked_system = NativeOutInfo { picked: "pw:".into(), ..linux.clone() };
        assert_eq!(device_line(&picked_system), None, "a system's default isn't an unplugged device");
        assert_eq!(device_options(&picked_system).len(), 2, "no stray 'Picked output' row");
        let gone = NativeOutInfo { picked: "pw:gone".into(), ..linux.clone() };
        assert!(device_line(&gone).is_some());
        assert_eq!(system_options(&out(256)), None, "a Mac has no Sound System");
        assert_eq!(picked_option(&out(256)), "");
    }

    fn out(buffer: i64) -> NativeOutInfo {
        NativeOutInfo { buffer, min: 64, max: 2048, rate: 48000.0, device_ms: 4.5, device: "MacBook Pro Speakers".into(), can_exclusive: None, exclusive: None, note: None, devices: vec![], uid: String::new(), picked: String::new(), channels: 2, cue_pair: 0, wireless: false, systems: vec![], system: String::new() }
    }

    /// Cue Out (Leo 2026-12-04, G1): Off and the pairs after Main's; a 2-out device only has Off (the menu says it
    /// needs a second pair); the Cue meter follows nativeState's cue and drops to 0 when it's gone.
    #[test]
    fn a_takes_peaks_gather_while_it_records_only() {
        let state = |rec: Vec<u8>| ServerMsg::NativeState { playing: true, pos: 0.0, peaks: vec![], missing: vec![], loud: None, drops: None, heard: None, rec_full: false, cue: None, rec };
        let mut st = AudioStatus::default();
        st.take(&state(vec![9]));
        assert!(st.rec_peaks.is_empty(), "nothing recording: no peaks kept");
        st.recording = true;
        st.take(&state(vec![1, 2]));
        st.take(&state(vec![]));
        st.take(&state(vec![3]));
        assert_eq!(st.rec_peaks, vec![1, 2, 3], "in order, as they came");
        let ServerMsg::NativeState { rec, .. } = ServerMsg::parse(r#"{"t":"nativeState","playing":true,"pos":0,"peaks":[],"rec":[0,128,255]}"#).unwrap() else { panic!() };
        assert_eq!(rec, vec![0, 128, 255]);
    }

    #[test]
    fn cue_out_lists_the_pairs_after_mains_and_the_cue_meter_follows_the_state() {
        assert_eq!(cue_options(&out(256)), vec![(0, "Off".to_string())]);
        let six = NativeOutInfo { channels: 6, cue_pair: 1, ..out(256) };
        assert_eq!(cue_options(&six), vec![(0, "Off".to_string()), (1, "3/4".to_string()), (2, "5/6".to_string())]);
        assert!(cue_live(Some(&six)) && !cue_live(Some(&out(256))) && !cue_live(None));
        let mut st = AudioStatus::default();
        let state = |cue: Option<f64>| ServerMsg::NativeState { playing: true, pos: 0.0, peaks: vec![], missing: vec![], loud: None, drops: None, heard: None, rec_full: false, cue, rec: vec![] };
        st.take(&state(Some(0.5)));
        assert_eq!(st.cue_peak, 0.5);
        st.take(&state(None));
        assert_eq!(st.cue_peak, 0.0);
    }

    #[test]
    fn the_loudness_line_reads_short_term_integrated_and_true_peak() {
        assert_eq!(loud_line([f64::NEG_INFINITY; 4]), "\u{2212}\u{221e} short \u{b7} \u{2212}\u{221e} int LUFS \u{b7} \u{2212}\u{221e} TP");
        assert_eq!(loud_line([-10.0, -14.24, -15.06, -1.0]), "\u{2212}14.2 short \u{b7} \u{2212}15.1 int LUFS \u{b7} \u{2212}1.0 TP");
    }

    #[test]
    fn a_dropout_names_the_plug_in_behind_it() {
        let mut s = AudioStatus::default();
        let st = ServerMsg::parse(r#"{"t":"nativeState","playing":true,"pos":4800,"peaks":[],"drops":{"over":0,"plugins":2,"disk":0,"who":[{"cause":"plugins","track":"t1","name":"Bass","plugin":"Omnisphere","ms":12.5}]}}"#).unwrap();
        assert!(s.take(&st));
        assert_eq!(s.drop_log.len(), 1);
        assert_eq!(drop_text(&s.drop_log[0]), "Dropout \u{b7} Bass: Omnisphere \u{b7} 2 times");
        // Another plug-in a moment later is a line of its own; one nobody named merges.
        s.log_drop_by(9600.0, 1, 1, s.drop_log[0].at_ms + 10, Some("Keys: Pianoteq".into()));
        s.log_drop_by(9600.0, 1, 1, s.drop_log[1].at_ms + 10, None);
        assert_eq!(s.drop_log.len(), 2);
        assert_eq!(drop_text(&s.drop_log[1]), "Dropout \u{b7} Keys: Pianoteq \u{b7} 2 times");
        // Without a name: why.
        s.log_drop(0.0, 0, 1, 1);
        assert_eq!(drop_text(s.drop_log.last().unwrap()), "The computer was too busy to keep up");
    }

    #[test]
    fn dropouts_are_listed_with_where_and_why_and_neighbors_merge() {
        let mut s = AudioStatus::default();
        let heard = |frame: f64, over: u64| ServerMsg::parse(&format!(r#"{{"t":"nativeState","playing":true,"pos":{frame},"peaks":[],"drops":{{"over":{over},"plugins":0,"disk":0}}}}"#)).unwrap();
        s.take(&heard(48000.0, 1));
        s.take(&heard(96000.0, 2));
        assert_eq!(s.drop_log.len(), 1, "two a moment apart are one line");
        assert_eq!((s.drop_log[0].frame, s.drop_log[0].n, s.drop_log[0].cause), (48000.0, 3, 0));
        s.log_drop(480000.0, 2, 1, s.drop_log[0].at_ms + DROP_MERGE_MS + 1);
        s.log_drop(500000.0, 0, 1, s.drop_log[0].at_ms + DROP_MERGE_MS + 5);
        assert_eq!(s.drop_log.iter().map(|l| l.cause).collect::<Vec<_>>(), vec![0, 2, 0], "another cause, or later, is its own line");
        assert_eq!(drop_words(1), "Plug-ins came back late");
        s.clear_drops();
        assert!(s.drop_log.is_empty() && s.drop_total() == 0);
    }

    #[test]
    fn the_menu_follows_the_app() {
        let mut s = AudioStatus::default();
        assert!(s.take(&ServerMsg::NativeOut { out: out(256) }));
        assert!(!s.take(&ServerMsg::NativeOut { out: out(256) }), "the same output again changes nothing");
        assert_eq!(format!("{:.1}", output_ms(s.out.as_ref().unwrap())), "9.8");
        let st = ServerMsg::parse(r#"{"t":"nativeState","playing":true,"pos":0,"peaks":[],"drops":{"over":2,"plugins":0,"disk":1}}"#).unwrap();
        assert!(s.take(&st));
        assert_eq!(drops_line(&s), "3 while playing");
        assert_eq!(drop_kinds(&s).len(), 2);
        s.clear_drops();
        assert_eq!(drops_line(&s), "None while playing");
        let ports = ServerMsg::parse(r#"{"t":"midiPorts","ins":[{"name":"Push","on":true,"open":true},{"name":"Keys","on":false,"open":false}],"outs":[{"name":"Push","on":true,"open":true}]}"#).unwrap();
        assert!(s.take(&ports));
        let c = s.controllers();
        assert_eq!(c.len(), 2);
        assert!(c[0].2.is_some() && c[1].2.is_none());
    }

    #[test]
    fn calibrate_words_and_state() {
        let mut s = AudioStatus::default();
        assert!(!s.calibrates_interface(), "no interface open: the microphone");
        let dev = HwDevice { id: "u".into(), name: "UAD".into(), ins: 8, outs: 8, buffer: Some(128) };
        let msg = ServerMsg::parse(r#"{"t":"hwStatus","devices":[],"picked":"","open":true,"device":{"id":"u","name":"UAD","ins":8,"outs":8,"buffer":128},"roundTrip":312,"measured":true}"#).unwrap();
        assert!(s.take(&msg));
        assert!(s.calibrates_interface());
        let hw = s.hardware.clone().unwrap();
        assert_eq!(hw.device, Some(dev));
        assert_eq!(takes_line(&hw, 48000.0).unwrap(), "Takes move back 6.5 ms, measured.");
        assert_eq!(takes_line(&Hardware { round_trip: Some(96.0), ..Default::default() }, 48000.0).unwrap(), "Takes move back 2.0 ms, estimated.");
        assert!(takes_line(&Hardware::default(), 48000.0).is_none());
        assert!(s.calibrate_begin());
        assert!(!s.calibrate_begin(), "one at a time");
        s.calibrate_end(Err("no sound came back".into()));
        assert_eq!(s.calibration, Calibration::Failed("no sound came back".into()));
        assert!(s.calibrate_begin());
        s.calibrate_end(Ok(()));
        assert_eq!(s.calibration, Calibration::Idle);
    }

    #[test]
    fn hardware_words() {
        let hw = Hardware { devices: vec![HwDevice { id: "u".into(), name: "UAD".into(), ins: 8, outs: 8, buffer: None }], picked: "gone".into(), ..Default::default() };
        let o = hardware_options(&hw);
        assert_eq!(o.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(), ["Automatic", "UAD (8 in, 8 out)", "Not connected"]);
        assert_eq!(hardware_line(&hw, 48000.0), "Opens with a Hardware Insert or Instrument.");
        let open = Hardware { device: Some(HwDevice { id: "u".into(), name: "UAD".into(), ins: 8, outs: 8, buffer: Some(256) }), open: true, ..hw.clone() };
        assert_eq!(hardware_line(&open, 96000.0), "UAD is open at 96 kHz, buffer 256.");
        assert_eq!(khz(44100.0), "44.1 kHz");
        assert_eq!(khz(48000.0), "48 kHz");
    }
    #[test]
    fn dropouts_mark_the_play_strip_once_per_spot() {
        let l = |frame: f64, cause: usize| DropLine { frame, cause, n: 1, at_ms: 0, who: None };
        let log = [l(96000.0, 1), l(48000.0, 0), l(48000.0, 2), l(-10.0, 0)];
        assert_eq!(drop_marks(&log, |f| f / 24000.0), vec![2.0, 4.0]);
    }

}
