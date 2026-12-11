//! Convert to MIDI (edit::tomidi, transcribe): made-up takes heard back as notes on a new MIDI track, and a small
//! bench: each take scored note for note (pitch right and start within 50 ms), `cargo test --release -p
//! togeda-project --test tomidi -- --nocapture` prints the scores; the edge cases and `TOMIDI_FUZZ=<rounds>` random audio
//! check nothing breaks. Real takes stay off the repo.
use loro::LoroDoc;
use std::collections::HashMap;
use std::f64::consts::PI;
use togeda_project::edit::tomidi::{self, Kind, Opts, Source};
use togeda_project::edit::{Editor, Env, NewClip};
use togeda_project::transcribe::midi_to_hz;

const SR: f64 = 48000.0;
const BEAT: f64 = 960.0; // 0.5 s at 120 BPM

fn fresh() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}

struct Rng(u64);
impl Rng { fn next(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 as f64 / u64::MAX as f64) * 2.0 - 1.0 } }

/// A voice: (start s, end s, MIDI) notes, vibrato depth, a slide into a note that follows straight on, breath noise,
/// how far off the singer's tuning is, and how much each note wanders.
struct Take { notes: Vec<(f64, f64, f64)>, vib: f64, slide: f64, noise: f64, off: f64, wander: f64, bright: f64 }
fn sing(t: &Take, seed: u64) -> Vec<f32> {
    let end = t.notes.iter().map(|n| n.1).fold(0.0, f64::max) + 0.4;
    let mut out = vec![0f32; (end * SR) as usize];
    let mut r = Rng(seed);
    for (i, &(a, b, m)) in t.notes.iter().enumerate() {
        let prev = (i > 0 && (t.notes[i - 1].1 - a).abs() < 0.005).then(|| t.notes[i - 1].2);
        let drift = t.wander * r.next();
        let (s, e) = ((a * SR) as usize, (b * SR) as usize);
        let rate = 5.0 + r.next();
        let mut ph = 0.0;
        for k in s..e.min(out.len()) {
            let x = (k - s) as f64 / SR;
            let mut pm = m + t.off + drift + t.vib * (x / 0.25).min(1.0) * (2.0 * PI * rate * x).sin();
            if let Some(p) = prev { if x < t.slide { pm = p + t.off + (m - p) * (x / t.slide); } }
            ph += 2.0 * PI * midi_to_hz(pm) / SR;
            let env = (x / 0.025).min(1.0) * ((b - a - x) / 0.04).clamp(0.0, 1.0) * (1.0 - 0.2 * x / (b - a));
            let mut v = 0.0;
            for h in 1..=10 { v += (ph * h as f64).sin() * t.bright.powi(h - 1); }
            out[k] += (0.22 * env * v) as f32;
        }
    }
    for v in out.iter_mut() { *v += (t.noise * r.next()) as f32; }
    out
}

/// Notes right: one to one, same pitch, starts within 50 ms. Precision, recall, F.
fn score(want: &[(f64, i64)], got: &[(f64, i64)]) -> (f64, f64, f64) {
    let mut used = vec![false; got.len()];
    let mut hit = 0;
    for &(t, p) in want {
        if let Some(j) = (0..got.len()).find(|&j| !used[j] && got[j].1 == p && (got[j].0 - t).abs() <= 0.05) { used[j] = true; hit += 1; }
    }
    let (pr, rc) = (hit as f64 / got.len().max(1) as f64, hit as f64 / want.len().max(1) as f64);
    (pr, rc, if pr + rc > 0.0 { 2.0 * pr * rc / (pr + rc) } else { 0.0 })
}

/// A take on its own track as one clip at bar 1, converted; the notes back as (seconds, pitch).
fn convert(audio: Vec<f32>, o: Opts, hits: Option<Vec<f64>>) -> (Editor, Vec<tomidi::Heard2>) {
    let mut ed = fresh();
    let t = ed.add_track("Vox", None, None);
    let n = audio.len() as f64;
    ed.add_clip(NewClip::audio(&t, 0.0, "h", n, "take"), true);
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
    let files: HashMap<String, Vec<Vec<f32>>> = [("h".to_string(), vec![audio])].into();
    let hits: HashMap<String, Vec<f64>> = hits.map(|h| [("h".to_string(), h)].into()).unwrap_or_default();
    let got = tomidi::hear(&song, &[Source { clip: c.id.clone(), a: 0.0, b: n }], SR, |h| files.get(h).map(|v| v.as_slice()), |h| hits.get(h).map(|v| v.as_slice()), &o).unwrap();
    (ed, got)
}

fn melody_take(name: &str, t: &Take, seed: u64, o: Opts) -> (f64, f64, f64) {
    let (_, got) = convert(sing(t, seed), o, None);
    let heard: Vec<(f64, i64)> = got[0].notes.iter().map(|m| (m.t / BEAT * 0.5, m.p)).collect();
    let want: Vec<(f64, i64)> = t.notes.iter().map(|n| (n.0, n.2.round() as i64)).collect();
    let s = score(&want, &heard);
    if std::env::var("TOMIDI_SHOW").is_ok_and(|v| name.starts_with(&v)) { println!("want {want:?}\nheard {heard:?}"); }
    println!("{name:<28} notes {:>3}  heard {:>3}  P {:.2}  R {:.2}  F {:.2}  {}", want.len(), heard.len(), s.0, s.1, s.2, got[0].said);
    s
}

fn tune(pitches: &[f64], start: f64, len: f64, gap: f64) -> Vec<(f64, f64, f64)> {
    pitches.iter().enumerate().map(|(i, &m)| { let a = start + i as f64 * (len + gap); (a, a + len, m) }).collect()
}

/// Exact timing, so the bench reads the hearing (the grid would move starts).
fn exact(kind: Kind) -> Opts { Opts { amount: 0.0, key: false, ..Opts::new(kind) } }

