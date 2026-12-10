//! User devices (issue #631, DEV-1..4): a `.togeda-device` file (TOML) is read, checked and compiled into the
//! program text the engine's `Togeda` plug-in format runs (native/plugin_host/DeviceHost.cpp). The program is the
//! plug-in's saved settings, so a device travels inside the project like any plug-in state (`plugins/<sha256>`).
//!
//! Program text, one item a line (the engine checks it all again, since a project can come from anywhere):
//! ```text
//! TDV1
//! name <text>              by <text>          version <n>         tail <seconds>
//! kind instrument          voices <n>         (instruments only: notes in, as many voices as it plays at once)
//! post <node>              (an instrument's post stage: the nodes after this line run once on the voices' sum, `in`;
//!                           the voices play <node>, `output` is a post node)
//! kind midi                                    (MIDI devices: `rule` and `arp` nodes, no `output`)
//! kind modulator                               (passes its sound through: only `mod` outputs, no `output`)
//! sample <name> <rate> <channels> <base64…>  (a sample's 16-bit audio, before the nodes that play it)
//! param <id> <min> <max> <default> <lin|log> <steps> <unit|-> <label…>
//! choice <text>            (a choice of the param above)
//! button                   (the param above is a momentary button: 1 while held)
//! node <kind> <option>     (option: a filter's type, an lfo's shape, a delay's longest time in ms…; `-` none)
//! in <slot> <rpn…>         (an input of the node above)
//! output <node>
//! mod <name> <rpn…>        (a modulation output, -1..1, read every 128 samples: it moves knobs it is mapped to)
//! values <v0> <v1> …       (normalised; only in saved settings)
//! source                   (the rest is the device file itself)
//! ```

pub mod expr;
pub mod samples;
pub mod look;
pub mod inside;

use std::collections::{BTreeMap, BTreeSet};
use toml::Value;

/// The plug-in id every device has; what it does is in its settings.
pub const PLUGIN_ID: &str = "Togeda:Device";
pub const FORMAT: i64 = 1;
pub const MAX_BLOCKS: usize = 64;
pub const MAX_PARAMS: usize = 32;
/// Choices a choice knob may have (a menu on the card): 64, enough for every note value with dots and triplets.
pub const MAX_CHOICES: usize = 64;
pub const MAX_FILE: usize = 64 * 1024;
/// The most a device's buffers may take (delays, combs, allpasses, records, plucks, every voice), in bytes at 48 kHz:
/// allocated when it loads, never while it plays (the engine checks the same, DeviceHost.cpp kMaxMemory).
pub const MAX_MEMORY: f64 = 64e6;
/// A delay's longest time (ms) and a record's (s).
pub const MAX_DELAY_MS: f64 = 20_000.0;
pub const MAX_RECORD_S: f64 = 120.0;
/// CPU budget, in rough nanoseconds per stereo sample: 5 % of one core at 48 kHz.
pub const BUDGET_NS: f64 = 0.05 * 1e9 / 48_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub log: bool,
    pub steps: i64,
    pub choices: Vec<String>,
    /// A momentary button (`button = true`): 1 while held on the card (or while automation holds it), else 0.
    pub button: bool,
}

impl Param {
    pub fn norm(&self, plain: f64) -> f64 {
        let x = plain.clamp(self.min.min(self.max), self.max.max(self.min));
        if self.max == self.min { return 0.0; }
        if self.log { (x / self.min).ln() / (self.max / self.min).ln() } else { (x - self.min) / (self.max - self.min) }
    }
    pub fn plain(&self, n: f64) -> f64 {
        let n = n.clamp(0.0, 1.0);
        let v = if self.log { self.min * (self.max / self.min).powf(n) } else { self.min + n * (self.max - self.min) };
        if self.steps > 1 { let s = (self.max - self.min) / (self.steps - 1) as f64; self.min + ((v - self.min) / s).round() * s } else { v }
    }
    pub fn text(&self, plain: f64) -> String {
        if !self.choices.is_empty() { return self.choices.get(plain.round().max(0.0) as usize).cloned().unwrap_or_default(); }
        if self.button { return if plain >= 0.5 { "On".into() } else { "Off".into() }; }
        let a = plain.abs();
        let n = if a >= 100.0 || self.steps > 1 { format!("{plain:.0}") } else if a >= 10.0 { format!("{plain:.1}") } else { format!("{plain:.2}") };
        if self.unit.is_empty() { n } else { format!("{n} {}", self.unit) }
    }
}

#[derive(Clone, Debug)]
pub struct Block { pub name: String, pub kind: String, pub option: String, pub inputs: Vec<(String, expr::Ast)> }

#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    /// effect, or instrument (DEV-11): notes in, each voice runs the whole graph and they are summed.
    pub kind: String,
    /// Voices an instrument plays at once (1 for an effect).
    pub voices: usize,
    pub version: i64,
    pub by: String,
    pub about: String,
    pub params: Vec<Param>,
    pub groups: Vec<(String, Vec<String>)>,
    /// In the order they run: an instrument's voice blocks, then its post stage's (from `post`).
    pub blocks: Vec<Block>,
    /// What it plays: a post block's index when it has a post stage, else the voices' `out`.
    pub output: usize,
    /// An instrument's post stage (`[post]`): blocks from this index on run once on the voices' sum, after them, and
    /// `voice_out` is what each voice plays. `blocks.len()` (and `output`) when it has none.
    pub post: usize,
    pub voice_out: usize,
    /// Modulation outputs (DEV-13): name and expr, -1..1, mapped to other plug-ins' knobs on the track.
    pub mods: Vec<(String, expr::Ast)>,
    /// Samples it plays (DEV-14), with their audio once `load_samples` read it.
    pub samples: Vec<samples::Sample>,
    /// Tables of numbers (DEV-17): `[tables] name = [..]`, read by `table` blocks.
    pub tables: Vec<(String, Vec<f64>)>,
    /// What its card shows besides knobs (DEV-19): meters and scopes of an expr, XY pads over two knobs.
    pub displays: Vec<Display>,
    pub tail: f64,
    pub cost_ns: f64,
    pub source: String,
    /// Its card's look (`[look]`, Leo 2026-12-03 CD), checked against its params.
    pub look: Option<look::Look>,
    /// A MIDI device's memory between notes (`[state] last = 60`): rules and the seq read them, a rule's `set` writes
    /// them after each note it makes; they start at these values, and again on a reset.
    pub states: Vec<(String, f64)>,
}

/// A block kind: its option (name, allowed values, default) and its inputs with their defaults.
/// `cost`: what one block takes each sample, both channels, in ns, its inputs left out (measured, see `cost_of`).
struct Kind { name: &'static str, option: Option<(&'static str, &'static [&'static str], &'static str)>, inputs: &'static [(&'static str, &'static str)], cost: f64, about: &'static str }

const MS: &[&str] = &[];
/// An option that names one of the device's samples.
const SMP: &[&str] = &["(sample)"];
const TBL: &[&str] = &["(table)"];
/// Tables a device may have, and the numbers one may hold.
pub const MAX_TABLES: usize = 16;
pub const MAX_TABLE: usize = 256;
/// Displays a device's card may have (DEV-19).
pub const MAX_DISPLAYS: usize = 8;

/// A display on a device's card (DEV-19): a meter (the block's highest value) or a scope (its lowest and highest,
/// a trace over time) of `value` within `range`, or an XY pad over the knobs `x` and `y`.
#[derive(Clone, Debug)]
pub struct Display { pub name: String, pub kind: String, pub label: String, pub value: Option<expr::Ast>, pub range: (f64, f64), pub x: String, pub y: String }
const KINDS: &[Kind] = &[
    Kind { name: "gain", option: None, inputs: &[("input", "in"), ("db", "0")], cost: 6.0, about: "input × db(db)" },
    Kind { name: "mix", option: None, inputs: &[("dry", "0"), ("wet", "0")], cost: 7.0, about: "dry + wet" },
    Kind { name: "pan", option: None, inputs: &[("input", "in"), ("pan", "0")], cost: 7.0, about: "equal-power pan, -1 left .. 1 right" },
    Kind { name: "filter", option: Some(("type", &["lp", "hp", "bp", "notch", "peak", "lowshelf", "highshelf"], "lp")), inputs: &[("input", "in"), ("cutoff", "1000"), ("q", "0.707"), ("db", "0")], cost: 7.0, about: "state-variable filter, cutoff in Hz, db for peak and shelves" },
    Kind { name: "delay", option: Some(("max_ms", MS, "1000")), inputs: &[("input", "in"), ("time", "250"), ("feedback", "0")], cost: 11.0, about: "delay, time in ms (max_ms up to 20000); the only block that may feed back into itself" },
    Kind { name: "allpass", option: Some(("max_ms", MS, "100")), inputs: &[("input", "in"), ("time", "10"), ("g", "0.5")], cost: 8.0, about: "Schroeder allpass, time in ms (max_ms up to 1000)" },
    Kind { name: "comb", option: Some(("max_ms", MS, "100")), inputs: &[("input", "in"), ("time", "10"), ("feedback", "0.5"), ("damp", "0")], cost: 9.0, about: "feedback comb with damping, time in ms (max_ms up to 1000)" },
    Kind { name: "lfo", option: Some(("shape", &["sine", "tri", "saw", "square", "random"], "sine")), inputs: &[("rate", "1"), ("beats", "0"), ("phase", "0")], cost: 12.0, about: "-1..1; rate in Hz, or one cycle every `beats` quarter notes when beats > 0" },
    Kind { name: "env", option: None, inputs: &[("gate", "0"), ("attack", "10"), ("decay", "100"), ("sustain", "0.7"), ("release", "200")], cost: 7.0, about: "ADSR 0..1 while gate > 0.5, times in ms" },
    Kind { name: "follower", option: None, inputs: &[("input", "in"), ("attack", "5"), ("release", "100")], cost: 6.0, about: "level 0..1 of the input (both channels), times in ms" },
    Kind { name: "saturate", option: Some(("type", &["soft", "hard", "tube"], "soft")), inputs: &[("input", "in"), ("drive", "0")], cost: 8.0, about: "drive in dB" },
    Kind { name: "compress", option: None, inputs: &[("input", "in"), ("key", "in"), ("threshold", "-18"), ("ratio", "4"), ("attack", "10"), ("release", "100"), ("makeup", "0")], cost: 15.0, about: "compressor, key is what it listens to (dB, ms)" },
    Kind { name: "sh", option: None, inputs: &[("input", "in"), ("trigger", "0")], cost: 2.0, about: "sample and hold on each rise of trigger above 0.5" },
    Kind { name: "slew", option: None, inputs: &[("input", "in"), ("ms", "10")], cost: 6.0, about: "smooths changes over ms" },
    Kind { name: "noise", option: Some(("color", &["white", "pink", "brown", "blue", "violet"], "white")), inputs: &[], cost: 6.0, about: "noise -1..1: white, pink (-3 dB an octave), brown (-6), blue (+3), violet (+6)" },
    Kind { name: "osc", option: Some(("shape", &["sine", "tri", "saw", "square"], "saw")), inputs: &[("freq", "440"), ("pw", "0.5"), ("phase", "0"), ("sync", "0"), ("drift", "0")], cost: 17.0, about: "oscillator -1..1 without aliasing, freq in Hz (in an instrument: freq = \"freq\"), pw the square's width, phase added in cycles (FM), sync a leader's Hz it starts over at (0 off), drift 0..1 an analog wander up to ±15 cents" },
    Kind { name: "fm", option: None, inputs: &[("freq", "440"), ("ratio", "1"), ("index", "1"), ("feedback", "0")], cost: 17.0, about: "two-operator FM: a sine at freq whose phase a sine at freq × ratio moves by index (0..20); feedback (0..1) feeds the modulator into itself" },
    Kind { name: "pluck", option: None, inputs: &[("freq", "220"), ("trig", "1"), ("decay", "2"), ("tone", "0.5")], cost: 9.0, about: "plucked string (Karplus-Strong): plucked on each rise of trig above 0.5 (in an instrument: trig = \"gate\"), decay in s, tone 0 dark .. 1 bright" },
    Kind { name: "impulse", option: None, inputs: &[("trig", "0"), ("rate", "0")], cost: 4.0, about: "1 for one sample on each rise of trig above 0.5, and rate times a second when rate > 0; else 0 (rings pluck, resonator, filters)" },
    Kind { name: "resonator", option: None, inputs: &[("input", "in"), ("freq", "220"), ("decay", "1")], cost: 6.0, about: "one tuned mode rung by input (an impulse, noise, a sound): rings at freq for decay s; stack several at chosen ratios for bells, bars and plates" },
    Kind { name: "sample", option: Some(("sample", SMP, "")), inputs: &[("trig", "1"), ("speed", "1"), ("start", "0"), ("loop", "0")], cost: 4.0, about: "plays a sample from start (0..1 of it) at speed (1 its own pitch, 2 an octave up, negative backwards), again on each rise of trig above 0.5 (in an instrument: trig = \"gate\", speed = \"freq / 261.63\" plays it at its pitch on C4); loop 1 goes round" },
    Kind { name: "grain", option: Some(("sample", SMP, "")), inputs: &[("pos", "0.5"), ("size", "80"), ("density", "20"), ("speed", "1"), ("spray", "0.05"), ("spread", "0.5")], cost: 17.0, about: "granular: grains of size ms from pos (0..1 of the sample), density a second (up to 16 at once), speed their pitch, spray how far pos wanders, spread how wide they go; source = \"<a record block>\" instead of a sample plays what that record takes, live: pos is then how far behind its write head (0..1 of its seconds), and grains keep clear of the head (a granular delay; rec 0 freezes it)" },
    Kind { name: "wavetable", option: Some(("sample", SMP, "")), inputs: &[("freq", "440"), ("pos", "0"), ("phase", "0")], cost: 6.0, about: "wavetable oscillator: the sample cut into 2048-sample cycles, pos (0..1) morphs through them, freq in Hz, phase added in cycles" },
    Kind { name: "morph", option: None, inputs: &[("freq", "440"), ("pos", "0"), ("pw", "0.5"), ("phase", "0")], cost: 10.0, about: "oscillator that morphs sine → tri → saw → square as pos goes 0..1" },
    Kind { name: "unison", option: Some(("shape", &["sine", "tri", "saw", "square"], "saw")), inputs: &[("freq", "440"), ("voices", "5"), ("detune", "20"), ("spread", "0.7")], cost: 37.0, about: "1-8 oscillators detuned across detune cents and spread (0..1) across the sides, free-running" },
    Kind { name: "harmonia", option: Some(("shape", &["sine", "tri", "saw", "square"], "saw")), inputs: &[("freq", "440"), ("a", "7"), ("b", "12"), ("c", "-12"), ("mix", "0.5")], cost: 19.0, about: "an oscillator and three more a, b and c semitones away (chords and octaves from one note), mix their level" },
    Kind { name: "ringmod", option: None, inputs: &[("input", "in"), ("freq", "200"), ("mix", "1")], cost: 6.0, about: "input times a sine at freq: bells, robots, tremolo below 20 Hz" },
    Kind { name: "freqshift", option: None, inputs: &[("input", "in"), ("shift", "100"), ("mix", "1")], cost: 17.0, about: "moves every partial by shift Hz (-/+): inharmonic, barber-pole in a delay's feedback" },
    Kind { name: "crush", option: None, inputs: &[("input", "in"), ("bits", "8"), ("rate", "11025"), ("mix", "1")], cost: 6.0, about: "bit and rate reduction: bits 1..16 (fractions too), rate in Hz" },
    Kind { name: "stages", option: None, inputs: &[("gate", "0"), ("t1", "10"), ("l1", "1"), ("t2", "200"), ("l2", "0.4"), ("t3", "400"), ("l3", "0.7"), ("release", "300"), ("loop", "0")], cost: 3.0, about: "envelope of three timed stages (t ms to level l) while gate > 0.5, the last level held (or loop 1 goes round), release ms to 0" },
    Kind { name: "chaos", option: Some(("type", &["lorenz", "logistic"], "lorenz")), inputs: &[("rate", "1"), ("amount", "0.8")], cost: 7.0, about: "-1..1 that never repeats: lorenz wanders smoothly, logistic steps rate times a second; amount 0 settles, 1 is wild" },
    Kind { name: "table", option: Some(("table", TBL, "")), inputs: &[("at", "beat * 4"), ("glide", "0")], cost: 5.0, about: "a [tables] list's value at index at (wraps round; at = \"beat * 4\" steps each sixteenth), glide 0 steps, 1 slides to the next" },
    Kind { name: "record", option: Some(("seconds", &[], "4")), inputs: &[("input", "in"), ("rec", "0"), ("speed", "1"), ("start", "0")], cost: 3.0, about: "records input while rec > 0.5 (up to seconds, the option, 0.1..120), then loops what it took from start (0..1 of it) at speed (negative backwards); while recording it plays the input; one a grain reads (source) records round and round, keeping the last seconds" },
    Kind { name: "history", option: None, inputs: &[("input", "0")], cost: 3.0, about: "its input one sample ago: feedback with no delay's length (your own filters, feedback FM); blocks may read each other through it" },
    Kind { name: "counter", option: None, inputs: &[("trig", "0"), ("max", "16"), ("reset", "0")], cost: 2.0, about: "counts each rise of trig above 0.5: 0, 1, … max-1, then 0 again; a rise of reset goes back to 0 (step sequencers with table)" },
];
/// Names an instrument's exprs read for its voice: the note (MIDI number, bend included), its pitch in Hz, how hard
/// it was played (0..1) and 1 while held (the sustain pedal holds it too).
pub const VOICE_NAMES: &[&str] = &["note", "freq", "velocity", "gate", "pressure", "slide", "voice", "voices"];
/// What a modulator reads of what's played on its track (DEV-18): the last note, and whether a key is down.
pub const PLAY_NAMES: &[&str] = &["note", "freq", "velocity", "gate", "pressure", "slide"];
/// Voices an instrument may ask for.
pub const MAX_VOICES: i64 = 16;

/// One line per block kind, for `togeda device blocks` and the skill.
pub fn kinds_help() -> String {
    KINDS.iter().map(|k| {
        let opt = k.option.map(|(n, vals, d)| if vals == SMP { format!(" {n}=<a sample's name>") } else if vals == TBL { format!(" {n}=<a table's name>") } else if vals.is_empty() { format!(" {n}={d}") } else { format!(" {n}={}", vals.join("|")) }).unwrap_or_default();
        let ins = k.inputs.iter().map(|(n, d)| format!("{n}={d}")).collect::<Vec<_>>().join(" ");
        format!("{:<9}{opt} {ins}  # {}", k.name, k.about)
    }).collect::<Vec<_>>().join("\n")
}

