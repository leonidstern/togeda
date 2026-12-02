//! AutoMap for controller surfaces (Leo 2026-12-02, pick 2): which of a plug-in's settings go on a controller's 16
//! knobs, and which switches on its 16 keys. The rule is the o11's, word for word (o11hq/o11
//! `bridge/crates/live/src/automap.rs`, MIT, Copyright (c) 2026 o11), so a plug-in maps the same in Togeda as in
//! Ableton and Bitwig through the o11 app; `automap_cases.json` is the o11's own cases, kept as they are there.
//! Togeda's plug-in hosts say less than Live: a setting is "quantized" when it moves in steps, and an on/off when it
//! has two values, so a choice with more values goes on a knob. [`from_params`] makes the rule's settings from the
//! host's, with the plug-in's on/off (its slot's bypass) as "Device On" first.
//!
//! The o11's description of the rule follows.
//!
//! AutoMap: which of a device's settings go on the 16 knobs, and which
//! switches on the 16 keys. The Live script maps by the same rule when the
//! app isn't there (`live/o11/automap.py`, which describes the rule);
//! `live/tests/automap_cases.json` keeps the two in step.
//!
//! In short: a rack's macros go on the knobs in order. Otherwise the settings
//! go on the knobs grouped by the part of the device their names start with,
//! an instrument's parts in the order sound goes through it; knob 16 is the
//! volume or an effect's dry/wet; with more than fit, an instrument keeps what
//! Live's own banks for its devices keep (the filter's best 3, the
//! oscillators' 5, the amp envelope's 4, the LFOs' 2, the other envelopes' 1,
//! then the rest), and a setting that says how much another moves it ("A
//! Freq<Vel") is reached for least. A switch goes on the key under its part's
//! first knob, and key 16 is Device On.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Knobs and keys the rule fills.
pub const SLOTS: usize = 16;

/// A setting as the rule reads it (the o11's `msg::Param`).
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Param {
    pub name: String,
    /// It moves in steps: on/off, a choice, or a whole number.
    pub quantized: bool,
    pub min: f64,
    pub max: f64,
    /// The names of its choices, for a choice.
    #[serde(default)]
    pub items: Vec<String>,
    /// False while it can't be changed.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// 1 while it has no effect, 2 while it can't change; 0 otherwise.
    #[serde(default)]
    pub state: u8,
    /// It has automation in the project.
    #[serde(default)]
    pub automated: bool,
}
fn yes() -> bool { true }

/// The rule's settings for a plug-in: "Device On" (the slot's bypass) first, then the host's parameters in their
/// order; `automated` are the ids with a lane in the project. Index i + 1 is the host's parameter i.
pub fn from_params(list: &[applink::msg::Param], automated: &dyn Fn(&str) -> bool) -> Vec<Param> {
    let mut out = vec![Param { name: "Device On".into(), quantized: true, min: 0.0, max: 1.0, items: vec!["Off".into(), "On".into()], enabled: true, state: 0, automated: false }];
    out.extend(list.iter().map(|p| Param { name: p.name.clone(), quantized: p.steps > 0, min: 0.0, max: if p.steps > 0 { p.steps as f64 } else { 1.0 }, items: vec![], enabled: true, state: 0, automated: automated(&p.id) }));
    out
}

/// What's on the 16 knobs and 16 keys: a parameter index each, or none.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Map {
    pub knobs: Vec<Option<usize>>,
    pub keys: Vec<Option<usize>>,
}

impl Map {
    pub fn new(knobs: Vec<Option<usize>>, keys: Vec<Option<usize>>) -> Map {
        Map { knobs: sixteen(knobs), keys: sixteen(keys) }
    }
}

fn sixteen(mut xs: Vec<Option<usize>>) -> Vec<Option<usize>> {
    xs.resize(SLOTS, None);
    xs
}

/// What AutoMap needs to know of a device besides its parameters.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub struct Shape {
    /// An audio or MIDI effect: its settings stay in Live's order, and dry/wet goes on knob 16.
    #[serde(default)]
    pub effect: bool,
    /// A rack, showing this many macros.
    #[serde(default)]
    pub macros: Option<usize>,
}

// The parts of a device, in the order sound goes through an instrument.
pub const SOURCE: u8 = 1;
pub const FILTER: u8 = 2;
pub const AMP: u8 = 3;
pub const ENV: u8 = 4;
pub const MOD: u8 = 5;
pub const OTHER: u8 = 6;
pub const FX: u8 = 7;
pub const OUTPUT: u8 = 8;