#[test]
fn melody_bench() {
    let ode = [64.0, 64.0, 65.0, 67.0, 67.0, 65.0, 64.0, 62.0, 60.0, 60.0, 62.0, 64.0, 64.0, 62.0, 62.0];
    let wide = [57.0, 64.0, 69.0, 72.0, 71.0, 67.0, 62.0, 55.0, 60.0, 76.0, 74.0, 69.0];
    let bass = [33.0, 33.0, 36.0, 38.0, 40.0, 40.0, 43.0, 45.0, 28.0, 31.0];
    let legato: Vec<(f64, f64, f64)> = { let p = [60.0, 62.0, 64.0, 65.0, 67.0, 65.0, 64.0, 62.0, 60.0]; p.iter().enumerate().map(|(i, &m)| (0.3 + i as f64 * 0.35, 0.65 + i as f64 * 0.35, m)).collect() };
    let takes: Vec<(&str, Take)> = vec![
        ("clean, staccato", Take { notes: tune(&ode, 0.3, 0.32, 0.08), vib: 0.0, slide: 0.0, noise: 0.0, off: 0.0, wander: 0.0, bright: 0.6 }),
        ("vibrato", Take { notes: tune(&ode, 0.3, 0.42, 0.06), vib: 0.4, slide: 0.0, noise: 0.003, off: 0.0, wander: 0.0, bright: 0.6 }),
        ("flat singer, wandering", Take { notes: tune(&ode, 0.3, 0.35, 0.07), vib: 0.15, slide: 0.0, noise: 0.003, off: -0.35, wander: 0.15, bright: 0.55 }),
        ("legato with slides", Take { notes: legato, vib: 0.1, slide: 0.07, noise: 0.002, off: 0.0, wander: 0.05, bright: 0.6 }),
        ("leaps", Take { notes: tune(&wide, 0.3, 0.4, 0.1), vib: 0.2, slide: 0.0, noise: 0.003, off: 0.1, wander: 0.08, bright: 0.65 }),
        ("hum (dark)", Take { notes: tune(&ode, 0.3, 0.38, 0.07), vib: 0.1, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.05, bright: 0.3 }),
        ("breathy", Take { notes: tune(&ode, 0.3, 0.38, 0.07), vib: 0.2, slide: 0.0, noise: 0.03, off: 0.0, wander: 0.05, bright: 0.5 }),
        ("bass line", Take { notes: tune(&bass, 0.3, 0.4, 0.1), vib: 0.0, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.03, bright: 0.75 }),
        ("wide vibrato (±0.9)", Take { notes: tune(&[60.0, 64.0, 62.0, 67.0, 65.0, 60.0], 0.3, 0.9, 0.12), vib: 0.9, slide: 0.0, noise: 0.003, off: 0.0, wander: 0.03, bright: 0.6 }),
        ("fast run (90 ms notes)", Take { notes: tune(&[60.0, 62.0, 64.0, 65.0, 67.0, 69.0, 71.0, 72.0, 71.0, 69.0, 67.0, 65.0, 64.0, 62.0, 60.0], 0.3, 0.09, 0.03), vib: 0.0, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.03, bright: 0.6 }),
    ];
    let mut fs = vec![];
    println!();
    for (i, (name, t)) in takes.iter().enumerate() { fs.push(melody_take(name, t, 99 + i as u64, exact(Kind::Melody)).2); }
    let mean = fs.iter().sum::<f64>() / fs.len() as f64;
    println!("{:<28} F {mean:.2}", "mean");
    assert!(mean >= 0.9, "melody F {mean:.2}");
    assert!(fs.iter().all(|f| *f >= 0.75), "{fs:?}");
}

#[test]
fn a_tune_becomes_a_midi_track_after_its_audio() {
    let t = Take { notes: tune(&[60.0, 62.0, 64.0, 65.0, 67.0], 0.5, 0.4, 0.1), vib: 0.3, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.0, bright: 0.6 };
    let (mut ed, got) = convert(sing(&t, 3), Opts { bend: true, ..Opts::new(Kind::Melody) }, None);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].name, "Vox Melody");
    assert_eq!(got[0].role, "lead");
    let (track, clip) = ed.place_heard(&got[0]).unwrap();
    let song = ed.song();
    let names: Vec<&str> = song.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Vox", "Vox Melody"], "right after its source");
    let tr = song.tracks.iter().find(|t| t.id == track).unwrap();
    assert!(tr.midi);
    let c = song.clips.iter().find(|c| c.id == clip).unwrap();
    assert_eq!(c.span.s, 0.0, "on its bar");
    let notes = c.notes.as_ref().unwrap();
    let mut ps: Vec<(f64, i64)> = notes.iter().map(|n| (n.t, n.p)).collect();
    ps.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(ps.iter().map(|x| x.1).collect::<Vec<_>>(), vec![60, 62, 64, 65, 67]);
    // Half the way to the 16ths: 0.5 s is on the grid already.
    assert_eq!(ps[0].0, BEAT);
    assert!(c.cc.as_ref().is_some_and(|m| m.get("pb").is_some_and(|p| p.len() > 10)), "vibrato in the bend lane");
    // A second one takes the next free name.
    ed.place_heard(&got[0]).unwrap();
    assert!(ed.song().tracks.iter().any(|t| t.name == "Vox Melody 2"));
}