/// A choice knob's choices as one line of words: `/` between them, ` | ` when a name has a slash of its own ("1/16 T"),
/// and past 12 the first six, the last and how many.
pub fn choices_text(c: &[String]) -> String {
    let sep = if c.iter().any(|x| x.contains('/')) { " | " } else { "/" };
    if c.len() <= 12 { return c.join(sep); }
    format!("{}{sep}…{sep}{} ({} choices)", c[..6].join(sep), c[c.len() - 1], c.len())
}

fn line_of(src: &str, key: &str) -> Option<usize> {
    src.lines().position(|l| {
        let t = l.trim_start();
        let t = t.strip_prefix('[').map(|x| x.trim_start_matches("blocks.").trim_start_matches("params.")).unwrap_or(t);
        t.strip_prefix(key).is_some_and(|r| r.starts_with([' ', '=', ']', '\t']))
    }).map(|n| n + 1)
}

fn at(src: &str, key: &str, msg: String) -> String {
    match line_of(src, key) { Some(n) => format!("line {n}: {msg}"), None => msg }
}

fn num(v: &Value) -> Option<f64> { v.as_float().or_else(|| v.as_integer().map(|i| i as f64)) }
fn ok_name(n: &str) -> bool { n.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') }
const RESERVED: &[&str] = &["in", "sidechain", "sr", "beat", "pi", "out"];
/// Names every expr of an effect or instrument may read: the input (this channel), the sidechain, the sample rate, the
/// beat, the tempo (bpm), pi, and for stereo work the input's left and right (from either channel) and which channel runs (0 left, 1 right).
/// A knob or block named like bpm or the last three (from before they existed) keeps its name.
pub const SOUND_NAMES: &[&str] = &["in", "sidechain", "sr", "beat", "bpm", "pi", "left", "right", "channel"];

fn title(id: &str) -> String {
    id.split('_').filter(|w| !w.is_empty()).map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}

/// Reads and checks a device file (DEV-1, DEV-4). The error names the line where it can.
pub fn read(src: &str) -> Result<Device, String> {
    if src.len() > MAX_FILE { return Err(format!("the file is {} KB, at most 64", src.len() / 1024)); }
    let doc: toml::Table = src.parse().map_err(|e: toml::de::Error| {
        let line = e.span().map(|s| src[..s.start.min(src.len())].lines().count().max(1));
        match line { Some(n) => format!("line {n}: {}", e.message()), None => e.message().to_string() }
    })?;
    for k in doc.keys() {
        if !["format", "name", "kind", "voices", "version", "by", "about", "params", "groups", "blocks", "post", "notes", "arp", "seq", "mods", "samples", "tables", "display", "look", "state", "defs"].contains(&k.as_str()) {
            return Err(at(src, k, format!("unknown key `{k}`")));
        }
    }
    let format = doc.get("format").and_then(Value::as_integer).unwrap_or(FORMAT);
    if format > FORMAT { return Err("this device needs a newer Togeda: update Togeda to open it".into()); }
    let s = |k: &str| doc.get(k).and_then(Value::as_str).map(str::to_string);
    let name = s("name").filter(|n| !n.trim().is_empty()).ok_or("the device has no `name`")?;
    if name.chars().count() > 64 { return Err(at(src, "name", "the name is longer than 64 letters".into())); }
    let kind = match doc.get("kind") {
        None => "effect".to_string(),
        Some(v) => v.as_str().map(str::to_string).ok_or_else(|| at(src, "kind", "kind is a word: effect or instrument".into()))?,
    };
    match kind.as_str() {
        "effect" | "instrument" | "midi" | "modulator" => {}
        k => return Err(at(src, "kind", format!("unknown kind `{k}` (effect, instrument, midi or modulator)"))),
    }
    let inst = kind == "instrument";
    let voices = match doc.get("voices") {
        None => if inst { 8 } else { 1 },
        Some(_) if !inst => return Err(at(src, "voices", "only an instrument has voices".into())),
        Some(v) => v.as_integer().filter(|n| (1..=MAX_VOICES).contains(n)).ok_or_else(|| at(src, "voices", format!("voices is a whole number from 1 to {MAX_VOICES}")))? as usize,
    };
    let midi = kind == "midi";
    if (inst || midi) && doc.contains_key("mods") { return Err(at(src, "mods", "`[mods]` are an effect's or a modulator's".into())); }
    let modulator = kind == "modulator";
    let taken = |n: &str| RESERVED.contains(&n) || (inst && VOICE_NAMES.contains(&n)) || (modulator && PLAY_NAMES.contains(&n)) || (midi && (NOTE_NAMES.contains(&n) || n == "step"));
    // What's played: a note's names in an instrument, the track's notes in a modulator (DEV-18); cc(n) in both.
    let plays = |n: &str| (inst && VOICE_NAMES.contains(&n)) || (modulator && PLAY_NAMES.contains(&n));
    let cc_ok = |a: &expr::Ast| -> Result<(), String> {
        let mut c = Vec::new();
        expr::calls(a, &mut c);
        if c.iter().any(|f| f == "cc") && !inst && !modulator { return Err("cc(n) reads what's played: only in an instrument or a modulator".into()); }
        if let Some(t) = c.iter().find_map(|f| f.strip_prefix('@')) { return Err(format!("`{t}[…]` reads a table in a MIDI device's rules; here a `table` block steps through it")); }
        Ok(())
    };
    let version = match doc.get("version") {
        None => 1,
        Some(v) => v.as_integer().filter(|n| (1..=1_000_000_000).contains(n)).ok_or_else(|| at(src, "version", "version is a whole number from 1".into()))?,
    };
    let one_line = |x: String| x.replace(['\n', '\r'], " ");

    // Params.
    let mut params = Vec::new();
    if let Some(t) = doc.get("params") {
        let t = t.as_table().ok_or_else(|| at(src, "params", "`params` must be a table".into()))?;
        for (id, v) in t {
            let e = |m: String| at(src, id, format!("param `{id}`: {m}"));
            if !ok_name(id) || taken(id) { return Err(e("names are lowercase letters, digits and _, and not in, sidechain, sr, beat, pi or out (nor note, freq, velocity or gate in an instrument)".into())); }
            let p = v.as_table().ok_or_else(|| e("must be a table, like { range = [0, 1], default = 0.5 }".into()))?;
            for k in p.keys() {
                if !["range", "default", "unit", "curve", "step", "choices", "label", "button"].contains(&k.as_str()) { return Err(e(format!("unknown key `{k}`"))); }
            }
            let label = p.get("label").and_then(Value::as_str).map(|l| one_line(l.to_string())).unwrap_or_else(|| title(id));
            let unit = p.get("unit").and_then(Value::as_str).unwrap_or("").to_string();
            if unit.contains(char::is_whitespace) || unit.len() > 8 { return Err(e("unit is one short word (ms, Hz, dB, %)".into())); }
            let param = if let Some(b) = p.get("button") {
                if b.as_bool() != Some(true) { return Err(e("a momentary button is `button = true`".into())); }
                if let Some(k) = p.keys().find(|k| !["button", "label"].contains(&k.as_str())) { return Err(e(format!("a button has only a label (1 while held, else 0), not `{k}`"))); }
                Param { id: id.clone(), label, unit: String::new(), min: 0.0, max: 1.0, default: 0.0, log: false, steps: 2, choices: vec![], button: true }
            } else if let Some(c) = p.get("choices") {
                let c: Vec<String> = c.as_array().ok_or_else(|| e("choices is a list of words".into()))?.iter().map(|x| x.as_str().map(|s| one_line(s.to_string()))).collect::<Option<_>>().ok_or_else(|| e("choices is a list of words".into()))?;
                if c.len() < 2 || c.len() > MAX_CHOICES { return Err(e(format!("2 to {MAX_CHOICES} choices"))); }
                let d = match p.get("default") {
                    None => 0.0,
                    Some(Value::String(s)) => c.iter().position(|x| x == s).ok_or_else(|| e(format!("default `{s}` isn't one of the choices")))? as f64,
                    Some(v) => num(v).map(f64::round).filter(|n| *n >= 0.0 && *n < c.len() as f64).ok_or_else(|| e("default is one of the choices".into()))?,
                };
                Param { id: id.clone(), label, unit: String::new(), min: 0.0, max: (c.len() - 1) as f64, default: d, log: false, steps: c.len() as i64, choices: c, button: false }
            } else {
                let r = p.get("range").and_then(Value::as_array).filter(|a| a.len() == 2).and_then(|a| Some((num(&a[0])?, num(&a[1])?)))
                    .ok_or_else(|| e("needs range = [low, high]".into()))?;
                if !(r.0 < r.1) || !r.0.is_finite() || !r.1.is_finite() { return Err(e("range's low must be below its high".into())); }
                let log = match p.get("curve").and_then(Value::as_str).unwrap_or("lin") { "lin" => false, "log" => true, c => return Err(e(format!("curve is lin or log, not `{c}`"))) };
                if log && r.0 <= 0.0 { return Err(e("a log curve needs a range above 0".into())); }
                let steps = match p.get("step").and_then(num) {
                    Some(st) if st > 0.0 && st.is_finite() => { let n = ((r.1 - r.0) / st).round(); if n.is_finite() && n < 1024.0 { n as i64 + 1 } else { 0 } }
                    Some(_) => return Err(e("step must be a number above 0".into())),
                    None => 0,
                };
                let d = p.get("default").and_then(num).unwrap_or(r.0);
                if !d.is_finite() || d < r.0 || d > r.1 { return Err(e(format!("default {d} is outside its range"))); }
                Param { id: id.clone(), label, unit, min: r.0, max: r.1, default: d, log, steps, choices: vec![], button: false }
            };
            params.push(param);
        }
    }
    if params.len() > MAX_PARAMS { return Err(format!("{} params, at most {MAX_PARAMS}", params.len())); }

    // Groups.
    let mut groups = Vec::new();
    if let Some(g) = doc.get("groups") {
        let g = g.as_table().ok_or_else(|| at(src, "groups", "`groups` must be a table of name = [params]".into()))?;
        for (gname, list) in g {
            let ids: Vec<String> = list.as_array().and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect::<Option<_>>())
                .ok_or_else(|| at(src, gname, format!("group `{gname}` is a list of param names, like [\"time\", \"mix\"]")))?;
            if let Some(bad) = ids.iter().find(|i| !params.iter().any(|p| &p.id == *i)) { return Err(at(src, gname, format!("group `{gname}`: no param `{bad}`"))); }
            groups.push((gname.clone(), ids));
        }
    }

    // Its card's look ([look]): a look file's keys, its params only (DEV + CD).
    let look = match doc.get("look") {
        None => None,
        Some(v) => {
            let t = v.as_table().ok_or_else(|| at(src, "look", "`[look]` is a table: size and [[look.slot]]s".into()))?;
            let l = look::from_table(t, src).map_err(|m| at(src, "look", format!("look: {m}")))?;
            look::check(&l, &look_params(&params, &groups), false).map_err(|m| at(src, "look", format!("look: {m}")))?;
            Some(l)
        }
    };
    let samples_doc = doc.get("samples").and_then(Value::as_table);
    // Tables (DEV-17): name = [numbers], stepped through by `table` blocks.
    let mut tbl: Vec<(String, Vec<f64>)> = Vec::new();
    if let Some(t) = doc.get("tables") {
        let t = t.as_table().ok_or_else(|| at(src, "tables", "`tables` is a table of name = [numbers]".into()))?;
        for (n, v) in t {
            let e = |m: String| at(src, n, format!("table `{n}`: {m}"));
            if !ok_name(n) || taken(n) || params.iter().any(|p| &p.id == n) || samples_doc.is_some_and(|t| t.contains_key(n.as_str())) { return Err(e("names are lowercase letters, digits and _, and not a param's or sample's name".into())); }
            let a = v.as_array().ok_or_else(|| e("is a list of numbers, like [0, 3, 7, 12]".into()))?;
            let vals: Vec<f64> = a.iter().map(|x| num(x).filter(|f| f.is_finite())).collect::<Option<_>>().ok_or_else(|| e("holds numbers only".into()))?;
            if vals.is_empty() || vals.len() > MAX_TABLE { return Err(e(format!("holds 1 to {MAX_TABLE} numbers"))); }
            tbl.push((n.clone(), vals));
        }
    }
    if tbl.len() > MAX_TABLES { return Err(at(src, "tables", format!("{} tables, at most {MAX_TABLES}", tbl.len()))); }
    let defs = read_defs(src, &doc, &|n: &str| !ok_name(n) || taken(n) || params.iter().any(|p| p.id == n) || tbl.iter().any(|x| x.0 == n) || samples_doc.is_some_and(|t| t.contains_key(n)))?;

    if midi {
        if doc.contains_key("blocks") { return Err(at(src, "blocks", "a MIDI device has `[[notes]]` (and `[arp]`), not blocks".into())); }
        if doc.contains_key("samples") { return Err(at(src, "samples", "a MIDI device plays no samples".into())); }
        let mut states: Vec<(String, f64)> = Vec::new();
        if let Some(t) = doc.get("state") {
            let t = t.as_table().ok_or_else(|| at(src, "state", "`[state]` is a table of name = starting value".into()))?;
            for (n, v) in t {
                let e = |m: String| at(src, n, format!("state `{n}`: {m}"));
                if !ok_name(n) || taken(n) || n == "pitch" || params.iter().any(|p| &p.id == n) || tbl.iter().any(|x| &x.0 == n) || defs.iter().any(|x| &x.0 == n) { return Err(e("names are lowercase letters, digits and _, and not pitch or a knob's or table's name".into())); }
                states.push((n.clone(), num(v).filter(|x| x.is_finite()).ok_or_else(|| e("starts at a number, like last = 60".into()))?));
            }
            if states.len() > MAX_STATES { return Err(at(src, "state", format!("{} states, at most {MAX_STATES}", states.len()))); }
        }
        let (blocks, cost) = midi_rules(src, &doc, &params, &tbl, &states, &defs)?;
        return Ok(Device {
            name: one_line(name), kind, voices: 1, version, by: one_line(s("by").unwrap_or_default()), about: one_line(s("about").unwrap_or_default()),
            params, groups, output: blocks.len(), post: blocks.len(), voice_out: blocks.len(), blocks, mods: vec![], samples: vec![], tables: tbl, displays: vec![], tail: 0.0, cost_ns: cost, source: src.to_string(), look, states,
        });
    }
    if doc.contains_key("state") { return Err(at(src, "state", "`[state]` is a MIDI device's: its rules' memory between notes".into())); }
    if doc.contains_key("notes") || doc.contains_key("arp") || doc.contains_key("seq") { return Err(at(src, "notes", "`[[notes]]`, `[arp]` and `[seq]` are a MIDI device's (kind = \"midi\")".into())); }

    // Samples (DEV-14): name = "file.wav", next to the device file.
    let mut smp: Vec<samples::Sample> = Vec::new();
    if let Some(t) = doc.get("samples") {
        let t = t.as_table().ok_or_else(|| at(src, "samples", "`samples` is a table of name = \"file.wav\"".into()))?;
        for (n, v) in t {
            let e = |m: String| at(src, n, format!("sample `{n}`: {m}"));
            if !ok_name(n) || taken(n) || params.iter().any(|p| &p.id == n) { return Err(e("names are lowercase letters, digits and _, and not a param's name".into())); }
            let path = v.as_str().ok_or_else(|| e("is a file name in quotes, like \"kick.wav\"".into()))?;
            if !samples::safe_path(path) { return Err(e("is a .wav file next to the device file (or in a folder beside it)".into())); }
            smp.push(samples::Sample { name: n.clone(), path: path.to_string(), audio: None });
        }
    }
    if smp.len() > samples::MAX_SAMPLES { return Err(at(src, "samples", format!("{} samples, at most {}", smp.len(), samples::MAX_SAMPLES))); }

    // Blocks.
    let empty = toml::Table::new();
    let bt = match doc.get("blocks") {
        Some(b) => b.as_table().ok_or_else(|| at(src, "blocks", "`blocks` must be a table".into()))?,
        None if modulator => &empty,
        None => return Err("the device has no `[blocks]`".into()),
    };
    // An instrument's post stage: blocks that run once on the voices' sum (`in`, or `voices_out`), after them.
    let pt = match doc.get("post") {
        None => None,
        Some(_) if !inst => return Err(at(src, "post", "`[post]` is an instrument's: blocks that run once on its voices' sum".into())),
        Some(v) => Some(v.as_table().ok_or_else(|| at(src, "post", "`post` is a table of blocks, like [blocks]".into()))?),
    };
    let nb = bt.len() + pt.map_or(0, |t| t.len());
    if nb > MAX_BLOCKS { return Err(format!("{nb} blocks, at most {MAX_BLOCKS}")); }
    let pnames: BTreeSet<&str> = params.iter().map(|p| p.id.as_str()).collect();
    let parse_blocks = |bt: &toml::Table, post: bool| -> Result<Vec<Block>, String> {
    let mut blocks: Vec<Block> = Vec::new();
    for (bname, v) in bt {
        let e = |m: String| at(src, bname, format!("block `{bname}`: {m}"));
        if !ok_name(bname) || (taken(bname) && bname != "out") { return Err(e("names are lowercase letters, digits and _, and not in, sidechain, sr, beat or pi (nor note, freq, velocity or gate in an instrument)".into())); }
        if post && bname == "voices_out" { return Err(e("`voices_out` is what the voices play (the post stage's `in`): name the block otherwise".into())); }
        if pnames.contains(bname.as_str()) { return Err(e("a param has the same name".into())); }
        if smp.iter().any(|x| &x.name == bname) { return Err(e("a sample has the same name".into())); }
        if tbl.iter().any(|x| &x.0 == bname) { return Err(e("a table has the same name".into())); }
        if defs.iter().any(|x| &x.0 == bname) { return Err(e("a def has the same name".into())); }
        let b = v.as_table().ok_or_else(|| e("must be a table, like { kind = \"gain\", db = -6 }".into()))?;
        let kname = b.get("kind").and_then(Value::as_str).ok_or_else(|| e("needs a kind".into()))?;
        let k = KINDS.iter().find(|k| k.name == kname).ok_or_else(|| {
            let near = KINDS.iter().map(|k| k.name).min_by_key(|n| lev(n, kname)).unwrap_or("gain");
            e(format!("unknown block `{kname}` (did you mean `{near}`?)"))
        })?;
        let mut option = "-".to_string();
        // A grain may play a record block's buffer, live: `source = "<record block>"` instead of a sample.
        let live = kname == "grain" && b.contains_key("source");
        if live {
            if b.contains_key("sample") { return Err(e("a grain plays a sample or a source (a record block), not both".into())); }
            let n = b.get("source").and_then(Value::as_str).ok_or_else(|| e("source is a record block's name in quotes".into()))?;
            option = format!("@{n}");
        }
        if let Some((oname, vals, d)) = k.option.filter(|_| !live) {
            let v = b.get(oname);
            option = if vals == SMP {
                let n = match v { None => smp.first().map(|x| x.name.clone()).ok_or_else(|| e(format!("needs a sample: add [samples] and {oname} = \"<its name>\"")))?,
                    Some(v) => v.as_str().map(str::to_string).ok_or_else(|| e(format!("{oname} is a sample's name in quotes")))? };
                if !smp.iter().any(|x| x.name == n) { return Err(e(format!("no sample `{n}` (its samples: {})", if smp.is_empty() { "none".to_string() } else { smp.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ") }))); }
                n
            } else if vals == TBL {
                let n = match v { None => tbl.first().map(|x| x.0.clone()).ok_or_else(|| e(format!("needs a table: add [tables] and {oname} = \"<its name>\"")))?,
                    Some(v) => v.as_str().map(str::to_string).ok_or_else(|| e(format!("{oname} is a table's name in quotes")))? };
                if !tbl.iter().any(|x| x.0 == n) { return Err(e(format!("no table `{n}` (its tables: {})", if tbl.is_empty() { "none".to_string() } else { tbl.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", ") }))); }
                n
            } else if vals.is_empty() {
                let (low, lim) = match kname { "delay" => (1.0, MAX_DELAY_MS), "record" => (0.1, MAX_RECORD_S), _ => (1.0, 1000.0) };
                let n = v.map(|v| num(v).ok_or_else(|| e(format!("{oname} is a number")))).transpose()?.unwrap_or_else(|| d.parse().unwrap());
                if !(low..=lim).contains(&n) { return Err(e(format!("{oname} is {low} to {lim}"))); }
                format!("{n}")
            } else {
                let s = v.map(|v| v.as_str().map(str::to_string).ok_or_else(|| e(format!("{oname} is one of {}", vals.join(", "))))).transpose()?.unwrap_or_else(|| d.to_string());
                if !vals.contains(&s.as_str()) { return Err(e(format!("{oname} is one of {}, not `{s}`", vals.join(", ")))); }
                s
            };
        }
        for key in b.keys() {
            if key != "kind" && k.option.is_none_or(|(o, _, _)| o != key) && !k.inputs.iter().any(|(n, _)| n == key) && !(kname == "grain" && key == "source") {
                let all: Vec<&str> = k.inputs.iter().map(|(n, _)| *n).chain(k.option.map(|o| o.0)).collect();
                return Err(e(format!("`{kname}` has no `{key}` (it takes {})", if all.is_empty() { "nothing".to_string() } else { all.join(", ") })));
            }
        }
        let mut inputs = Vec::new();
        for (iname, d) in k.inputs {
            let text = match b.get(*iname) {
                None => d.to_string(),
                Some(Value::String(s)) => s.clone(),
                Some(Value::Boolean(x)) => if *x { "1".into() } else { "0".into() },
                Some(v) => num(v).map(|n| format!("{n}")).ok_or_else(|| e(format!("{iname} is a number or an expr in quotes")))?,
            };
            let ast = expr::inline(&expr::parse(&text).map_err(|m| e(format!("{iname}: {m}")))?, &defs);
            inputs.push((iname.to_string(), ast));
        }
        blocks.push(Block { name: bname.clone(), kind: kname.to_string(), option, inputs });
    }
    Ok(blocks)
    };
    let vblocks = parse_blocks(bt, false)?;
    let pblocks = match pt { Some(t) => parse_blocks(t, true)?, None => vec![] };
    if let Some(b) = pblocks.iter().find(|b| b.name != "out" && vblocks.iter().any(|v| v.name == b.name)) {
        return Err(at(src, &b.name, format!("block `{}`: a voice's block has the same name (the post stage reads the voices' sum as `in`)", b.name)));
    }
    let out_i = vblocks.iter().position(|b| b.name == "out");
    if modulator && out_i.is_some() { return Err(at(src, "out", "a modulator passes its sound through: it has no `out` block".into())); }
    if !modulator && out_i.is_none() { return Err("the device needs a block called `out`: what it plays".into()); }
    if pt.is_some() && !pblocks.iter().any(|b| b.name == "out") { return Err(at(src, "post", "`[post]` needs a block called `out`: what the instrument plays (it reads the voices' sum as `in`)".into())); }
    let other: Vec<String> = vblocks.iter().chain(&pblocks).map(|b| b.name.clone()).collect();
    let (blocks, voice_out) = order_stage(src, vblocks, false, &other, &pnames, inst, modulator, &plays, &cc_ok)?;
    let (pblocks, post_out) = order_stage(src, pblocks, true, &other, &pnames, inst, modulator, &plays, &cc_ok)?;
    let post = blocks.len();
    let voice_out = voice_out.unwrap_or(blocks.len());
    let output = match post_out { Some(o) => post + o, None => voice_out };
    let blocks: Vec<Block> = blocks.into_iter().chain(pblocks).collect();
    let bidx: BTreeMap<&str, usize> = blocks.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();

    // Modulation outputs (DEV-13): read after the blocks, every 128 samples.
    let mut mods = Vec::new();
    if let Some(m) = doc.get("mods") {
        let m = m.as_table().ok_or_else(|| at(src, "mods", "`mods` is a table of name = \"expr\"".into()))?;
        for (mname, v) in m {
            let e = |x: String| at(src, mname, format!("mod `{mname}`: {x}"));
            if !ok_name(mname) { return Err(e("names are lowercase letters, digits and _".into())); }
            let text = match v { Value::String(s) => s.clone(), v => num(v).map(|n| format!("{n}")).ok_or_else(|| e("is a number or an expr in quotes".into()))? };
            let ast = expr::inline(&expr::parse(&text).map_err(e)?, &defs);
            let mut ns = Vec::new();
            expr::names(&ast, &mut ns);
            for n in ns {
                if pnames.contains(n.as_str()) || bidx.contains_key(n.as_str()) || SOUND_NAMES.contains(&n.as_str()) || (modulator && PLAY_NAMES.contains(&n.as_str())) { continue; }
                return Err(e(format!("unknown name `{n}`")));
            }
            cc_ok(&ast).map_err(e)?;
            mods.push((mname.clone(), ast));
        }
    }
    if mods.len() > MAX_MODS { return Err(at(src, "mods", format!("{} mods, at most {MAX_MODS}", mods.len()))); }
    if modulator && mods.is_empty() { return Err("a modulator needs `[mods]`: what it moves knobs with".into()); }

    // Displays (DEV-19): what the card shows besides knobs. Its drawing is the card's; the file names only what.
    let mut displays = Vec::new();
    if let Some(t) = doc.get("display") {
        let t = t.as_table().ok_or_else(|| at(src, "display", "`display` is a table of name = { kind = \"meter\" | \"scope\" | \"xy\", … }".into()))?;
        if inst || midi { return Err(at(src, "display", "displays are an effect's or a modulator's for now".into())); }
        for (dname, v) in t {
            let e = |x: String| at(src, dname, format!("display `{dname}`: {x}"));
            if !ok_name(dname) { return Err(e("names are lowercase letters, digits and _".into())); }
            let d = v.as_table().ok_or_else(|| e("is a table, like { kind = \"meter\", value = \"env\" }".into()))?;
            let kind = d.get("kind").and_then(Value::as_str).unwrap_or("");
            let allowed: &[&str] = match kind { "meter" | "scope" => &["kind", "value", "range", "label"], "xy" => &["kind", "x", "y", "label"], _ => return Err(e("kind is meter, scope or xy".into())) };
            if let Some(k) = d.keys().find(|k| !allowed.contains(&k.as_str())) { return Err(e(format!("a {kind} has no `{k}` (it takes {})", allowed[1..].join(", ")))); }
            let label = d.get("label").and_then(Value::as_str).map(|x| one_line(x.to_string())).unwrap_or_else(|| dname.clone());
            if kind == "xy" {
                let knob = |k: &str| -> Result<String, String> {
                    let id = d.get(k).and_then(Value::as_str).ok_or_else(|| e(format!("needs {k} = \"<a param's name>\"")))?;
                    if !pnames.contains(id) { return Err(e(format!("{k}: no param `{id}`"))); }
                    Ok(id.to_string())
                };
                let (x, y) = (knob("x")?, knob("y")?);
                if x == y { return Err(e("x and y are two different params".into())); }
                displays.push(Display { name: dname.clone(), kind: "xy".into(), label, value: None, range: (0.0, 1.0), x, y });
                continue;
            }
            let text = match d.get("value") { Some(Value::String(s)) => s.clone(), Some(v) => num(v).map(|n| format!("{n}")).ok_or_else(|| e("value is an expr in quotes".into()))?, None => return Err(e("needs value = \"<an expr>\"".into())) };
            let ast = expr::inline(&expr::parse(&text).map_err(e)?, &defs);
            let mut ns = Vec::new();
            expr::names(&ast, &mut ns);
            for n in ns {
                if pnames.contains(n.as_str()) || bidx.contains_key(n.as_str()) || SOUND_NAMES.contains(&n.as_str()) || (modulator && PLAY_NAMES.contains(&n.as_str())) { continue; }
                return Err(e(format!("unknown name `{n}`")));
            }
            cc_ok(&ast).map_err(e)?;
            let range = match d.get("range").and_then(Value::as_array) {
                Some(a) if a.len() == 2 => match (num(&a[0]), num(&a[1])) { (Some(lo), Some(hi)) if lo < hi && lo.is_finite() && hi.is_finite() => (lo, hi), _ => return Err(e("range is [low, high]".into())) },
                Some(_) => return Err(e("range is [low, high]".into())),
                None => if kind == "meter" { (0.0, 1.0) } else { (-1.0, 1.0) },
            };
            displays.push(Display { name: dname.clone(), kind: kind.into(), label, value: Some(ast), range, x: String::new(), y: String::new() });
        }
    }
    if displays.len() > MAX_DISPLAYS { return Err(at(src, "display", format!("{} displays, at most {MAX_DISPLAYS}", displays.len()))); }

    // Memory: every buffer is taken when it loads; a cap keeps a device from taking the computer's.
    let mem = memory_of(&blocks, voices, post);
    if mem > MAX_MEMORY * 1.001 {
        return Err(format!("about {:.0} MB of buffers at 48 kHz (at most {:.0} MB): shorter delays or records{}", mem / 1e6, MAX_MEMORY / 1e6, if inst { ", or fewer voices" } else { "" }));
    }

    // CPU estimate (DEV-4): what the engine does each sample, the knob-only parts once a block; an instrument's voice
    // blocks once a voice, its post stage once (`cost_of`).
    let cost = {
        let pidx: BTreeMap<&str, usize> = params.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
        let stages = stage_names(&blocks, post);
        cost_of(&blocks, post, &mods, &displays, voices, inst, &|post: bool, n: &str| namer(n, &pidx, &stages[usize::from(post)]))
    };
    let (budget, most) = if inst { (BUDGET_NS * 4.0, 20.0) } else { (BUDGET_NS, 5.0) };
    if cost > budget {
        let fewer = if inst { "fewer voices, fewer blocks or shorter exprs" } else { "fewer blocks or shorter exprs" };
        return Err(format!("too heavy: about {:.0} % of a core at 48 kHz (at most {most:.0} %): {fewer}", cost / BUDGET_NS * 5.0));
    }

    // The VM's limits (stack, length), per input, so `program` can't fail later.
    {
        let pidx: BTreeMap<&str, usize> = params.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
        let stages = stage_names(&blocks, post);
        for (i, b) in blocks.iter().enumerate() {
            let name = |n: &str| namer(n, &pidx, &stages[usize::from(i >= post)]);
            for (iname, a) in &b.inputs {
                expr::rpn(a, &name).map_err(|m| at(src, &b.name, format!("block `{}`: {iname}: {m}", b.name)))?;
            }
        }
        let name = |n: &str| namer(n, &pidx, &stages[0]);
        for (mname, a) in &mods { expr::rpn(a, &name).map_err(|m| at(src, mname, format!("mod `{mname}`: {m}")))?; }
        for d in &displays { if let Some(a) = &d.value { expr::rpn(a, &name).map_err(|m| at(src, &d.name, format!("display `{}`: {m}", d.name)))?; } }
    }

    let tail = blocks.iter().filter(|b| ["delay", "comb", "allpass"].contains(&b.kind.as_str())).map(|b| b.option.parse::<f64>().unwrap_or(0.0) / 1000.0 + 2.0).fold(0.0, f64::max).min(10.0);
    Ok(Device {
        name: one_line(name), kind, voices, version, by: one_line(s("by").unwrap_or_default()), about: one_line(s("about").unwrap_or_default()),
        params, groups, blocks, output, post, voice_out, mods, samples: smp, tables: tbl, displays, tail, cost_ns: cost, source: src.to_string(), look, states: vec![],
    })
}

/// The block names each stage's exprs read, with their place among all the blocks: [the voice's, the post stage's].
fn stage_names(blocks: &[Block], post: usize) -> [BTreeMap<&str, usize>; 2] {
    let mut m = [BTreeMap::new(), BTreeMap::new()];
    for (i, b) in blocks.iter().enumerate() { m[usize::from(i >= post)].insert(b.name.as_str(), i); }
    m
}

/// Checks the names a stage's blocks read and puts them in the order they run: a block runs after the blocks it reads,
/// except a delay's inputs (a delay plays what it was given before, so feedback through a delay is fine). `post`: an
/// instrument's post stage, which reads the voices' sum as `in` (or `voices_out`) and none of a voice's names or
/// blocks. `all` names every block of both stages. Returns the blocks in order and where its `out` went.
#[allow(clippy::too_many_arguments)]
fn order_stage(src: &str, blocks: Vec<Block>, post: bool, all: &[String], pnames: &BTreeSet<&str>, inst: bool, modulator: bool,
               plays: &dyn Fn(&str) -> bool, cc_ok: &dyn Fn(&expr::Ast) -> Result<(), String>) -> Result<(Vec<Block>, Option<usize>), String> {
    let bidx: BTreeMap<&str, usize> = blocks.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
    let out_i = blocks.iter().position(|b| b.name == "out");
    let mut deps: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); blocks.len()];
    for (i, b) in blocks.iter().enumerate() {
        // A grain's source: a record block of its own stage, which runs first.
        if let Some(r) = b.option.strip_prefix('@').filter(|_| b.kind == "grain") {
            match bidx.get(r) {
                Some(&j) if blocks[j].kind == "record" => { deps[i].insert(j); }
                _ => return Err(at(src, &b.name, format!("block `{}`: source `{r}` isn't a record block{}", b.name,
                    if all.iter().any(|n| n == r) && !bidx.contains_key(r) { if post { " here: it is a voice's, and `[post]` reads what the voices play only as `in`" } else { " here: it is a `[post]` block, which runs once, after the voices" } } else { "" }))),
            }
        }
        for (iname, a) in &b.inputs {
            cc_ok(a).map_err(|m| at(src, &b.name, format!("block `{}`: {iname}: {m}", b.name)))?;
            let mut ns = Vec::new();
            expr::names(a, &mut ns);
            for n in ns {
                if pnames.contains(n.as_str()) || (SOUND_NAMES.contains(&n.as_str()) && !bidx.contains_key(n.as_str())) { continue; }
                if post && n == "voices_out" { continue; }
                if VOICE_NAMES.contains(&n.as_str()) && !bidx.contains_key(n.as_str()) {
                    if post { return Err(at(src, &b.name, format!("block `{}`: {iname}: `{n}` is a voice's: `[post]` runs once on the voices' sum (`in`), after them", b.name))); }
                    if plays(&n) { continue; }
                    return Err(at(src, &b.name, format!("block `{}`: {iname}: `{n}` is a note's, only in an instrument (kind = \"instrument\"){}", b.name,
                        if PLAY_NAMES.contains(&n.as_str()) { " or a modulator" } else { "" })));
                }
                let Some(&j) = bidx.get(n.as_str()) else {
                    let mut known: Vec<&str> = pnames.iter().copied().chain(bidx.keys().copied()).collect();
                    known.extend(SOUND_NAMES.iter().filter(|n| **n != "pi"));
                    if post { known.push("voices_out") } else if inst { known.extend(VOICE_NAMES) } else if modulator { known.extend(PLAY_NAMES) }
                    let hint = if ["l", "r", "mid", "side", "inl", "inr", "in_l", "in_r", "ch", "chan"].contains(&n.to_lowercase().as_str()) {
                        "; every block runs once per channel: `left` and `right` are the input's two sides, `channel` is 0 on the left and 1 on the right (mid = (left + right) / 2, side = (left - right) / 2, back out: mid + side * (1 - 2 * channel))".to_string()
                    } else if all.contains(&n) {
                        if post { "; it is a voice's block: `[post]` reads what the voices play, summed, as `in`".to_string() }
                        else { "; it is a `[post]` block: those run once, after the voices".to_string() }
                    } else { String::new() };
                    return Err(at(src, &b.name, format!("block `{}`: {iname}: unknown name `{n}` (it can read {}){hint}", b.name, known.join(", "))));
                };
                if b.kind != "delay" && b.kind != "history" { deps[i].insert(j); }
            }
        }
    }
    let mut order = Vec::new();
    let mut state = vec![0u8; blocks.len()]; // 0 new, 1 visiting, 2 done
    fn visit(i: usize, deps: &[BTreeSet<usize>], st: &mut [u8], order: &mut Vec<usize>, path: &mut Vec<usize>) -> Result<(), Vec<usize>> {
        if st[i] == 2 { return Ok(()); }
        if st[i] == 1 { let from = path.iter().position(|x| *x == i).unwrap_or(0); return Err(path[from..].to_vec()); }
        st[i] = 1; path.push(i);
        for &j in &deps[i] { visit(j, deps, st, order, path)?; }
        path.pop(); st[i] = 2; order.push(i);
        Ok(())
    }
    for i in 0..blocks.len() {
        if let Err(cycle) = visit(i, &deps, &mut state, &mut order, &mut Vec::new()) {
            let names: Vec<&str> = cycle.iter().map(|&c| blocks[c].name.as_str()).collect();
            if names.len() == 1 { return Err(at(src, names[0], format!("block `{}` reads itself: read a `history` block of it instead (its value one sample ago), or go through a delay", names[0]))); }
            return Err(at(src, names[0], format!("blocks {} feed each other with no delay or history between them", names.join(" → "))));
        }
    }
    let output = out_i.map(|o| order.iter().position(|&i| i == o).unwrap());
    Ok((order.iter().map(|&i| blocks[i].clone()).collect(), output))
}

/// The bytes a device's buffers take at 48 kHz: what DeviceHost.cpp's Runtime allocates, a voice's blocks for every
/// voice and an instrument's post stage (blocks from `post`) once. A live grain reads its record's buffer: nothing of
/// its own.
fn memory_of(blocks: &[Block], voices: usize, post: usize) -> f64 {
    let size = |b: &Block| {
        let n: f64 = b.option.parse().unwrap_or(0.0);
        match b.kind.as_str() {
            "delay" | "allpass" | "comb" => ((n * 0.001 * 48_000.0).ceil() + 4.0) * 8.0,
            "record" => ((n * 48_000.0).ceil() + 2.0) * 8.0,
            "pluck" => (48_000.0 / 20.0 + 8.0) * 4.0,
            _ => 0.0,
        }
    };
    let post = post.min(blocks.len());
    blocks[..post].iter().map(size).sum::<f64>() * voices.max(1) as f64 + blocks[post..].iter().map(size).sum::<f64>()
}

/// Modulation outputs a device may have.
pub const MAX_MODS: usize = 8;

/// Names a MIDI device's exprs read for each played note: its pitch (MIDI number), velocity (0..1), which repeat
/// of a rule this is (0..), a fresh random number (0..1) and the song position in quarter notes.
pub const NOTE_NAMES: &[&str] = &["note", "velocity", "k", "rand"];
/// What a rule reads besides NOTE_NAMES: the seq's step (an arp's, 0 with neither).
pub const RULE_NAMES: &[&str] = &["note", "velocity", "k", "rand", "step"];
/// Rules a MIDI device may have, and repeats a rule may make.
pub const MAX_RULES: usize = 16;
/// States one rule may set: the engine takes 9 inputs a block, 5 of them the rule's own (DeviceHost.cpp kMaxSlots).
pub const MAX_RULE_SETS: usize = 4;
/// Named parts (`[defs]`) a device may have.
pub const MAX_DEFS: usize = 64;
/// States a MIDI device may keep.
pub const MAX_STATES: usize = 16;
pub const MAX_REPEATS: i64 = 64;
/// Notes all rules together may make of one played note (the sum of their repeats): what one note costs the engine
/// stays where 16 rules of 16 repeats had it.
pub const MAX_RULE_NOTES: i64 = 256;
pub const ARP_ORDERS: &[&str] = &["up", "down", "updown", "played", "random"];
/// A `[seq]`'s keys and defaults: beats a step, steps before it starts over, and each step's note (its length in
/// beats, 0 half a step) when `when` isn't 0.
const SEQ_KEYS: &[(&str, &str)] = &[("rate", "0.25"), ("steps", "16"), ("pitch", "note"), ("velocity", "velocity"), ("length", "0"), ("when", "1")];
/// Names a `[seq]`'s step exprs read: which step (0..steps-1), the last key played (60 until one is) and its velocity.
pub const SEQ_NAMES: &[&str] = &["step", "note", "velocity", "rand"];

/// `[defs] name = "expr"`: named parts any expr reads by name, inlined where it is read (each use counts toward an
/// expr's 256 parts). A def may read others, not itself. `bad`: a name a def may not take.
fn read_defs(src: &str, doc: &toml::Table, bad: &dyn Fn(&str) -> bool) -> Result<Vec<(String, expr::Ast)>, String> {
    let Some(t) = doc.get("defs") else { return Ok(vec![]) };
    let t = t.as_table().ok_or_else(|| at(src, "defs", "`[defs]` is a table of name = \"expr\"".into()))?;
    if t.len() > MAX_DEFS { return Err(at(src, "defs", format!("{} defs, at most {MAX_DEFS}", t.len()))); }
    let mut raw: Vec<(String, expr::Ast)> = vec![];
    for (n, v) in t {
        let e = |m: String| at(src, n, format!("def `{n}`: {m}"));
        if bad(n) { return Err(e("names are lowercase letters, digits and _, and not a knob's, table's or sample's name nor one the device reads (in, note, step…)".into())); }
        let text = match v { Value::String(x) => x.clone(), v => num(v).map(|x| format!("{x}")).ok_or_else(|| e("is an expr in quotes".into()))? };
        raw.push((n.clone(), expr::parse(&text).map_err(|m| e(m))?));
    }
    // Each def with the defs it reads put in, deepest first; one that comes round to itself is refused.
    fn done(n: &str, raw: &[(String, expr::Ast)], path: &mut Vec<String>) -> Result<expr::Ast, String> {
        if path.iter().any(|p| p == n) { return Err(format!("def `{n}` reads itself ({} → {n})", path.join(" → "))); }
        let a = &raw.iter().find(|d| d.0 == n).expect("a def").1;
        let mut ns = vec![];
        expr::names(a, &mut ns);
        path.push(n.to_string());
        let mut sub = vec![];
        for m in ns.iter().filter(|m| raw.iter().any(|d| &d.0 == *m)) { if !sub.iter().any(|(x, _): &(String, expr::Ast)| x == m) { sub.push((m.clone(), done(m, raw, path)?)); } }
        path.pop();
        // Defs that read each other twice over double at each step: stop once one is longer than the VM takes.
        let a = expr::inline(a, &sub);
        if expr::size(&a) > expr::MAX_TOKENS { return Err(format!("def `{n}` is too long with the defs it reads put in (at most {} parts)", expr::MAX_TOKENS)); }
        Ok(a)
    }
    raw.iter().map(|(n, _)| Ok((n.clone(), done(n, &raw, &mut vec![]).map_err(|m| at(src, n, m))?))).collect()
}

/// A MIDI device's `[[notes]]` rules and its `[arp]`, as `rule` and `arp` blocks (DEV-12).
fn midi_rules(src: &str, doc: &toml::Table, params: &[Param], tables: &[(String, Vec<f64>)], states: &[(String, f64)], defs: &[(String, expr::Ast)]) -> Result<(Vec<Block>, f64), String> {
    let pidx: BTreeMap<&str, usize> = params.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
    let none = BTreeMap::new();
    let tnames: Vec<&str> = tables.iter().map(|t| t.0.as_str()).collect();
    let text = |v: Option<&Value>, d: &str, what: &str| -> Result<String, String> {
        Ok(match v {
            None => d.to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(Value::Boolean(x)) => if *x { "1".into() } else { "0".into() },
            Some(v) => num(v).map(|n| format!("{n}")).ok_or_else(|| format!("{what} is a number or an expr in quotes"))?,
        })
    };
    let input = |name: &str, txt: String, names: &[&str], key: &str| -> Result<(String, expr::Ast), String> {
        let a = expr::inline(&expr::parse(&txt).map_err(|m| at(src, key, format!("{name}: {m}")))?, defs);
        let mut ns = Vec::new();
        expr::names(&a, &mut ns);
        if let Some(n) = ns.iter().find(|n| !pidx.contains_key(n.as_str()) && !names.contains(&n.as_str()) && !states.iter().any(|s| &s.0 == *n) && !["beat", "bpm", "pi"].contains(&n.as_str())) {
            let hint = if tnames.contains(&n.as_str()) { format!(" (`{n}` is a table: read it as {n}[i])") } else { String::new() };
            return Err(at(src, key, format!("{key}: unknown name `{n}` (it can read {}, beat, bpm, pi{}{}{}){hint}", names.join(", "),
                if states.is_empty() { String::new() } else { format!(", the states {}", states.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", ")) },
                if pidx.is_empty() { String::new() } else { format!(", the knobs {}", pidx.keys().copied().collect::<Vec<_>>().join(", ")) },
                if tnames.is_empty() { String::new() } else { format!(", the tables {} as name[i]", tnames.join(", ")) })));
        }
        expr::rpn(&a, &|n: &str| midi_namer(n, &pidx, &none, tables, states)).map_err(|m| at(src, key, format!("{name}: {m}")))?;
        Ok((name.to_string(), a))
    };
    // An arp alone plays the held notes as they are: one plain rule under it.
    let plain = vec![Value::Table(toml::Table::new())];
    let rules = match doc.get("notes").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        Some(r) => r,
        None if doc.contains_key("arp") || doc.contains_key("seq") => &plain,
        None => return Err("a MIDI device needs at least one `[[notes]]`, an `[arp]` or a `[seq]`: what each played note becomes".to_string()),
    };
    if doc.contains_key("arp") && doc.contains_key("seq") { return Err(at(src, "seq", "a MIDI device has an `[arp]` or a `[seq]`, not both".into())); }
    if rules.len() > MAX_RULES { return Err(format!("{} [[notes]], at most {MAX_RULES}", rules.len())); }
    let mut blocks = Vec::new();
    let mut total = 0;
    for r in rules {
        let r = r.as_table().ok_or_else(|| at(src, "notes", "each [[notes]] is a table: pitch, velocity, delay, length, repeat, when, on, hold".into()))?;
        if let Some(k) = r.keys().find(|k| !["pitch", "velocity", "delay", "length", "repeat", "when", "on", "hold", "set"].contains(&k.as_str())) {
            return Err(at(src, k, format!("[[notes]] has no `{k}` (it takes pitch, velocity, delay, length, repeat, when, on, hold, set)")));
        }
        // When it plays (the key going down, or its release) and whether its notes stop with the key.
        let release = match r.get("on") {
            None => false,
            Some(v) => match v.as_str() { Some("press") => false, Some("release") => true, _ => return Err(at(src, "on", "on is \"press\" (the default) or \"release\"".into())) },
        };
        let hold = match r.get("hold") { None => false, Some(v) => v.as_bool().ok_or_else(|| at(src, "hold", "hold is true or false".into()))? };
        if (release || hold) && (doc.contains_key("arp") || doc.contains_key("seq")) { return Err(at(src, if release { "on" } else { "hold" }, "an arp's or a seq's notes are timed steps: `on` and `hold` are for rules on played keys".into())); }
        if release && hold { return Err(at(src, "hold", "a release's notes come after the key is up: `hold` is for `on = \"press\"` rules".into())); }
        let repeat = match r.get("repeat") {
            None => 1,
            Some(v) => v.as_integer().filter(|n| (1..=MAX_REPEATS).contains(n)).ok_or_else(|| at(src, "repeat", format!("repeat is a whole number from 1 to {MAX_REPEATS}")))?,
        };
        total += repeat;
        if total > MAX_RULE_NOTES { return Err(at(src, "repeat", format!("the rules' repeats add up to more than {MAX_RULE_NOTES} notes for one played note: fewer repeats or rules"))); }
        let mut inputs = Vec::new();
        for (key, d) in [("pitch", "note"), ("velocity", "velocity"), ("delay", "0"), ("when", "1"), ("length", "0")] {
            let t = text(r.get(key), d, key).map_err(|m| at(src, key, m))?;
            inputs.push(input(key, t, RULE_NAMES, key)?);
        }
        // `set = { last = "pitch" }`: states it writes after each note it makes (`pitch` the note made).
        let mut sets = vec![];
        if let Some(t) = r.get("set") {
            let t = t.as_table().ok_or_else(|| at(src, "set", "set is a table of state = expr, like set = { last = \"pitch\" }".into()))?;
            let set_names: Vec<&str> = RULE_NAMES.iter().copied().chain(["pitch"]).collect();
            if t.len() > MAX_RULE_SETS { return Err(at(src, "set", format!("set: {} states, at most {MAX_RULE_SETS} a rule", t.len()))); }
            for (sn, v) in t {
                let i = states.iter().position(|x| &x.0 == sn).ok_or_else(|| at(src, "set", format!("set: no state `{sn}` (add it under [state], like {sn} = 0)")))?;
                if pidx.contains_key("pitch") { return Err(at(src, "set", "set reads `pitch` as the note made: rename the knob called pitch".into())); }
                let txt = text(Some(v), "0", "set").map_err(|m| at(src, "set", m))?;
                inputs.push(input(&format!("set {sn}"), txt, &set_names, "set")?);
                sets.push(i.to_string());
            }
        }
        let option = format!("{repeat}{}{}{}", if hold { "h" } else { "" }, if release { "r" } else { "" }, if sets.is_empty() { String::new() } else { format!("={}", sets.join(",")) });
        blocks.push(Block { name: format!("notes{}", blocks.len() + 1), kind: "rule".into(), option, inputs });
    }
    if let Some(a) = doc.get("arp") {
        let a = a.as_table().ok_or_else(|| at(src, "arp", "`[arp]` is a table: order, rate, octaves, gate".into()))?;
        if let Some(k) = a.keys().find(|k| !["order", "rate", "octaves", "gate"].contains(&k.as_str())) {
            return Err(at(src, k, format!("[arp] has no `{k}` (it takes order, rate, octaves, gate)")));
        }
        let order = a.get("order").map(|v| v.as_str().map(str::to_string)).unwrap_or(Some("up".into()))
            .filter(|o| ARP_ORDERS.contains(&o.as_str())).ok_or_else(|| at(src, "order", format!("order is one of {}", ARP_ORDERS.join(", "))))?;
        let mut inputs = Vec::new();
        for (key, d) in [("rate", "0.25"), ("octaves", "1"), ("gate", "0.5")] {
            let t = text(a.get(key), d, key).map_err(|m| at(src, key, m))?;
            inputs.push(input(key, t, &[], key)?);
        }
        blocks.push(Block { name: "arp".into(), kind: "arp".into(), option: order, inputs });
    }
    // A step sequencer on the transport: one step every `rate` beats while the song plays, through the rules (as an
    // arp step); played keys only set `note` and `velocity` for it.
    if let Some(q) = doc.get("seq") {
        let q = q.as_table().ok_or_else(|| at(src, "seq", "`[seq]` is a table: rate, steps, pitch, velocity, length, when".into()))?;
        if let Some(k) = q.keys().find(|k| !SEQ_KEYS.iter().any(|(n, _)| n == &k.as_str())) {
            return Err(at(src, k, format!("[seq] has no `{k}` (it takes rate, steps, pitch, velocity, length, when)")));
        }
        let mut inputs = Vec::new();
        for (key, d) in SEQ_KEYS {
            let t = text(q.get(*key), d, key).map_err(|m| at(src, key, m))?;
            inputs.push(input(key, t, if ["rate", "steps"].contains(key) { &[] } else { SEQ_NAMES }, key)?);
        }
        blocks.push(Block { name: "seq".into(), kind: "seq".into(), option: "-".into(), inputs });
    }
    let cost = blocks.iter().map(|b| b.inputs.iter().map(|(_, a)| nodes(a) as f64 * MIDI_EXPR_NS).sum::<f64>()).sum::<f64>() / 100.0;
    Ok((blocks, cost))
}

