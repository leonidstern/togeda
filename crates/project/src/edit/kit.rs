//! Slice to MIDI Track and New Drum Kit (Leo 2026-11-30, sample cutting pick 5; web kitMake.ts, sampler.ts and
//! drumSort.ts): pieces of audio become pads of an Apple AUSampler kit on a new MIDI track, and a MIDI clip plays
//! them where the audio played, so it sounds as before and the notes can be moved, quantized or replaced.
//!
//! At transients the hits are sorted into a drum kit: each hit is heard as its attack (the first 43 ms) and what
//! follows (the next 43 ms), as band levels, named from where its energy sits (Kick, Snare, Hat, Open Hat, Tom,
//! Cymbal, Perc) on its General MIDI key, and hits that sound alike share the loudest of them as one pad, each note
//! at its own velocity. From clips a pad a clip, named the same way; on the grid the chops stay in order from key 36.
//!
//! The kit's state holds no paths: each pad's file is `togeda-audio:<sha256>`, which each Mac's app puts its own
//! Audio Files path in place of (Bridge::localKit). Pads are 24-bit WAVs (AUSampler streams float WAVs with gaps).
use super::*;
use super::cutting::ticks_for;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const SAMPLER_ID: &str = "AU:aumu:samp:appl";
/// The first pad's key (GM's kick) and the highest key that plays in tune.
pub const FIRST_KEY: i64 = 36;
pub const LAST_KEY: i64 = 120;
pub const KIT_MAX: usize = (LAST_KEY - FIRST_KEY + 1) as usize;
/// The first key past General MIDI's drums.
pub const MORE_KEY: i64 = 84;
pub const AUDIO_REF: &str = "togeda-audio:";
/// AUSampler plays a zone 7.3 dB under its file at velocity 127 (measured on the Mac): each pad gets it back.
pub const KIT_GAIN_DB: f64 = 7.3;
/// Hits at least this alike, with the same name, are one pad.
pub const ALIKE_HITS: f64 = 0.88;
/// A pad's fades: 2 ms at 48 kHz.
pub const PAD_FADE: usize = 96;
/// The longest plug-in state a slot keeps in the project (model.ts MAX_FX_STATE).
pub const MAX_FX_STATE: usize = 240_000;

/// A piece of a clip's file, [a, b) in source frames.
#[derive(Clone, Debug)]
pub struct Piece { pub clip: String, pub a: f64, pub b: f64 }

/// How a kit's pads are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Drums, Clips, Chops }

/// The pieces (the same audio twice is one) and the notes that play them where they sat.
#[derive(Clone, Debug)]
pub struct Plan { pub pieces: Vec<Piece>, pub notes: Vec<(usize, f64, f64)>, pub s: f64, pub e: f64 }

pub fn plan(song: &Song, pieces: &[Piece]) -> Result<Plan, String> {
    if pieces.is_empty() { return Err("Nothing to make pads from.".into()); }
    let clip = |id: &str| song.clips.iter().find(|c| c.id == id).cloned();
    let mut cs = vec![];
    for p in pieces { cs.push(clip(&p.clip).ok_or("A clip went away.")?); }
    let at = |c: &Clip, f: f64| c.span.s + src_to_ticks(song, c, f - c.span.o, c.span.o);
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&x, &y| at(&cs[x], pieces[x].a).total_cmp(&at(&cs[y], pieces[y].a)));
    let (mut uniq, mut uc, mut notes): (Vec<Piece>, Vec<&Clip>, Vec<(usize, f64, f64)>) = (vec![], vec![], vec![]);
    for &k in &order {
        let (p, c) = (&pieces[k], &cs[k]);
        let i = match uniq.iter().zip(&uc).position(|(q, qc)| qc.blob == c.blob && qc.ch == c.ch && q.a == p.a && q.b == p.b) {
            Some(i) => i,
            None => { uniq.push(p.clone()); uc.push(c); uniq.len() - 1 }
        };
        let (tick, end) = (at(c, p.a), at(c, p.b));
        // As long as the slice played (AUSampler has no one-shot: a note-off ends it), at the project's tempo there.
        notes.push((i, tick, (end - tick).max(ticks_for(song, tick, p.b - p.a)).ceil().max(1.0)));
    }
    let s = cs.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min);
    let e = cs.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max);
    Ok(Plan { pieces: uniq, notes, s, e })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label { Kick, Snare, Hat, OpenHat, Tom, Cymbal, Perc }
impl Label {
    fn word(self) -> &'static str {
        match self { Label::Kick => "Kick", Label::Snare => "Snare", Label::Hat => "Hat", Label::OpenHat => "Open Hat", Label::Tom => "Tom", Label::Cymbal => "Cymbal", Label::Perc => "Perc" }
    }
    fn gm(self) -> &'static [i64] {
        match self { Label::Kick => &[36, 35], Label::Snare => &[38, 40], Label::Hat => &[42, 44], Label::OpenHat => &[46],
            Label::Tom => &[45, 47, 48, 50, 43, 41], Label::Cymbal => &[49, 57, 51, 59, 55, 52], Label::Perc => &[] }
    }
    fn order(self) -> usize { self as usize }
    fn noisy(self) -> bool { matches!(self, Label::Hat | Label::OpenHat | Label::Cymbal) }
}

#[derive(Clone, Debug)]
pub struct Pad { pub piece: usize, pub key: i64, pub name: String, pub label: Option<Label> }
/// A note: its pad, tick, length, velocity, and `lag` frames after `tick` so a shared pad's hit lands where this piece's did.
#[derive(Clone, Debug)]
pub struct KitNote { pub pad: usize, pub tick: f64, pub ticks: f64, pub v: i64, pub lag: i64 }
#[derive(Clone, Debug)]
pub struct Layout { pub pads: Vec<Pad>, pub notes: Vec<KitNote>, pub s: f64, pub e: f64 }

/// The pads and the notes that play them: `sounds` (hit_sound of each plan piece) for Drums and Clips.
pub fn layout(plan: &Plan, mode: Mode, sounds: Option<&[HitSound]>, alike: Option<f64>) -> Result<Layout, String> {
    let (pads, of): (Vec<Pad>, Vec<(usize, i64, i64)>) = if mode == Mode::Chops {
        if plan.pieces.len() > KIT_MAX {
            return Err(format!("That's {} sounds: a kit holds {KIT_MAX}. Pick a coarser grid or fewer hits.", plan.pieces.len()));
        }
        ((0..plan.pieces.len()).map(|i| Pad { piece: i, key: FIRST_KEY + i as i64, name: format!("Slice {:02}", i + 1), label: None }).collect(),
         (0..plan.pieces.len()).map(|i| (i, 127, 0)).collect())
    } else {
        let sounds = sounds.filter(|s| s.len() == plan.pieces.len()).ok_or("A piece has no sound read.")?;
        let k = sort_kit(sounds, mode == Mode::Drums && alike.unwrap_or(0.0) < 1.0, alike, LAST_KEY)?;
        (k.0, k.1)
    };
    let notes = plan.notes.iter().map(|&(p, tick, ticks)| KitNote { pad: of[p].0, tick, ticks, v: of[p].1, lag: of[p].2 }).collect();
    Ok(Layout { pads, notes, s: plan.s, e: plan.e })
}

