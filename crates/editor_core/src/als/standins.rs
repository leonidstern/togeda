//! Pick 6: stand-ins for three of Live's devices (Leo 2026-12-09, "do 1-9"), so a set that leans on them sounds near
//! what it did: EQ Eight plays as Apple's AUNBandEQ, Delay as AUDelay, and Utility's gain, balance and mute go into the
//! track's own volume, pan and mute. Close, never the same sound; the report says so for each one. Every other Live
//! device is named in the report.
use super::read::{at, flag, num, target_id, N};
use crate::dawproject::read::PlanFx;
use std::collections::BTreeMap;

/// A Live value to the stand-in's parameter (0-1, the host maps it over the parameter's range).
pub type Conv = fn(f64) -> f64;
pub fn same(v: f64) -> f64 { v }

pub enum Stand {
    /// A plug-in, and Live's automation targets (id) that move its parameters: (parameter id, conversion).
    Fx(PlanFx, Vec<(String, (String, Conv))>),
    Utility { db: f64, pan: f64, mute: bool },
}

fn lin(v: f64, lo: f64, hi: f64) -> f64 { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) }
// AUNBandEQ: band i's bypass 1000+i (0 plays), type 2000+i (type / 10), frequency 3000+i (10-23520 Hz),
// gain 4000+i (−96 to 24 dB), bandwidth 5000+i (0.05-5 octaves); global gain 0.
fn eq_freq(v: f64) -> f64 { lin(v, 10.0, 23520.0) }
fn eq_gain(v: f64) -> f64 { lin(v, -96.0, 24.0) }
fn eq_on(v: f64) -> f64 { if v >= 0.5 { 0.0 } else { 1.0 } }
/// A Q as the bandwidth in octaves.
fn q_bw(q: f64) -> f64 { 2.0 * (1.0 / (2.0 * q.max(0.05))).asinh() / std::f64::consts::LN_2 }
fn eq_q(v: f64) -> f64 { lin(q_bw(v), 0.05, 5.0) }
/// EQ Eight's modes (48 and 12 dB low cut, low shelf, bell, notch, high shelf, 12 and 48 dB high cut) as AUNBandEQ's types.
fn eq_type(mode: f64) -> f64 {
    match mode.round() as i64 { 0 | 1 => 2.0, 2 => 7.0, 3 => 0.0, 4 => 6.0, 5 => 8.0, _ => 1.0 }
}
// AUDelay: dry/wet 0 (0-100 %), delay time 1 (0-2 s), feedback 2 (−99.9 to 99.9 %), lowpass cutoff 3 (10 Hz to 24 kHz).
fn dl_mix(v: f64) -> f64 { v.clamp(0.0, 1.0) }
fn dl_feedback(v: f64) -> f64 { lin(v * 100.0, -99.9, 99.9) }
fn dl_cut(v: f64) -> f64 { lin(v, 10.0, 24000.0) }
/// Live's synced delay steps in 16ths.
const SIXTEENTHS: [f64; 8] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 16.0];

fn apple(plugin: &str, name: &str) -> PlanFx {
    PlanFx { plugin: plugin.into(), name: name.into(), vendor: "Apple".into(), format: "AU".into(), ..Default::default() }
}