/// A device's params as a look sees them: label, unit, steps, range, choices and group.
pub fn look_params(params: &[Param], groups: &[(String, Vec<String>)]) -> Vec<look::ParamData> {
    params.iter().map(|p| look::ParamData {
        id: p.id.clone(), name: p.label.clone(), unit: p.unit.clone(), steps: if p.steps > 1 { p.steps } else { 0 },
        range: Some((p.min, p.max)), choices: p.choices.clone(), button: p.button,
        group: groups.iter().find(|(_, ids)| ids.contains(&p.id)).map(|(g, _)| g.clone()),
    }).collect()
}

fn namer(n: &str, pidx: &BTreeMap<&str, usize>, bidx: &BTreeMap<&str, usize>) -> Option<String> {
    match n { "in" => Some("i".into()),
        // A post stage reads the voices' sum as its input (the engine runs it with `in` set to that sum).
        "voices_out" if !bidx.contains_key(n) && !pidx.contains_key(n) => Some("i".into()), "sidechain" => Some("s".into()), "sr" => Some("sr".into()), "beat" => Some("beat".into()),
        "left" | "right" | "channel" | "bpm" if !bidx.contains_key(n) && !pidx.contains_key(n) => Some(match n { "left" => "il", "right" => "ir", "bpm" => "bpm", _ => "ch" }.into()),
        // An instrument's voice names, unless a block or knob took the name (read() lets that only in an effect).
        "note" | "freq" | "velocity" | "gate" | "pressure" | "slide" | "voice" | "voices" | "k" | "rand" if !bidx.contains_key(n) && !pidx.contains_key(n) => Some(match n {
            "voice" => "vi".into(), "voices" => "vc".into(), n => format!("v{}", &n[..1]) }),
        n => pidx.get(n).map(|i| format!("p{i}")).or_else(|| bidx.get(n).map(|i| format!("n{i}"))) }
}