/// "on keys 36, 38, 42" or "on keys 36-47".
pub fn keys_text(l: &Layout) -> String {
    let mut ks: Vec<i64> = l.pads.iter().map(|p| p.key).collect();
    ks.sort();
    if ks.len() == 1 { return format!("on key {}", ks[0]); }
    if ks.windows(2).all(|w| w[1] == w[0] + 1) { return format!("on keys {}-{}", ks[0], ks[ks.len() - 1]); }
    format!("on keys {}", ks.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", "))
}

/// "Kick, Snare, Hat ×2": the pads by name (None for chops).
pub fn pads_text(l: &Layout) -> Option<String> {
    if !l.pads.iter().any(|p| p.label.is_some()) { return None; }
    let mut n: Vec<(String, usize)> = vec![];
    for p in &l.pads {
        let w = p.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_string();
        match n.iter_mut().find(|x| x.0 == w) { Some(x) => x.1 += 1, None => n.push((w, 1)) }
    }
    Some(n.iter().map(|(w, c)| if *c > 1 { format!("{w} ×{c}") } else { w.clone() }).collect::<Vec<_>>().join(", "))
}

// ---------- the sampler's state ----------

enum P { S(String), B(bool), I(i64), R(f64), D(Vec<u8>), A(Vec<P>), M(Vec<(&'static str, P)>), Mo(Vec<(String, P)>) }

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }
fn num(x: f64) -> String { if x == x.trunc() && x.abs() < 1e21 { format!("{}", x as i64) } else { format!("{x}") } }
fn put(x: &P, pad: &str, out: &mut Vec<String>) {
    let dict = |kv: Vec<(&str, &P)>, out: &mut Vec<String>| {
        if kv.is_empty() { out.push(format!("{pad}<dict/>")); return; }
        out.push(format!("{pad}<dict>"));
        for (k, v) in kv { out.push(format!("{pad}\t<key>{}</key>", esc(k))); put(v, &format!("{pad}\t"), out); }
        out.push(format!("{pad}</dict>"));
    };
    match x {
        P::S(s) => out.push(format!("{pad}<string>{}</string>", esc(s))),
        P::B(b) => out.push(format!("{pad}<{b}/>")),
        P::I(i) => out.push(format!("{pad}<integer>{i}</integer>")),
        P::R(r) => out.push(format!("{pad}<real>{}</real>", num(*r))),
        P::D(d) => out.push(format!("{pad}<data>{}</data>", base64(d))),
        P::A(a) if a.is_empty() => out.push(format!("{pad}<array/>")),
        P::A(a) => { out.push(format!("{pad}<array>")); for y in a { put(y, &format!("{pad}\t"), out); } out.push(format!("{pad}</array>")); }
        P::M(m) => dict(m.iter().map(|(k, v)| (*k, v)).collect(), out),
        P::Mo(m) => dict(m.iter().map(|(k, v)| (k.as_str(), v)).collect(), out),
    }
}

pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    s
}

/// A zone: its key, the pad file's sha256 and dB on the zone.
#[derive(Clone, Debug)]
pub struct Zone { pub key: i64, pub hash: String, pub gain_db: f64 }

/// AUSampler's own default state (read from it on the Mac, 2026-11-30) with these zones and files in it, as XML.
fn sampler_xml(zones: &[Zone]) -> String {
    use P::*;
    let conn = |id: i64, control: i64, destination: i64, inverse: bool, range: Vec<(&'static str, P)>, source: i64, transform: i64| {
        let mut m = vec![("ID", I(id)), ("control", I(control)), ("destination", I(destination)), ("enabled", B(true)), ("inverse", B(inverse))];
        m.extend(range);
        m.extend([("source", I(source)), ("transform", I(transform))]);
        M(m)
    };
    let stage = |n: i64, time: f64, curve: i64| M(vec![("curve", I(curve)), ("stage", I(n)), ("time", R(time))]);
    const W0: i64 = 268435457;
    let refs = Mo(zones.iter().enumerate().map(|(i, z)| (format!("Sample:{}", W0 + i as i64), S(format!("{AUDIO_REF}{}", z.hash)))).collect());
    let layer = M(vec![
        ("Amplifier", M(vec![("ID", I(0)), ("enabled", B(true))])),
        ("Connections", A(vec![
            conn(0, 0, 816840704, false, vec![("scale", R(12800.0))], 300, 1),
            conn(1, 0, 1343225856, true, vec![("scale", R(-96.0))], 301, 2),
            conn(2, 0, 1343225856, true, vec![("scale", R(-96.0))], 7, 2),
            conn(3, 0, 1343225856, true, vec![("scale", R(-96.0))], 11, 2),
            conn(4, 0, 1344274432, false, vec![("max value", R(0.5080000162124634)), ("min value", R(-0.5080000162124634))], 10, 1),
            conn(7, 241, 816840704, false, vec![("max value", R(12800.0)), ("min value", R(-12800.0))], 224, 1),
            conn(8, 0, 816840704, false, vec![("max value", R(100.0)), ("min value", R(-100.0))], 242, 1),
            conn(6, 1, 816840704, false, vec![("max value", R(50.0)), ("min value", R(-50.0))], 268435456, 1),
            conn(5, 0, 1343225856, true, vec![("scale", R(-96.0))], 536870912, 1),
        ])),
        ("Envelopes", A(vec![M(vec![
            ("ID", I(0)),
            // Stage 5 is the release: its longest, 60 s, so a slice plays to its end (no one-shot in AUSampler).
            ("Stages", A(vec![stage(0, 0.0, 20), stage(1, 0.0, 22), stage(2, 0.0, 20), stage(3, 0.0, 20),
                M(vec![("level", R(1.0)), ("stage", I(4))]), stage(5, 60.0, 20), stage(6, 0.004999999888241291, 20)])),
            ("enabled", B(true)),
        ])])),
        ("Filters", M(vec![("ID", I(0)), ("cutoff", R(20000.0)), ("enabled", B(false)), ("resonance", R(-3.0))])),
        ("ID", I(0)),
        ("LFOs", A(vec![M(vec![("ID", I(0)), ("enabled", B(true))])])),
        ("Oscillator", M(vec![("ID", I(0)), ("enabled", B(true))])),
        ("Zones", A(zones.iter().enumerate().map(|(i, z)| M(vec![
            ("ID", I(i as i64)), ("enabled", B(true)), ("loop enabled", B(false)), ("max key", I(z.key)), ("min key", I(z.key)),
            ("root key", I(z.key)), ("waveform", I(W0 + i as i64)), ("gain", R(js_round((KIT_GAIN_DB + z.gain_db) * 10.0) / 10.0)),
        ])).collect())),
    ]);
    let data = [0u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 3, 132, 0, 0, 0, 0, 0, 0, 3, 133, 0, 0, 0, 0, 0, 0, 3, 134, 0, 0, 0, 0, 0, 0, 3, 135, 0, 0, 0, 0];
    let root = M(vec![
        ("AU version", R(1.0)),
        ("Instrument", M(vec![("Layers", A(vec![layer])), ("name", S("Togeda Kit".into()))])),
        ("coarse tune", I(0)),
        ("data", D(data.to_vec())),
        ("file-references", refs),
        ("fine tune", R(0.0)),
        ("gain", R(0.0)),
        ("manufacturer", I(1634758764)),
        ("name", S("Togeda Kit".into())),
        ("output", I(0)),
        ("pan", R(0.0)),
        ("subtype", I(1935764848)),
        ("type", I(1635085685)),
        ("version", I(0)),
        ("voice count", I(64)),
    ]);
    let mut out = vec![
        r#"<?xml version="1.0" encoding="UTF-8"?>"#.to_string(),
        r#"<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">"#.to_string(),
        r#"<plist version="1.0">"#.to_string(),
    ];
    put(&root, "", &mut out);
    out.push("</plist>".into());
    out.push(String::new());
    out.join("\n")
}

/// A kit's state as the project keeps it (base64 of the XML), keys checked: one zone a key, up to 120.
pub fn state(zones: &[Zone]) -> Result<String, String> {
    if zones.is_empty() { return Err("A kit needs at least one sound.".into()); }
    if zones.len() > KIT_MAX { return Err(format!("A kit holds at most {KIT_MAX} sounds (keys {FIRST_KEY} to {LAST_KEY}).")); }
    let mut keys = HashSet::new();
    for z in zones {
        if z.key < 0 || z.key > LAST_KEY { return Err(format!("Key {}: a kit's keys go up to {LAST_KEY} (higher ones play out of tune).", z.key)); }
        if !keys.insert(z.key) { return Err(format!("Key {} has two sounds.", z.key)); }
        if z.hash.len() != 64 || !z.hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) { return Err("A kit's sound is a file of the project.".into()); }
    }
    Ok(base64(sampler_xml(zones).as_bytes()))
}