#[test]
fn notes_a_little_off_the_key_move_onto_it() {
    // C major, the F sung 0.6 sharp (heard as F♯ but nearer F than G); a real F♯ stays out of it at 0.0.
    let mut ed = fresh();
    ed.set_scale(Some((0, "major")));
    let notes = vec![(0.3, 0.7, 60.0), (0.8, 1.2, 62.0), (1.3, 1.7, 65.6), (1.8, 2.2, 67.0)];
    let t = ed.add_track("Vox", None, None);
    let a = sing(&Take { notes, vib: 0.0, slide: 0.0, noise: 0.0, off: 0.0, wander: 0.0, bright: 0.6 }, 1);
    ed.add_clip(NewClip::audio(&t, 0.0, "h", a.len() as f64, "take"), true);
    let song = ed.song();
    let c = song.clips[0].clone();
    let files: HashMap<String, Vec<Vec<f32>>> = [("h".to_string(), vec![a])].into();
    let got = tomidi::hear(&song, &[Source { clip: c.id.clone(), a: 0.0, b: c.span.n }], SR, |h| files.get(h).map(|v| v.as_slice()), |_| None, &exact(Kind::Melody)).unwrap();
    assert_eq!(got[0].notes.iter().map(|n| n.p).collect::<Vec<_>>(), vec![60, 62, 66, 67], "no key: as heard");
    let got = tomidi::hear(&song, &[Source { clip: c.id.clone(), a: 0.0, b: c.span.n }], SR, |h| files.get(h).map(|v| v.as_slice()), |_| None, &Opts { key: true, ..exact(Kind::Melody) }).unwrap();
    assert_eq!(got[0].notes.iter().map(|n| n.p).collect::<Vec<_>>(), vec![60, 62, 65, 67], "{}", got[0].said);
    assert!(got[0].said.contains("C Major"));
}

/// Drum sounds: a kick (a falling low sine), a snare (a short tone and noise), a hat (high noise), a floor and a
/// high tom (ringing pitches).
fn drum(kind: &str, r: &mut Rng) -> Vec<f32> {
    let n = (0.25 * SR) as usize;
    let (mut hp, mut last, mut lp) = (0.0, 0.0, 0.0);
    (0..n).map(|i| {
        let t = i as f64 / SR;
        let white = r.next();
        let high = { hp = 0.6 * (hp + white - last); last = white; hp };
        // A snare's wires: noise rolled off over about 5 kHz.
        let noise = { lp += 0.5 * (white - lp); lp };
        (match kind {
            "kick" => (2.0 * PI * (50.0 * t + 60.0 * (1.0 - (-t * 30.0).exp()) / 30.0)).sin() * (-t * 12.0).exp(),
            "snare" => 0.5 * (2.0 * PI * 190.0 * t).sin() * (-t * 25.0).exp() + 1.2 * noise * (-t * 22.0).exp(),
            "hat" => 0.6 * high * (-t * 60.0).exp(),
            // A membrane's modes (1, 1.59, 2.14 of its pitch) and the stick's click.
            "floor" | "tom" => {
                let f = if kind == "floor" { 105.0 } else { 190.0 };
                [(1.0, 1.0), (1.59, 0.5), (2.14, 0.35)].iter().map(|(m, a)| a * (2.0 * PI * f * m * t).sin()).sum::<f64>() * (-t * 5.0).exp() + 0.3 * noise * (-t * 60.0).exp()
            }
            _ => 0.0,
        } * 0.5) as f32
    }).collect()
}

/// Beatbox sounds: "b" a lip pop with a low thump, "k" a click of mid noise, "ts" a hiss.
fn mouth(kind: &str, r: &mut Rng) -> Vec<f32> {
    let n = (0.22 * SR) as usize;
    let (mut lp, mut hp, mut last) = (0.0, 0.0, 0.0);
    (0..n).map(|i| {
        let t = i as f64 / SR;
        let x = r.next();
        lp += 0.25 * (x - lp);
        let mid = lp - { hp += 0.02 * (lp - hp); hp };
        let hiss = { let h = x - last; last = x; h };
        (match kind {
            "b" => (2.0 * PI * 85.0 * t).sin() * (-t * 18.0).exp() + 0.2 * x * (-t * 200.0).exp(),
            "k" => 1.6 * mid * (-t * 30.0).exp() + 0.1 * (2.0 * PI * 400.0 * t).sin() * (-t * 50.0).exp(),
            "ts" => 0.35 * hiss * (-t * 35.0).exp(),
            "tss" => 0.3 * hiss * (-t * 6.0).exp(),
            _ => 0.0,
        } * 0.4) as f32
    }).collect()
}

fn pattern(sound: impl Fn(&str, &mut Rng) -> Vec<f32>, steps: &[&str], step_s: f64) -> (Vec<f32>, Vec<f64>) {
    let mut r = Rng(5);
    let mut out = vec![0f32; ((steps.len() as f64 * step_s + 0.5) * SR) as usize];
    let mut hits = vec![];
    for (i, s) in steps.iter().enumerate() {
        if s.is_empty() { continue; }
        let at = ((0.25 + i as f64 * step_s) * SR) as usize;
        for (k, v) in sound(s, &mut r).into_iter().enumerate() { if at + k < out.len() { out[at + k] += v; } }
        hits.push(at as f64);
    }
    (out, hits)
}

#[test]
fn drums_become_notes_on_general_midi_keys() {
    let steps = ["kick", "hat", "snare", "hat", "kick", "kick", "snare", "hat", "floor", "tom", "floor", "tom", "kick", "hat", "snare", "hat"];
    let (a, hits) = pattern(drum, &steps, 0.25);
    let (mut ed, got) = convert(a, exact(Kind::Drums), Some(hits));
    let keys: Vec<i64> = got[0].notes.iter().map(|n| n.p).collect();
    let want: Vec<i64> = steps.iter().map(|s| match *s { "kick" => 36, "snare" => 38, "hat" => 42, "floor" => 41, "tom" => 45, _ => 0 }).collect();
    println!("drums {keys:?} ({})", got[0].said);
    let right = keys.iter().zip(&want).filter(|(a, b)| a == b).count();
    assert!(right >= 14, "{right}/16: {keys:?}");
    assert_eq!(got[0].role, "drums");
    assert_eq!(got[0].name, "Vox Drums");
    ed.place_heard(&got[0]).unwrap();
}

