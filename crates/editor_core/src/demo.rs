//! The Demo Song (old main.tsx writeDemo, synth.ts): five tracks of made-up stems (Drums, Bass, Keys, Vocals with
//! three takes comped by section, Guitar) over Intro, Verse, Chorus, Verse 2 and Outro, at the project's tempo.
//! The old page made the stems on the fly from `gen:` names; here they are real WAV files kept in the project's Audio
//! Files, so the engine, exports and collaborators treat them like any other audio.
//! A first launch with no project makes a new local "Demo Song" (`create`); an empty project's Load Demo Song
//! (Projects menu, the browser's button) writes the same into it as one Undo step (`write`).
use anyhow::Result;
use project::edit::{Editor, Env, NewClip, TrackFields};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const NAME: &str = "Demo Song";
/// The stems' sample rate (synth.ts RATE).
pub const RATE: f64 = 48000.0;
const PPQ: f64 = 960.0;

/// One made-up stem: what it sounds like, where it plays and what it is called.
#[derive(Clone, Debug, PartialEq)]
pub struct Stem {
    pub kind: &'static str,
    pub bars: u32,
    pub seed: u32,
    /// The track it goes on.
    pub track: &'static str,
    /// Its first bar (from 0).
    pub at: u32,
    pub name: String,
    /// The vocal takes: which take lane (1-3).
    pub take: Option<u32>,
}

/// The demo's stems, in the old page's order (seeds as there, so it sounds the same).
pub fn stems() -> Vec<Stem> {
    let s = |kind, bars, seed, track, at, name: &str, take| Stem { kind, bars, seed, track, at, name: name.into(), take };
    let mut v = vec![
        s("drums", 32, 1, "Drums", 0, "Drums", None),
        s("bass", 24, 2, "Bass", 4, "Bass", None),
        s("keys", 32, 3, "Keys", 0, "Keys", None),
        s("gtr", 16, 7, "Guitar", 12, "Guitar", None),
    ];
    for i in 0..3 { v.push(s("vox", 24, 10 + i, "Vocals", 4, &format!("Vocals take {}", i + 1), Some(i + 1))); }
    v
}

/// Tracks in order with their colors (the old page's 0-4).
const TRACKS: [(&str, i64); 5] = [("Drums", 0), ("Bass", 1), ("Keys", 2), ("Vocals", 3), ("Guitar", 4)];
/// Sections: name and first bar.
const SECTIONS: [(&str, u32); 5] = [("Intro", 0), ("Verse", 4), ("Chorus", 12), ("Verse 2", 20), ("Outro", 28)];
/// The vocal comp: which take plays in which bars (Verse take 2, Chorus take 1, Verse 2 take 3).
const COMP: [(u32, u32, u32); 3] = [(4, 12, 2), (12, 20, 1), (20, 28, 3)];

/// synth.ts rng: xorshift32, the same numbers as the page's.
fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut s = if seed == 0 { 1 } else { seed };
    move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s % 100000) as f64 / 100000.0
    }
}