/// A pad's file: a 24-bit PCM WAV (AUSampler streams float WAVs with gaps from about 0.43 s on).
pub fn pad_wav(chs: &[Vec<f32>], rate: u32) -> Vec<u8> {
    let k = chs.len().max(1) as u32;
    let n = chs.first().map_or(0, |c| c.len());
    let data = n as u32 * 3 * k;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF"); b.extend_from_slice(&(36 + data).to_le_bytes()); b.extend_from_slice(b"WAVE");
    b.extend_from_slice(b"fmt "); b.extend_from_slice(&16u32.to_le_bytes()); b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(k as u16).to_le_bytes()); b.extend_from_slice(&rate.to_le_bytes()); b.extend_from_slice(&(rate * 3 * k).to_le_bytes());
    b.extend_from_slice(&(3 * k as u16).to_le_bytes()); b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(b"data"); b.extend_from_slice(&data.to_le_bytes());
    for i in 0..n {
        for c in 0..k as usize {
            let x = chs.get(c).map_or(0.0, |ch| ch[i]).clamp(-1.0, 1.0) as f64;
            let q = js_round(if x < 0.0 { x * 8388608.0 } else { x * 8388607.0 }) as i32 & 0xffffff;
            b.extend_from_slice(&[(q & 0xff) as u8, ((q >> 8) & 0xff) as u8, ((q >> 16) & 0xff) as u8]);
        }
    }
    b
}

/// A piece's audio as its pad plays it, from its clip's file `src` (clip span `o`, `n`): faded in over PAD_FADE from
/// its cut (not at the file's start), and on past its end by PAD_FADE, faded out there, so back to back pads cross at
/// the cut and play the audio whole. At its clip's end it fades out inside.
pub fn pad_slice(src: &[Vec<f32>], o: f64, n_clip: f64, a: f64, b: f64) -> Vec<Vec<f32>> {
    let n = src.first().map_or(0, |c| c.len());
    let a = (a.max(0.0) as usize).min(n);
    let end = ((o + n_clip).max(0.0) as usize).min(n);
    let b0 = ((b.max(0.0) as usize).min(n)).max(a);
    let on = b0 < end && b0 + PAD_FADE <= n;
    let b = if on { b0 + PAD_FADE } else { b0 };
    let fin = if a > 0 { PAD_FADE.min((b0 - a) / 4) } else { 0 };
    let fout = if on { PAD_FADE } else { PAD_FADE.min((b0 - a) / 4) };
    src.iter().map(|ch| {
        let mut r = ch[a..b].to_vec();
        for k in 0..fin { r[k] = (r[k] as f64 * (k as f64 / fin as f64)) as f32; }
        let len = r.len();
        for k in 0..fout { r[len - 1 - k] = (r[len - 1 - k] as f64 * ((k + on as usize) as f64 / fout as f64)) as f32; }
        r
    }).collect()
}

// ---------- what a hit sounds like (drumSort.ts) ----------

const N: usize = 2048; // 43 ms at 48 kHz
const FLOOR: f64 = -60.0;
const ALIKE_NOISE: f64 = 0.03;
const SLACK: f64 = 960.0;
const KICK_LIKE: f64 = 0.8;

/// What a hit sounds like (drumSort.ts HitSound).
#[derive(Clone, Debug)]
pub struct HitSound {
    pub label: Label, pub db: f64, pub decay_ms: f64, pub ring_ms: f64,
    pub low: f64, pub mid: f64, pub high: f64, pub low_all: f64, pub low_hz: f64, pub sweep: f64,
    pub attack: i64, pub frames: f64, pub env: Vec<f32>, pub centroid: f64, pub noise: f64, pub sub: f64, pub shape: Vec<f64>,
}