#[test]
fn beatbox_becomes_kick_snare_and_hat() {
    let steps = ["b", "ts", "k", "ts", "b", "b", "k", "ts", "b", "ts", "k", "tss", "b", "ts", "k", "ts"];
    let (a, hits) = pattern(mouth, &steps, 0.25);
    let (_, got) = convert(a, exact(Kind::Beatbox), Some(hits));
    let keys: Vec<i64> = got[0].notes.iter().map(|n| n.p).collect();
    let want: Vec<i64> = steps.iter().map(|s| match *s { "b" => 36, "k" => 38, "ts" => 42, "tss" => 46, _ => 0 }).collect();
    println!("beatbox {keys:?} ({})", got[0].said);
    let right = keys.iter().zip(&want).filter(|(a, b)| a == b).count();
    assert!(right >= 15, "{right}/16: {keys:?}");
    assert_eq!(got[0].name, "Vox Beat");
}

#[test]
fn chords_by_beat_as_held_voicings() {
    // A strummed-like pad: C for a bar, Am, F, G (2 s bars at 120 BPM).
    let prog = [(48, [60, 64, 67]), (45, [57, 60, 64]), (41, [57, 60, 65]), (43, [59, 62, 67])];
    let mut a = vec![0f32; (SR * 8.0) as usize];
    for (k, (b, tri)) in prog.iter().enumerate() {
        for i in 0..(2.0 * SR) as usize {
            let t = i as f64 / SR;
            let env = (t / 0.01).min(1.0) * (-t * 0.6).exp();
            let mut v = 0.6 * (2.0 * PI * midi_to_hz(*b as f64) * t).sin();
            for &m in tri { for h in 1..5 { v += 0.25 / h as f64 * (2.0 * PI * midi_to_hz(m as f64) * h as f64 * t).sin(); } }
            a[k * (2.0 * SR) as usize + i] = (0.12 * env * v) as f32;
        }
    }
    let (mut ed, got) = convert(a, Opts::new(Kind::Chords), None);
    assert_eq!(got[0].said, "C Am F G", "{}", got[0].said);
    let first: Vec<i64> = got[0].notes.iter().filter(|n| n.t == 0.0).map(|n| n.p).collect();
    assert_eq!(first, vec![48, 60, 64, 67]);
    assert!(got[0].notes.iter().all(|n| n.d == 4.0 * BEAT), "each held a bar");
    let (_, clip) = ed.place_heard(&got[0]).unwrap();
    assert_eq!(ed.song().clips.iter().find(|c| c.id == clip).unwrap().notes.as_ref().unwrap().len(), 16);
}

/// A real take, by hand: `TOMIDI_FILE=take.wav` (48 kHz mono float WAV) prints its pitch path and notes.
#[test]
#[ignore]
fn a_real_take() {
    let Ok(p) = std::env::var("TOMIDI_FILE") else { return };
    let b = std::fs::read(p).unwrap();
    let d = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    let x: Vec<f32> = b[d..].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if let Ok(b) = std::env::var("TOMIDI_BEAT") {
        let beat: f64 = b.parse().unwrap();
        let ch = togeda_project::transcribe::chroma(&x, SR);
        let n = (x.len() as f64 / SR / beat).ceil() as usize;
        let spans: Vec<Vec<&togeda_project::transcribe::Chroma>> = (0..n).map(|i| ch.iter().filter(|c| c.t >= i as f64 * beat && c.t < (i + 1) as f64 * beat).collect()).collect();
        for (i, s) in spans.iter().enumerate() {
            let mut c = [0.0; 12];
            for f in s { for k in 0..12 { c[k] += f.c[k]; } }
            let tot: f64 = c.iter().sum();
            let peak = c.iter().cloned().fold(0.0, f64::max);
            let e = s.iter().map(|f| f.e).sum::<f64>() / s.len().max(1) as f64;
            println!("beat {i}: ratio {:.2} e {e:.2e} chroma {:?}", peak / (tot / 12.0).max(1e-12), c.iter().map(|v| (v / peak.max(1e-12) * 9.0).round() as i64).collect::<Vec<_>>());
        }
        let got = togeda_project::transcribe::chords(&spans);
        println!("{:?}", got.iter().map(|c| togeda_project::transcribe::chord_name(*c)).collect::<Vec<_>>());
        return;
    }
    let fr = togeda_project::transcribe::pitch_path(&x, SR, 40.0, 1600.0);
    let mut hist = [0usize; 128];
    let mut voiced = 0;
    for f in &fr { if f.f0 > 0.0 { voiced += 1; hist[f.f0.round().clamp(0.0, 127.0) as usize] += 1; } }
    println!("frames {} voiced {voiced}", fr.len());
    for t in [1.3f64, 2.1, 5.4, 8.0, 11.0, 15.5] {
        let at = (t * SR) as usize;
        if at + 8192 > x.len() { continue; }
        let seg: Vec<f64> = (0..8192).map(|i| x[at + i] as f64 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / 8192.0).cos())).collect();
        let mag: Vec<(f64, f64)> = (60..1200).map(|f| { let w = 2.0 * std::f64::consts::PI * f as f64 / SR; let (mut r, mut i) = (0.0, 0.0); for (k, v) in seg.iter().enumerate() { r += v * (w * k as f64).cos(); i += v * (w * k as f64).sin(); } (f as f64, (r * r + i * i).sqrt()) }).collect();
        let mut pk: Vec<(f64, f64)> = (1..mag.len() - 1).filter(|&k| mag[k].1 > mag[k - 1].1 && mag[k].1 >= mag[k + 1].1).map(|k| mag[k]).collect();
        pk.sort_by(|a, b| b.1.total_cmp(&a.1));
        let near = fr.iter().min_by(|a, b| (a.t - t - 0.085).abs().total_cmp(&(b.t - t - 0.085).abs())).unwrap();
        println!("t {t}: peaks {:?}  path {:.2}", pk.iter().take(6).map(|p| p.0 as i64).collect::<Vec<_>>(), near.f0);
    }
    for (m, n) in hist.iter().enumerate() { if *n > 0 { println!("  midi {m}: {n}"); } }
    if std::env::var("TOMIDI_PATH").is_ok() { for f in fr.iter().step_by(5) { println!("{:.2} {:.1} p{:.2} {:.0}dB", f.t, f.f0, f.p, f.db); } }
    let (notes, tune) = togeda_project::transcribe::melody(&x, SR, Default::default());
    println!("tune {tune:.2}, {} notes", notes.len());
    let lens: Vec<(i64, f64)> = notes.iter().map(|n| (n.pitch, n.b - n.a)).collect();
    println!("key {:?}", togeda_project::transcribe::key_of(&lens));
    let mut ls: Vec<f64> = lens.iter().map(|l| l.1).collect(); ls.sort_by(f64::total_cmp);
    if !ls.is_empty() { println!("lengths p10 {:.2} p50 {:.2} p90 {:.2}", ls[ls.len() / 10], ls[ls.len() / 2], ls[ls.len() * 9 / 10]); }
    for n in notes.iter().take(60) { println!("  {:.2}-{:.2} {:.2} sure {:.2} {:.0}dB", n.a, n.b, n.raw, n.sure, n.db); }
}