pub fn stand_in(d: N, tag: &str, bpm: f64) -> Option<Stand> {
    match tag {
        "Eq8" => {
            let mut f = apple("AU:aufx:nbeq:appl", "AUNBandEQ");
            let mut moves: Vec<(String, (String, Conv))> = vec![];
            let mut p = BTreeMap::new();
            p.insert("0".to_string(), eq_gain(num(d, "GlobalGain/Manual").unwrap_or(0.0)));
            for i in 0..16usize {
                let b = (i < 8).then(|| at(d, &format!("Bands.{i}/ParameterA"))).flatten();
                let Some(b) = b else { p.insert(format!("{}", 1000 + i), 1.0); continue };
                let on = flag(b, "IsOn/Manual").unwrap_or(false);
                p.insert(format!("{}", 1000 + i), if on { 0.0 } else { 1.0 });
                p.insert(format!("{}", 2000 + i), eq_type(num(b, "Mode/Manual").unwrap_or(3.0)) / 10.0);
                p.insert(format!("{}", 3000 + i), eq_freq(num(b, "Freq/Manual").unwrap_or(1000.0)));
                p.insert(format!("{}", 4000 + i), eq_gain(num(b, "Gain/Manual").unwrap_or(0.0)));
                p.insert(format!("{}", 5000 + i), eq_q(num(b, "Q/Manual").unwrap_or(0.71)));
                for (part, base, conv) in [("IsOn", 1000, eq_on as Conv), ("Freq", 3000, eq_freq), ("Gain", 4000, eq_gain), ("Q", 5000, eq_q)] {
                    if let Some(id) = target_id(b, &format!("{part}/AutomationTarget")) { moves.push((id, (format!("{}", base + i), conv))); }
                }
            }
            if let Some(id) = target_id(d, "GlobalGain/AutomationTarget") { moves.push((id, ("0".into(), eq_gain))); }
            f.params = p;
            Some(Stand::Fx(f, moves))
        }
        "Delay" => {
            let mut f = apple("AU:aufx:dely:appl", "AUDelay");
            let synced = flag(d, "DelayLine_SyncL/Manual").unwrap_or(true);
            let secs = if synced {
                let i = num(d, "DelayLine_SyncedSixteenthL/Manual").unwrap_or(3.0).round().clamp(0.0, 7.0) as usize;
                SIXTEENTHS[i] * 15.0 / bpm.max(1.0)
            } else { num(d, "DelayLine_TimeL/Manual").unwrap_or(0.25) };
            let cut = if flag(d, "Filter_On/Manual").unwrap_or(false) { num(d, "Filter_Frequency/Manual").unwrap_or(15000.0) } else { 15000.0 };
            let mut p = BTreeMap::new();
            p.insert("0".to_string(), dl_mix(num(d, "DryWet/Manual").unwrap_or(0.5)));
            p.insert("1".to_string(), lin(secs, 0.0, 2.0));
            p.insert("2".to_string(), dl_feedback(num(d, "Feedback/Manual").unwrap_or(0.5)));
            p.insert("3".to_string(), dl_cut(cut));
            let mut moves: Vec<(String, (String, Conv))> = vec![];
            for (part, pid, conv) in [("DryWet", "0", dl_mix as Conv), ("Feedback", "2", dl_feedback)] {
                if let Some(id) = target_id(d, &format!("{part}/AutomationTarget")) { moves.push((id, (pid.into(), conv))); }
            }
            f.params = p;
            Some(Stand::Fx(f, moves))
        }
        "StereoGain" => {
            // Utility's gain is linear (up to +35 dB); balance −1 to 1.
            let g = num(d, "Gain/Manual").unwrap_or(1.0);
            Some(Stand::Utility { db: super::read::gain_db(g), pan: num(d, "Balance/Manual").unwrap_or(0.0).clamp(-1.0, 1.0), mute: flag(d, "Mute/Manual").unwrap_or(false) })
        }
        _ => None,
    }
}

/// A Live device's name as Live shows it.
pub fn live_name(tag: &str) -> String {
    let known = [
        ("OriginalSimpler", "Simpler"), ("MultiSampler", "Sampler"), ("InstrumentVector", "Wavetable"), ("Eq8", "EQ Eight"), ("Compressor2", "Compressor"),
        ("AutoFilter", "Auto Filter"), ("StereoGain", "Utility"), ("GlueCompressor", "Glue Compressor"), ("DrumGroupDevice", "Drum Rack"),
        ("UltraAnalog", "Analog"), ("LoungeLizard", "Electric"), ("StringStudio", "Tension"), ("InstrumentImpulse", "Impulse"), ("Collision", "Collision"),
        ("Drift", "Drift"), ("InstrumentMeld", "Meld"), ("Hybrid", "Hybrid Reverb"), ("FilterEq3", "EQ Three"), ("FilterEQ3", "EQ Three"), ("ChannelEq", "Channel EQ"),
        ("MidiArpeggiator", "Arpeggiator"), ("MidiChord", "Chord"), ("MidiScale", "Scale"), ("MidiNoteLength", "Note Length"), ("MidiPitcher", "Pitch"),
        ("MidiRandom", "Random"), ("MidiVelocity", "Velocity"), ("ProxyInstrumentDevice", "External Instrument"), ("ProxyAudioEffectDevice", "External Audio Effect"),
        ("MxDeviceAudioEffect", "Max for Live device"), ("MxDeviceInstrument", "Max for Live instrument"), ("MxDeviceMidiEffect", "Max for Live MIDI device"),
        ("PingPongDelay", "Ping Pong Delay"), ("FilterDelay", "Filter Delay"), ("GrainDelay", "Grain Delay"), ("BeatRepeat", "Beat Repeat"),
        ("Tuner", "Tuner"), ("SpectrumAnalyzer", "Spectrum"), ("Amp", "Amp"), ("Cabinet", "Cabinet"), ("Pedal", "Pedal"), ("Redux2", "Redux"),
        ("Vinyl", "Vinyl Distortion"), ("DrumBuss", "Drum Buss"), ("Saturator", "Saturator"), ("Limiter", "Limiter"), ("Reverb", "Reverb"),
    ];
    if let Some((_, n)) = known.iter().find(|(t, _)| *t == tag) { return n.to_string(); }
    // Others: their XML name with spaces between words.
    let mut out = String::new();
    let cs: Vec<char> = tag.chars().collect();
    for (i, c) in cs.iter().enumerate() { if i > 0 && c.is_ascii_uppercase() && !cs[i - 1].is_ascii_uppercase() { out.push(' '); } out.push(*c); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_q_of_one_is_about_one_and_a_third_octaves() { assert!((q_bw(1.0) - 1.39).abs() < 0.01); }
    #[test]
    fn eq_eight_modes_map_to_their_apple_kinds() {
        assert_eq!(eq_type(3.0), 0.0);
        assert_eq!(eq_type(2.0), 7.0);
        assert_eq!(eq_type(7.0), 1.0);
    }
}