struct Tables { rev: Vec<usize>, cos: Vec<f64>, sin: Vec<f64>, hann: Vec<f64>, edges: Vec<f64> }
fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let bits = N.trailing_zeros();
        let rev = (0..N).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let cos = (0..N / 2).map(|k| (-2.0 * std::f64::consts::PI * k as f64 / N as f64).cos()).collect();
        let sin = (0..N / 2).map(|k| (-2.0 * std::f64::consts::PI * k as f64 / N as f64).sin()).collect();
        let hann = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (N - 1) as f64).cos()).collect();
        let edges = (0..=24).map(|i| 40.0 * (16000.0f64 / 40.0).powf(i as f64 / 24.0)).collect();
        Tables { rev, cos, sin, hann, edges }
    })
}
fn fft(re: &mut [f64], im: &mut [f64]) {
    let t = tables();
    for i in 0..N { let j = t.rev[i]; if i < j { re.swap(i, j); im.swap(i, j); } }
    let mut len = 2;
    while len <= N {
        let (half, step) = (len / 2, N / len);
        for i in (0..N).step_by(len) {
            for k in 0..half {
                let (p, q, cr, ci) = (i + k, i + k + half, t.cos[k * step], t.sin[k * step]);
                let (xr, xi) = (re[q] * cr - im[q] * ci, re[q] * ci + im[q] * cr);
                re[q] = re[p] - xr; im[q] = im[p] - xi; re[p] += xr; im[p] += xi;
            }
        }
        len <<= 1;
    }
}
/// One frame's power per bin (N/2), from `at` in the mono signal (zeros past its end).
fn power(mono: &[f32], at: usize) -> Vec<f64> {
    let h = &tables().hann;
    let mut re: Vec<f64> = (0..N).map(|i| mono.get(at + i).map_or(0.0, |&x| x as f64 * h[i])).collect();
    let mut im = vec![0.0; N];
    fft(&mut re, &mut im);
    (0..N / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}
fn band_db(p: &[f64], rate: f64) -> Vec<f64> {
    let ed = &tables().edges;
    let mut e = vec![0.0; 24];
    for (k, &x) in p.iter().enumerate().skip(1) {
        let f = k as f64 * rate / N as f64;
        if f < ed[0] || f >= ed[24] { continue; }
        let mut b = 0;
        while b < 23 && f >= ed[b + 1] { b += 1; }
        e[b] += x;
    }
    e.iter().map(|x| 10.0 * (x + 1e-20).log10()).collect()
}
fn r1(x: f64, d: f64) -> f64 { js_round(x * d) / d }

/// The audio just before frame `a` that hit_sound's `before` reads: 43 ms of each channel.
pub fn before_of(src: &[Vec<f32>], a: f64) -> Vec<Vec<f32>> {
    let a = a.max(0.0) as usize;
    src.iter().map(|ch| ch[a.saturating_sub(N).min(ch.len())..a.min(ch.len())].to_vec()).collect()
}

/// A hit's sound from its audio (the slice, from just before its attack). With `before`, what was already sounding
/// is taken out of the attack: only what the hit adds is named and compared.
pub fn hit_sound(chs: &[Vec<f32>], rate: f64, before: Option<&[Vec<f32>]>) -> HitSound {
    let n = chs.first().map_or(0, |c| c.len());
    let mut mono = vec![0f32; n];
    for ch in chs { for i in 0..n { mono[i] += ch[i] / chs.len() as f32; } }
    let bn = before.and_then(|b| b.first()).map_or(0, |c| c.len());
    let under = before.filter(|_| bn >= N / 4).map(|before| {
        let m = N.min(bn);
        let mut bm = vec![0f32; N];
        for ch in before { for i in 0..m { bm[N - m + i] += ch[bn - m + i] / before.len() as f32; } }
        power(&bm, 0)
    });
    let blk = (js_round(rate / 1000.0) as usize).max(1);
    let mut blocks: Vec<f64> = vec![];
    let mut i = 0;
    while i + blk <= n || (i < n && blocks.is_empty()) {
        let s: f64 = mono[i..(i + blk).min(n)].iter().map(|&x| x as f64 * x as f64).sum();
        blocks.push(10.0 * (s / blk as f64 + 1e-20).log10());
        i += blk;
    }
    let first = &blocks[..blocks.len().min(30)];
    let db = 10.0 * (first.iter().map(|x| 10f64.powf(x / 10.0)).sum::<f64>() / first.len().max(1) as f64 + 1e-20).log10();
    let mut peak = 0usize;
    for i in 1..blocks.len().min(50) { if blocks[i] > blocks[peak] { peak = i; } }
    let len = blocks.len() as i64;
    let mean = |a: i64, b: i64| {
        let (lo, hi) = (a.max(0), (a + 1).max(len.min(b)));
        let x = if lo < hi.min(len) { &blocks[lo as usize..hi.min(len) as usize] } else { &blocks[0..0] };
        10.0 * (x.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>() / x.len().max(1) as f64 + 1e-20).log10()
    };
    let mut before_db = -200.0;
    if let Some(before) = before.filter(|_| bn >= blk * 10) {
        let m = bn.min(blk * 20);
        let e: f64 = before.iter().map(|ch| ch[bn - m..bn].iter().map(|&x| x as f64 * x as f64 / before.len() as f64).sum::<f64>()).sum();
        before_db = 10.0 * (e / m as f64 + 1e-20).log10();
    }
    let pk = peak as i64;
    let loudest = mean(pk, pk + 10);
    let decay_to = |target: f64| -> f64 {
        let mut i = pk;
        while i + 10 <= len { if mean(i, i + 10) <= target { return (i - pk) as f64; } i += 2; }
        // Cut before it fell that far: from its fall to the slice's last 40 ms (a ride's wash falls slowly).
        let end_at = len - 4;
        let e0 = if end_at - pk >= 300 { pk + 100 } else { pk + 20 };
        let (early, late, dt) = (mean(e0, e0 + 40), mean(end_at - 40, end_at), (end_at - 20 - (e0 + 20)) as f64);
        let cut = (len - pk) as f64;
        if dt >= 60.0 && early > late { return cut.max(js_round((e0 + 20 - pk) as f64 + (20.0 - (loudest - early)) / ((early - late) / dt))); }
        if dt >= 60.0 { cut.max(2000.0) } else { cut }
    };
    let decay_ms = decay_to((loudest - 20.0).max(before_db + 3.0));
    let ring_ms = if before_db + 3.0 > loudest - 20.0 { decay_to(loudest - 20.0) } else { decay_ms };
    let amax = mono[..n.min(blk * 50)].iter().fold(0f32, |m, x| m.max(x.abs()));
    let mut attack = 0;
    while attack < n && mono[attack].abs() < amax / 4.0 { attack += 1; }
    let sm = (js_round(rate / 4000.0) as usize).max(1);
    let mut env = vec![0f32; n.min(js_round(rate * 0.06) as usize)];
    let mut acc = 0f32;
    for i in 0..env.len() { acc += mono[i].abs() - if i >= sm { mono[i - sm].abs() } else { 0.0 }; env[i] = acc / sm as f32; }
    let raw = power(&mono, 0);
    let (mut p1, mut p2) = (raw.clone(), power(&mono, N));
    if let Some(u) = &under { for k in 0..N / 2 { p1[k] = (p1[k] * 0.01).max(p1[k] - u[k]); p2[k] = (p2[k] * 0.01).max(p2[k] - u[k]); } }
    let (mut lo, mut mi, mut hi, mut wsum, mut tot) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut lg, mut ar, mut nb, mut lgh, mut arh, mut nbh) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut s90, mut s300, mut la, mut aa, mut low_top, mut low_hz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut f1, mut e1, mut f2, mut e2) = (0.0, 0.0, 0.0, 0.0);
    for k in 1..N / 2 {
        let (f, x, y) = (k as f64 * rate / N as f64, p1[k], p2[k]);
        if f < 90.0 { s90 += x + y; }
        if f < 300.0 { s300 += x + y; if x + y > low_top { low_top = x + y; low_hz = f; } f1 += f * x; e1 += x; f2 += f * y; e2 += y; }
        if f < 150.0 { la += x + y; }
        aa += x + y;
        if f < 150.0 { lo += x } else if f < 6000.0 { mi += x } else { hi += x }
        wsum += f * x; tot += x;
        if (150.0..12000.0).contains(&f) { lg += (raw[k] + 1e-20).ln(); ar += raw[k]; nb += 1.0; }
        if (4000.0..16000.0).contains(&f) { lgh += (raw[k] + 1e-20).ln(); arh += raw[k]; nbh += 1.0; }
    }
    let flat = |l: f64, a: f64, n: f64| if n > 0.0 && a > 0.0 { (l / n).exp() / (a / n) } else { 0.0 };
    let noise = flat(lg, ar, nb).max(flat(lgh, arh, nbh));
    let all = if lo + mi + hi != 0.0 { lo + mi + hi } else { 1.0 };
    let centroid = if tot > 0.0 { wsum / tot } else { 0.0 };
    let (a, b) = (band_db(&p1, rate), band_db(&p2, rate));
    let top = a.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let shape = a.iter().chain(&b).map(|x| FLOOR.max(r1(x - top, 10.0))).collect();
    let mut h = HitSound {
        label: Label::Perc, db: r1(db, 10.0), decay_ms, ring_ms, low: lo / all, mid: mi / all, high: hi / all,
        centroid: js_round(centroid), noise: r1(noise, 1000.0), sub: if s300 > 0.0 { r1(s90 / s300, 1000.0) } else { 0.0 },
        low_all: if aa > 0.0 { r1(la / aa, 1000.0) } else { 0.0 }, low_hz: js_round(low_hz),
        sweep: if e1 > 0.0 && e2 > 0.0 && f2 > 0.0 { r1(f1 / e1 / (f2 / e2), 100.0) } else { 1.0 },
        attack: attack as i64, frames: n as f64, env, shape,
    };
    h.label = drum_label(&h);
    h
}

