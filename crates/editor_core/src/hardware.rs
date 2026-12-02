//! Outboard gear on a track's card (web arrange/ui/Hardware.tsx; the gear runs in the app, native/plugin_host/Hardware.h):
//! Hardware Insert (Pro Tools' H/W Insert: Output and Input pairs, Send, Return, Mix, Invert, Delay with Ping) and
//! Hardware Instrument (a synth or drum machine that follows the project's tempo by MIDI Clock). Their settings are a
//! plug-in's parameters (`out`, `in`, `channel`, `clock`, `invert`, `send`, `return`, `mix`, `delay`), so presets,
//! Commit Track and exports go through them as through any plug-in; this module holds the words and the steps.
use applink::msg::Param;

/// Whether a plug-in is outboard gear.
pub fn is_hardware(plugin: &str) -> bool { plugin.starts_with("Hardware:") }
/// Whether a track's chain has outboard gear in it that prints (not bypassed): such a print runs in real time and a
/// busy computer leaves a gap (nativeExport.ts' gear rule).
pub fn track_prints_gear(t: &project::types::Track) -> bool { t.fx.iter().any(|s| is_hardware(&s.plugin) && !crate::chains::fx_off(t, s)) }

/// The tracks among `tracks` whose chain has outboard gear that prints, and the rest: the Togeda app prints plug-ins
/// offline, and gear only plays in real time, so an export from the native app leaves those chains out (and says so).
pub fn split_gear(song: &project::Song, tracks: Vec<String>) -> (Vec<String>, Vec<String>) {
    tracks.into_iter().partition(|id| song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()).any(|t| &t.id == id && track_prints_gear(t)))
}
/// A track's name for a sentence ("Main" for Main's).
pub fn track_name(song: &project::Song, id: &str) -> String {
    if song.main.as_ref().is_some_and(|m| m.id == id) { return "Main".into(); }
    song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).map_or_else(|| "A track".into(), |t| t.name.clone())
}
/// Commit Track on a track with outboard gear: the app can't print it, so nothing starts.
pub const GEAR_NOT_IN_APP: &str = "Outboard gear prints in real time, which the Togeda app can't do yet. Bypass the Hardware Insert or Instrument to commit the rest.";

/// What a gear print's late blocks mean: `Ok(true)` print again (the first one missed), `Ok(false)` it is fine, `Err`
/// the sentence when the second one missed too (client.ts render).
pub fn gear_print_outcome(late: i64, second: bool) -> Result<bool, String> {
    match (late > 0, second) {
        (false, _) => Ok(false),
        (true, false) => Ok(true),
        (true, true) => Err("The outboard gear print missed its timing twice (the computer was too busy). Close other apps or raise Buffer Size in the Audio menu, then try again.".into()),
    }
}

/// Hardware Instrument (else Hardware Insert).
pub fn is_instrument(plugin: &str) -> bool { plugin == "Hardware:Instrument" }

/// Where a hardware plug-in's gear is (the app's `hw` answer).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearHere { pub here: bool, pub mac: String, pub instrument: bool, pub port: String }

/// A Ping's state: running, or how it went.
#[derive(Clone, Debug, PartialEq)]
pub enum Ping { Busy, Done { ok: bool, frames: i64, error: Option<String> } }

/// The pairs of an interface's channels as a pop-up's choices: "Out 1-2", "Out 3-4"... (at most 16 pairs; one without
/// a known interface offers 32 channels).
pub fn pairs(io: &str, channels: u32) -> Vec<(String, String)> {
    let n = (channels.min(32) / 2).max(1);
    (0..n).map(|n| (n.to_string(), format!("{io} {}-{}", n * 2 + 1, n * 2 + 2))).collect()
}

/// The MIDI channels of a Hardware Instrument: "Ch 1"...
pub fn channels() -> Vec<(String, String)> { (0..16).map(|n| (n.to_string(), format!("Ch {}", n + 1))).collect() }

pub fn param<'a>(list: &'a [Param], id: &str) -> Option<&'a Param> { list.iter().find(|p| p.id == id) }

/// The step a stepped parameter stands on (0 when it has none).
pub fn step_of(list: &[Param], id: &str) -> usize {
    param(list, id).filter(|p| p.steps > 1).map_or(0, |p| (p.v * (p.steps - 1) as f64).round() as usize)
}
/// The value (0..1) of step `n` of a stepped parameter.
pub fn value_of_step(p: &Param, n: usize) -> f64 {
    if p.steps > 1 { (n as f64 / (p.steps - 1) as f64).clamp(0.0, 1.0) } else { 0.0 }
}