/// A name's first word that names a part of the device ("Osc A Level", "Filter 1 Freq", "LP Freq").
fn module(w: &str) -> Option<u8> {
    Some(match w {
        "osc" | "oscillator" | "sub" | "noise" | "wave" | "wavetable" | "wt" | "sample" => SOURCE,
        "filter" | "filt" | "flt" | "vcf" | "lp" | "hp" | "bp" => FILTER,
        "amp" | "vca" | "ve" | "aeg" | "ae" => AMP,
        "env" | "envelope" | "eg" | "fe" | "pe" | "feg" | "peg" | "be" | "ce" | "de" | "le" | "oe" => ENV,
        "lfo" | "mod" | "modulation" => MOD,
        "fx" | "effect" | "effects" | "reverb" | "delay" | "chorus" | "flanger" | "phaser" | "distortion" | "dist" | "comp" | "compressor" | "eq" => FX,
        "volume" | "vol" | "master" | "output" | "out" | "main" | "global" => OUTPUT,
        _ => return None,
    })
}

/// A first word that names a part only with a number after it: Collision's
/// "Res 1 Tune" (a resonator; "Filter Res" is resonance), Analog's "F1 Freq",
/// Sampler's "L 1 Rate".
fn numbered(w: &str) -> Option<u8> {
    Some(match w {
        "res" => SOURCE,
        "f" => FILTER,
        "l" => MOD,
        _ => return None,
    })
}

/// A single letter first that names an oscillator: Operator's "A Coarse" to "D Coarse".
const OSC_LETTERS: &str = "abcd";
/// An envelope's first word: one of these with nothing else naming an amp envelope is one ("Env 1 Attack", Drift's).
const FIRST_ENVELOPE: [&str; 3] = ["env", "envelope", "eg"];

/// A word that says what a setting does: the part it belongs to (None for
/// any) and how much it's reached for, as Live's own banks for its devices
/// reach for them.
fn role(w: &str) -> Option<(Option<u8>, i32)> {
    Some(match w {
        "cutoff" => (Some(FILTER), 10),
        "freq" | "frequency" | "res" | "reso" | "resonance" => (Some(FILTER), 9),
        "q" => (Some(FILTER), 8),
        "drive" => (Some(FILTER), 5),
        "attack" | "atk" | "release" | "rel" => (Some(AMP), 7),
        "decay" | "dec" | "sustain" | "sus" => (Some(AMP), 6),
        "hold" => (Some(AMP), 3),
        "rate" | "speed" => (Some(MOD), 5),
        "depth" => (Some(MOD), 4),
        "mix" | "wet" => (Some(FX), 8),
        "dry" => (Some(FX), 6),
        "position" | "pos" | "shape" | "coarse" | "octave" | "oct" => (Some(SOURCE), 8),
        "morph" | "timbre" | "transpose" | "pitch" | "tune" => (Some(SOURCE), 7),
        "semi" | "pw" | "start" => (Some(SOURCE), 6),
        "length" | "detune" => (Some(SOURCE), 5),
        "fine" => (Some(SOURCE), 4),
        "amount" | "amt" => (None, 6),
        "level" | "gain" => (None, 5),
        "volume" => (Some(OUTPUT), 5),
        "glide" => (None, 4),
        "width" => (None, 3),
        _ => return None,
    })
}

/// What a word that belongs to another part is worth less, and a second oscillator, filter or envelope.
const ELSEWHERE: i32 = 3;
const INSTANCE: i32 = 2;
/// An envelope's attack, decay, sustain and release in an envelope that isn't
/// the amp's (Drift's "Env 1 Attack" before it's known to be the amp's, "Fe
/// Attack") count a little less than other words that belong to another part.
const ENVELOPE_ELSEWHERE: i32 = 2;
/// With more than fit, an instrument's parts keep their best this many first, in this order.
const QUOTAS: [(u8, usize); 5] = [(FILTER, 3), (SOURCE, 5), (AMP, 4), (MOD, 2), (ENV, 1)];
/// The same for the best 8 and the best 4 of the proposal (AutoMap clicked
/// again), as Live's 8-knob banks keep them: the filter, the oscillators'
/// pitch and shape, the amp envelope's attack and release.
const QUOTAS_8: [(u8, usize); 3] = [(FILTER, 2), (SOURCE, 3), (AMP, 2)];
const QUOTAS_4: [(u8, usize); 3] = [(FILTER, 1), (SOURCE, 1), (AMP, 1)];