/// A hit's name from where its energy sits and how long it rings.
pub fn drum_label(s: &HitSound) -> Label {
    // Low and deep is a kick; a floor tom sits over 90 Hz, its pitch holds and it rings.
    let low = s.low.max(s.low_all);
    if low >= 0.5 || (low >= 0.3 && s.centroid < 300.0) {
        return if s.sub < 0.2 && s.sweep < 1.3 && s.ring_ms >= 150.0 { Label::Tom } else { Label::Kick };
    }
    // Hats and cymbals are noise up high; a high tone (a bell, a blip) is a perc.
    if (s.high >= 0.45 || (s.centroid > 5000.0 && s.low < 0.05)) && s.noise >= 0.05 {
        return if s.decay_ms >= 450.0 { Label::Cymbal } else if s.decay_ms >= 120.0 { Label::OpenHat } else { Label::Hat };
    }
    if s.centroid < 900.0 && (s.low >= 0.08 || s.low_hz >= 120.0) { return Label::Tom; }
    // A snare (or a clap) is a crack of noise over a short tone.
    if s.centroid >= 900.0 && s.mid >= 0.4 && s.noise >= 0.05 { return Label::Snare; }
    Label::Perc
}

/// How alike two hits sound, 0 to 1.
pub fn alikeness(x: &HitSound, y: &HitSound) -> f64 {
    let d: f64 = x.shape.iter().zip(&y.shape).map(|(a, b)| (a - b).abs()).sum();
    1.0 - d / x.shape.len() as f64 / -FLOOR
}

/// Where hit `h` sits in its slice against pad `r`'s hit in its own, frames: the lag that best lines up their level
/// lines over the pad's first 10 ms, within 10 ms of where their attacks say.
fn line_up(r: &HitSound, h: &HitSound) -> i64 {
    let near = h.attack - r.attack;
    let (a, b) = ((r.attack - 48).max(0) as usize, ((r.attack + 480) as usize).min(r.env.len()));
    if b < a + 48 { return near; }
    let w = (b - a) as f64;
    let rm: f64 = r.env[a..b].iter().map(|&x| x as f64 / w).sum();
    let rr: f64 = r.env[a..b].iter().map(|&x| (x as f64 - rm).powi(2)).sum();
    let at = |j: i64| if j >= 0 && (j as usize) < h.env.len() { h.env[j as usize] as f64 } else { 0.0 };
    let (mut best, mut top) = (near, -2.0);
    for d in near - 480..=near + 480 {
        let hm: f64 = (a..b).map(|k| at(k as i64 + d) / w).sum();
        let (mut xy, mut hh) = (0.0, 0.0);
        for k in a..b { let y = at(k as i64 + d) - hm; xy += (r.env[k] as f64 - rm) * y; hh += y * y; }
        let c = if hh > 0.0 && rr > 0.0 { xy / (rr * hh).sqrt() } else { -2.0 };
        if c > top + 1e-9 { top = c; best = d; }
    }
    best.clamp(-960, 960)
}