// ---------- edge cases (Leo 2026-12-11, "make this algo bulletproof run edgecases") ----------

/// What every conversion must hold, whatever went in: no panic; notes 0-127 with finite starts, lengths over 0 and
/// velocities 1-127 inside the heard stretch (a grid move aside); sure 0..1; bend 0..1 at finite ticks; and every
/// result places as a track and clip.
fn sound(ed: &mut Editor, got: &[tomidi::Heard2], lo: f64, hi: f64, grid: f64) -> Result<usize, String> {
    let slack = grid.max(BEAT) / 2.0 + 1.0; // a start may move half a grid step toward the grid
    let mut n = 0;
    for h in got {
        for m in &h.notes {
            if !(0..=127).contains(&m.p) { return Err(format!("pitch {}", m.p)); }
            if !(1..=127).contains(&m.v) { return Err(format!("velocity {}", m.v)); }
            if !m.t.is_finite() || !m.d.is_finite() || m.d <= 0.0 { return Err(format!("time {} {}", m.t, m.d)); }
            if m.t < lo - slack || m.t > hi + slack { return Err(format!("note at {} outside {lo}..{hi}", m.t)); }
            if !(0.0..=1.0).contains(&m.sure) { return Err(format!("sure {}", m.sure)); }
        }
        for (t, v) in &h.bend { if !t.is_finite() || !(0.0..=1.0).contains(v) { return Err(format!("bend {t} {v}")); } }
        if !h.notes.is_empty() { ed.place_heard(h).map_err(|e| format!("place: {e}"))?; }
        n += h.notes.len();
    }
    Ok(n)
}

/// One file on one clip (`o` frames into it, `n` long, channel `ch`), heard every way; returns what each kind made
/// (Err for a refusal, which must be a plain message) or panics with the case's name.
fn every_way(name: &str, chs: Vec<Vec<f32>>, hits: Vec<f64>, o: f64, n: f64, ch: Option<i64>, setup: &dyn Fn(&mut Editor)) -> Vec<String> {
    let mut out = vec![];
    for kind in Kind::ALL {
        for (bend, sens, shortest, grid, amount) in [(false, 0.5, 70.0, BEAT / 4.0, 0.5), (true, 0.0, 20.0, 1.0, 1.0), (true, 1.0, 1000.0, BEAT / 6.0, 1.0)] {
            let opts = Opts { bend, sensitivity: sens, shortest_ms: shortest, grid, amount, ..Opts::new(kind) };
            let (chs, hits) = (chs.clone(), hits.clone());
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut ed = fresh();
                setup(&mut ed);
                let t = ed.add_track("Vox", None, None);
                let mut nc = NewClip::audio(&t, 0.0, "h", n, "take");
                nc.offset = o;
                nc.ch = ch;
                ed.add_clip(nc, true);
                let song = ed.song();
                let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
                let (lo, hi) = (c.span.s, c.end_tick);
                let files: HashMap<String, Vec<Vec<f32>>> = [("h".to_string(), chs)].into();
                let hm: HashMap<String, Vec<f64>> = [("h".to_string(), hits)].into();
                match tomidi::hear(&song, &tomidi::sources_of(&song, [&*c], None), SR, |h| files.get(h).map(|v| v.as_slice()), |h| hm.get(h).map(|v| v.as_slice()), &opts) {
                    Ok(got) => sound(&mut ed, &got, lo, hi, opts.grid).map(|n| format!("{n}")),
                    Err(e) => { assert!(!e.is_empty()); Ok(format!("refused: {e}")) }
                }
            }));
            match r {
                Ok(Ok(s)) => out.push(format!("{}: {s}", kind.word())),
                Ok(Err(e)) => out.push(format!("FAIL {name} / {} {opts:?}: {e}", kind.word())),
                Err(p) => out.push(format!("FAIL {name} / {} {opts:?}: panicked: {}", kind.word(), p.downcast_ref::<String>().cloned().or(p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())),
            }
        }
    }
    out
}

fn tone(hz: f64, secs: f64, amp: f64) -> Vec<f32> { (0..(secs * SR) as usize).map(|i| (amp * (2.0 * PI * hz * i as f64 / SR).sin()) as f32).collect() }
fn noise(secs: f64, amp: f64, seed: u64) -> Vec<f32> { let mut r = Rng(seed); (0..(secs * SR) as usize).map(|_| (amp * r.next()) as f32).collect() }