/// A MIDI device's names: a table read (`@steps` as `t0`), `step` (the seq's step, `vt`; the arp's in a rule), else as
/// `namer`.
fn midi_namer(n: &str, pidx: &BTreeMap<&str, usize>, bidx: &BTreeMap<&str, usize>, tables: &[(String, Vec<f64>)], states: &[(String, f64)]) -> Option<String> {
    if let Some(t) = n.strip_prefix('@') { return tables.iter().position(|x| x.0 == t).map(|i| format!("t{i}")); }
    if let Some(i) = states.iter().position(|x| x.0 == n) { return Some(format!("x{i}")); }
    if n == "pitch" && !pidx.contains_key(n) { return Some("vm".into()); }
    if n == "step" && !pidx.contains_key(n) { return Some("vt".into()); }
    namer(n, pidx, bidx)
}

/// The CPU model, in ns a sample (both channels) on the Mac the numbers were measured on (Mac Studio M5 Max,
/// togeda-render device, 2026-12-03; fitted to the 31 sounding devices of the two agent rounds, 24 of them within
/// ±25 % of `device test`; sources raised 2026-12-03 from per-block runs: an osc costs what a filter does, an lfo
/// more, and the 35 sounding test devices keep 30 within 25 % of their median while the 10-sine instrument goes from
/// 0.71 to 0.82 of it): each block's own cost (`Kind::cost`, measured with constant inputs, × KIND_SCALE +
/// NODE_NS), and each input as the engine works it out: a number or a knob-only part costs nothing a sample (worked
/// out once a block, or while a knob glides; a gain or mix of knobs only counts as a knob), an input that reads no
/// channel's own values (in, sidechain, channel, blocks) once, any other once for each channel. An evaluation costs
/// CALL_NS plus LOAD_NS a value and OP_NS an operator, maths functions their own (`fn_ns`). A display is read each
/// sample, a mod every 128. An instrument runs its blocks once a voice: all its voices count, VOICE_NS each.
const FIXED_NS: f64 = 3.0;
/// A MIDI device's rule exprs, per played note (a hundredth of a sample's work).
const MIDI_EXPR_NS: f64 = 1.5;
const PART_NS: f64 = 2.5;
const LOAD_NS: f64 = 0.6;
const OP_NS: f64 = 0.7;
const SEL_NS: f64 = 0.3;
const CALL_NS: f64 = 3.0;
const KIND_SCALE: f64 = 0.85;
const NODE_NS: f64 = 2.0;
const VOICE_NS: f64 = 15.0;
fn fn_ns(f: &str) -> f64 {
    match f { "sin" | "cos" | "log" | "log2" | "todb" | "exp" => 9.0, "tan" | "tanh" => 10.0, "sqrt" => 4.5, "%" => 8.0, "/" => 3.5,
        "^" | "pow" => 12.0, "db" | "mtof" | "ftom" => 13.0, _ => PART_NS }
}
/// Whether an expr reads only numbers, knobs, sr and bpm (the engine's `hoist`), and whether it reads a channel's own
/// values (in, sidechain, channel, a block's output).
fn knob_only(a: &expr::Ast, name: &dyn Fn(&str) -> Option<String>) -> bool {
    use expr::Ast::*;
    match a {
        Num(_) => true,
        Name(n) => n == "pi" || name(n).is_some_and(|t| t.starts_with('p') || t == "sr" || t == "bpm"),
        Neg(x) | Not(x) => knob_only(x, name),
        Bin(_, l, r) => knob_only(l, name) && knob_only(r, name),
        Sel(c, x, y) => knob_only(c, name) && knob_only(x, name) && knob_only(y, name),
        Call(f, xs) => f != "cc" && xs.iter().all(|x| knob_only(x, name)),
    }
}
fn per_channel(a: &expr::Ast, name: &dyn Fn(&str) -> Option<String>) -> bool {
    let mut ns = vec![];
    expr::names(a, &mut ns);
    ns.iter().any(|n| name(n).is_some_and(|t| t == "i" || t == "s" || t == "ch" || t.starts_with('n')))
}
/// One evaluation's ns, a knob-only part (of more than one) counted as one part read from the cache.
fn eval_ns(a: &expr::Ast, name: &dyn Fn(&str) -> Option<String>) -> f64 {
    fn parts(a: &expr::Ast, name: &dyn Fn(&str) -> Option<String>) -> f64 {
        use expr::Ast::*;
        if !matches!(a, Num(_) | Name(_)) && knob_only(a, name) { return PART_NS; }
        match a {
            Num(_) | Name(_) => LOAD_NS,
            Neg(x) | Not(x) => OP_NS + parts(x, name),
            Bin(o, l, r) => OP_NS + (fn_ns(o) - PART_NS).max(0.0) + parts(l, name) + parts(r, name),
            Sel(c, x, y) => SEL_NS + parts(c, name) + parts(x, name) + parts(y, name),
            Call(f, xs) => OP_NS + (fn_ns(f) - PART_NS).max(0.0) + xs.iter().map(|x| parts(x, name)).sum::<f64>(),
        }
    }
    (parts(a, name) + CALL_NS).max(LOAD_NS)
}
/// The whole expr's ns as the engine works it out once a block (a knob-only one): spread over a block of 128.
fn block_ns(a: &expr::Ast) -> f64 { nodes(a) as f64 * PART_NS / 128.0 }
/// An input's ns a sample (see the model above).
fn input_ns(a: &expr::Ast, name: &dyn Fn(&str) -> Option<String>) -> f64 {
    if knob_only(a, name) { return if matches!(a, expr::Ast::Num(_)) || nodes(a) == 1 && !matches!(a, expr::Ast::Name(_)) { 0.0 } else if nodes(a) == 1 { PART_NS } else { block_ns(a) }; }
    eval_ns(a, name) * if per_channel(a, name) { 2.0 } else { 1.0 }
}
/// The CPU a device takes, in ns a sample at 48 kHz (BUDGET_NS is 5 % of a core).
fn cost_of(blocks: &[Block], post: usize, mods: &[(String, expr::Ast)], displays: &[Display], voices: usize, inst: bool, name: &dyn Fn(bool, &str) -> Option<String>) -> f64 {
    let post = post.min(blocks.len());
    // A gain or mix of knobs only is the same every sample: the engine reads its maths in its place (`inlineSteady`),
    // so here it reads as a knob. Names resolve within a stage (voices, `[post]`).
    let mut steady: BTreeSet<(bool, &str)> = BTreeSet::new();
    loop {
        let more: Vec<(bool, &str)> = blocks.iter().enumerate().filter(|(i, b)| ["gain", "mix"].contains(&b.kind.as_str()) && !steady.contains(&(*i >= post, b.name.as_str()))
            && b.inputs.iter().all(|(_, a)| { let st = *i >= post; knob_only(a, &|n: &str| if steady.contains(&(st, n)) { Some("p-".to_string()) } else { name(st, n) }) }))
            .map(|(i, b)| (i >= post, b.name.as_str())).collect();
        if more.is_empty() { break; }
        steady.extend(more);
    }
    let mut stage = [0.0, 0.0];
    for (i, b) in blocks.iter().enumerate() {
        let st = i >= post;
        let named = |n: &str| if steady.contains(&(st, n)) { Some("p-".to_string()) } else { name(st, n) };
        let k = KINDS.iter().find(|k| k.name == b.kind).map_or(PART_NS, |k| k.cost);
        // A unison's cost goes with its oscillators (measured at 5).
        let k = if b.kind == "unison" { match &b.inputs[1].1 { expr::Ast::Num(v) => k / 5.0 * v.clamp(1.0, 8.0), _ => k / 5.0 * 8.0 } } else { k };
        stage[usize::from(st)] += k * KIND_SCALE + NODE_NS + b.inputs.iter().map(|(_, a)| input_ns(a, &named)).sum::<f64>();
    }
    let named = |n: &str| if steady.contains(&(false, n)) { Some("p-".to_string()) } else { name(false, n) };
    let mut once = FIXED_NS + stage[1];
    for (_, a) in mods { once += eval_ns(a, &named) / 128.0; }
    for d in displays { if let Some(a) = &d.value { once += if knob_only(a, &named) { block_ns(a) } else { eval_ns(a, &named) }; } }
    once + stage[0] * voices.max(1) as f64 + if inst { VOICE_NS * voices as f64 } else { 0.0 }
}

