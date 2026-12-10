//! Kits that sort their hits (Leo 2026-11-30, "recs" 1 and 2 on the Demucs page; edit/kit.rs) and pads that crossfade
//! at their cuts: the checks of web/scripts/drum-sort-test.mjs (deleted with the web editor) on the same made-up drums (the same random numbers), kept
//! when the TypeScript model went with the web editor (web removal step 5).

use togeda_project::edit::kit::{alikeness, before_of, hit_sound, pad_slice, sort_kit, HitSound, Label, ALIKE_HITS, MORE_KEY, PAD_FADE};

const SR: usize = 48000;
const SRF: f64 = 48000.0;

/// drum-sort-test.mjs's random numbers: one sequence for the whole test, in the same order.
struct Rnd(u32);
impl Rnd {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 as f64 / 4294967296.0) * 2.0 - 1.0
    }
    /// A kick's falling sine.
    fn kick(&mut self, n: usize, a: f64) -> Vec<f32> {
        let mut ph = 0.0;
        (0..n).map(|i| { let t = i as f64 / SRF; ph += 2.0 * std::f64::consts::PI * (50.0 + 90.0 * (-t / 0.03).exp()) / SRF; (a * ph.sin() * (-t / 0.15).exp()) as f32 }).collect()
    }
    /// A snare's crack of noise (to about 5 kHz) over a tone.
    fn snare(&mut self, n: usize, a: f64) -> Vec<f32> {
        let mut lp = 0.0;
        (0..n).map(|i| {
            let t = i as f64 / SRF;
            lp += 0.45 * (self.next() - lp);
            (a * (0.7 * lp * (-t / 0.07).exp() + 0.4 * (2.0 * std::f64::consts::PI * 190.0 * t).sin() * (-t / 0.04).exp())) as f32
        }).collect()
    }
    /// Hats' noise up high.
    fn hat(&mut self, n: usize, a: f64, tau: f64) -> Vec<f32> {
        let (mut p1, mut p2) = (0.0, 0.0);
        (0..n).map(|i| { let x = self.next(); let d1 = x - p1; let d2 = d1 - p2; p1 = x; p2 = d1; (a * 0.5 * d2 * (-(i as f64) / SRF / tau).exp()) as f32 }).collect()
    }
}