#[test]
fn edge_cases_never_break() {
    let none: &dyn Fn(&mut Editor) = &|_| {};
    let mut r = Rng(11);
    let tune_ = sing(&Take { notes: tune(&[60.0, 62.0, 64.0, 65.0, 67.0], 0.3, 0.35, 0.08), vib: 0.2, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.03, bright: 0.6 }, 4);
    let n = |v: &Vec<f32>| v.len() as f64;
    let every = |len: usize, step: usize| (0..len).step_by(step).map(|i| i as f64).collect::<Vec<f64>>();
    let mut cases: Vec<(&str, Vec<Vec<f32>>, Vec<f64>, f64, f64, Option<i64>)> = vec![];
    // Sizes.
    cases.push(("one sample", vec![vec![0.3]], vec![0.0], 0.0, 1.0, None));
    cases.push(("100 samples", vec![noise(100.0 / SR, 0.5, 1)], vec![0.0, 50.0], 0.0, 100.0, None));
    cases.push(("20 ms tone", vec![tone(440.0, 0.02, 0.5)], vec![0.0], 0.0, 960.0, None));
    cases.push(("60 ms tone", vec![tone(440.0, 0.06, 0.5)], vec![0.0], 0.0, 2880.0, None));
    // Levels and bad samples.
    let silence = vec![0f32; (3.0 * SR) as usize];
    cases.push(("silence", vec![silence.clone()], vec![], 0.0, n(&silence), None));
    cases.push(("denormals", vec![vec![1e-40f32; (2.0 * SR) as usize]], vec![], 0.0, 2.0 * SR, None));
    cases.push(("DC offset", vec![tune_.iter().map(|x| x + 0.6).collect()], vec![], 0.0, n(&tune_), None));
    cases.push(("clipped hard", vec![tune_.iter().map(|x| (x * 40.0).clamp(-1.0, 1.0)).collect()], vec![], 0.0, n(&tune_), None));
    cases.push(("over full scale", vec![tune_.iter().map(|x| x * 30.0).collect()], vec![], 0.0, n(&tune_), None));
    cases.push(("-90 dB", vec![tune_.iter().map(|x| x * 3e-5).collect()], vec![], 0.0, n(&tune_), None));
    let mut nan = tune_.clone();
    for i in (0..nan.len()).step_by(4801) { nan[i] = f32::NAN; }
    nan[1000] = f32::INFINITY;
    nan[2000] = f32::NEG_INFINITY;
    cases.push(("NaN and inf samples", vec![nan.clone()], vec![0.0, 24000.0], 0.0, n(&nan), None));
    cases.push(("all NaN", vec![vec![f32::NAN; 48000]], vec![0.0, 100.0], 0.0, 48000.0, None));
    cases.push(("loud noise", vec![noise(3.0, 0.9, 2)], every(144000, 12000), 0.0, 144000.0, None));
    cases.push(("one click", vec![{ let mut v = vec![0f32; 96000]; v[48000] = 1.0; v }], vec![48000.0], 0.0, 96000.0, None));
    // Pitch extremes.
    cases.push(("30 Hz (below range)", vec![tone(30.0, 2.0, 0.5)], vec![], 0.0, 96000.0, None));
    cases.push(("41 Hz", vec![tone(41.0, 2.0, 0.5)], vec![], 0.0, 96000.0, None));
    cases.push(("1550 Hz", vec![tone(1550.0, 2.0, 0.5)], vec![], 0.0, 96000.0, None));
    cases.push(("5 kHz (above range)", vec![tone(5000.0, 2.0, 0.5)], vec![], 0.0, 96000.0, None));
    cases.push(("23 kHz (past Nyquist of 16 k)", vec![tone(23000.0, 2.0, 0.5)], vec![], 0.0, 96000.0, None));
    let gliss: Vec<f32> = { let mut ph = 0.0; (0..(4.0 * SR) as usize).map(|i| { ph += 2.0 * PI * midi_to_hz(36.0 + 60.0 * i as f64 / (4.0 * SR)) / SR; (0.4 * ph.sin()) as f32 }).collect() };
    cases.push(("5-octave glide", vec![gliss.clone()], vec![], 0.0, n(&gliss), None));
    let octaves: Vec<f32> = (0..20).flat_map(|i| tone(if i % 2 == 0 { 220.0 } else { 440.0 }, 0.1, 0.5)).collect();
    cases.push(("octave jumps every 100 ms", vec![octaves.clone()], vec![], 0.0, n(&octaves), None));
    let two: Vec<f32> = tone(220.0, 2.0, 0.3).iter().zip(tone(330.0, 2.0, 0.3)).map(|(a, b)| a + b).collect();
    cases.push(("two voices", vec![two.clone()], vec![], 0.0, n(&two), None));
    // Drums' hits that make no sense.
    let (beat, bh) = pattern(drum, &["kick", "hat", "snare", "hat"], 0.25);
    cases.push(("no hits", vec![beat.clone()], vec![], 0.0, n(&beat), None));
    cases.push(("hits outside the file", vec![beat.clone()], vec![-500.0, 1e9, f64::NAN, f64::INFINITY], 0.0, n(&beat), None));
    cases.push(("hits unsorted and twice", vec![beat.clone()], { let mut h = bh.clone(); h.reverse(); h.extend(bh.iter().copied()); h }, 0.0, n(&beat), None));
    cases.push(("a hit every 2 ms", vec![beat.clone()], every(beat.len(), 96), 0.0, n(&beat), None));
    // Clips and channels.
    cases.push(("clip past the file's end", vec![tune_.clone()], vec![1000.0], 0.0, n(&tune_) * 3.0, None));
    cases.push(("clip starting past the file", vec![tune_.clone()], vec![], n(&tune_) + 100.0, 48000.0, None));
    cases.push(("channel 5 of a mono file", vec![tune_.clone()], vec![0.0], 0.0, n(&tune_), Some(5)));
    cases.push(("no channels", vec![], vec![0.0], 0.0, 48000.0, None));
    cases.push(("channels of different lengths", vec![tune_.clone(), tune_[..1000].to_vec()], vec![0.0], 0.0, n(&tune_), None));
    cases.push(("stereo out of phase", vec![tune_.clone(), tune_.iter().map(|x| -x).collect()], vec![0.0], 0.0, n(&tune_), None));
    cases.push(("offset into the file", vec![tune_.clone()], bh.clone(), 30000.0, n(&tune_) - 30000.0, None));
    let _ = r.next();
    let mut lines = vec![];
    let mut fails = vec![];
    for (name, chs, hits, o, len, ch) in cases {
        let got = every_way(name, chs, hits, o, len, ch, none);
        fails.extend(got.iter().filter(|g| g.starts_with("FAIL")).cloned());
        lines.push(format!("{name:<34} {}", got.iter().step_by(3).map(|s| s.replace("refused: ", "✗ ")).collect::<Vec<_>>().join(" · ")));
    }
    // The project's own tempo and scale.
    let setups: Vec<(&str, Box<dyn Fn(&mut Editor)>)> = vec![
        ("tempo 20", Box::new(|e: &mut Editor| e.set_tempo(20.0, 0.0))),
        ("tempo 999", Box::new(|e: &mut Editor| e.set_tempo(999.0, 0.0))),
        ("7/8", Box::new(|e: &mut Editor| e.set_sig(7, 8))),
        ("tempo ramp", Box::new(|e: &mut Editor| { e.edit_tempo(&[togeda_project::edit::TempoPut { id: None, tick: Some(BEAT), bpm: Some(60.0), ramp: Some(true) }, togeda_project::edit::TempoPut { id: None, tick: Some(BEAT * 4.0), bpm: Some(200.0), ramp: Some(false) }], &[]).unwrap(); })),
        ("scale D dorian", Box::new(|e: &mut Editor| e.set_scale(Some((2, "dorian"))))),
        ("scale unknown mode", Box::new(|e: &mut Editor| e.set_scale(Some((11, "nonsense"))))),
    ];
    for (name, s) in &setups {
        let got = every_way(name, vec![tune_.clone()], bh.clone(), 0.0, n(&tune_), None, s.as_ref());
        fails.extend(got.iter().filter(|g| g.starts_with("FAIL")).cloned());
        lines.push(format!("{name:<34} {}", got.iter().step_by(3).cloned().collect::<Vec<_>>().join(" · ")));
    }
    println!("\n{}", lines.join("\n"));
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
}