fn nodes(a: &expr::Ast) -> usize {
    use expr::Ast::*;
    match a { Num(_) | Name(_) => 1, Neg(x) | Not(x) => 1 + nodes(x), Bin(_, l, r) => 1 + nodes(l) + nodes(r), Sel(c, x, y) => 1 + nodes(c) + nodes(x) + nodes(y), Call(_, xs) => 1 + xs.iter().map(nodes).sum::<usize>() }
}

fn lev(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() { cur.push((prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1)); }
        prev = cur;
    }
    prev[b.len()]
}

/// One step of a `[seq]` as its card draws it (pick 16): the note it plays, its velocity 0..1, how often it plays
/// (its `when` over the rand values), and its length in steps (0: the seq's own gate).
#[derive(Clone, Debug, PartialEq)]
pub struct SeqStep { pub pitch: f64, pub velocity: f64, pub chance: f64, pub length: f64 }

/// An expr with its names from `v` and `[tables]` read as name[i] (wrapping round, as the engine does).
pub fn eval_tables(a: &expr::Ast, v: &dyn Fn(&str) -> f64, tables: &[(String, Vec<f64>)]) -> f64 {
    use expr::Ast;
    let e = |x: &Ast| eval_tables(x, v, tables);
    match a {
        Ast::Call(f, xs) if f.starts_with('@') => {
            let t = tables.iter().find(|t| t.0 == f[1..]).map(|t| t.1.as_slice()).unwrap_or(&[]);
            if t.is_empty() { return 0.0; }
            let i = xs.first().map_or(0.0, e).floor() as i64;
            t[i.rem_euclid(t.len() as i64) as usize]
        }
        Ast::Neg(x) => -e(x),
        Ast::Not(x) => if e(x) == 0.0 { 1.0 } else { 0.0 },
        Ast::Bin(o, l, r) => { let (l, r) = (e(l), e(r)); expr::op2(o, l, r) }
        Ast::Sel(c, x, y) => if e(c) != 0.0 { e(x) } else { e(y) },
        Ast::Call(f, xs) => { let a: Vec<f64> = xs.iter().map(e).collect(); expr::call(f, &a) }
        _ => expr::eval(a, v),
    }
}

impl Device {
    /// A MIDI device's `[seq]` as steps (pick 16), its knobs at `knob` (by id; their defaults otherwise), the last key
    /// played as note 60 at velocity 1, as before any is. None without a `[seq]`.
    pub fn seq_steps(&self, knob: &dyn Fn(&str) -> Option<f64>) -> Option<Vec<SeqStep>> {
        let b = self.blocks.iter().find(|b| b.kind == "seq")?;
        let get = |k: &str| b.inputs.iter().find(|(n, _)| n == k).map(|(_, a)| a);
        let base = |n: &str| -> f64 {
            if let Some(p) = self.params.iter().find(|p| p.id == n) { return knob(n).unwrap_or(p.default); }
            if let Some(st) = self.states.iter().find(|s| s.0 == n) { return st.1; }
            match n { "note" => 60.0, "velocity" => 1.0, _ => 0.0 }
        };
        let at = |k: &str, step: usize, rand: f64| get(k).map_or(0.0, |a| eval_tables(a, &|n: &str| match n { "step" => step as f64, "rand" => rand, _ => base(n) }, &self.tables));
        let steps = (at("steps", 0, 0.5).round() as usize).clamp(1, 64);
        Some((0..steps).map(|i| {
            let tries = 16;
            let chance = (0..tries).filter(|k| at("when", i, (*k as f64 + 0.5) / tries as f64) != 0.0).count() as f64 / tries as f64;
            SeqStep { pitch: at("pitch", i, 0.5), velocity: at("velocity", i, 0.5).clamp(0.0, 1.0), chance, length: at("length", i, 0.5).max(0.0) }
        }).collect())
    }

    /// A MIDI device's arpeggiator order (pick 16): up, down, updown, played or random; None without an `[arp]`.
    pub fn arp_order(&self) -> Option<&str> { self.blocks.iter().find(|b| b.kind == "arp").map(|b| b.option.as_str()) }

    /// It reads `sidechain`: its card offers a track to hear there (the slot key `sc`).
    /// Every name its exprs read (blocks, mods, displays) and the knobs an XY pad moves.
    fn read_names(&self) -> Vec<String> {
        let mut names = vec![];
        for b in &self.blocks { for (_, a) in &b.inputs { expr::names(a, &mut names); } }
        for (_, a) in &self.mods { expr::names(a, &mut names); }
        for d in &self.displays { if let Some(a) = &d.value { expr::names(a, &mut names); } names.push(d.x.clone()); names.push(d.y.clone()); }
        names
    }
    pub fn hears_sidechain(&self) -> bool { self.read_names().iter().any(|n| n == "sidechain") }
    /// A modulator reading the track's notes (the engine plays it the notes wherever it sits).
    pub fn hears_notes(&self) -> bool {
        if self.kind != "modulator" { return false; }
        let mut calls = vec![];
        for b in &self.blocks { for (_, a) in &b.inputs { expr::calls(a, &mut calls); } }
        for (_, a) in &self.mods { expr::calls(a, &mut calls); }
        for d in &self.displays { if let Some(a) = &d.value { expr::calls(a, &mut calls); } }
        calls.iter().any(|c| c == "cc") || self.read_names().iter().any(|n| PLAY_NAMES.contains(&n.as_str()))
    }
    /// How long `device test` listens after the input ends: its tail, or its longest delay (`max_ms`) or record
    /// (`seconds`, a live grain's reach) and 2 s for it to ring out, whichever is longer (the tail stops at 10 s).
    pub fn listen_seconds(&self) -> f64 {
        self.blocks.iter().filter_map(|b| match b.kind.as_str() {
            "delay" => b.option.parse::<f64>().ok().map(|ms| ms / 1000.0 + 2.0),
            "record" => b.option.parse::<f64>().ok().map(|s| s + 2.0),
            _ => None,
        }).fold(self.tail, f64::max)
    }
    /// Knobs nothing reads: they would do nothing on the card (`check` says so).
    pub fn unused_params(&self) -> Vec<String> {
        let names = self.read_names();
        self.params.iter().filter(|p| !names.contains(&p.id)).map(|p| p.id.clone()).collect()
    }
    /// Blocks nothing reads: neither `out` nor a mod or display reaches them through the blocks it reads, so they
    /// cost CPU and are never heard (a block read only by such a block too).
    pub fn unused_blocks(&self) -> Vec<String> {
        // A MIDI device's blocks are its rules, arp and seq: each is what it plays.
        if self.kind == "midi" { return vec![]; }
        // Names resolve within a stage (an instrument's voice blocks, its `[post]` blocks: both may have an `out`).
        let post = self.post.min(self.blocks.len());
        let find = |stage: bool, n: &str| (0..self.blocks.len()).find(|&i| (i >= post) == stage && self.blocks[i].name == n);
        let mut want: Vec<usize> = vec![];
        let mut names = vec![];
        for (_, a) in &self.mods { expr::names(a, &mut names); }
        for d in &self.displays { if let Some(a) = &d.value { expr::names(a, &mut names); } }
        want.extend(names.iter().filter_map(|n| find(false, n)));
        if self.output < self.blocks.len() { want.push(self.output); }
        // The post stage hears the voices' `out` (as `in`).
        if post < self.blocks.len() && self.voice_out < post { want.push(self.voice_out); }
        let mut seen = vec![false; self.blocks.len()];
        while let Some(i) = want.pop() {
            if seen[i] { continue; }
            seen[i] = true;
            let b = &self.blocks[i];
            let mut ns = vec![];
            for (_, a) in &b.inputs { expr::names(a, &mut ns); }
            // A live grain plays its record block's buffer.
            if b.kind == "grain" { if let Some(r) = b.option.strip_prefix('@') { ns.push(r.to_string()); } }
            want.extend(ns.iter().filter_map(|n| find(i >= post, n)));
        }
        let mut out: Vec<String> = self.blocks.iter().zip(&seen).filter(|(_, s)| !**s).map(|(b, _)| b.name.clone()).collect();
        out.sort();
        out
    }
    /// The program text (see the module's notes), with `values` (normalised, one per param) when given.
    pub fn program(&self, values: Option<&[f64]>) -> String {
        let pidx: BTreeMap<&str, usize> = self.params.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
        let stages = stage_names(&self.blocks, self.post);
        let name = |n: &str| if self.kind == "midi" { midi_namer(n, &pidx, &stages[0], &self.tables, &self.states) } else { namer(n, &pidx, &stages[0]) };
        let mut o = format!("TDV1\nname {}\nby {}\nversion {}\ntail {}\n", self.name, self.by, self.version, self.tail);
        if self.kind == "instrument" { o += &format!("kind instrument\nvoices {}\n", self.voices); }
        if self.kind == "midi" || self.kind == "modulator" { o += &format!("kind {}\n", self.kind); }
        for x in &self.samples { if let Some(a) = &x.audio { o += &samples::line(&x.name, a); } }
        for (n, v) in &self.tables { o += &format!("table {n} {}\n", v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(" ")); }
        for (n, v) in &self.states { o += &format!("state {n} {v}\n"); }
        for p in &self.params {
            o += &format!("param {} {} {} {} {} {} {} {}\n", p.id, p.min, p.max, p.default, if p.log { "log" } else { "lin" }, p.steps, if p.unit.is_empty() { "-" } else { &p.unit }, p.label);
            for c in &p.choices { o += &format!("choice {c}\n"); }
            if p.button { o += "button\n"; }
        }
        for (i, b) in self.blocks.iter().enumerate() {
            let stage = &stages[usize::from(i >= self.post)];
            if i == self.post { o += &format!("post {}\n", self.voice_out); }
            // A grain playing a record block's buffer names it by its place: `@<node>`.
            let option = match b.option.strip_prefix('@') { Some(r) if b.kind == "grain" => format!("@{}", stage[r]), _ => b.option.clone() };
            o += &format!("node {} {}\n", b.kind, option);
            let name = |n: &str| if self.kind == "midi" { midi_namer(n, &pidx, stage, &self.tables, &self.states) } else { namer(n, &pidx, stage) };
            for (slot, (_, a)) in b.inputs.iter().enumerate() {
                let (t, _) = expr::rpn(a, &name).expect("checked by read");
                o += &format!("in {slot} {}\n", t.join(" "));
            }
        }
        if self.output < self.blocks.len() && self.kind != "midi" { o += &format!("output {}\n", self.output); }
        for (mname, a) in &self.mods {
            let (t, _) = expr::rpn(a, &name).expect("checked by read");
            o += &format!("mod {mname} {}\n", t.join(" "));
        }
        for d in &self.displays {
            match &d.value {
                Some(a) => { let (t, _) = expr::rpn(a, &name).expect("checked by read"); o += &format!("show {} {} {} {} {}\n", d.kind, d.name, d.range.0, d.range.1, t.join(" ")); }
                None => o += &format!("show xy {} {} {}\n", d.name, pidx[d.x.as_str()], pidx[d.y.as_str()]),
            }
        }
        if let Some(v) = values { o += &format!("values {}\n", v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(" ")); }
        o += "source\n";
        o += &self.source;
        o
    }
    /// Reads its samples' audio: from files beside the device file in `dir`, else from `old` (the program a slot
    /// keeps, so a new version written without the files keeps the sounds it had). Fails naming what's missing.
    pub fn load_samples(&mut self, dir: Option<&std::path::Path>, old: Option<&str>) -> Result<(), String> {
        let kept = old.map(samples::of_program).unwrap_or_default();
        let mut total = 0;
        for x in &mut self.samples {
            let file = dir.map(|d| samples::path_in(d, &x.path)).filter(|f| f.is_file());
            x.audio = match file {
                Some(f) => Some(std::fs::read(&f).map_err(|e| format!("can't read {}: {e}", f.display())).and_then(|b| samples::read_wav(&b).map_err(|e| format!("{}: {e}", x.path)))?),
                None => kept.iter().find(|(n, _)| *n == x.name).map(|(_, a)| a.clone()),
            };
            let a = x.audio.as_ref().ok_or_else(|| format!("sample `{}`: no file {}{}", x.name, x.path, dir.map_or(String::new(), |d| if d.as_os_str().is_empty() { " beside the device file".into() } else { format!(" in {}", d.display()) })))?;
            total += a.pcm.len();
        }
        if total > samples::MAX_VALUES { return Err(format!("the samples hold {:.0} s of stereo, at most {:.0}", total as f64 / 96_000.0, samples::MAX_VALUES as f64 / 96_000.0)); }
        Ok(())
    }
    /// The bytes its buffers take at 48 kHz (twice at 96 kHz), every voice; at most MAX_MEMORY.
    pub fn memory_bytes(&self) -> f64 { memory_of(&self.blocks, self.voices, self.post) }
    /// The defaults, normalised.
    pub fn defaults(&self) -> Vec<f64> { self.params.iter().map(|p| p.norm(p.default)).collect() }
}

/// Reads and checks a device file, with its samples' audio (see `Device::load_samples`).
pub fn read_in(src: &str, dir: Option<&std::path::Path>, old: Option<&str>) -> Result<Device, String> {
    let mut d = read(src)?;
    d.load_samples(dir, old)?;
    Ok(d)
}

/// What Save to My Devices writes for a slot's program: the device file and its samples' audio.
pub fn save_program_to(dir: &std::path::Path, program: &str) -> Result<(std::path::PathBuf, &'static str), String> {
    let src = source_of(program).ok_or("no device file saved")?;
    save_to(dir, src, &samples::of_program(program))
}