/// Pads from the pieces' sounds: with `group`, hits as alike as `alike` (and with one name) share the loudest of
/// them, each played at a velocity from its level; without, a pad a piece. Keys by name on General MIDI's.
/// Gives the pads and each piece's (pad, velocity, lag).
pub fn sort_kit(sounds: &[HitSound], group: bool, alike: Option<f64>, max_key: i64) -> Result<(Vec<Pad>, Vec<(usize, i64, i64)>), String> {
    let alike = alike.unwrap_or(ALIKE_HITS);
    let mut order: Vec<usize> = (0..sounds.len()).collect();
    order.sort_by(|&a, &b| sounds[b].db.total_cmp(&sounds[a].db).then(a.cmp(&b)));
    // A low hit that sounds like one of the loop's kicks is a kick.
    let kicks: Vec<&HitSound> = sounds.iter().filter(|x| x.label == Label::Kick).collect();
    let label: Vec<Label> = sounds.iter().map(|h| {
        let kickish = matches!(h.label, Label::Tom | Label::Perc) && kicks.iter().any(|k| {
            let al = alikeness(k, h);
            al >= KICK_LIKE && ((k.low_hz - h.low_hz).abs() <= 12.0 || (al >= ALIKE_HITS && h.sub >= 0.1))
        });
        if kickish { Label::Kick } else { h.label }
    }).collect();
    struct G { label: Label, rep: usize, members: Vec<usize> }
    let mut groups: Vec<G> = vec![];
    for &i in &order {
        let fits = |x: &G| {
            let (r, h) = (&sounds[x.rep], &sounds[i]);
            if x.label != label[i] { return false; }
            if !h.label.noisy() { return alikeness(r, h) >= alike; }
            let long = r.decay_ms.max(h.decay_ms);
            alikeness(r, h) >= (alike + ALIKE_NOISE).min(1.0) && (long < 120.0 || long <= 1.5 * r.decay_ms.min(h.decay_ms))
        };
        // A pad plays only as long as its own slice: a hit with a slot over 20 ms longer gets its own.
        let g = if group { groups.iter_mut().find(|x| fits(x) && sounds[i].frames <= sounds[x.rep].frames + SLACK) } else { None };
        match g { Some(g) => g.members.push(i), None => groups.push(G { label: label[i], rep: i, members: vec![i] }) }
    }
    groups.sort_by(|a, b| a.label.order().cmp(&b.label.order()).then(sounds[b.rep].db.total_cmp(&sounds[a.rep].db)));
    let mut used = HashSet::new();
    let mut count: HashMap<usize, usize> = HashMap::new();
    let (mut pads, mut of) = (vec![], vec![(0usize, 127i64, 0i64); sounds.len()]);
    for g in &groups {
        let free = (MORE_KEY..=max_key).chain(36..MORE_KEY).find(|k| !used.contains(k));
        let key = g.label.gm().iter().copied().find(|k| !used.contains(k)).or(free).ok_or_else(|| {
            format!("That's {} different sounds: more than a kit's keys. Make hits that sound alike one pad, or fewer hits.", groups.len())
        })?;
        used.insert(key);
        let n = { let c = count.entry(g.label.order()).or_insert(0); *c += 1; *c };
        let pad = pads.len();
        pads.push(Pad { piece: g.rep, key, label: Some(g.label), name: if n == 1 { g.label.word().into() } else { format!("{} {n}", g.label.word()) } });
        for &i in &g.members {
            let v = js_round(127.0 * 10f64.powf((sounds[i].db - sounds[g.rep].db) / 40.0)) as i64;
            let lag = if i == g.rep { 0 } else { line_up(&sounds[g.rep], &sounds[i]) };
            of[i] = (pad, v.clamp(1, 127), lag);
        }
    }
    Ok((pads, of))
}

impl Editor {
    /// The kit on a new MIDI track after `after`: AUSampler first with Togeda's state (each pad on its key, its file
    /// `hashes[n]`), and one MIDI clip on whole bars playing the notes. Returns the track, slot and clip.
    pub fn place_kit(&mut self, l: &Layout, hashes: &[String], name: &str, after: Option<&str>, drums: bool, color: Option<i64>) -> Result<(String, String, String), String> {
        if hashes.len() != l.pads.len() { return Err("A pad has no file.".into()); }
        let zones: Vec<Zone> = l.pads.iter().zip(hashes).map(|(p, h)| Zone { key: p.key, hash: h.clone(), gain_db: 0.0 }).collect();
        let st = state(&zones)?;
        let track = self.add_midi_track(name, color, after);
        if drums { self.set_track_role(&track, Some("drums")); }
        let key = self.new_id();
        let fx = super::fx::NewFx { key: key.clone(), plugin: SAMPLER_ID.into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: true };
        if !self.add_fx(&track, &fx, false) || !self.set_kit(&track, &key, &st, false) { return Err(format!("{name} can't take the kit")); }
        let song = self.song();
        let tm = map_of(&song);
        let b0 = tm.tick_of_bar((tm.bar_at(l.s) + 1e-9).floor());
        let last = l.notes.iter().map(|n| n.tick + n.ticks).fold(l.e, f64::max);
        // A note's length is rounded up to whole ticks: up to a tick past a bar line still ends there.
        let b1 = tm.tick_of_bar(tm.bar_at(last - 1.0).ceil()).max(b0 + PPQ);
        let at = |n: &KitNote| b0.max(n.tick + if n.lag >= 0 { ticks_for(&song, n.tick, n.lag as f64) } else { -ticks_for(&song, n.tick, -n.lag as f64) });
        let notes: Vec<(i64, f64, f64, i64)> = l.notes.iter().map(|n| (l.pads[n.pad].key, at(n) - b0, n.ticks, n.v)).collect();
        let clip = self.add_midi_clip(&track, b0, b1 - b0, Some(name), &notes, None, false).ok_or_else(|| format!("{name} can't take a MIDI clip"))?;
        self.commit();
        Ok((track, key, clip))
    }
}

// ---------- a kit read back and kept (sampler.ts kitZones, model.ts kitSources and setPadSwitch) ----------

/// A pad of a kit made from tracks (Combine into Kit): where it came from, so Update Kit can print it again.
#[derive(Clone, Debug, PartialEq)]
pub struct KitSource { pub key: i64, pub track: String, pub tick: f64, pub frames: f64, pub gain_db: f64, pub name: String, pub hash: String }

/// model.ts kitSources: a track's `kitFrom`, the rows that read right.
pub fn sources_of(t: &Track) -> Vec<KitSource> {
    t.kit_from.iter().filter_map(|v| Some(KitSource {
        key: v["key"].as_i64()?, track: v["track"].as_str()?.to_string(), tick: v["tick"].as_f64()?, frames: v["frames"].as_f64()?,
        gain_db: v["gainDb"].as_f64()?, name: v["name"].as_str()?.to_string(), hash: v["hash"].as_str()?.to_string(),
    })).collect()
}

/// An XML property list value, as plist.ts reads it (data and dates kept as nothing).
#[derive(Clone, Debug)]
enum Pv { S(String), I(f64), R(f64), B, D(Vec<(String, Pv)>), A(Vec<Pv>), Other }
type Tok = (bool, String, bool, String);