/// A knob's words: the plug-in's text and its unit.
pub fn knob_text(p: &Param) -> String {
    if p.unit.is_empty() || p.text.contains(&p.unit) { p.text.clone() } else { format!("{} {}", p.text, p.unit) }
}

/// The port choices of a Hardware Instrument: None, each port, and the saved one when it isn't connected.
pub fn port_options(ports: &[String], current: &str) -> Vec<(String, String)> {
    let mut v = vec![(String::new(), "None".to_string())];
    v.extend(ports.iter().map(|m| (m.clone(), m.clone())));
    if !current.is_empty() && !ports.iter().any(|m| m == current) { v.push((current.to_string(), format!("{current} (not connected)"))); }
    v
}

/// The line under a Ping: the round trip, or why it didn't work.
pub fn ping_line(p: &Ping) -> Option<String> {
    match p {
        Ping::Busy => None,
        Ping::Done { ok: true, frames, .. } => Some(format!("Round trip {frames} samples: Delay set.")),
        Ping::Done { ok: false, error, .. } => Some(error.clone().unwrap_or_else(|| "It didn't work.".into())),
    }
}

/// What the card says when the interface isn't open (a short warning); None when it is.
pub fn closed_line(open: bool, error: Option<&str>, devices: usize) -> Option<String> {
    if open { return None; }
    Some(error.map(str::to_string).unwrap_or_else(|| if devices > 0 { "The audio interface is opening…".into() } else { "Connect an audio interface with inputs and outputs.".into() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(id: &str, v: f64, steps: i64) -> Param { Param { i: 0, id: id.into(), name: id.into(), unit: String::new(), v, text: String::new(), steps, def: None } }
    #[test]
    fn pairs_and_steps() {
        assert_eq!(pairs("Out", 8).last().unwrap(), &("3".to_string(), "Out 7-8".to_string()));
        assert_eq!(pairs("In", 0).len(), 1);
        assert_eq!(pairs("In", 64).len(), 16);
        let l = vec![p("out", 0.5, 5)];
        assert_eq!(step_of(&l, "out"), 2);
        assert_eq!(value_of_step(&l[0], 4), 1.0);
        assert_eq!(step_of(&l, "none"), 0);
    }
    #[test]
    fn a_late_gear_print_runs_once_more_then_fails() {
        assert_eq!(gear_print_outcome(0, false), Ok(false));
        assert_eq!(gear_print_outcome(3, false), Ok(true));
        assert_eq!(gear_print_outcome(0, true), Ok(false));
        assert!(gear_print_outcome(1, true).unwrap_err().starts_with("The outboard gear print missed its timing twice"));
    }
    #[test]
    fn only_gear_that_is_on_makes_a_print_real_time() {
        use project::types::{FxSlot, Track};
        let g = |plugin: &str, bypass: bool| FxSlot { key: "k".into(), plugin: plugin.into(), bypass, ..Default::default() };
        assert!(track_prints_gear(&Track { fx: vec![g("AU:x", false), g("Hardware:Insert", false)], ..Default::default() }));
        assert!(!track_prints_gear(&Track { fx: vec![g("Hardware:Insert", true)], ..Default::default() }));
        assert!(!track_prints_gear(&Track { fx: vec![g("AU:x", false)], ..Default::default() }));
    }
    #[test]
    fn ports_and_lines() {
        let o = port_options(&["A".into()], "B");
        assert_eq!(o.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["None", "A", "B (not connected)"]);
        assert_eq!(ping_line(&Ping::Done { ok: true, frames: 96, error: None }).unwrap(), "Round trip 96 samples: Delay set.");
        assert_eq!(ping_line(&Ping::Done { ok: false, frames: 0, error: Some("No signal".into()) }).unwrap(), "No signal");
        assert!(ping_line(&Ping::Busy).is_none());
        assert_eq!(closed_line(false, None, 0).unwrap(), "Connect an audio interface with inputs and outputs.");
        assert!(closed_line(true, Some("x"), 1).is_none());
        assert!(is_hardware("Hardware:Insert") && !is_instrument("Hardware:Insert"));
    }
}