/// The device file inside saved settings (what follows `source`).
pub fn source_of(program: &str) -> Option<&str> {
    let i = program.find("\nsource\n")?;
    Some(&program[i + 8..])
}
/// The normalised values in saved settings, if the engine wrote them.
pub fn values_of(program: &str) -> Option<Vec<f64>> {
    let end = program.find("\nsource\n").unwrap_or(program.len());
    program[..end].lines().find_map(|l| l.strip_prefix("values ")).map(|v| v.split_whitespace().filter_map(|x| x.parse().ok()).collect())
}

/// The file name a device is kept under in My Devices: its name, with the characters no file system takes as `-`.
pub fn file_stem(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() { "Device".into() } else { s }
}

/// Saves a device file into My Devices (`dir`) as `<name>.togeda-device`. A file there already for the same device
/// is replaced only by the same or a newer version, so a project's older copy never overwrites newer work; the
/// answer says what happened.
pub fn save_to(dir: &std::path::Path, src: &str, audio: &[(String, samples::Audio)]) -> Result<(std::path::PathBuf, &'static str), String> {
    let d = read(src)?;
    let to = dir.join(format!("{}.togeda-device", file_stem(&d.name)));
    let old = std::fs::read_to_string(&to).ok();
    if let Some(o) = old.as_deref().filter(|o| *o != src).and_then(|o| read(o).ok()) {
        if o.version > d.version {
            return Err(format!("My Devices has a newer {} (v{}, this is v{})", o.name, o.version, d.version));
        }
    }
    // Its samples go back to the paths the file names, beside it (this version is the newest, so its sounds win).
    for x in &d.samples {
        let Some((_, a)) = audio.iter().find(|(n, _)| *n == x.name) else { continue };
        let f = samples::path_in(dir, &x.path);
        if std::fs::read(&f).ok().and_then(|b| samples::read_wav(&b).ok()).as_ref() == Some(a) { continue; }
        if let Some(p) = f.parent() { std::fs::create_dir_all(p).map_err(|e| format!("can't make {}: {e}", p.display()))?; }
        std::fs::write(&f, samples::wav(a)).map_err(|e| format!("can't write {}: {e}", f.display()))?;
    }
    if old.as_deref() == Some(src) { return Ok((to, "already in My Devices")); }
    std::fs::create_dir_all(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    std::fs::write(&to, src).map_err(|e| format!("can't write {}: {e}", to.display()))?;
    Ok((to, "saved to My Devices"))
}

/// The device file with its `version` set to `v`: the parsed root key, so quoted keys and lines inside multi-line
/// strings can't fool it, with the rest of the file kept as written.
pub fn with_version(src: &str, v: i64) -> String {
    match src.parse::<toml_edit::DocumentMut>() {
        Ok(mut doc) => {
            match doc.get_mut("version").and_then(|i| i.as_value_mut()) {
                // Keep the old value's spacing and comment (`version = 1 # release`).
                Some(old) => { let decor = old.decor().clone(); *old = v.into(); *old.decor_mut() = decor; }
                None => doc["version"] = toml_edit::value(v),
            }
            doc.to_string()
        }
        Err(_) => src.to_string(), // read() reports what's wrong with it
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub const DUCK: &str = r#"name = "Ducking Delay"
version = 3
by = "Claude"
[params]
time   = { range = [10, 1000], unit = "ms", default = 375, curve = "log" }
wobble = { range = [0, 1], default = 0.2 }
duck   = { range = [0, 24], unit = "dB", default = 9 }
mode   = { choices = ["Clean", "Tape"], default = "Clean" }
[blocks]
out = { kind = "mix", dry = "in", wet = "sat * db(-duck * env)" }
lfo = { kind = "lfo", shape = "sine", rate = 0.3 }
dly = { kind = "delay", max_ms = 2000, time = "time * (1 + wobble * 0.02 * lfo)", feedback = "0.35 + 0.1 * out" }
sat = { kind = "saturate", input = "dly", drive = "mode == 1 ? 6 : 0" }
env = { kind = "follower", input = "sidechain", attack = 5, release = 120 }
"#;

    #[test]
    fn a_device_compiles_in_running_order() {
        let d = read(DUCK).unwrap();
        let order: Vec<&str> = d.blocks.iter().map(|b| b.name.as_str()).collect();
        let pos = |n: &str| order.iter().position(|x| *x == n).unwrap();
        assert!(pos("sat") > pos("dly") && pos("out") > pos("env") && pos("out") > pos("sat"));
        assert_eq!(d.output, pos("out"));
        let p = d.program(Some(&d.defaults()));
        assert!(p.starts_with("TDV1\nname Ducking Delay\nby Claude\nversion 3\ntail 4\n"));
        assert!(p.contains("param time 10 1000 375 log 0 ms Time\n"));
        assert!(p.contains("param mode 0 1 0 lin 2 - Mode\nchoice Clean\nchoice Tape\n"));
        assert_eq!(source_of(&p), Some(DUCK));
        assert_eq!(values_of(&p).unwrap().len(), 4);
    }

    #[test]
    fn feedback_through_a_delay_is_fine_but_not_elsewhere() {
        let bad = "name = \"Loop\"\n[blocks]\na = { kind = \"gain\", input = \"b\" }\nb = { kind = \"gain\", input = \"a\" }\nout = { kind = \"mix\", dry = \"b\" }\n";
        let e = read(bad).unwrap_err();
        assert!(e.contains("feed each other") && e.starts_with("line 3:"), "{e}");
    }

    #[test]
    fn mistakes_name_the_line() {
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"delya\" }\n").unwrap_err();
        assert_eq!(e, "line 3: block `out`: unknown block `delya` (did you mean `delay`?)");
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", db = \"vol\" }\n").unwrap_err();
        assert_eq!(e, "line 3: block `out`: db: unknown name `vol` (it can read out, in, sidechain, sr, beat, bpm, left, right, channel)");
        // Stereo work: the input's sides and which channel runs; a guess like `mid` says how.
        let ms = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", input = \"(left + right) / 2 + (left - right) * (1 - 2 * channel)\" }\n").unwrap();
        assert!(ms.program(None).contains("il ir + k2 / il ir - k1 k2 ch * - * +"), "{}", ms.program(None));
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", input = \"mid\" }\n").unwrap_err();
        assert!(e.contains("`left` and `right`") && e.contains("channel"), "{e}");
        // A knob named like a note's name in an effect is the knob.
        let k = read("name = \"X\"\n[params]\nnote = { range = [0, 1], default = 0.5 }\n[blocks]\nout = { kind = \"gain\", input = \"in * note\" }\n").unwrap();
        assert!(k.program(None).contains("in 0 i p0 *"), "{}", k.program(None));
        // A block named `left` from before keeps its name.
        let old = read("name = \"X\"\n[blocks]\nleft = { kind = \"gain\" }\nout = { kind = \"gain\", input = \"left\" }\n").unwrap();
        assert!(old.program(None).contains("in 0 n0"), "{}", old.program(None));
        // A block reading itself says so, and what to use.
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", input = \"in + out\" }\n").unwrap_err();
        assert!(e.contains("block `out` reads itself") && e.contains("history"), "{e}");
        let e = read("name = \"X\"\nkind = \"midi\"\n[[notes]]\npitch = \"chordz\"\n").unwrap_err();
        assert!(e.contains("pitch: unknown name `chordz` (it can read note,") && !e.contains("pitch: pitch"), "{e}");
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", speed = 2 }\n").unwrap_err();
        assert!(e.contains("`gain` has no `speed` (it takes input, db)"), "{e}");
        assert!(read("name = \"X\"\n[blocks]\nx = { kind = \"gain\" }\n").unwrap_err().contains("called `out`"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[blocks]\nout = { kind = \"gain\" }\n").unwrap_err().contains("not blocks"));
        assert!(read("format = 9\nname = \"X\"\n").unwrap_err().contains("newer Togeda"));
    }

    pub const SYNTH: &str = r#"name = "Little Synth"
kind = "instrument"
voices = 4
[params]
cutoff = { range = [100, 12000], default = 2000, unit = "Hz", curve = "log" }
[blocks]
osc = { kind = "osc", shape = "saw", freq = "freq" }
amp = { kind = "env", gate = "gate", attack = 5, release = 300 }
flt = { kind = "filter", input = "osc", cutoff = "cutoff * (0.5 + velocity)" }
out = { kind = "gain", input = "flt * amp * 0.3" }
"#;

    #[test]
    fn an_instrument_reads_its_notes_and_plays_in_voices() {
        let d = read(SYNTH).unwrap();
        assert_eq!((d.kind.as_str(), d.voices), ("instrument", 4));
        let p = d.program(None);
        assert!(p.contains("kind instrument\nvoices 4\n"), "{p}");
        assert!(p.contains(" vf") && p.contains(" vg") && p.contains(" vv"), "{p}");
        // Voice names are an instrument's only; an effect may still call a param `gate`.
        let e = read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", input = \"in * gate\" }\n").unwrap_err();
        assert!(e.contains("only in an instrument"), "{e}");
        assert!(read("name = \"X\"\n[params]\ngate = { range = [0, 1] }\n[blocks]\nout = { kind = \"gain\", input = \"in * gate\" }\n").is_ok());
        assert!(read("name = \"X\"\nkind = \"instrument\"\n[params]\ngate = { range = [0, 1] }\n[blocks]\nout = { kind = \"gain\" }\n").is_err());
        assert!(read("name = \"X\"\nvoices = 2\n[blocks]\nout = { kind = \"gain\" }\n").unwrap_err().contains("only an instrument"));
        assert!(read(&SYNTH.replace("voices = 4", "voices = 40")).is_err());
        // Voices multiply the cost: what one voice can afford, 16 may not.
        let mut heavy = "name = \"H\"\nkind = \"instrument\"\nvoices = 16\n[blocks]\nout = { kind = \"gain\", input = \"f0\" }\n".to_string();
        for i in 0..20 { heavy += &format!("f{i} = {{ kind = \"filter\", input = \"{}\", cutoff = \"freq * (1 + velocity)\" }}\n", if i == 19 { "0".into() } else { format!("f{}", i + 1) }); }
        assert!(read(&heavy).unwrap_err().contains("fewer voices"));
        assert!(read(&heavy.replace("voices = 16", "voices = 1")).is_ok());
    }

    pub const ECHO: &str = r#"name = "Up and Echo"