fn plist_text(toks: &[Tok], i: &mut usize) -> Option<String> {
    let open = toks.get(*i)?.clone();
    *i += 1;
    if open.2 { return Some(String::new()); }
    let close = toks.get(*i)?;
    *i += 1;
    if !close.0 || close.1 != open.1 { return None; }
    Some(open.3.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}
fn plist_value(toks: &[Tok], i: &mut usize) -> Option<Pv> {
    let (close, name, empty, _) = toks.get(*i)?.clone();
    if close { return None; }
    match name.as_str() {
        "plist" => { *i += 1; if empty { return Some(Pv::D(vec![])); } let v = plist_value(toks, i)?; if !toks.get(*i)?.0 { return None; } *i += 1; Some(v) }
        "dict" => {
            *i += 1;
            let mut d = vec![];
            if empty { return Some(Pv::D(d)); }
            while !(toks.get(*i)?.0 && toks[*i].1 == "dict") {
                if toks[*i].1 != "key" { return None; }
                let k = plist_text(toks, i)?;
                d.push((k, plist_value(toks, i)?));
            }
            *i += 1;
            Some(Pv::D(d))
        }
        "array" => {
            *i += 1;
            let mut a = vec![];
            if empty { return Some(Pv::A(a)); }
            while !(toks.get(*i)?.0 && toks[*i].1 == "array") { a.push(plist_value(toks, i)?); }
            *i += 1;
            Some(Pv::A(a))
        }
        "string" => Some(Pv::S(plist_text(toks, i)?)),
        "integer" => Some(Pv::I(plist_text(toks, i)?.trim().parse::<f64>().unwrap_or(f64::NAN))),
        "real" => Some(Pv::R(plist_text(toks, i)?.trim().parse::<f64>().unwrap_or(f64::NAN))),
        "true" | "false" => { *i += 1; Some(Pv::B) }
        "data" | "date" => { plist_text(toks, i)?; Some(Pv::Other) }
        _ => None,
    }
}

/// plist.ts parsePlist: tags, each with the text after it.
fn parse_plist(xml: &str) -> Option<Pv> {
    let mut src = xml.to_string();
    for (open, close) in [("<!--", "-->"), ("<?", "?>")] {
        while let Some(a) = src.find(open) { let Some(b) = src[a..].find(close) else { break }; src.replace_range(a..a + b + close.len(), ""); }
    }
    if let Some(a) = src.to_ascii_lowercase().find("<!doctype") { if let Some(b) = src[a..].find('>') { src.replace_range(a..a + b + 1, ""); } }
    let mut toks: Vec<Tok> = vec![];
    let mut k = 0;
    while let Some(off) = src[k..].find('<') {
        let at = k + off;
        let Some(end) = src[at..].find('>') else { break };
        let inner = &src[at + 1..at + end];
        let (close, rest) = match inner.strip_prefix('/') { Some(r) => (true, r), None => (false, inner) };
        let (rest, empty) = match rest.strip_suffix('/') { Some(r) => (r, true), None => (rest, false) };
        let name = rest.trim();
        let from = at + end + 1;
        let to = src[from..].find('<').map_or(src.len(), |x| from + x);
        if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic()) { toks.push((close, name.to_string(), empty, src[from..to].to_string())); }
        k = from;
    }
    let mut i = 0;
    plist_value(&toks, &mut i)
}

/// sampler.ts kitZones: a kit's zones back from its state (key, file and level, in key order); empty when it isn't one.
pub fn zones(state: Option<&str>) -> Vec<Zone> {
    let Some(st) = state.filter(|s| !s.is_empty()) else { return vec![] };
    let Some(xml) = crate::util::b64_decode(st).and_then(|b| String::from_utf8(b).ok()) else { return vec![] };
    let Some(Pv::D(root)) = parse_plist(&xml) else { return vec![] };
    let get = |d: &[(String, Pv)], k: &str| d.iter().rev().find(|x| x.0 == k).map(|x| x.1.clone());
    let num_of = |v: Option<Pv>| match v { Some(Pv::I(x)) | Some(Pv::R(x)) => x, _ => 0.0 };
    let refs = match get(&root, "file-references") { Some(Pv::D(d)) => d, _ => vec![] };
    let layer = match get(&root, "Instrument") { Some(Pv::D(i)) => match get(&i, "Layers") { Some(Pv::A(l)) => l.into_iter().next(), _ => None }, _ => None };
    let zs = match layer { Some(Pv::D(l)) => match get(&l, "Zones") { Some(Pv::A(z)) => z, _ => vec![] }, _ => vec![] };
    let mut out: Vec<Zone> = zs.into_iter().filter_map(|z| {
        let Pv::D(z) = z else { return None };
        let name = format!("Sample:{}", num(num_of(get(&z, "waveform"))));
        let hash = match get(&refs, &name) { Some(Pv::S(r)) if r.starts_with(AUDIO_REF) => r[AUDIO_REF.len()..].to_string(), _ => String::new() };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) { return None; }
        Some(Zone { key: num_of(get(&z, "min key")) as i64, hash, gain_db: js_round((num_of(get(&z, "gain")) - KIT_GAIN_DB) * 10.0) / 10.0 })
    }).collect();
    out.sort_by_key(|z| z.key);
    out
}

/// A pad: its key, file, level and name; `from` is the track it was made from (a kit made from tracks).
#[derive(Clone, Debug, PartialEq)]
pub struct KitPad { pub key: i64, pub hash: String, pub gain_db: f64, pub name: String, pub from: Option<String> }

/// kitTracks.ts kitPads: a kit's pads from its state, named as Combine into Kit named them, else by their file
/// ("Loop Kick" in "Loop Kit" is "Kick").
pub fn kit_pads(s: &Song, t: &Track, state: Option<&str>) -> Vec<KitPad> {
    let from = sources_of(t);
    let base = t.name.strip_suffix(" Kit").unwrap_or(&t.name);
    zones(state).into_iter().map(|z| {
        let src = from.iter().find(|k| k.key == z.key);
        let file = s.files.iter().find(|f| f.hash == z.hash).map(|f| {
            let n = f.name.as_str();
            if n.len() >= 4 && n.is_char_boundary(n.len() - 4) && n[n.len() - 4..].eq_ignore_ascii_case(".wav") { n[..n.len() - 4].to_string() } else { n.to_string() }
        }).unwrap_or_else(|| format!("Pad {}", z.key));
        let name = match src {
            Some(k) => k.name.clone(),
            None => if !base.is_empty() && file.starts_with(&format!("{base} ")) { file[base.len() + 1..].to_string() } else { file },
        };
        KitPad { key: z.key, hash: z.hash, gain_db: z.gain_db, name, from: src.map(|k| k.track.clone()) }
    }).collect()
}

/// A pad's level range (what the engine takes).
pub const LEVEL_MIN: f64 = -60.0;
pub const LEVEL_MAX: f64 = 12.0;

