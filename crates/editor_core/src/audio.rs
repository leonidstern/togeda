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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStatus {
    pub calibration: Calibration,
    /// An audio take is starting, recording or being saved (set by the editor): Calibrate waits.
    pub recording: bool,
    pub out: Option<NativeOutInfo>,
    /// Dropouts heard while playing since the project opened (or Clear): the Mac's overloads, plug-ins late, disk.
    pub drops: [u64; 3],
    pub plugins: usize,
    pub scanning: bool,
    pub midi_ins: Vec<MidiPort>,
    pub midi_outs: Vec<MidiPort>,
    /// None until the app answered (an app without outboard gear never does).
    pub hardware: Option<Hardware>,
    /// Settings › Plug-ins: None until the app answered `settings`.
    pub settings: Option<PluginSettings>,
    /// Settings › Places: the folders listed under Places, and whether this app can show a folder dialog.
    pub places: Vec<applink::msg::Place>,
    pub can_add_place: bool,
    /// Counts every change, so a view redraws only when something it shows moved.
    pub stamp: u64,
}

/// The formats this computer hosts, those the picker leaves out, and plug-in windows kept in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginSettings { pub formats: Vec<String>, pub hidden: Vec<String>, pub in_front: bool }

impl PluginSettings {
    pub fn shown(&self, format: &str) -> bool { !self.hidden.iter().any(|f| f == format) }
}

impl AudioStatus {
    /// Folds one message from the app in; true when something the menu shows changed.
    pub fn take(&mut self, msg: &ServerMsg) -> bool {
        let changed = match msg {
            ServerMsg::Native { out: Some(out), .. } | ServerMsg::NativeOut { out } => {
                let c = self.out.as_ref() != Some(out);
                self.out = Some(out.clone());
                c
            }
            ServerMsg::NativeState { drops: Some(d), .. } => {
                let add = [d.over, d.plugins, d.disk].map(|v| v.max(0.0).round() as u64);
                if add.iter().all(|&n| n == 0) { return false; }
                for (a, b) in self.drops.iter_mut().zip(add) { *a += b; }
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
            ServerMsg::Places { list, can_add, .. } => {
                let add = can_add.unwrap_or(false);
                let c = &self.places != list || self.can_add_place != add;
                self.places = list.clone();
                self.can_add_place = add;
                c
            }
            _ => false,
        };
        if changed { self.stamp += 1; }
        changed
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
    pub fn clear_drops(&mut self) {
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
/// The line under the Hardware Interface.
pub fn hardware_line(hw: &Hardware) -> String {
    if let Some(e) = &hw.error { return e.clone(); }
    match (&hw.device, hw.open) {
        (Some(d), true) => format!("{} is open at 48 kHz, buffer {}.", d.name, d.buffer.unwrap_or(0)),
        _ if hw.devices.is_empty() => "No interface connected.".into(),
        _ => "Opens with a Hardware Insert or Instrument.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(buffer: i64) -> NativeOutInfo {
        NativeOutInfo { buffer, min: 64, max: 2048, rate: 48000.0, device_ms: 4.5, device: "MacBook Pro Speakers".into(), can_exclusive: None, exclusive: None, note: None }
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
        assert_eq!(hardware_line(&hw), "Opens with a Hardware Insert or Instrument.");
        assert_eq!(khz(44100.0), "44.1 kHz");
        assert_eq!(khz(48000.0), "48 kHz");
    }
}