kind = "midi"
[params]
spread = { range = [0, 24], default = 12, step = 1 }
[[notes]]
[[notes]]
pitch = "note + spread"
velocity = "velocity * 0.7 ^ (k + 1)"
delay = "(k + 1) * 0.5"
repeat = 3
when = "rand < 0.9"
[arp]
order = "updown"
rate = 0.25
"#;

    #[test]
    fn a_modulator_passes_its_sound_and_writes_mod_outputs() {
        let src = "name = \"Wobble\"\nkind = \"modulator\"\n[params]\nrate = { range = [0.1, 10], default = 2 }\n[blocks]\nl = { kind = \"lfo\", rate = \"rate\" }\n[mods]\nwobble = \"l\"\nslow = \"sin(beat * pi / 8)\"\n";
        let d = read(src).unwrap();
        assert_eq!(d.mods.len(), 2);
        let p = d.program(None);
        assert!(p.contains("kind modulator\n") && !p.contains("\noutput "), "{p}");
        assert!(p.contains("\nmod slow ") && p.contains("\nmod wobble n0\n"), "{p}");
        assert!(read("name = \"X\"\nkind = \"modulator\"\n").unwrap_err().contains("needs `[mods]`"));
        assert!(read("name = \"X\"\nkind = \"modulator\"\n[blocks]\nout = { kind = \"gain\" }\n[mods]\na = 0\n").unwrap_err().contains("no `out`"));
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"gain\" }\n[mods]\na = \"nope\"\n").unwrap_err().contains("unknown name `nope`"));
        // An effect may have mods too: its own sound and knobs it moves elsewhere.
        let fx = read("name = \"X\"\n[blocks]\nenv = { kind = \"follower\" }\nout = { kind = \"gain\" }\n[mods]\nlevel = \"env\"\n").unwrap();
        assert!(fx.program(None).contains("\noutput "));
        assert!(read("name = \"X\"\nkind = \"instrument\"\n[blocks]\nout = { kind = \"osc\" }\n[mods]\na = 0\n").is_err());
    }

    #[test]
    fn a_seq_reads_as_steps_with_their_notes_velocity_chance_and_length() {
        let d = read("name = \"X\"\nkind = \"midi\"\n[params]\nroot = { range = [24, 72], default = 36, step = 1 }\n[tables]\nnotes = [0, 3, 7, 10]\n\
            [seq]\nrate = 0.25\nsteps = 4\npitch = \"root + notes[step]\"\nvelocity = \"step == 0 ? 1 : 0.5\"\nwhen = \"step != 3 || rand < 0.5\"\nlength = \"step == 2 ? 2 : 0\"\n").unwrap();
        let s = d.seq_steps(&|_| None).unwrap();
        assert_eq!(s.iter().map(|x| x.pitch).collect::<Vec<_>>(), [36.0, 39.0, 43.0, 46.0]);
        assert_eq!(s.iter().map(|x| x.velocity).collect::<Vec<_>>(), [1.0, 0.5, 0.5, 0.5]);
        assert_eq!(s.iter().map(|x| x.chance).collect::<Vec<_>>(), [1.0, 1.0, 1.0, 0.5]);
        assert_eq!(s[2].length, 2.0);
        // A knob turned moves the notes; no [seq], no steps; an [arp] says its order.
        assert_eq!(d.seq_steps(&|n| (n == "root").then_some(48.0)).unwrap()[0].pitch, 48.0);
        assert!(read(ECHO).unwrap().seq_steps(&|_| None).is_none());
        assert_eq!(read(ECHO).unwrap().arp_order(), Some("updown"));
    }

    #[test]
    fn a_midi_device_turns_each_note_into_rules() {
        let d = read(ECHO).unwrap();
        assert_eq!(d.kind, "midi");
        let p = d.program(None);
        assert!(p.contains("kind midi\n") && p.contains("node rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nnode rule 3\n"), "{p}");
        assert!(p.contains("node arp updown\nin 0 k0.25\nin 1 k1\nin 2 k0.5\n") && !p.contains("\noutput "), "{p}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n").unwrap_err().contains("at least one"));
        // An arp needs no rule of its own: the notes go through as played.
        let arp = read("name = \"X\"\nkind = \"midi\"\n[arp]\norder = \"up\"\n").unwrap().program(None);
        assert!(arp.contains("node rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nnode arp up\n"), "{arp}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\npitch = \"freq\"\n").unwrap_err().contains("unknown name `freq`"));
        // A rule's own length in beats: a strum's notes ring on together, past the played one.
        let strum = read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nlength = 2\n").unwrap();
        assert!(strum.program(None).contains("in 4 k2\n"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nsize = 2\n").unwrap_err().contains("no `size`"));
        // A rule on the key's release, and one whose notes stop with the key (DEV-12: rule options `r`, `h`).
        let rel = read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nrepeat = 16\nhold = true\n[[notes]]\non = \"release\"\npitch = \"note + 12\"\n").unwrap().program(None);
        assert!(rel.contains("node rule 16h\n") && rel.contains("node rule 1r\n"), "{rel}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\non = \"lift\"\n").unwrap_err().contains("\"press\" (the default) or \"release\""));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nhold = true\n[arp]\n").unwrap_err().contains("are timed steps"));
        // Rules read [tables] as name[i]; a [seq] steps on the transport through them (DEV-12).
        let seq = read("name = \"X\"\nkind = \"midi\"\n[params]\nrun = { choices = [\"Off\", \"On\"], default = \"On\" }\n[tables]\nnotes = [0, 3, 7]\ngates = [1, 0, 1]\n\
            [seq]\nrate = 0.5\nsteps = 3\npitch = \"36 + notes[step]\"\nwhen = \"run == 1 && gates[step] > 0\"\n[[notes]]\npitch = \"note + notes[k]\"\nrepeat = 2\n").unwrap();
        let sp = seq.program(None);
        assert!(sp.contains("table notes 0 3 7\ntable gates 1 0 1\n"), "{sp}");
        assert!(sp.contains("node rule 2\nin 0 vn vk t0 +\n") && sp.contains("node seq -\nin 0 k0.5\nin 1 k3\nin 2 k36 vt t0 +\nin 3 vv\nin 4 k0\nin 5 p0 k1 == vt t1 k0 > and\n"), "{sp}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n[seq]\npitch = \"notes[step]\"\n").unwrap_err().contains("no table `notes`"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[tables]\nt = [1]\n[[notes]]\npitch = \"t\"\n").unwrap_err().contains("read it as t[i]"));
        // Memory between notes: [state] values rules and the seq read, and a rule's `set` writes after each note it
        // makes (`pitch` there is the note it made).
        let mem = read("name = \"X\"\nkind = \"midi\"\n[state]\nlast = 60\ncount = 0\n[[notes]]\npitch = \"note + (note < last ? 12 : 0)\"\nwhen = \"count < 8\"\nset = { last = \"pitch\", count = \"count + 1\" }\n").unwrap();
        let mp = mem.program(None);
        assert!(mp.contains("state last 60\nstate count 0\n") && mp.contains("node rule 1=0,1\n") && mp.contains("in 5 vm\nin 6 x1 k1 +\n") && mp.contains("in 0 vn vn x0 < k12 k0 sel +\n"), "{mp}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nset = { last = \"pitch\" }\n").unwrap_err().contains("no state `last`"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[state]\nlast = 60\n[[notes]]\npitch = \"pitch\"\n").unwrap_err().contains("unknown name `pitch`"), "pitch is the made note's only in set");
        assert!(read("name = \"X\"\n[state]\nlast = 60\n[blocks]\nout = { kind = \"gain\" }\n").unwrap_err().contains("MIDI device's"));
        // A rule reads the seq's step (the arp's, or 0 with neither).
        let st = read("name = \"X\"\nkind = \"midi\"\n[[notes]]\npitch = \"note + (step == 2 ? 12 : 0)\"\n[seq]\npitch = \"48 + step\"\n").unwrap().program(None);
        assert!(st.contains("in 0 vn vt k2 == k12 k0 sel +\n") && st.contains("in 2 k48 vt +\n"), "{st}");
        assert!(read("name = \"X\"\nkind = \"midi\"\n[seq]\n[arp]\n").unwrap_err().contains("not both"));
        assert!(read("name = \"X\"\n[tables]\nt = [1]\n[blocks]\nout = { kind = \"gain\", input = \"in * t[0]\" }\n").unwrap_err().contains("a `table` block steps through it"));
        // Up to 64 repeats a rule, 256 notes of one played note in all.
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nrepeat = 64\n").unwrap().program(None).contains("node rule 64\n"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\nrepeat = 65\n").unwrap_err().contains("from 1 to 64"));
        let five = "[[notes]]\nrepeat = 64\n".repeat(5);
        assert!(read(&format!("name = \"X\"\nkind = \"midi\"\n{five}")).unwrap_err().contains("more than 256"));
        assert!(read("name = \"X\"\nkind = \"midi\"\n[[notes]]\n[arp]\norder = \"sideways\"\n").unwrap_err().contains("order is one of"));
        assert!(read("name = \"X\"\n[[notes]]\n[blocks]\nout = { kind = \"gain\" }\n").unwrap_err().contains("MIDI device's"));
    }

    const POST: &str = "name = \"Pad\"\nkind = \"instrument\"\nvoices = 8\n[params]\nmix = { range = [0, 1], default = 0.3 }\n\
[blocks]\nosc = { kind = \"osc\", freq = \"freq\" }\namp = { kind = \"env\", gate = \"gate\" }\nout = { kind = \"gain\", input = \"osc * amp * 0.1\" }\n\
[post]\nsq = { kind = \"compress\", input = \"in\" }\nverb = { kind = \"delay\", max_ms = 2000, input = \"sq\", time = 300, feedback = 0.5 }\n\
out = { kind = \"mix\", dry = \"sq\", wet = \"verb * mix + voices_out * 0\" }\n";

    #[test]
    fn an_instrument_s_post_stage_runs_once_on_the_voices_sum() {
        let d = read(POST).unwrap();
        assert_eq!((d.post, d.voice_out, d.output, d.blocks.len()), (3, 2, 5, 6));
        let p = d.program(None);
        // Voice nodes, then `post <voices' out>`, then the post nodes reading the sum as `i`; the output is a post node.
        assert!(p.contains("node gain -\nin 0 n0 n1 * k0.1 *\nin 1 k0\npost 2\nnode compress -\nin 0 i\n"), "{p}");
        assert!(p.contains("node mix -\nin 0 n3\nin 1 n4 p0 * i k0 * +\noutput 5\n"), "{p}");
        // CPU: the voice's blocks count once a voice, the post stage's once.
        let flat = read(&POST.replace("[post]\nsq", "sq").replace("out = { kind = \"gain\", input = \"osc * amp * 0.1\" }\n", "dry = { kind = \"gain\", input = \"osc * amp * 0.1\" }\n")
            .replace("\"in\" }\nverb", "\"dry\" }\nverb").replace("voices_out", "dry")).unwrap();
        let voice = read(&POST[..POST.find("[post]").unwrap()].replace("voices = 8", "voices = 1")).unwrap().cost_ns;
        let post = read(&format!("name = \"Fx\"\n[params]\nmix = {{ range = [0, 1] }}\n[blocks]\n{}", &POST[POST.find("[post]").unwrap() + 7..].replace("voices_out", "in"))).unwrap().cost_ns;
        // (A device's fixed work each sample, FIXED_NS, counts once.)
        assert!((d.cost_ns - (8.0 * (voice - FIXED_NS) + post)).abs() < 1e-6, "{} = 8 × ({voice} - {FIXED_NS}) + {post}", d.cost_ns);
        assert!(d.cost_ns < flat.cost_ns * 0.7, "post {} vs per voice {}", d.cost_ns, flat.cost_ns);
        // Mistakes: a post stage in an effect, without `out`, reading a voice's name or block, a voice reading a post block.
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"gain\" }\n[post]\nout = { kind = \"gain\" }\n").unwrap_err().contains("instrument's"));
        assert!(read(&POST.replace("out = { kind = \"mix\"", "fin = { kind = \"mix\"")).unwrap_err().contains("needs a block called `out`"));
        assert!(read(&POST.replace("input = \"in\" }\nverb", "input = \"in * gate\" }\nverb")).unwrap_err().contains("is a voice's"));
        assert!(read(&POST.replace("input = \"in\" }\nverb", "input = \"osc\" }\nverb")).unwrap_err().contains("voice's block"));
        assert!(read(&POST.replace("osc * amp * 0.1", "osc * amp * sq")).unwrap_err().contains("`[post]` block"));
        assert!(read(&POST.replace("[post]\nsq", "[post]\nosc")).unwrap_err().contains("same name"));
        assert!(read(&POST.replace("osc * amp * 0.1", "voices_out")).unwrap_err().contains("unknown name `voices_out`"));
        // Its tail counts the post stage's delay.
        assert!(d.tail >= 4.0);
    }

    #[test]
    fn a_grain_plays_a_record_block_s_buffer_live() {
        let src = "name = \"Cloud\"\n[blocks]\nbuf = { kind = \"record\", seconds = 4, input = \"in\", rec = 1 }\n\
                   g = { kind = \"grain\", source = \"buf\", pos = 0.2, size = 90, density = 60 }\nout = { kind = \"mix\", dry = \"in\", wet = \"g\" }\n";
        let d = read(src).unwrap();
        let p = d.program(None);
        // No sample needed: the grain names its record by its place, and runs after it.
        assert!(p.contains("node record 4\nin 0 i\nin 1 k1\n") && p.contains("node grain @0\nin 0 k0.2\nin 1 k90\nin 2 k60\n"), "{p}");
        assert!(read(&src.replace("source = \"buf\"", "source = \"out\"")).unwrap_err().contains("isn't a record block"));
        assert!(read(&src.replace("source = \"buf\"", "source = \"nope\"")).unwrap_err().contains("isn't a record block"));
        assert!(read(&src.replace("source = \"buf\"", "source = 3")).unwrap_err().contains("record block's name"));
        assert!(read(&src.replace("[blocks]", "[samples]\nx = \"x.wav\"\n[blocks]").replace("source = \"buf\"", "source = \"buf\", sample = \"x\"")).unwrap_err().contains("not both"));
        // A grain without a source still needs a sample.
        assert!(read(&src.replace("source = \"buf\", ", "")).unwrap_err().contains("needs a sample"));
        // In an instrument's post stage it reads a post record; a voice's record is out of its reach.
        let inst = "name = \"I\"\nkind = \"instrument\"\n[blocks]\nout = { kind = \"osc\", freq = \"freq\" }\n[post]\n\
                    buf = { kind = \"record\", input = \"in\", rec = 1 }\ng = { kind = \"grain\", source = \"buf\" }\nout = { kind = \"gain\", input = \"g\" }\n";
        let i = read(inst).unwrap().program(None);
        assert!(i.contains("post 0\nnode record 4\n") && i.contains("node grain @1\n"), "{i}");
        let across = inst.replace("[blocks]\nout = { kind = \"osc\", freq = \"freq\" }", "[blocks]\nvb = { kind = \"record\", input = \"in\", rec = 1 }\nout = { kind = \"osc\", freq = \"freq + vb * 0\" }").replace("source = \"buf\"", "source = \"vb\"");
        assert!(read(&across).unwrap_err().contains("it is a voice's"), "{}", read(&across).unwrap_err());
    }

    #[test]
    fn too_heavy_devices_are_refused() {
        let mut s = "name = \"Heavy\"\n[blocks]\nout = { kind = \"gain\", input = \"f0\" }\n".to_string();
        for i in 0..60 { s += &format!("f{i} = {{ kind = \"filter\", input = \"{}\", cutoff = \"1000 + in * 500\" }}\n", if i == 59 { "in".into() } else { format!("f{}", i + 1) }); }
        assert!(read(&s).unwrap_err().contains("too heavy"));
    }

    #[test]
    fn params_map_both_ways() {
        let d = read(DUCK).unwrap();
        let t = &d.params[0];
        assert!((t.plain(t.norm(375.0)) - 375.0).abs() < 1e-9);
        assert_eq!(t.text(375.0), "375 ms");
        assert_eq!(d.params[3].text(1.0), "Tape");
    }

    #[test]
    fn version_is_written_in() {
        assert_eq!(with_version("name = \"A\"\nversion = 2\n", 3), "name = \"A\"\nversion = 3\n");
        assert_eq!(with_version("version = 1 # release\nname = \"A\"\n", 2), "version = 2 # release\nname = \"A\"\n");
        assert_eq!(read(&with_version("name = \"A\"\n[blocks]\nout = { kind = \"gain\" }\n", 2)).unwrap().version, 2);
        assert_eq!(read(&with_version("\"version\" = 1\nname = \"A\"\n[blocks]\nout = { kind = \"gain\" }\n", 2)).unwrap().version, 2);
        let tricky = "name = \"\"\"A\nversion = 1\n\"\"\"\n[blocks]\nout = { kind = \"gain\" }\n";
        let d = read(&with_version(tricky, 2)).unwrap();
        assert_eq!((d.version, d.name.as_str()), (2, "A version = 1 "), "the line inside the name is left alone");
        let multi = "name = \"\"\"A\nB\"\"\"\n[blocks]\nout = { kind = \"gain\" }\n";
        assert_eq!(read(&with_version(multi, 4)).unwrap().version, 4);
    }
    #[test]
    fn a_file_past_the_vms_limits_or_with_bad_numbers_is_refused_by_read() {
        let dev = |blocks: &str| format!("name = \"X\"\n[params]\nmix = {{ range = [0, 1] }}\n[blocks]\n{blocks}\n");
        let nested = (0..33).map(|_| "(in+").collect::<String>() + "in" + &")".repeat(33);
        let e = read(&dev(&format!("out = {{ kind = \"gain\", input = \"{nested}\" }}"))).unwrap_err();
        assert!(e.contains("block `out`: input"), "{e}");
        let flat = vec!["in"; 140].join("+");
        let e = read(&dev(&format!("out = {{ kind = \"gain\", input = \"{flat}\" }}"))).unwrap_err();
        assert!(e.contains("too long") || e.contains("too heavy"), "{e}");
        let pow = vec!["2"; 300].join("^");
        assert!(read(&dev(&format!("out = {{ kind = \"gain\", input = \"{pow}\" }}"))).is_err());
        assert!(read(&dev("out = { kind = \"gain\", input = \"in * 1e400\" }")).is_err());
        let bad_default = "name = \"X\"\n[params]\nm = { choices = [\"A\", \"B\"], default = 1.6 }\n[blocks]\nout = { kind = \"gain\" }\n";
        assert!(read(bad_default).is_err(), "1.6 rounds to 2, past the last choice");
        let tiny_step = "name = \"X\"\n[params]\nm = { range = [0, 1], step = 1e-30 }\n[blocks]\nout = { kind = \"gain\" }\n";
        assert_eq!(read(tiny_step).unwrap().params[0].steps, 0);
        assert!(read("name = \"X\"\nversion = 2147483648\n[blocks]\nout = { kind = \"gain\" }\n").is_err());
        assert!(read("name = \"X\"\nkind = true\n[blocks]\nout = { kind = \"gain\" }\n").is_err());
        assert!(read("name = \"X\"\n[params]\nm = { range = [0, 1] }\n[groups]\ng = [\"m\", 7]\n[blocks]\nout = { kind = \"gain\" }\n").is_err());
    }

    #[test]
    fn saving_to_my_devices_never_replaces_a_newer_version() {
        let dir = std::env::temp_dir().join(format!("togeda-device-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let v = |n: i64| format!("name = \"Wide/Bus\"\nversion = {n}\n[blocks]\nout = {{ kind = \"gain\" }}\n");
        let (p, said) = save_to(&dir, &v(2), &[]).unwrap();
        assert_eq!((p.file_name().unwrap().to_str().unwrap(), said), ("Wide-Bus.togeda-device", "saved to My Devices"));
        assert_eq!(save_to(&dir, &v(2), &[]).unwrap().1, "already in My Devices");
        assert!(save_to(&dir, &v(1), &[]).unwrap_err().contains("newer"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), v(2));
        assert_eq!(save_to(&dir, &v(3), &[]).unwrap().1, "saved to My Devices");
        assert_eq!(file_stem("..hidden"), "hidden");
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn wav24(rate: u32, ch: u16, v: &[f64]) -> Vec<u8> {
        let mut o = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        o.extend(16u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(ch.to_le_bytes()); o.extend(rate.to_le_bytes());
        o.extend((rate * ch as u32 * 3).to_le_bytes()); o.extend((ch * 3).to_le_bytes()); o.extend(24u16.to_le_bytes());
        o.extend(b"LIST"); o.extend(3u32.to_le_bytes()); o.extend(b"abc\0"); // an odd chunk, padded
        o.extend(b"data"); o.extend(((v.len() * 3) as u32).to_le_bytes());
        for x in v { o.extend(&((x * 8_388_607.0) as i32).to_le_bytes()[..3]); }
        o
    }

    #[test]
    fn samples_are_read_from_beside_the_file_kept_in_the_program_and_written_back() {
        let dir = std::env::temp_dir().join(format!("togeda-device-samples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("kit")).unwrap();
        std::fs::write(dir.join("kit/hit.wav"), wav24(44_100, 2, &[0.5, -0.5, 0.25, -0.25, 1.0, -1.0])).unwrap();
        let src = "name = \"Hit\"\nkind = \"instrument\"\n[samples]\nhit = \"kit/hit.wav\"\n[blocks]\np = { kind = \"sample\", trig = \"gate\" }\nout = { kind = \"gain\", input = \"p\" }\n";
        // The sample block takes the first sample when none is named.
        assert_eq!(read(src).unwrap().blocks.iter().find(|b| b.kind == "sample").unwrap().option, "hit");
        let d = read_in(src, Some(&dir), None).unwrap();
        let a = d.samples[0].audio.clone().unwrap();
        assert_eq!((a.rate, a.channels, a.frames()), (44_100, 2, 3));
        assert_eq!(a.pcm, vec![16384, -16384, 8192, -8192, 32767, -32768]);
        let prog = d.program(None);
        assert!(prog.contains("\nsample hit 44100 2 "));
        assert_eq!(samples::of_program(&prog), vec![("hit".to_string(), a.clone())]);
        // A new version written without the files keeps the sounds the slot had; with neither, it says what's missing.
        assert_eq!(read_in(src, None, Some(&prog)).unwrap().samples[0].audio, Some(a.clone()));
        assert!(read_in(src, None, None).unwrap_err().contains("no file kit/hit.wav"));
        // Save to My Devices writes the audio back beside the file, as 16-bit WAV.
        let lib = dir.join("lib");
        save_program_to(&lib, &prog).unwrap();
        assert_eq!(samples::read_wav(&std::fs::read(lib.join("kit/hit.wav")).unwrap()).unwrap(), a);
        assert_eq!(std::fs::read_to_string(lib.join("Hit.togeda-device")).unwrap(), src);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_samples_are_refused() {
        let bad = |s: &str| read(&format!("name = \"X\"\n{s}\n[blocks]\nout = {{ kind = \"gain\" }}\n")).unwrap_err();
        assert!(bad("[samples]\na = \"../a.wav\"").contains("next to the device file"));
        assert!(bad("[samples]\na = \"/etc/a.wav\"").contains("next to the device file"));
        assert!(bad("[samples]\na = \"a.mp3\"").contains("next to the device file"));
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"grain\" }\n").unwrap_err().contains("needs a sample"));
        assert!(read("name = \"X\"\n[samples]\na = \"a.wav\"\n[blocks]\nout = { kind = \"grain\", sample = \"b\" }\n").unwrap_err().contains("no sample `b`"));
        assert!(samples::read_wav(b"RIFF\0\0\0\0WAVE").unwrap_err().contains("fmt"));
        let mut six = wav24(48_000, 2, &[0.0; 4]);
        six[22] = 6; // channels
        assert!(samples::read_wav(&six).unwrap_err().contains("6 channels"));
        assert_eq!(samples::unb64(&samples::b64(b"togeda")).unwrap(), b"togeda");
    }

    #[test]
    fn the_new_sources_check_their_inputs() {
        let ok = |b: &str| read(&format!("name = \"X\"\n[blocks]\nout = {b}\n")).map(|_| ()).map_err(|e| e);
        ok("{ kind = \"noise\", color = \"pink\" }").unwrap();
        ok("{ kind = \"fm\", ratio = 2, index = 3, feedback = 0.2 }").unwrap();
        ok("{ kind = \"pluck\", trig = \"i\" }\ni = { kind = \"impulse\", rate = 2 }").unwrap();
        ok("{ kind = \"resonator\", input = \"i\", freq = 880 }\ni = { kind = \"impulse\", rate = 1 }").unwrap();
        assert!(ok("{ kind = \"noise\", color = \"grey\" }").unwrap_err().contains("white, pink"));
    }
    #[test]
    fn the_shaping_blocks_compile_and_mpe_names_are_an_instrument_s() {
        let src = "name = \"Pad\"\nkind = \"instrument\"\n[blocks]\nu = { kind = \"unison\", freq = \"freq\", voices = 7 }\n\
            h = { kind = \"harmonia\", shape = \"sine\", freq = \"freq * (1 + slide * 0.01)\" }\nm = { kind = \"morph\", freq = \"freq\", pos = \"pressure\" }\n\
            o = { kind = \"osc\", freq = \"freq\", sync = \"freq / 2\", drift = 0.5 }\nc = { kind = \"chaos\", type = \"logistic\" }\n\
            e = { kind = \"stages\", gate = \"gate\", loop = 1 }\nr = { kind = \"ringmod\", input = \"u + h + m + o\", freq = \"200 + c * 50\" }\n\
            f = { kind = \"freqshift\", input = \"r\" }\nout = { kind = \"crush\", input = \"f * e\", bits = 6 }\n";
        let p = read(src).unwrap().program(None);
        assert!(p.contains(" vp") && p.contains(" vs") && p.contains("node chaos logistic") && p.contains("node unison saw"), "{p}");
        // An osc writes its five inputs; an effect can't read a note's pressure.
        let osc = p.lines().skip_while(|l| !l.starts_with("node osc")).take(6).filter(|l| l.starts_with("in ")).count();
        assert_eq!(osc, 5);
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", db = \"pressure\" }\n").unwrap_err().contains("only in an instrument"));
    }
    #[test]
    fn tables_go_into_the_program_and_record_takes_seconds() {
        let src = "name = \"Seq\"\n[tables]\nseq = [0, 3, 7, 10.5]\n[blocks]\nt = { kind = \"table\", glide = 0.2 }\nr = { kind = \"record\", seconds = 0.5, rec = \"t > 5\" }\nout = { kind = \"gain\", input = \"r\" }\n";
        let d = read(src).unwrap();
        assert_eq!(d.tables, vec![("seq".to_string(), vec![0.0, 3.0, 7.0, 10.5])]);
        let p = d.program(None);
        assert!(p.contains("\ntable seq 0 3 7 10.5\n") && p.contains("node table seq") && p.contains("node record 0.5"), "{p}");
        let bad = |t: &str| read(&format!("name = \"X\"\n{t}\n[blocks]\nout = {{ kind = \"table\" }}\n")).unwrap_err();
        assert!(bad("").contains("needs a table"));
        assert!(bad("[tables]\nseq = []").contains("1 to 256"));
        assert!(bad("[tables]\nseq = [1, \"a\"]").contains("numbers only"));
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"record\", seconds = 160 }\n").unwrap_err().contains("0.1 to 120"));
    }
    #[test]
    fn history_counter_voices_and_modulators_hearing_notes() {
        // Feedback through history is fine; a voice's index and the voice count compile to their own names.
        let lp = read("name = \"LP\"\n[blocks]\nh = { kind = \"history\", input = \"out\" }\nout = { kind = \"mix\", dry = \"in * 0.1\", wet = \"h * 0.9\" }\n").unwrap();
        assert_eq!(lp.blocks.iter().map(|b| b.kind.as_str()).collect::<Vec<_>>(), ["history", "mix"]);
        let v = read("name = \"V\"\nkind = \"instrument\"\n[blocks]\nout = { kind = \"osc\", freq = \"freq * (1 + voice / voices * 0.01) + cc(1)\" }\n").unwrap().program(None);
        assert!(v.contains(" vi ") && v.contains(" vc ") && v.contains(" cc "), "{v}");
        let m = read("name = \"H\"\nkind = \"modulator\"\n[blocks]\ne = { kind = \"env\", gate = \"gate\" }\n[mods]\nheld = \"e * velocity\"\nwheel = \"cc(1)\"\n").unwrap().program(None);
        assert!(m.contains(" vg") && m.contains("mod held") && m.contains("k1 cc"), "{m}");
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"gain\", db = \"cc(1)\" }\n").unwrap_err().contains("only in an instrument or a modulator"));
        assert!(read("name = \"X\"\nkind = \"modulator\"\n[mods]\na = \"voice\"\n").is_err());
        assert!(read("name = \"X\"\n[blocks]\na = { kind = \"gain\", input = \"out\" }\nout = { kind = \"gain\", input = \"a\" }\n").unwrap_err().contains("no delay or history"));
    }
    #[test]
    fn a_choice_knob_takes_up_to_64_choices() {
        let names: Vec<String> = (0..64).map(|i| format!("\"{}/{} T\"", 1, i + 1)).collect();
        let src = |n: usize| format!("name = \"X\"\n[params]\nrate = {{ choices = [{}] }}\n[blocks]\nout = {{ kind = \"gain\", db = \"rate\" }}\n", names[..n].join(", "));
        let d = read(&src(64)).unwrap();
        assert_eq!((d.params[0].steps, d.params[0].max), (64, 63.0));
        assert_eq!(d.params[0].text(63.0), "1/64 T");
        assert_eq!(d.program(None).matches("\nchoice ").count(), 64);
        let mut more = names.clone();
        more.push("\"one more\"".into());
        let e = read(&format!("name = \"X\"\n[params]\nrate = {{ choices = [{}] }}\n[blocks]\nout = {{ kind = \"gain\", db = \"rate\" }}\n", more.join(", "))).unwrap_err();
        assert!(e.contains("2 to 64 choices"), "{e}");
        // Names with a slash read apart in a list.
        assert_eq!(choices_text(&["Free".into(), "Sync".into()]), "Free/Sync");
        assert_eq!(choices_text(&["1/4".into(), "1/8".into(), "1/16 T".into()]), "1/4 | 1/8 | 1/16 T");
        let many: Vec<String> = (1..=40).map(|i| format!("S{i}")).collect();
        assert_eq!(choices_text(&many), "S1/S2/S3/S4/S5/S6/…/S40 (40 choices)");
    }
    #[test]
    fn a_button_is_a_two_step_knob_held_at_1_and_its_card_knows() {
        let d = read("name = \"X\"\n[params]\nfire = { button = true, label = \"Fire!\" }\n[blocks]\nr = { kind = \"record\", rec = \"fire\" }\nout = { kind = \"gain\", input = \"r\" }\n").unwrap();
        let p = &d.params[0];
        assert_eq!((p.button, p.steps, p.min, p.max, p.default, p.label.as_str()), (true, 2, 0.0, 1.0, 0.0, "Fire!"));
        assert_eq!((p.text(1.0).as_str(), p.text(0.0).as_str()), ("On", "Off"));
        assert!(d.program(None).contains("param fire 0 1 0 lin 2 - Fire!\nbutton\n"), "{}", d.program(None));
        assert!(look_params(&d.params, &[])[0].button);
        let bad = |x: &str| read(&format!("name = \"X\"\n[params]\nfire = {x}\n[blocks]\nout = {{ kind = \"gain\", db = \"fire\" }}\n")).unwrap_err();
        assert!(bad("{ button = true, range = [0, 2] }").contains("a button has only a label"));
        assert!(bad("{ button = 1 }").contains("button = true"));
    }
    #[test]
    fn long_delays_and_records_fit_under_the_memory_cap() {
        let d = read("name = \"X\"\n[blocks]\nd = { kind = \"delay\", max_ms = 20000, time = 15000 }\nr = { kind = \"record\", seconds = 120, input = \"d\" }\nout = { kind = \"gain\", input = \"r\" }\n").unwrap();
        // 20 s and 120 s of stereo floats at 48 kHz: 7.7 + 46.1 MB.
        assert!((d.memory_bytes() / 1e6 - 53.76).abs() < 0.05, "{}", d.memory_bytes());
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"delay\", max_ms = 20001 }\n").unwrap_err().contains("1 to 20000"));
        assert!(read("name = \"X\"\n[blocks]\nout = { kind = \"record\", seconds = 121 }\n").unwrap_err().contains("0.1 to 120"));
        let e = read("name = \"X\"\nkind = \"instrument\"\nvoices = 2\n[blocks]\nr = { kind = \"record\", seconds = 120, rec = \"gate\" }\nout = { kind = \"gain\", input = \"r\" }\n").unwrap_err();
        assert!(e.contains("92 MB of buffers") && e.contains("at most 64"), "{e}");
        // In an instrument's post stage a record is kept once, not once a voice.
        let post = read("name = \"X\"\nkind = \"instrument\"\nvoices = 16\n[blocks]\nout = { kind = \"osc\", freq = \"freq\" }\n[post]\nr = { kind = \"record\", seconds = 120, rec = 1 }\nout = { kind = \"gain\", input = \"r\" }\n").unwrap();
        assert!((post.memory_bytes() / 1e6 - 46.08).abs() < 0.05, "{}", post.memory_bytes());
    }
    #[test]
    fn defs_are_named_parts_inlined_where_they_are_read() {
        // In an effect's blocks and mods, and a def may read another.
        let d = read("name = \"X\"\n[params]\nk = { range = [0, 1] }\n[defs]\nhalf = \"k / 2\"\nwob = \"lfo1 * half\"\n[blocks]\nlfo1 = { kind = \"lfo\" }\nout = { kind = \"gain\", input = \"in * (1 + wob)\" }\n").unwrap();
        let p = d.program(None);
        assert!(p.contains("in 0 i k1 n0 p0 k2 / * + *\n"), "{p}");
        // In a MIDI device's rules and seq, reading states and step.
        let m = read("name = \"M\"\nkind = \"midi\"\n[state]\nlast = 60\n[defs]\nup = \"note > last ? 12 : 0\"\n[[notes]]\npitch = \"note + up\"\nset = { last = \"pitch\" }\n").unwrap();
        assert!(m.program(None).contains("in 0 vn vn x0 > k12 k0 sel +\n"), "{}", m.program(None));
        // Each use counts toward the 256 parts: a 100-part def read three times is too long.
        let big = (0..50).map(|i| format!("{i}")).collect::<Vec<_>>().join(" + ");
        let e = read(&format!("name = \"X\"\n[defs]\nbig = \"{big}\"\n[blocks]\nout = {{ kind = \"gain\", input = \"in * (big + big + big)\" }}\n")).unwrap_err();
        assert!(e.contains("too long"), "{e}");
        assert!(read("name = \"X\"\n[defs]\na = \"b + 1\"\nb = \"a * 2\"\n[blocks]\nout = { kind = \"gain\", input = \"in * a\" }\n").unwrap_err().contains("reads itself"));
        assert!(read("name = \"X\"\n[defs]\nw = \"1\"\n[blocks]\nw = { kind = \"lfo\" }\nout = { kind = \"gain\", input = \"in * w\" }\n").unwrap_err().contains("a def has the same name"));
        assert!(read("name = \"X\"\n[params]\nk = { range = [0, 1] }\n[defs]\nk = \"1\"\n[blocks]\nout = { kind = \"gain\" }\n").unwrap_err().contains("names are"));
    }
    #[test]
    fn a_block_nothing_reads_is_named() {
        let d = read("name = \"X\"\n[blocks]\nlfo = { kind = \"lfo\" }\nspare = { kind = \"filter\", input = \"in * feed\" }\nfeed = { kind = \"lfo\" }\nh = { kind = \"history\", input = \"out\" }\nenv = { kind = \"follower\" }\nout = { kind = \"gain\", input = \"in * lfo\" }\n[mods]\nlevel = \"env\"\n").unwrap();
        assert_eq!(d.unused_blocks(), ["feed", "h", "spare"].map(String::from).to_vec(), "a block read only by an unread one, and a history nothing reads");
        let m = read("name = \"M\"\nkind = \"modulator\"\n[blocks]\na = { kind = \"lfo\" }\nb = { kind = \"lfo\" }\n[mods]\nx = \"a\"\n[display]\nm = { kind = \"meter\", value = \"b\" }\n").unwrap();
        assert!(m.unused_blocks().is_empty());
        // An instrument's voices feed its post stage; a live grain plays its record.
        let p = read("name = \"P\"\nkind = \"instrument\"\n[blocks]\nout = { kind = \"osc\", freq = \"freq\" }\nidle = { kind = \"lfo\" }\n[post]\nr = { kind = \"record\", seconds = 2, rec = 1 }\ng = { kind = \"grain\", source = \"r\" }\nout = { kind = \"mix\", dry = \"in\", wet = \"g\" }\n").unwrap();
        assert_eq!(p.unused_blocks(), vec!["idle".to_string()]);
        // A 20 s tap is heard out, past the 10 s tail.
        let tap = read("name = \"T\"\n[blocks]\nout = { kind = \"delay\", max_ms = 20000, time = 20000 }\n").unwrap();
        assert_eq!((tap.tail, tap.listen_seconds()), (10.0, 22.0));
        // A MIDI device's rules, arp and seq are what it plays: never unread.
        let q = read("name = \"Q\"\nkind = \"midi\"\n[[notes]]\n[[notes]]\npitch = \"note + 7\"\n[seq]\n").unwrap();
        assert!(q.unused_blocks().is_empty(), "{:?}", q.unused_blocks());
        let a = read("name = \"A\"\nkind = \"midi\"\n[arp]\n").unwrap();
        assert!(a.unused_blocks().is_empty(), "{:?}", a.unused_blocks());
    }
    #[test]
    fn many_oscillators_cost_what_they_measure() {
        // Loop 2's additive instrument: 10 sines a voice, 6 voices, measured 17-23 % with all voices sounding (the
        // estimate said 11.6). An oscillator costs about what a filter does (togeda-render device, 2026-12-03).
        let parts: String = (1..=10).map(|k| format!("p{k} = {{ kind = \"osc\", shape = \"sine\", freq = \"min(freq * {k}, 20000)\" }}\n")).collect();
        let sum: Vec<String> = (1..=10).map(|k| format!("p{k}")).collect();
        let d = read(&format!("name = \"A\"\nkind = \"instrument\"\nvoices = 6\n[blocks]\namp = {{ kind = \"env\", gate = \"gate\" }}\n{parts}out = {{ kind = \"gain\", input = \"({}) * amp * 0.05\" }}\n", sum.join(" + "))).unwrap();
        let pct = d.cost_ns / BUDGET_NS * 5.0;
        assert!(pct > 8.5, "{pct}");
        let one = read("name = \"O\"\n[blocks]\no = { kind = \"osc\", freq = 220 }\nout = { kind = \"gain\", input = \"in + o\" }\n").unwrap().cost_ns;
        let flt = read("name = \"F\"\n[blocks]\no = { kind = \"filter\", cutoff = 220 }\nout = { kind = \"gain\", input = \"in + o\" }\n").unwrap().cost_ns;
        assert!(one >= flt, "an osc {one} ns, a filter {flt} ns");
    }
    #[test]
    fn knob_only_maths_is_charged_once_a_block_not_each_sample() {
        let dev = |db: &str| read(&format!("name = \"X\"\n[params]\na = {{ range = [0, 1] }}\nb = {{ range = [1, 10] }}\n[blocks]\nk = {{ kind = \"gain\", input = \"pow(abs(cos(a * pi) * sin(b)), 2 * a)\" }}\nout = {{ kind = \"gain\", input = \"in\", db = \"{db}\" }}\n")).unwrap().cost_ns;
        let plain = dev("0");
        // The same maths on knobs only, or reading a gain of knobs only: a few ns more at most, not its parts each sample.
        assert!(dev("db(-20 * a) * mtof(60 + b * 12) / sqrt(b) + tanh(a)") - plain < 2.0, "{} vs {plain}", dev("db(-20 * a) * mtof(60 + b * 12) / sqrt(b) + tanh(a)"));
        assert!(dev("k * 6") - plain < 2.0);
        // Reading the input makes it work each sample, for each channel.
        assert!(dev("db(-20 * a * in) * mtof(60 + b * 12 * in)") - plain > 20.0);
    }
    #[test]
    fn a_knob_nothing_reads_is_named() {
        let d = read("name = \"X\"\n[params]\na = { range = [0, 1] }\nb = { range = [0, 1] }\nc = { range = [0, 1] }\n[blocks]\nout = { kind = \"gain\", input = \"in * a\" }\n[display]\np = { kind = \"xy\", x = \"a\", y = \"b\" }\n").unwrap();
        assert_eq!(d.unused_params(), vec!["c".to_string()]);
    }
    #[test]
    fn displays_name_what_the_card_shows() {
        let src = "name = \"Duck\"\n[params]\ndepth = { range = [0, 1], default = 0.5 }\nspeed = { range = [0, 1], default = 0.5 }\n[blocks]\nf = { kind = \"follower\", input = \"in\" }\nout = { kind = \"gain\", input = \"in\" }\n\
            [display]\nlevel = { kind = \"meter\", value = \"f\", label = \"Level\" }\nwave = { kind = \"scope\", value = \"in\", range = [-2, 2] }\npad = { kind = \"xy\", x = \"depth\", y = \"speed\" }\n";
        let d = read(src).unwrap();
        assert_eq!(d.displays.iter().map(|x| (x.kind.as_str(), x.label.as_str(), x.range)).collect::<Vec<_>>(), [("meter", "Level", (0.0, 1.0)), ("scope", "wave", (-2.0, 2.0)), ("xy", "pad", (0.0, 1.0))]);
        let p = d.program(None);
        assert!(p.contains("\nshow meter level 0 1 n0\n") && p.contains("\nshow scope wave -2 2 i\n") && p.contains("\nshow xy pad 0 1\n"), "{p}");
        let bad = |x: &str| read(&format!("name = \"X\"\n[params]\na = {{ range = [0, 1] }}\n[blocks]\nout = {{ kind = \"gain\" }}\n[display]\n{x}\n")).unwrap_err();
        assert!(bad("p = { kind = \"xy\", x = \"a\", y = \"a\" }").contains("two different"));
        assert!(bad("p = { kind = \"xy\", x = \"a\", y = \"b\" }").contains("no param `b`"));
        assert!(bad("p = { kind = \"dial\" }").contains("meter, scope or xy"));
        assert!(bad("p = { kind = \"meter\", value = \"zz\" }").contains("unknown name"));
        assert!(bad("p = { kind = \"meter\", value = \"in\", range = [1, 0] }").contains("[low, high]"));
    }

    #[test]
    fn a_modulator_reading_only_a_controller_hears_notes() {
        let d = read("name = \"Wheel\"\nkind = \"modulator\"\n[mods]\nwheel = \"cc(1)\"\n").unwrap();
        assert!(d.hears_notes());
        assert!(d.blocks.is_empty(), "{}", d.program(None));
    }

    #[test]
    fn a_device_carries_its_cards_look() {
        let with = format!("{DUCK}[look]\nsize = [3, 3]\n[[look.slot]]\nat = [0, 0, 2, 2]\ncontrol = \"large-knob\"\nparam = \"wobble\"\n[[look.slot]]\nat = [2, 0]\ncontrol = \"toggle\"\nparam = \"mode\"\n");
        let d = read(&with).unwrap();
        let l = d.look.expect("its look");
        assert_eq!((l.w, l.slots.len()), (3.0, 2));
        assert!(read(DUCK).unwrap().look.is_none());
        // A look naming a param the device hasn't is refused with the device.
        let bad = with.replace("param = \"wobble\"", "param = \"shimmer\"");
        assert!(read(&bad).unwrap_err().contains("no parameter `shimmer`"));
        let p = look_params(&read(DUCK).unwrap().params, &[("Delay".into(), vec!["time".into()])]);
        assert_eq!((p[0].group.as_deref(), p[3].steps, p[3].choices.len()), (Some("Delay"), 2, 2));
    }

    #[test]
    fn a_display_too_long_for_the_vm_is_refused_by_read_not_by_program() {
        let sum = vec!["in"; 150].join("+");
        let src = format!("name = \"X\"\n[blocks]\nout = {{ kind = \"gain\", input = \"in\" }}\n[display]\nm = {{ kind = \"meter\", value = \"{sum}\" }}\n");
        assert!(read(&src).unwrap_err().contains("display `m`"));
    }
    #[test]
    fn defs_that_double_each_other_are_refused_quickly() {
        let mut src = String::from("name = \"X\"\n[defs]\na0 = \"in\"\n");
        for i in 1..=40 { src += &format!("a{i} = \"a{} + a{}\"\n", i - 1, i - 1); }
        src += "[blocks]\nout = { kind = \"gain\", input = \"in\" }\n";
        assert!(read(&src).unwrap_err().contains("too long"));
    }
    #[test]
    fn a_rule_setting_more_states_than_the_engine_takes_is_refused() {
        let src = "name = \"X\"\nkind = \"midi\"\n[state]\na = 0\nb = 0\nc = 0\nd = 0\ne = 0\n[[notes]]\nset = { a = \"pitch\", b = \"pitch\", c = \"pitch\", d = \"pitch\", e = \"pitch\" }\n";
        assert!(read(src).unwrap_err().contains("at most 4"));
    }
    #[test]
    fn a_one_sample_wav_is_refused_like_the_engine_does() {
        let w = samples::wav(&samples::Audio { rate: 48000, channels: 1, pcm: vec![1] });
        assert!(samples::read_wav(&w).unwrap_err().contains("one sample"));
    }
}