/// Random audio (tones, glides, noise, clicks, silence, bad samples), random settings, clips and ranges: whatever
/// comes in, every kind keeps `sound`'s rules. `TOMIDI_FUZZ=<rounds>` for more (default 60).
#[test]
fn random_audio_and_settings_never_break() {
    let rounds: u64 = std::env::var("TOMIDI_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let mut fails = vec![];
    let mut seen: std::collections::BTreeMap<String, usize> = Default::default();
    for seed in 1..=rounds {
        let mut r = Rng(seed * 7919);
        let u = |r: &mut Rng| (r.next() + 1.0) / 2.0;
        let secs = 0.01 + 6.0 * u(&mut r).powi(2);
        let len = (secs * SR) as usize;
        let chans = (u(&mut r) * 3.0) as usize; // 0, 1 or 2
        let mut chs: Vec<Vec<f32>> = vec![];
        for _ in 0..chans {
            let mut x = vec![0f32; len];
            for _ in 0..(1 + (u(&mut r) * 6.0) as usize) {
                let (a, b) = { let a = (u(&mut r) * len as f64) as usize; (a, (a + (u(&mut r) * len as f64 * 0.5) as usize).min(len)) };
                let amp = 10f64.powf(-4.0 * u(&mut r)) * if u(&mut r) < 0.1 { 20.0 } else { 1.0 };
                let (f0, f1) = (20.0 * 2f64.powf(10.0 * u(&mut r)), 20.0 * 2f64.powf(10.0 * u(&mut r)));
                let kind = (u(&mut r) * 4.0) as usize;
                let mut ph = 0.0;
                for i in a..b {
                    let k = (i - a) as f64 / (b - a).max(1) as f64;
                    ph += 2.0 * PI * (f0 + (f1 - f0) * k) / SR;
                    x[i] += (amp * match kind { 0 => ph.sin(), 1 => (0..6).map(|h| (ph * (h + 1) as f64).sin() * 0.6f64.powi(h)).sum(), 2 => r.next(), _ => if i == a { 1.0 } else { 0.0 } }) as f32;
                }
            }
            if u(&mut r) < 0.15 { for _ in 0..5 { let i = (u(&mut r) * len as f64) as usize; if i < len { x[i] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][(u(&mut r) * 2.99) as usize]; } } }
            if u(&mut r) < 0.2 { x.truncate((u(&mut r) * len as f64) as usize); }
            chs.push(x);
        }
        let hits: Vec<f64> = (0..(u(&mut r) * 40.0) as usize).map(|_| if u(&mut r) < 0.05 { f64::NAN } else { (u(&mut r) * 1.2 - 0.1) * len as f64 }).collect();
        let o = if u(&mut r) < 0.3 { u(&mut r) * len as f64 } else { 0.0 };
        let n = ((len as f64 - o) * (0.2 + u(&mut r) * 1.2)).max(1.0);
        let ch = if u(&mut r) < 0.2 { Some((u(&mut r) * 3.0) as i64) } else { None };
        let range = (u(&mut r) < 0.3).then(|| { let a = u(&mut r) * 8.0 * BEAT; (a, a + u(&mut r) * 8.0 * BEAT) });
        for kind in Kind::ALL {
            let opts = Opts { bend: u(&mut r) < 0.5, key: u(&mut r) < 0.7, sensitivity: u(&mut r), shortest_ms: 20.0 + 980.0 * u(&mut r).powi(3),
                grid: [0.0, 1.0, BEAT / 6.0, BEAT / 4.0, BEAT * 4.0][(u(&mut r) * 4.99) as usize], amount: u(&mut r), ..Opts::new(kind) };
            let bpm = 20.0 + 400.0 * u(&mut r);
            let scale = u(&mut r) < 0.3;
            let (chs, hits) = (chs.clone(), hits.clone());
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut ed = fresh();
                ed.set_tempo(bpm, 0.0);
                if scale { ed.set_scale(Some(((seed % 12) as i64, ["major", "minor", "dorian"][(seed % 3) as usize]))); }
                let t = ed.add_track("Vox", None, None);
                let mut nc = NewClip::audio(&t, BEAT * (seed % 5) as f64, "h", n, "take");
                nc.offset = o;
                nc.ch = ch;
                ed.add_clip(nc, true);
                let song = ed.song();
                let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
                let (lo, hi) = match range { Some((a, b)) => (a.max(c.span.s), b.min(c.end_tick)), None => (c.span.s, c.end_tick) };
                let files: HashMap<String, Vec<Vec<f32>>> = [("h".to_string(), chs)].into();
                let hm: HashMap<String, Vec<f64>> = [("h".to_string(), hits)].into();
                let src = tomidi::sources_of(&song, [&*c], range);
                match tomidi::hear(&song, &src, SR, |h| files.get(h).map(|v| v.as_slice()), |h| hm.get(h).map(|v| v.as_slice()), &opts) {
                    Ok(got) => sound(&mut ed, &got, lo, hi, opts.grid).map(|n| if n > 0 { "notes".to_string() } else { "none".into() }),
                    Err(e) => if e.is_empty() { Err("an empty refusal".into()) } else { Ok(e.split(':').next_back().unwrap_or("").trim().to_string()) },
                }
            }));
            match res {
                Ok(Ok(what)) => *seen.entry(what).or_insert(0) += 1,
                Ok(Err(e)) => fails.push(format!("seed {seed} {}: {e}", kind.word())),
                Err(p) => fails.push(format!("seed {seed} {}: panicked: {}", kind.word(), p.downcast_ref::<String>().cloned().or(p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())),
            }
        }
    }
    println!("{rounds} rounds: {seen:?}");
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
}