/// The kit's state with pad `key` at `db` (clamped, to a tenth), and the level it got; None when the pad isn't in it.
pub fn state_with_level(state: &str, key: i64, db: f64) -> Option<(String, f64)> {
    let mut zs = zones(Some(state));
    let z = zs.iter_mut().find(|z| z.key == key)?;
    z.gain_db = js_round(db.clamp(LEVEL_MIN, LEVEL_MAX) * 10.0) / 10.0;
    let at = z.gain_db;
    self::state(&zs).ok().map(|s| (s, at))
}

impl Editor {
    /// model.ts setKitSources: where each pad came from (`kitFrom`, a row a pad).
    pub fn set_kit_sources(&mut self, track: &str, list: &[KitSource], commit: bool) {
        if self.shut(track) { return; }
        let Some(n) = self.node(track) else { return };
        let rows: Vec<LoroValue> = list.iter().map(|k| llist(vec![lnum(k.key as f64), LoroValue::from(k.track.as_str()), lnum(js_round(k.tick)), lnum(js_round(k.frames)),
            lnum(js_round(k.gain_db * 10.0) / 10.0), LoroValue::from(crate::util::utf16_prefix(&k.name, 64).as_str()), LoroValue::from(k.hash.as_str())])).collect();
        self.data(n).insert("kitFrom", llist(rows)).unwrap();
        if commit { self.commit(); } else { self.touch(); }
    }
    /// model.ts setPadLevel: one pad's level (AUSampler's zone gain), the kit's state written again, `kitFrom` too.
    /// False when the pad or the kit isn't there.
    pub fn set_pad_level(&mut self, track: &str, slot_key: &str, key: i64, db: f64, commit: bool) -> bool {
        let state_now = self.song().tracks.iter().find(|t| t.id == track).and_then(|t| t.fx.iter().find(|x| x.key == slot_key)).map(|x| x.state.clone().unwrap_or_default());
        let Some((st, at)) = state_now.and_then(|s| state_with_level(&s, key, db)) else { return false };
        self.set_kit_from_gain(track, key, at);
        self.set_kit(track, slot_key, &st, commit)
    }
    /// model.ts setPadSwitch: mutes or solos a kit's pad (`key`, a note), or takes that off. False when nothing changed.
    pub fn set_pad_switch(&mut self, track: &str, slot: &str, key: i64, solo: bool, on: bool) -> bool {
        if self.shut(track) { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, slot)) else { return false };
        if !matches!(getv(&m, "kit"), Some(LoroValue::Bool(true))) { return false; }
        let field = if solo { "padSolo" } else { "padMute" };
        let mut now: Vec<i64> = match getv(&m, field) { Some(LoroValue::List(l)) => l.iter().filter_map(|v| match v { LoroValue::I64(i) => Some(*i), LoroValue::Double(d) => Some(*d as i64), _ => None }).collect(), _ => vec![] };
        if on == now.contains(&key) { return false; }
        if on { now.push(key); } else { now.retain(|k| *k != key); }
        now.sort_unstable();
        now.dedup();
        m.insert(field, llist(now.into_iter().map(|k| lnum(k as f64)).collect())).unwrap();
        self.commit();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f64, ms: f64, decay: f64) -> Vec<f32> {
        let n = (48.0 * ms) as usize;
        (0..n).map(|i| { let t = i as f64 / 48000.0; ((2.0 * std::f64::consts::PI * f * t).sin() * (-t / decay).exp() * 0.8) as f32 }).collect()
    }
    fn noise(ms: f64, decay: f64, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..(48.0 * ms) as usize).map(|i| {
            s ^= s << 13; s ^= s >> 17; s ^= s << 5;
            let x = (s as f64 / u32::MAX as f64) * 2.0 - 1.0;
            (x * (-(i as f64) / 48000.0 / decay).exp() * 0.5) as f32
        }).collect()
    }

    #[test]
    fn kicks_and_hats_are_told_apart_and_alike_hits_share_a_pad() {
        let kick = |g: f32| { let mut k = tone(55.0, 200.0, 0.08); k.iter_mut().for_each(|x| *x *= g); hit_sound(&[k], 48000.0, None) };
        let hat = |seed| { let mut h = noise(80.0, 0.01, seed); for i in 1..h.len() { h[i] -= 0.95 * h[i - 1]; } hit_sound(&[h], 48000.0, None) };
        let (k1, k2, h1) = (kick(1.0), kick(0.5), hat(7));
        assert_eq!(k1.label, Label::Kick);
        assert_eq!(h1.label, Label::Hat);
        let (pads, of) = sort_kit(&[k1, h1, k2], true, None, LAST_KEY).unwrap();
        assert_eq!(pads.iter().map(|p| (p.key, p.name.as_str())).collect::<Vec<_>>(), vec![(36, "Kick"), (42, "Hat")]);
        // The softer kick plays the loud one's pad 6 dB down: 127 * 10^(-6/40).
        assert_eq!((of[2].0, of[0].0, of[1].0), (0, 0, 1));
        assert!((85..=95).contains(&of[2].1), "velocity {}", of[2].1);
    }

    #[test]
    fn state_holds_no_paths_and_checks_keys() {
        let h = "a".repeat(64);
        let s = state(&[Zone { key: 36, hash: h.clone(), gain_db: 0.0 }]).unwrap();
        assert!(s.starts_with("PD94bWwg")); // "<?xml "
        assert!(state(&[Zone { key: 121, hash: h.clone(), gain_db: 0.0 }]).is_err());
        assert!(state(&[Zone { key: 36, hash: h.clone(), gain_db: 0.0 }, Zone { key: 36, hash: h, gain_db: 0.0 }]).is_err());
        // The same state, to the byte, as the page's sampler.ts kitState writes.
        let z = [Zone { key: 38, hash: "b".repeat(64), gain_db: 0.0 }, Zone { key: 42, hash: "c".repeat(64), gain_db: -3.0 }];
        assert_eq!(state(&z).unwrap(), include_str!("../../tests/data/kit-state.b64").trim());
    }

    #[test]
    fn pads_cross_at_their_cuts() {
        let src = vec![vec![1.0f32; 2000]];
        let a = pad_slice(&src, 0.0, 2000.0, 0.0, 1000.0);
        let b = pad_slice(&src, 0.0, 2000.0, 1000.0, 2000.0);
        assert_eq!(a[0].len(), 1000 + PAD_FADE);
        // a's fade-out and b's fade-in add to 1 over the cut.
        for k in 0..PAD_FADE { assert!((a[0][1000 + k] + b[0][k] - 1.0).abs() < 1e-6); }
        let w = pad_wav(&a, 48000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + a[0].len() * 3);
    }
}