fn quotas(size: usize) -> &'static [(u8, usize)] {
    if size >= 8 {
        &QUOTAS_8
    } else {
        &QUOTAS_4
    }
}
/// Words in a setting that routes a modulation rather than being one: "Shape Mod Src", "LP Mod Amt 1".
const ROUTING: [&str; 6] = ["src", "source", "dst", "dest", "destination", "target"];
/// What moves a setting, as a word beside "Amt" or "Amount": Analog's MPE "Press Amt A" and "Slide Amt A".
const MOD_SOURCES: [&str; 10] = ["press", "pressure", "slide", "aftertouch", "vel", "velocity", "key", "wheel", "modwh", "mod"];

/// A name's first word for something that isn't a control.
const JUNK: [&str; 7] = ["bypass", "program", "preset", "bank", "reserved", "unused", "midi"];
/// Placeholder names: "Param 12".
const GENERIC: [&str; 3] = ["param", "parameter", "p"];
/// Knob 16: a level ("Volume", "Master Volume", "Output Gain").
const LEVEL_FIRST: [&str; 4] = ["volume", "vol", "output", "out"];
const LEVEL_PREFIX: [&str; 4] = ["master", "main", "global", "amp"];
const LEVEL_WORDS: [&str; 6] = ["volume", "vol", "level", "gain", "output", "out"];
/// How much more an automated setting, and how much less one with no effect now, counts.
const AUTOMATED: i32 = 20;
const INACTIVE: i32 = 20;

/// A setting a key can hold: on/off, or a choice with named settings (filter
/// type, waveform). A stepped number (octave, voices) isn't one: it goes on a knob.
pub fn is_switch(p: &Param) -> bool {
    p.quantized && (!p.items.is_empty() || p.max - p.min == 1.0)
}