/// A long take: ten minutes of singing is heard in seconds, its path in blocks (memory stays flat). A debug build
/// (CI) hears five minutes, still more than two blocks, and isn't timed.
#[test]
fn a_ten_minute_take() {
    let secs = if cfg!(debug_assertions) { 300.0 } else { 600.0 };
    let t = Take { notes: tune(&[60.0, 62.0, 64.0, 65.0, 67.0, 65.0, 64.0, 62.0], 0.3, 0.35, 0.1), vib: 0.2, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.03, bright: 0.6 };
    let one = sing(&t, 9);
    let long: Vec<f32> = one.iter().copied().cycle().take((secs * SR) as usize).collect();
    let started = std::time::Instant::now();
    let (_, got) = convert(long, exact(Kind::Melody), None);
    let took = started.elapsed().as_secs_f64();
    let reps = secs / (one.len() as f64 / SR);
    println!("{} min: {} notes ({:.0} expected) in {took:.1} s", secs / 60.0, got[0].notes.len(), reps * 8.0);
    assert!((got[0].notes.len() as f64 - reps * 8.0).abs() <= reps * 8.0 * 0.03, "{}", got[0].notes.len());
    if !cfg!(debug_assertions) { assert!(took < 30.0, "{took}"); }
}

/// Several clips: two overlapping on one track and one on another make one new track each; converting again names
/// the next ones "… 2"; a range across both clips takes only its part.
#[test]
fn clips_on_two_tracks_and_twice() {
    let t = Take { notes: tune(&[60.0, 64.0, 67.0], 0.2, 0.3, 0.1), vib: 0.1, slide: 0.0, noise: 0.002, off: 0.0, wander: 0.0, bright: 0.6 };
    let a = sing(&t, 1);
    let mut ed = fresh();
    let v = ed.add_track("Vox", None, None);
    let k = ed.add_track("Keys", None, None);
    ed.add_clip(NewClip::audio(&v, 0.0, "h", a.len() as f64, "one"), true);
    ed.add_clip(NewClip::audio(&v, BEAT, "h", a.len() as f64, "two"), true);
    ed.add_clip(NewClip::audio(&k, 0.0, "h", a.len() as f64, "three"), true);
    let files: HashMap<String, Vec<Vec<f32>>> = [("h".to_string(), vec![a])].into();
    for round in 0..2 {
        let song = ed.song();
        let src = tomidi::sources_of(&song, song.clips.iter().map(|c| &**c).filter(|c| c.blob.is_some()), if round == 0 { None } else { Some((BEAT * 1.5, BEAT * 2.5)) });
        let got = tomidi::hear(&song, &src, SR, |h| files.get(h).map(|v| v.as_slice()), |_| None, &Opts::new(Kind::Melody)).unwrap();
        assert_eq!(got.len(), 2, "one result a track");
        for h in &got {
            for w in h.notes.windows(2) { assert!(w[0].t + w[0].d <= w[1].t + 0.5, "melody notes don't overlap"); }
            ed.place_heard(h).unwrap();
        }
    }
    let names: Vec<String> = ed.song().tracks.iter().map(|t| t.name.clone()).collect();
    assert!(names.contains(&"Vox Melody".to_string()) && names.contains(&"Vox Melody 2".to_string()) && names.contains(&"Keys Melody 2".to_string()), "{names:?}");
}