/// synth.ts synthesize: a mono stem of `bars` 4/4 bars at `bpm`, at RATE.
pub fn synthesize(kind: &str, bpm: f64, bars: u32, seed: u32) -> Vec<f32> {
    if bpm.is_nan() || bpm <= 0.0 || bars == 0 || bars > 1024 { return vec![]; }
    let rate = RATE;
    let beat = 60.0 / bpm * rate;
    let frames = (bars as f64 * 4.0 * beat).round() as usize;
    if frames as f64 > rate * 600.0 { return vec![]; }
    let mut out = vec![0f32; frames];
    let mut r = rng(seed.wrapping_mul(7919).wrapping_add(kind.len() as u32));
    fn add(out: &mut [f32], at: f64, len: usize, rate: f64, mut f: impl FnMut(f64, usize) -> f64) {
        let a = at.round() as usize;
        for i in 0..len {
            if a + i >= out.len() { break; }
            out[a + i] += f(i as f64 / rate, i) as f32;
        }
    }
    let roots = [45.0, 41.0, 48.0, 43.0]; // A F C G, one per bar
    let hz = |m: f64| 440.0 * 2f64.powf((m - 69.0) / 12.0);
    let pi2 = 2.0 * std::f64::consts::PI;
    for bar in 0..bars as usize {
        let b0 = bar as f64 * 4.0 * beat;
        let root: f64 = roots[bar % 4];
        match kind {
            "drums" => {
                for q in 0..4 {
                    let at = b0 + q as f64 * beat;
                    if q % 2 == 0 { add(&mut out, at, 9000, rate, |t, _| (pi2 * (50.0 + 120.0 * (-t * 30.0).exp()) * t).sin() * (-t * 9.0).exp() * 0.8); }
                    else { add(&mut out, at, 7000, rate, |_, _| (r() * 2.0 - 1.0) * 0.45); }
                    for e in 0..2 { add(&mut out, b0 + (q as f64 + e as f64 / 2.0) * beat, 2500, rate, |t, _| (r() * 2.0 - 1.0) * 0.18 * (-t * 60.0).exp()); }
                }
                // The snare's noise decays.
                for q in [1.0, 3.0] {
                    let a = (b0 + q * beat).round() as usize;
                    for i in 0..7000 { if a + i >= frames { break; } out[a + i] *= ((-(i as f64) / rate * 18.0).exp() + 0.02) as f32; }
                }
            }
            "bass" => {
                for e in 0..8 {
                    let f = hz(root - 12.0 + if e == 6 { 7.0 } else { 0.0 });
                    add(&mut out, b0 + e as f64 * beat / 2.0, (beat / 2.0 * 0.9).round() as usize, rate, |t, _| {
                        let ph = (f * t) % 1.0;
                        (ph * 2.0 - 1.0) * 0.35 * (t * 200.0).min(1.0) * (-t * 3.0).exp()
                    });
                }
            }
            "keys" => {
                for iv in [0.0, 4.0, 7.0, 12.0] {
                    let f = hz(root + 12.0 + if iv == 4.0 && root == 45.0 { 3.0 } else { iv });
                    add(&mut out, b0, (4.0 * beat).round() as usize, rate, |t, _| (pi2 * f * t).sin() * 0.09 * (t * 20.0).min(1.0) * (0.6 + 0.4 * (-t * 1.5).exp()));
                }
            }
            "vox" | "gtr" => {
                let scale = [0.0, 2.0, 3.0, 5.0, 7.0, 9.0, 10.0, 12.0];
                let vox = kind == "vox";
                let steps = if vox { 4 } else { 8 };
                for n in 0..steps {
                    if r() < 0.3 { continue; }
                    let f = hz(root + 24.0 + scale[(r() * scale.len() as f64) as usize] - if vox { 0.0 } else { 12.0 });
                    let len = ((4.0 * beat / steps as f64) * if vox { 0.85 } else { 0.6 }).round();
                    add(&mut out, b0 + n as f64 * 4.0 * beat / steps as f64, len as usize, rate, |t, _| {
                        let vib = if vox { 1.0 + 0.006 * (pi2 * 5.5 * t).sin() } else { 1.0 };
                        let env = if vox { (t * 12.0).min(1.0) * ((len / rate - t) * 12.0).min(1.0) } else { (-t * 6.0).exp() };
                        let p = pi2 * f * vib * t;
                        (p.sin() + 0.5 * (2.0 * p).sin() + 0.25 * (3.0 * p).sin()) * 0.16 * env
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// A stem's file name in Audio Files ("Demo Drums.wav", "Demo Vocals take 2.wav").
pub fn file_name(s: &Stem) -> String { format!("Demo {}.wav", s.name) }

/// Writes the stems as 24-bit mono WAVs into `audio` (Audio Files). Returns each stem's (sha256, frames), in order.
pub fn write_stems(audio: &Path, bpm: f64) -> Result<Vec<(String, f64)>> {
    std::fs::create_dir_all(audio)?;
    let mut out = vec![];
    for s in stems() {
        let pcm = synthesize(s.kind, bpm, s.bars, s.seed);
        let bytes = crate::aaf::sequence::mono_wav_24(&pcm, RATE as u32);
        std::fs::write(audio.join(file_name(&s)), &bytes)?;
        out.push((project::audio::sha256_hex(&bytes), pcm.len() as f64));
    }
    Ok(out)
}

/// The demo into `e`, its stems listed in Project Audio: `sounds` are `write_stems`' (hash, frames). A new project's empty
/// "Audio 1" becomes the Drums; tracks the project already has by these names are used. False when the project
/// already has clips (the old page loaded the demo only into an empty project).
pub fn write(e: &mut Editor, sounds: &[(String, f64)], by: &str) -> bool {
    let song = e.song();
    if !song.clips.is_empty() || sounds.len() != stems().len() { return false; }
    let bar = PPQ * 4.0 * song.sig.0 as f64 / song.sig.1.max(1) as f64;
    if song.tracks.len() == 1 && song.tracks[0].name == "Audio 1" && !song.tracks[0].midi {
        e.set_track(&song.tracks[0].id, TrackFields { name: Some("Drums".into()), color: Some(0), ..Default::default() });
    }
    for (st, (hash, frames)) in stems().iter().zip(sounds) { e.add_file(hash, &file_name(st), *frames, None, false); }
    let mut ids: BTreeMap<&str, String> = BTreeMap::new();
    for (name, color) in TRACKS {
        let have = e.song().tracks.iter().find(|t| t.name == name && !t.midi).map(|t| t.id.clone());
        ids.insert(name, have.unwrap_or_else(|| e.add_track(name, Some(color), None)));
    }
    for (name, at) in SECTIONS { e.add_marker(at as f64 * bar, name); }
    let vocals = ids["Vocals"].clone();
    let lanes: Vec<String> = (1..=3).map(|n| e.add_lane(&vocals, &format!("Take {n}"), by, "Demo take", false)).collect();
    for (s, (hash, frames)) in stems().iter().zip(sounds) {
        let mut c = NewClip::audio(&ids[s.track], s.at as f64 * bar, hash, *frames, &s.name);
        c.lane = s.take.map(|t| lanes[t as usize - 1].clone());
        e.add_clip(c, false);
    }
    for (from, to, take) in COMP { e.copy_to_main(&vocals, from as f64 * bar, to as f64 * bar, &lanes[take as usize - 1], false); }
    e.commit();
    true
}

/// A first launch with no project: a new local "Demo Song" in `root` (as the old window opened one), its stems in
/// Audio Files. Returns its .togeda.
pub fn create(root: &Path) -> Result<PathBuf> {
    let file = crate::projects::create(root, Some(&crate::projects::free_name(root, NAME)))?;
    let dir = file.parent().unwrap_or(root).to_path_buf();
    let mut ed = Editor::open(&file, "gpui", Env::real())?;
    let bpm = if ed.song().bpm > 0.0 { ed.song().bpm } else { 120.0 };
    let sounds = write_stems(&dir.join("Audio Files"), bpm)?;
    write(&mut ed, &sounds, "");
    let parts = project::file::read_parts(&file)?;
    let at = ed.now();
    ed.save(&file, parts.project.as_deref(), parts.name.as_deref().unwrap_or(NAME), at, BTreeMap::new(), vec![])?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stems_sound_and_last_their_bars() {
        let d = synthesize("drums", 120.0, 2, 1);
        assert_eq!(d.len(), (2.0 * 4.0 * 0.5 * RATE) as usize);
        assert!(d.iter().any(|x| x.abs() > 0.3), "the kick is heard");
        assert!(synthesize("vox", 120.0, 4, 10).iter().any(|x| x.abs() > 0.01));
        assert!(synthesize("drums", 0.0, 2, 1).is_empty());
        // Same seed, same stem (collaborators and a second load hear the same).
        assert_eq!(synthesize("gtr", 100.0, 2, 7), synthesize("gtr", 100.0, 2, 7));
    }

    #[test]
    fn a_first_launch_demo_has_tracks_sections_and_comped_vocals() {
        let root = std::env::temp_dir().join(format!("togeda-demo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = create(&root).unwrap();
        assert_eq!(file.parent().unwrap().file_name().unwrap(), NAME);
        let song = Editor::open(&file, "t", Env::real()).unwrap().song();
        let names: Vec<&str> = song.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Drums", "Bass", "Keys", "Vocals", "Guitar"]);
        assert_eq!(song.sections.len(), 5);
        let vox = song.tracks.iter().find(|t| t.name == "Vocals").unwrap();
        assert_eq!(vox.lanes.len(), 3);
        // The takes in their own order, whatever their ids (each lane counts its place).
        assert_eq!(vox.lanes.iter().map(|l| (l.name.as_str(), l.n)).collect::<Vec<_>>(), [("Take 1", 0.0), ("Take 2", 1.0), ("Take 3", 2.0)]);
        assert_eq!(vox.comps.len(), 3);
        // The takes on their lanes and every stem in Audio Files.
        assert_eq!(song.clips.iter().filter(|c| c.lane.is_some()).count(), 3);
        for s in stems() { assert!(file.parent().unwrap().join("Audio Files").join(file_name(&s)).exists()); }
        // Load Demo Song only goes into an empty project.
        let mut ed = Editor::open(&file, "t", Env::real()).unwrap();
        assert!(!write(&mut ed, &[], "t"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