/// A name's words, lower case, letters and digits apart: "LFO1 Rate" is lfo, 1, rate.
pub fn words(name: &str) -> Vec<String> {
    let (mut out, mut word, mut kind) = (vec![], String::new(), None);
    for c in name.to_lowercase().chars() {
        let k = if c.is_ascii_digit() { Some('d') } else if c.is_alphabetic() { Some('a') } else { None };
        if !word.is_empty() && k != kind {
            out.push(std::mem::take(&mut word));
        }
        if k.is_some() {
            word.push(c);
        }
        kind = k;
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn number(w: &str) -> bool {
    !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())
}

/// "Osc A", "Filter 1": which one of a part.
fn id(w: &str) -> bool {
    number(w) || (w.len() == 1 && "abcdefgh".contains(w))
}

fn role_part(ws: &[String]) -> Option<u8> {
    ws.iter().find_map(|w| role(w).and_then(|(part, _)| part))
}

/// A setting's group ("osc a", "filter 1") and the part of the device it's in.
pub type Section = (String, u8);

/// The part a name's first words name, if they do: "Osc A", "Filter", "LP",
/// "Res 1", "F1", Operator's "A".
fn named(ws: &[String]) -> Option<u8> {
    let first = ws.first()?;
    if let Some(part) = module(first) {
        return Some(part);
    }
    if ws.len() >= 2 && number(&ws[1]) {
        if let Some(part) = numbered(first) {
            return Some(part);
        }
    }
    // Meld's "A Filter Freq": engine A's filter.
    (ws.len() >= 2 && first.len() == 1 && OSC_LETTERS.contains(first.as_str())).then(|| module(&ws[1]).unwrap_or(SOURCE))
}

/// Operator's "A Coarse": an oscillator's letter as a name's first word.
fn osc_letter(ws: &[String]) -> bool {
    ws.len() >= 2 && ws[0].len() == 1 && OSC_LETTERS.contains(ws[0].as_str()) && module(&ws[0]).is_none()
}

/// Which one of its part a setting's name says it's in, from 0: "Osc 2" and
/// "B Coarse" are 1, "Filter" 0.
pub fn instance(ws: &[String]) -> i32 {
    if osc_letter(ws) {
        return OSC_LETTERS.find(ws[0].as_str()).unwrap_or(0) as i32;
    }
    if ws.len() >= 2 && named(ws).is_some() && id(&ws[1]) {
        return if number(&ws[1]) { ws[1].parse::<i32>().map_or(0, |n| (n - 1).max(0)) } else { "abcdefgh".find(ws[1].as_str()).unwrap_or(0) as i32 };
    }
    0
}

/// (group, part): the part of the device a setting's name puts it in. "Osc
/// A Level" is in osc a, a source; Operator's "A Coarse" in osc a, a source;
/// "1 Frequency A" (EQ Eight) in band 1; "Cutoff" in the filter, by what it
/// does; "Glide" in a group of its own.
pub fn section(ws: &[String]) -> Section {
    if osc_letter(ws) {
        if let Some(part) = module(&ws[1]) {
            // Meld's "A Filter Freq", "A LFO 1 Rate": a part of engine A.
            let group = if ws.len() >= 3 && id(&ws[2]) { format!("{} {} {}", ws[0], ws[1], ws[2]) } else { format!("{} {}", ws[0], ws[1]) };
            return (group, part);
        }
        // Operator's "A Coarse" goes with its "Osc-A Level".
        return (format!("osc {}", ws[0]), SOURCE);
    }
    if let Some(part) = named(ws) {
        let group = if ws.len() >= 2 && id(&ws[1]) { format!("{} {}", ws[0], ws[1]) } else { ws[0].clone() };
        return (group, part);
    }
    let part = role_part(ws);
    if ws.first().is_some_and(|w| number(w)) {
        return (ws[0].clone(), part.unwrap_or(OTHER));
    }
    match part {
        Some(part) => (format!("#{part}"), part),
        None => (ws.first().cloned().unwrap_or_default(), OTHER),
    }
}

/// A setting that says how much something moves another, as Live names them:
/// "A Freq<Vel" (Operator's velocity to oscillator A's pitch), "Osc-A Lev <
/// Vel", Drift's "Vel > Vol" and "Osc 1 Shape Mod Amt", or that picks what
/// moves what ("Shape Mod Src").
pub fn modulation(name: &str) -> bool {
    if name.contains('<') || name.contains('>') {
        return true;
    }
    let ws = words(name);
    let has = |w: &str| ws.iter().any(|x| x == w);
    let amount = has("amt") || has("amount");
    // "Pitch Mod", "Filter Mod": how much the modulation moves it. A ring modulator is a sound.
    let depth = ws.len() >= 2 && ws.last().is_some_and(|w| w == "mod") && ws[0] != "ring";
    ws.iter().any(|w| ROUTING.contains(&w.as_str())) || has("matrix") || depth || (amount && ws.iter().any(|w| MOD_SOURCES.contains(&w.as_str())))
}

/// The words of what a modulation moves: before "<" ("A Freq<Vel"), after ">" ("Vel > Vol").
fn target(name: &str) -> Vec<String> {
    if let Some((head, _)) = name.split_once('<') {
        return words(head);
    }
    if let Some((_, tail)) = name.split_once('>') {
        return words(tail);
    }
    words(name)
}

/// [`section`] for a setting's name; a modulation by the words of what it
/// moves, and by a part's name only: "Osc-A Lev < Vel" is in osc a, "A
/// Freq<Vel" in osc a too.
pub fn section_of(name: &str) -> Section {
    if !name.contains('<') && !name.contains('>') {
        return section(&words(name));
    }
    let ws = target(name);
    if named(&ws).is_some() {
        return section(&ws);
    }
    (ws.first().cloned().unwrap_or_default(), OTHER)
}

fn junk(ws: &[String]) -> bool {
    ws.first().is_some_and(|w| JUNK.contains(&w.as_str()) || (w == "cc" && ws.len() == 2 && number(&ws[1]))) || ws.iter().any(|w| w == "legacy")
}

/// Set once, not played: the pitch bend range ("PB Range", "Note PB Range").
fn setup(ws: &[String]) -> bool {
    let has = |w: &str| ws.iter().any(|x| x == w);
    has("pb") || (has("bend") && has("range"))
}

fn generic(ws: &[String]) -> bool {
    ws.is_empty() || ws.iter().all(|w| number(w)) || (ws.len() == 2 && GENERIC.contains(&ws[0].as_str()) && number(&ws[1]))
}

/// How much a setting is reached for by its name alone: its best word, less
/// for a word that belongs to another part than the one its name starts with,
/// and less for a second oscillator, filter or envelope. 0 for a modulation,
/// a placeholder or a set-up setting (the pitch bend range), 1 for a name
/// with no word that says.
fn reach(name: &str, ws: &[String]) -> i32 {
    if generic(ws) || modulation(name) || setup(ws) {
        return 0;
    }
    let part = named(ws);
    let mut best = ws.iter().filter_map(|x| role(x)).map(|(p, w)| match (p, part) {
        (Some(AMP), Some(ENV)) => w - ENVELOPE_ELSEWHERE,
        (Some(p), Some(part)) if p != part => w - ELSEWHERE,
        _ => w,
    }).fold(1, i32::max);
    if ws.iter().any(|w| w == "fine") {
        // "Fine Tune" is fine, not tune.
        best = best.min(role("fine").map_or(best, |(_, w)| w));
    }
    (best - INSTANCE * instance(ws)).max(1)
}

fn weight(p: &Param, ws: &[String]) -> i32 {
    let mut w = reach(&p.name, ws);
    if p.automated {
        w += AUTOMATED;
    }
    if p.state == 1 {
        w -= INACTIVE;
    }
    w
}

fn device_on(ws: &[String]) -> bool {
    ws == ["device", "on"]
}

fn wet(ws: &[String]) -> bool {
    ws.iter().any(|w| w == "wet") || ws.first().is_some_and(|w| w == "mix")
}

fn level(name: &str, ws: &[String]) -> bool {
    // A modulation of the level isn't one: Simpler's "Vol < LFO".
    if modulation(name) {
        return false;
    }
    let Some(first) = ws.first() else { return false };
    LEVEL_FIRST.contains(&first.as_str()) || ws == ["gain"] || ws == ["level"] || (ws.len() == 2 && LEVEL_PREFIX.contains(&first.as_str()) && LEVEL_WORDS.contains(&ws[1].as_str()))
}

fn changeable(p: &Param) -> bool {
    p.enabled && p.state != 2
}

/// The settings AutoMap can use, and the part and group of each setting.
fn prepare(params: &[Param]) -> (Vec<Vec<String>>, Vec<usize>, Vec<Section>) {
    let ws: Vec<Vec<String>> = params.iter().map(|p| words(&p.name)).collect();
    let usable: Vec<usize> = (0..params.len()).filter(|&i| changeable(&params[i]) && !junk(&ws[i])).collect();
    let mut sections: Vec<Section> = params.iter().map(|p| section_of(&p.name)).collect();
    if !usable.iter().any(|&i| named(&ws[i]) == Some(AMP)) {
        // No amp envelope named: the first envelope is one (Drift's "Env 1").
        for (i, s) in sections.iter_mut().enumerate() {
            if s.1 == ENV && FIRST_ENVELOPE.contains(&s.0.split(' ').next().unwrap_or("")) && instance(&ws[i]) == 0 {
                s.1 = AMP;
            }
        }
    }
    (ws, usable, sections)
}

/// The `room` of `rest` reached for most: automated first; an instrument's
/// parts their best few (`quotas`), as Live's own banks; then the rest.
fn select(params: &[Param], ws: &[Vec<String>], sections: &[Section], rest: &[usize], room: usize, quotas: &[(u8, usize)], effect: bool) -> Vec<usize> {
    if rest.len() <= room {
        return rest.to_vec();
    }
    let weights: HashMap<usize, i32> = rest.iter().map(|&i| (i, weight(&params[i], &ws[i]))).collect();
    let mut ranked = rest.to_vec();
    ranked.sort_by_key(|&i| (-weights[&i], i));
    let mut kept: Vec<usize> = ranked.iter().copied().filter(|&i| params[i].automated).take(room).collect();
    if !effect {
        for &(part, quota) in quotas {
            let picks: Vec<usize> = ranked.iter().copied().filter(|&i| sections[i].1 == part && weights[&i] >= 2 && !kept.contains(&i)).take(quota).collect();
            kept.extend(picks.into_iter().take(room - kept.len()));
        }
    }
    let more: Vec<usize> = ranked.iter().copied().filter(|i| !kept.contains(i)).take(room - kept.len()).collect();
    kept.extend(more);
    kept
}

/// AutoMap's proposal for a device's parameters.
pub fn propose(params: &[Param], shape: &Shape) -> Map {
    let (ws, usable, sections) = prepare(params);
    let on = usable.iter().copied().find(|&i| device_on(&ws[i]) && is_switch(&params[i]));
    let mut keys = vec![None; SLOTS];
    let free = if on.is_some() { SLOTS - 1 } else { SLOTS };
    if on.is_some() {
        keys[SLOTS - 1] = on;
    }

    if let Some(macros) = shape.macros {
        // A rack: macro n (parameter n, after Device On) on knob n.
        let knobs = (1..=macros.min(SLOTS)).map(|i| (i < params.len() && changeable(&params[i])).then_some(i)).collect();
        return Map::new(knobs, keys);
    }

    let settings: Vec<usize> = usable.iter().copied().filter(|&i| !is_switch(&params[i])).collect();
    let switches: Vec<usize> = usable.iter().copied().filter(|&i| is_switch(&params[i]) && Some(i) != on).collect();

    // Knob 16: an effect's dry/wet, else the device's volume.
    let last = shape.effect.then(|| settings.iter().copied().find(|&i| wet(&ws[i]))).flatten().or_else(|| settings.iter().copied().find(|&i| level(&params[i].name, &ws[i])));
    let mut rest: Vec<usize> = settings.iter().copied().filter(|&i| Some(i) != last).collect();
    let room = SLOTS - usize::from(last.is_some());
    let kept = select(params, &ws, &sections, &rest, room, &QUOTAS, shape.effect);
    rest.retain(|i| kept.contains(i));
    // Grouped by part; an instrument's parts in the order sound goes through it.
    let mut first: HashMap<&str, usize> = HashMap::new();
    for &i in &rest {
        first.entry(sections[i].0.as_str()).or_insert(i);
    }
    rest.sort_by_key(|&i| {
        let f = first[sections[i].0.as_str()];
        (if shape.effect { 0 } else { sections[f].1 }, f, i)
    });
    let mut knobs: Vec<Option<usize>> = rest.into_iter().map(Some).collect();
    knobs.resize(room, None);
    if last.is_some() {
        knobs.push(last);
    }

    let under = |keys: &mut [Option<usize>], i: usize, same: &dyn Fn(&Section, &Section) -> bool| {
        for k in 0..free {
            if let (None, Some(j)) = (keys[k], knobs[k]) {
                if same(&sections[j], &sections[i]) {
                    keys[k] = Some(i);
                    return true;
                }
            }
        }
        false
    };
    // Under the first knob of its group (Filter Type under Filter Freq), else of its part.
    let left: Vec<usize> = switches.into_iter().filter(|&i| !under(&mut keys, i, &|a, b| a.0 == b.0)).collect();
    let left: Vec<usize> = left.into_iter().filter(|&i| sections[i].1 == OTHER || !under(&mut keys, i, &|a, b| a.1 == b.1)).collect();
    // Then under an empty knob, then anywhere.
    let order: Vec<usize> = (0..free).filter(|&k| knobs[k].is_none()).chain((0..free).filter(|&k| knobs[k].is_some())).collect();
    for i in left {
        let Some(&k) = order.iter().find(|&&k| keys[k].is_none()) else { break };
        keys[k] = Some(i);
    }
    Map::new(knobs, keys)
}

/// AutoMap clicked again: of its proposal, only the best `size` (8, then 4)
/// stay, each on the knob it has there, with the others empty between them:
/// knob 16 (the volume or dry/wet) and key 16 (Device On) stay, and of knobs
/// 1-15 the `size` - 1 reached for most, with smaller shares for the parts as
/// Live's own 8-knob banks keep; a key stays where its knob does.
pub fn propose_fewer(params: &[Param], shape: &Shape, size: usize) -> Map {
    let full = propose(params, shape);
    if size >= SLOTS {
        return full;
    }
    let (ws, _, sections) = prepare(params);
    let on: Vec<usize> = full.knobs[..SLOTS - 1].iter().flatten().copied().collect();
    let kept = select(params, &ws, &sections, &on, size.saturating_sub(1), quotas(size), shape.effect || shape.macros.is_some());
    let stays = |k: usize| k == SLOTS - 1 || full.knobs[k].is_some_and(|i| kept.contains(&i));
    Map::new((0..SLOTS).map(|k| full.knobs[k].filter(|_| stays(k))).collect(), (0..SLOTS).map(|k| full.keys[k].filter(|_| stays(k))).collect())
}

/// Every setting AutoMap would put on a knob, and every switch it would put
/// on a key, best first: its proposal's, in the proposal's order, then the
/// ones it left out, those reached for most first. For AutoMap on a few knobs
/// or keys, whose proposal's own picks may be taken already.
pub fn candidates(params: &[Param], proposal: &Map) -> (Vec<usize>, Vec<usize>) {
    let ws: Vec<Vec<String>> = params.iter().map(|p| words(&p.name)).collect();
    let usable: Vec<usize> = (0..params.len()).filter(|&i| changeable(&params[i]) && !junk(&ws[i])).collect();
    let rank = |picked: &[Option<usize>], switch: bool| {
        let mut out: Vec<usize> = picked.iter().flatten().copied().collect();
        let mut rest: Vec<usize> = usable.iter().copied().filter(|&i| is_switch(&params[i]) == switch && !out.contains(&i)).collect();
        rest.sort_by_key(|&i| (-weight(&params[i], &ws[i]), i));
        out.extend(rest);
        out
    };
    (rank(&proposal.knobs, false), rank(&proposal.keys, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use super::Param;

    #[test]
    fn the_cases_the_live_script_is_tested_against() {
        let cases: Value = serde_json::from_str(include_str!("automap_cases.json")).unwrap();
        for case in cases["cases"].as_array().unwrap() {
            let params: Vec<Param> = serde_json::from_value(case["params"].clone()).unwrap();
            let shape: Shape = case.get("shape").map(|s| serde_json::from_value(s.clone()).unwrap()).unwrap_or_default();
            let want = |k: &str| case[k].as_array().unwrap().iter().map(|v| v.as_u64().map(|i| i as usize)).collect();
            assert_eq!(propose(&params, &shape), Map::new(want("knobs"), want("keys")), "{}", case["name"]);
        }
    }

    #[test]
    fn names_split_into_words_and_parts() {
        let w = |s: &str| words(s);
        assert_eq!(w("LFO1 Rate"), ["lfo", "1", "rate"]);
        assert_eq!(w("Osc-A  Level"), ["osc", "a", "level"]);
        assert_eq!(w("Dry/Wet"), ["dry", "wet"]);
        assert!(w("").is_empty());
        assert_eq!(section(&w("Filter 1 Freq")), ("filter 1".into(), FILTER));
        assert_eq!(section(&w("Osc Wave")), ("osc".into(), SOURCE));
        assert_eq!(section(&w("Release")), ("#3".into(), AMP));
        assert_eq!(section(&w("2 Gain A")), ("2".into(), OTHER));
        assert_eq!(section(&w("Glide")), ("glide".into(), OTHER));
        assert_eq!(section_of("Osc-A Lev < Vel"), ("osc a".into(), SOURCE));
        assert_eq!(section_of("A Freq<Vel"), ("osc a".into(), SOURCE));
        assert_eq!(section_of("Vel > Vol"), ("vol".into(), OUTPUT));
        assert_eq!(section_of("Filter Freq"), ("filter".into(), FILTER));
        // Live's own devices: Operator's oscillators, Analog's filters, Drift's, Collision's resonators.
        assert_eq!(section(&w("A Coarse")), ("osc a".into(), SOURCE));
        assert_eq!(section(&w("F1 Freq")), ("f 1".into(), FILTER));
        assert_eq!(section(&w("LP Res")), ("lp".into(), FILTER));
        assert_eq!(section(&w("Res 1 Tune")), ("res 1".into(), SOURCE));
        assert_eq!(section(&w("Filter Res")), ("filter".into(), FILTER));
    }

    #[test]
    fn which_one_of_a_part() {
        let i = |s: &str| instance(&words(s));
        assert_eq!(i("Osc 2 Pos"), 1);
        assert_eq!(i("B Coarse"), 1);
        assert_eq!(i("Env 3 Attack"), 2);
        assert_eq!(i("Filter Freq"), 0);
        assert_eq!(i("1 Frequency A"), 0);
    }

    #[test]
    fn modulations() {
        for name in ["A Freq<Vel", "Osc-A Lev < Vel", "Vel > Vol", "Key > LPF", "Shape Mod Src", "Osc 1 Shape Mod Amt", "Mod Matrix Amt 1", "Press Amt A", "Slide Amt B", "Pitch Mod", "Filter Mod"] {
            assert!(modulation(name), "{name}");
        }
        for name in ["LFO Amt", "Fe Amount", "Filter Freq", "Mod Wheel", "Vib Amount", "Unison Amount", "Ring Mod"] {
            assert!(!modulation(name), "{name}");
        }
    }
}
