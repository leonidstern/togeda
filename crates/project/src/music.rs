//! Music theory shared by the app's piano roll and `togeda` (midiTools.ts): the scales, Quantize to a grid and to a
//! groove heard in a reference. One copy, so a quantize in the roll and `togeda transform quantize` land the same.
use crate::types::Note;
use crate::PPQ;

/// The modes the Scale picker offers: id, name and intervals from the root in semitones (midiTools.ts SCALES).
pub const SCALES: [(&str, &str, &[i64]); 12] = [
    ("major", "Major", &[0, 2, 4, 5, 7, 9, 11]), ("minor", "Minor", &[0, 2, 3, 5, 7, 8, 10]), ("dorian", "Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("phrygian", "Phrygian", &[0, 1, 3, 5, 7, 8, 10]), ("lydian", "Lydian", &[0, 2, 4, 6, 7, 9, 11]), ("mixolydian", "Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("locrian", "Locrian", &[0, 1, 3, 5, 6, 8, 10]), ("harmonic", "Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]), ("melodic", "Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("major-pent", "Major Pentatonic", &[0, 2, 4, 7, 9]), ("minor-pent", "Minor Pentatonic", &[0, 3, 5, 7, 10]), ("blues", "Blues", &[0, 3, 5, 6, 7, 10]),
];
/// The scale's roots, as the picker writes them (midiTools.ts ROOTS).
pub const ROOTS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];

/// A mode's intervals from the root, or None for a mode Togeda doesn't know.
pub fn scale_steps(mode: &str) -> Option<&'static [i64]> { SCALES.iter().find(|x| x.0 == mode).map(|x| x.2) }
/// A mode's name ("Harmonic Minor"); an unknown mode as it is.
pub fn scale_label(mode: &str) -> &str { SCALES.iter().find(|x| x.0 == mode).map_or(mode, |x| x.1) }
/// "A Minor": a scale as the Scale picker and `togeda scale` say it.
pub fn scale_name(root: i64, mode: &str) -> String { format!("{} {}", ROOTS[root.rem_euclid(12) as usize], scale_label(mode)) }
/// Whether pitch `p` is in the scale (any pitch is, with no scale or an unknown mode).
pub fn in_scale(s: Option<(i64, &str)>, p: i64) -> bool {
    match s.and_then(|(r, m)| scale_steps(m).map(|st| (r, st))) {
        Some((root, steps)) => steps.contains(&(p - root).rem_euclid(12)),
        None => true,
    }
}
/// The nearest pitch in the scale (down on a tie).
pub fn snap_to_scale(s: Option<(i64, &str)>, p: i64) -> i64 {
    if in_scale(s, p) { return p; }
    for k in 1..12 {
        if in_scale(s, p - k) { return p - k; }
        if in_scale(s, p + k) { return p + k; }
    }
    p
}

/// Quantize's settings (midiTools.ts: the grid, how far to it, swing and whether ends move too).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantize { pub grid: f64, pub strength: f64, pub swing: f64, pub ends: bool }
impl Quantize {
    pub fn to_grid(grid: f64) -> Quantize { Quantize { grid, strength: 1.0, swing: 0.0, ends: false } }
}
/// Quantize: each note's start moves `strength` of the way to the nearest grid line counted from `origin` (the clip's
/// bar line, in source ticks), odd steps late by up to a third of a step with swing; with `ends` the end moves too.
pub fn quantize(notes: &[Note], q: Quantize, origin: f64) -> Vec<Note> {
    let g = q.grid.max(1.0);
    let k = q.strength.clamp(0.0, 1.0);
    let sw = q.swing.clamp(0.0, 1.0);
    let target = |t: f64| {
        let i = ((t - origin) / g).round();
        origin + i * g + if (i as i64).rem_euclid(2) != 0 { sw * g / 3.0 } else { 0.0 }
    };
    notes
        .iter()
        .map(|n| {
            let t = (n.t + (target(n.t) - n.t) * k).round().max(0.0);
            let end = if q.ends { (n.t + n.d + (target(n.t + n.d) - (n.t + n.d)) * k).round() } else { t + n.d };
            Note { t, d: (end - t).max(1.0), ..n.clone() }
        })
        .collect()
}

/// A groove heard in a reference (`togeda music`): for each 16th of a bar where its hits land against the straight
/// grid (a fraction of a 16th, below 0 early) and how strong they are (0-1; 0 where nothing hit).
#[derive(Clone, Debug, PartialEq)]
pub struct Groove { pub name: String, pub offsets: [f64; 16], pub accents: [f64; 16] }
impl Groove {
    /// midiTools.ts readGroove: a name and 16 offsets and 16 accents, clamped; anything else is not a groove.
    pub fn read(v: &serde_json::Value) -> Option<Groove> {
        let name = v.get("name")?.as_str()?.to_string();
        let arr = |k: &str, lo: f64, hi: f64| -> Option<[f64; 16]> {
            let a = v.get(k)?.as_array()?;
            if a.len() != 16 { return None; }
            let mut out = [0.0; 16];
            for (i, x) in a.iter().enumerate() { out[i] = x.as_f64().filter(|x| x.is_finite())?.clamp(lo, hi); }
            Some(out)
        };
        Some(Groove { name, offsets: arr("offsets", -0.5, 0.5)?, accents: arr("accents", 0.0, 1.0)? })
    }
}
/// Quantize to a groove (pick 55): each note goes to its 16th as the reference played it, `strength` of the way, and
/// its velocity toward that 16th's accent by `feel`. Bars count from `origin`.
pub fn quantize_groove(notes: &[Note], g: &Groove, strength: f64, feel: f64, ends: bool, origin: f64) -> Vec<Note> {
    let g16 = PPQ / 4.0;
    let (k, feel) = (strength.clamp(0.0, 1.0), feel.clamp(0.0, 1.0));
    notes
        .iter()
        .map(|n| {
            let i = ((n.t - origin) / g16).round();
            let slot = (i as i64).rem_euclid(16) as usize;
            let target = origin + (i + g.offsets[slot]) * g16;
            let t = (n.t + (target - n.t) * k).round().max(0.0);
            // Move Ends: the end goes to its own place in the groove (the 16th it lands on), not just along with the start.
            let end = || {
                let e = n.t + n.d;
                let j = ((e - origin) / g16).round();
                let to = origin + (j + g.offsets[(j as i64).rem_euclid(16) as usize]) * g16;
                (e + (to - e) * k).round()
            };
            let a = g.accents[slot];
            let v = if a > 0.0 { (n.v as f64 + (30.0 + 97.0 * a - n.v as f64) * feel).round().clamp(1.0, 127.0) as i64 } else { n.v };
            Note { t, d: if ends { (end() - t).max(1.0) } else { n.d }, v, ..n.clone() }
        })
        .collect()
}


// ---------- drums ----------

/// A General MIDI drum's name, as the CLI and the piano roll's drum keys say it (midiOps.ts DRUMS).
pub fn drum_name(p: i64) -> Option<&'static str> {
    Some(match p { 35 => "kick 2", 36 => "kick", 37 => "rim", 38 => "snare", 39 => "clap", 40 => "snare 2", 41 => "floor tom", 42 => "hat", 43 => "tom 3", 44 => "pedal hat", 45 => "low tom", 46 => "open hat", 47 => "tom 2", 48 => "tom 2b",
        49 => "crash", 50 => "tom 1", 51 => "ride", 52 => "china", 53 => "ride bell", 54 => "tambourine", 55 => "splash", 56 => "cowbell", 57 => "crash 2", 62 => "conga high", 64 => "conga low", 70 => "shaker", _ => return None })
}