fn sweep(n: usize, a: f64, f0: f64, f1: f64, tau: f64) -> Vec<f32> {
    let mut ph = 0.0;
    (0..n).map(|i| { let t = i as f64 / SRF; ph += 2.0 * std::f64::consts::PI * (f0 + f1 * (-t / 0.02).exp()) / SRF; (a * ph.sin() * (-t / tau).exp()) as f32 }).collect()
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> { a.iter().zip(b).map(|(x, y)| x + y).collect() }
fn hit(x: Vec<f32>) -> HitSound { hit_sound(&[x], SRF, None) }
fn names(pads: &[togeda_project::edit::kit::Pad]) -> String { pads.iter().map(|p| format!("{} {}", p.key, p.name)).collect::<Vec<_>>().join(", ") }

#[test]
fn hits_are_named_by_their_sound_and_alike_ones_share_a_pad() {
    let mut r = Rnd(7);
    // A bar of 8ths at 120 BPM: K H S H K(soft) H S OH, each hit its own (different noise), a few dB apart.
    let step = SR / 4;
    let pattern = [("kick", 0.9), ("hat", 0.5), ("snare", 0.8), ("hat", 0.35), ("kick", 0.45), ("hat", 0.5), ("snare", 0.8), ("openhat", 0.5)];
    let len = step * pattern.len();
    let mut mono = vec![0f32; len];
    for (j, &(k, a)) in pattern.iter().enumerate() {
        let x = match k { "kick" => r.kick(step, a), "snare" => r.snare(step, a), "hat" => r.hat(step, a, 0.02), _ => r.hat(step, a, 0.1) };
        for (i, v) in x.iter().enumerate() { mono[j * step + i] += v; }
    }
    let src = vec![mono.clone()];
    let pieces: Vec<(f64, f64)> = (0..pattern.len()).map(|j| ((j * step) as f64 - 96.0, if j + 1 < pattern.len() { ((j + 1) * step) as f64 - 96.0 } else { len as f64 })).map(|(a, b)| (a.max(0.0), b)).collect();
    let audio: Vec<Vec<Vec<f32>>> = pieces.iter().map(|&(a, b)| pad_slice(&src, 0.0, len as f64, a, b)).collect();
    let sounds: Vec<HitSound> = audio.iter().zip(&pieces).map(|(chs, &(a, _))| hit_sound(chs, SRF, Some(&before_of(&src, a)))).collect();

    use Label::*;
    assert_eq!(sounds.iter().map(|s| s.label).collect::<Vec<_>>(), vec![Kick, Hat, Snare, Hat, Kick, Hat, Snare, OpenHat], "each hit named by its sound");
    let (pads, of) = sort_kit(&sounds, true, None, 120).unwrap();
    assert_eq!(names(&pads), "36 Kick, 38 Snare, 42 Hat, 46 Open Hat", "alike hits are one pad, on General MIDI's keys");
    assert!(of.iter().enumerate().all(|(i, x)| pads[x.0].label == Some(sounds[i].label)), "each hit plays a pad of its own name");
    let (vk, vh) = (of[4].1, of[3].1);
    let want = 127.0 * 10f64.powf((sounds[4].db - sounds[0].db) / 40.0);
    assert!(of[0].1 == 127 && (vk as f64 - want).abs() < 1.0 && vk < 100 && vk > 80, "the soft kick is the loud kick's pad at a lower velocity (127 and {vk}: 6 dB down)");
    assert!(of[1].1.max(of[5].1) == 127 && vh < of[1].1.min(of[5].1) - 5, "the soft hat too ({vh}, the others {} and {})", of[1].1, of[5].1);
    let (each, each_of) = sort_kit(&sounds, false, None, 120).unwrap();
    assert!(each.len() == 8 && each.iter().take(4).map(|p| p.name.as_str()).collect::<Vec<_>>() == ["Kick", "Kick 2", "Snare", "Snare 2"] && each_of.iter().all(|x| x.1 == 127),
        "without grouping a pad a hit, named in turn ({})", names(&each));

    // The two views: a hat 6 dB down is as alike as itself; a kick and a snare aren't.
    assert!(alikeness(&sounds[1], &sounds[5]) > ALIKE_HITS && alikeness(&sounds[0], &sounds[2]) < 0.6,
        "alikeness: hats {:.2}, kick and snare {:.2}", alikeness(&sounds[1], &sounds[5]), alikeness(&sounds[0], &sounds[2]));
    // A bell-like blip high up is a perc, not a hat (no noise).
    let blip = hit((0..9600).map(|i| (0.8 * (2.0 * std::f64::consts::PI * 7000.0 * i as f64 / SRF).sin() * (-(i as f64) / 2000.0).exp()) as f32).collect());
    assert_eq!(blip.label, Perc, "a high tone is a perc (noise {})", blip.noise);
    let cym = hit(r.hat(SR, 0.6, 0.5));
    assert_eq!(cym.label, Cymbal, "a long noise up high is a cymbal ({} ms)", cym.decay_ms);

    // Pads back to back give the audio back: each fades in over PAD_FADE from its cut and the one before fades out over it.
    let mut sum = vec![0f32; len];
    for (j, &(a, _)) in pieces.iter().enumerate() {
        let x = &audio[j][0];
        for (i, v) in x.iter().enumerate() { if a as usize + i < len { sum[a as usize + i] += v; } }
    }
    let worst = (0..len - PAD_FADE).map(|i| (sum[i] - mono[i]).abs()).fold(0f32, f32::max); // the clip's own end fades out
    assert!(worst < 1e-6, "pads back to back are the audio again, no dip at the cuts (largest difference {worst:e})");
    assert!(audio[0][0].len() == (pieces[0].1 - pieces[0].0) as usize + PAD_FADE && audio[7][0].len() == (pieces[7].1 - pieces[7].0) as usize,
        "a pad runs PAD_FADE past its cut, the last one ends at its clip's end");
    assert_eq!(audio[0][0][0], mono[0], "a pad on the file's start keeps its first sample (no fade-in over a hit right there)");

    // The slice check of 2026-11-30 on real loops: a house kick thumping at 100 Hz is a kick (not a tom), a tom at 200 Hz
    // a tom, a kick with a hat on it still a kick, and a ride cut at the next hit (436 ms on) a cymbal.
    let house = hit(sweep(SR / 2, 0.9, 100.0, 120.0, 0.12));
    assert_eq!(house.label, Kick, "a house kick thumping at 100 Hz is a kick ({} Hz, sub {})", house.low_hz, house.sub);
    let tom = hit(sweep(SR / 2, 0.8, 200.0, 60.0, 0.25));
    assert_eq!(tom.label, Tom, "a tom at 200 Hz is a tom ({} Hz)", tom.low_hz);
    let kh = sweep(SR / 2, 0.8, 60.0, 120.0, 0.15);
    let hh = r.hat(SR / 2, 0.9, 0.02);
    let kick_hat = hit(add(&kh, &hh));
    assert_eq!(kick_hat.label, Kick, "a kick with a hat on it is a kick (low {:.2} in the attack, {:.2} with the body)", kick_hat.low, kick_hat.low_all);
    let n436 = (0.436 * SRF).round() as usize;
    let ride = hit(r.hat(n436, 0.6, 1.5));
    assert_eq!(ride.label, Cymbal, "a ride cut at the next hit, 436 ms on, is a cymbal ({} ms)", ride.decay_ms);
    // The third check: a ride's stick ping falls fast and its wash slowly; a 90 ms kick with no fall to see is a kick.
    let ping = r.hat(n436, 0.9, 0.012);
    let wash = r.hat(n436, 0.2, 2.0);
    let ride2 = hit(add(&ping, &wash));
    assert_eq!(ride2.label, Cymbal, "a ride's ping over its wash, cut at 436 ms, is a cymbal ({} ms)", ride2.decay_ms);
    let flat = hit(sweep((0.09 * SRF).round() as usize, 0.9, 110.0, 0.0, 0.05));
    assert_eq!(flat.label, Kick, "a 90 ms kick at 110 Hz with no fall is a kick (sweep {}, {} ms)", flat.sweep, flat.decay_ms);
    // A pad plays only its own slice: no note may outlast it by more than 20 ms.
    let k_a = r.kick((0.23 * SRF).round() as usize, 0.9);
    let k_b = r.kick((0.44 * SRF).round() as usize, 0.85);
    let (longest, _) = sort_kit(&[hit(k_a.clone()), hit(k_b)], true, None, 120).unwrap();
    assert_eq!(longest.len(), 2, "a kick in a slot over 20 ms longer than the loudest gets its own pad, no gap ({})", names(&longest));
    let softer = r.kick((0.23 * SRF).round() as usize + 500, 0.4);
    let (near, near_of) = sort_kit(&[hit(k_a), hit(softer)], true, None, 120).unwrap();
    assert!(near.len() == 1 && near_of[1].1 < 100, "one 10 ms longer and softer shares the loud one's pad at its velocity ({} pads, velocity {})", near.len(), near_of[1].1);

    // A Tom that sounds like the loop's Kick is a Kick; a real tom stays a Tom.
    let kick_s = hit(r.kick(SR / 2, 0.9));
    let tom_s = hit(sweep(SR / 2, 0.8, 110.0, 40.0, 0.2));
    let like_kick = HitSound { label: Tom, ..kick_s.clone() };
    let (kt, kt_of) = sort_kit(&[kick_s.clone(), tom_s.clone(), like_kick], true, None, 120).unwrap();
    assert!(kt.iter().map(|p| p.name.as_str()).collect::<Vec<_>>() == ["Kick", "Tom"] && kt_of[2].0 == 0,
        "a Tom alike the Kick plays the Kick; a tom at 110 Hz stays Tom ({}; alike {:.2})", names(&kt), alikeness(&kick_s, &tom_s));

    // A closed hat over an open hat still ringing is a hat: only what it adds rings.
    let ring = r.hat(SR, 0.25, 0.4);
    let ch = r.hat(SR / 4, 0.6, 0.02);
    let over = hit_sound(&[add(&ch, &ring[SR / 2..])], SRF, Some(&[ring[SR / 2 - 2048..SR / 2].to_vec()]));
    assert_eq!(over.label, Hat, "a closed hat over an open hat's ring is a hat ({} ms)", over.decay_ms);

    // Alike hits cut a little differently: each note moves so its hit lands where the piece's did.
    let kk = r.kick(9000, 0.9);
    let (mut k1, mut k2) = (vec![0f32; 9600], vec![0f32; 9600]);
    k1[96..96 + 9000].copy_from_slice(&kk);
    for (i, v) in kk.iter().enumerate() { k2[300 + i] = v * 0.7; }
    let (lagged, lag_of) = sort_kit(&[hit(k1), hit(k2)], true, None, 120).unwrap();
    assert!(lagged.len() == 1 && (lag_of[1].2 - 204).abs() <= 2 && lag_of[0].2 == 0, "a shared pad's note moves by its hit's place in its slice ({} frames, cut 204 apart)", lag_of[1].2);
    // A name's third pad and every Perc go past General MIDI's drums, on no key that names another sound.
    let mut kicks: Vec<HitSound> = (0..3).map(|j| { let mut s = sounds[0].clone(); s.shape[j * 5] -= 60.0; s }).collect();
    kicks.push(blip.clone());
    let (more, _) = sort_kit(&kicks, false, None, 120).unwrap();
    assert_eq!(names(&more), format!("36 Kick, 35 Kick 2, {MORE_KEY} Kick 3, {} Perc", MORE_KEY + 1), "further pads from key {MORE_KEY}");

    // Too many sounds for the keys: a clear error, not a kit that plays wrong.
    let many: Vec<HitSound> = (0..90).map(|i| { let mut s = sounds[0].clone(); s.shape[i % 48] -= 50.0; s.db = -(i as f64); s }).collect();
    let err = sort_kit(&many, false, None, 120).unwrap_err();
    assert!(err.contains("more than a kit's keys"), "90 different sounds are refused ({err})");
}