/// A drum track (roll pick 7): its role is Drums, its first plug-in is a kit Togeda made, or its name says so
/// (whole words: "Drums", "Beat", "Kit", "Perc").
pub fn is_drum_track(t: &crate::types::Track) -> bool {
    if t.role.as_deref() == Some("drums") || t.fx.first().is_some_and(|f| f.kit) { return true; }
    let l = t.name.to_lowercase();
    l.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "drum" | "drums" | "beat" | "beats" | "kit" | "perc" | "percussion"))
}

/// A seeded number 0..1 per note and play (midiTools.ts `roll`): one copy, so the engine's snapshot (chance,
/// velocity spread) and `togeda transform` (humanize, scatter) roll the same dice.
pub fn roll(seed: i64, id: &str, k: f64) -> f64 {
    let to_i32 = |x: f64| -> u32 { (x as i64) as u32 };
    let mut h: u32 = (seed as i32 as u32) ^ 0x9e3779b9;
    for c in id.encode_utf16() { h = (h ^ c as u32).wrapping_mul(0x85ebca6b); }
    h = (h ^ to_i32(k + 1.0)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h as f64 / 4294967296.0
}

#[cfg(test)]
mod drum_tests {
    #[test]
    fn roll_is_the_clis_old_u32_roll() {
        // `togeda` had its own copy with u32 seeds and steps: the same dice for every seed and step it used.
        let old = |seed: u32, id: &str, k: u32| { let mut h = seed ^ 0x9e3779b9; for c in id.encode_utf16() { h = (h ^ c as u32).wrapping_mul(0x85ebca6b); } h = (h ^ (k + 1)).wrapping_mul(0xc2b2ae35); h ^= h >> 16; h as f64 / 4294967296.0 };
        for seed in [0u32, 1, 2, 3, 7, 8, 12345] { for id in ["a", "n1", "x-9"] { assert_eq!(super::roll(seed as i64, id, 0.0), old(seed, id, 0)); } }
    }

    #[test]
    fn a_track_named_drums_or_with_the_drums_role_is_a_drum_track_and_a_chat_track_is_not() {
        let t = |name: &str, role: Option<&str>| crate::types::Track { name: name.into(), role: role.map(str::to_string), ..Default::default() };
        assert!(super::is_drum_track(&t("Drums", None)));
        assert!(super::is_drum_track(&t("Lead", Some("drums"))));
        assert!(super::is_drum_track(&t("909 Kit", None)));
        assert!(!super::is_drum_track(&t("Chat", None)));
        assert_eq!(super::drum_name(36), Some("kick"));
    }
}
