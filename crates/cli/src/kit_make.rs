//! arrange/kitTracks.ts, the part that works on prints: a kit from source tracks' audio, Update Kit's pads, keeping the
//! sources, a kit's pads and their levels.
use crate::kit_tracks::track_hits;
use crate::project::Open;
use crate::util::js_round;
use anyhow::{anyhow, bail, Result};
use togeda_project::edit::kit::{self, KitNote, KitSource, Layout, Pad, Zone};
use crate::hits::ticks_for;
use togeda_project::edit::map_of;
use togeda_project::Song;

pub const MAX_RING_MS: f64 = 1500.0;
const PRE: f64 = 48.0;
const MAX_SLICE: f64 = 6.0 * 48000.0;
pub type Chs = Vec<Vec<f32>>;
/// A source track's print (pre-fader, through its plug-ins): channels from timeline frame `at`.
pub struct SourceAudio { pub track: String, pub at: f64, pub chs: Chs }
pub struct Made { pub layout: Layout, pub audio: Vec<Chs>, pub from: Vec<KitSource>, pub rings: Vec<(String, f64)> }

pub fn ticks_to_frames(s: &Song, t: f64) -> f64 { js_round(map_of(s).frame_at(t)) }
pub fn frames_to_ticks(s: &Song, f: f64) -> f64 { map_of(s).tick_at(f) }

/// JS `slice` on a typed array: clamped, empty when backwards.
pub fn cut(chs: &[Vec<f32>], a: f64, b: f64) -> Chs {
    chs.iter().map(|ch| {
        let n = ch.len() as f64;
        let (x, y) = (a.max(0.0).min(n) as usize, b.max(0.0).min(n) as usize);
        if y > x { ch[x..y].to_vec() } else { vec![] }
    }).collect()
}
/// How long a slice rings: frames to its last sample within 60 dB of its peak (10 ms after it), at least 10 ms.
fn ring_end(chs: &[Vec<f32>], a: f64, b: f64, rate: f64) -> f64 {
    let (ai, bi) = (a as usize, b.max(0.0) as usize);
    let mut peak = 0f64;
    for ch in chs { for i in ai..bi.min(ch.len()) { peak = peak.max((ch[i] as f64).abs()); } }
    let floor = f64::max(1e-6, peak * 1e-3);
    let mut last = ai;
    for ch in chs {
        let mut i = bi;
        while i > last + 1 { i -= 1; if i < ch.len() && (ch[i] as f64).abs() > floor { last = i; break; } }
    }
    let ten = js_round(rate * 0.01);
    b.min((a + ten).max(last as f64 + ten))
}
/// How long a slice rings to 50 dB under its peak, ms (the one-shot check).
fn ring_ms(chs: &[Vec<f32>], rate: f64) -> f64 {
    let (mut peak, mut at) = (0f64, 0usize);
    for ch in chs { for (i, x) in ch.iter().enumerate() { if (*x as f64).abs() > peak { peak = (*x as f64).abs(); at = i; } } }
    let floor = peak * 10f64.powf(-50.0 / 20.0);
    let mut last = at;
    for ch in chs {
        let mut i = ch.len();
        while i > last + 1 { i -= 1; if (ch[i] as f64).abs() > floor { last = i; break; } }
    }
    last as f64 / rate * 1000.0
}
/// A pad's name: the track's, without the kit's own family word ("UI Tap" in UI Kit becomes "Tap").
fn pad_name(track: &str, kit: &str) -> String {
    let word = kit.strip_suffix(" Kit").unwrap_or(kit).to_lowercase();
    let parts: Vec<&str> = track.split_whitespace().collect();
    if parts.len() > 1 && parts[0].to_lowercase() == word { parts[1..].join(" ") } else { track.trim().to_string() }
}

/// kitTracks.ts kitFromAudio: each track's notes cut its print into hits, alike hits of a track share a pad.
pub fn kit_from_audio(s: &Song, sources: &[SourceAudio], kit_name: &str, rate: f64) -> Result<Made> {
    let mut pads: Vec<Pad> = vec![];
    let (mut audio, mut from, mut notes, mut rings): (Vec<Chs>, Vec<KitSource>, Vec<KitNote>, Vec<(String, f64)>) = (vec![], vec![], vec![], vec![]);
    let (mut key, mut lo, mut hi) = (kit::FIRST_KEY, f64::INFINITY, 0f64);
    struct Sl { tick: f64, p: i64, a: f64, b: f64 }
    for src in sources {
        let Some(t) = s.tracks.iter().find(|t| t.id == src.track) else { continue };
        let hits = track_hits(s, &src.track);
        let len = src.chs.first().map_or(0, |c| c.len()) as f64;
        if hits.is_empty() || len == 0.0 { bail!("{} has no notes to make pads of.", t.name); }
        let mut slices: Vec<Sl> = vec![];
        for (i, h) in hits.iter().enumerate() {
            let a = (ticks_to_frames(s, h.tick) - src.at - PRE).max(0.0);
            let next = hits[i + 1..].iter().find(|x| x.tick > h.tick);
            let nl = match next { Some(x) => (a + 1.0).max(ticks_to_frames(s, x.tick) - src.at - PRE), None => len };
            let limit = len.min(a + MAX_SLICE).min(nl);
            let b = ring_end(&src.chs, a, limit, rate);
            if b > a { slices.push(Sl { tick: h.tick, p: h.p, a, b }); }
        }
        if slices.is_empty() { bail!("{} is silent where its notes are.", t.name); }
        let chs: Vec<Chs> = slices.iter().map(|x| cut(&src.chs, x.a, x.b)).collect();
        rings.push((src.track.clone(), chs.iter().map(|c| ring_ms(c, rate)).fold(f64::NEG_INFINITY, f64::max)));
        let sounds: Vec<kit::HitSound> = chs.iter().enumerate().map(|(i, c)| kit::hit_sound(c, rate, Some(&cut(&src.chs, (slices[i].a - 2048.0).max(0.0), slices[i].a)))).collect();
        let mut by_pitch: Vec<(i64, Vec<usize>)> = vec![];
        for (i, sl) in slices.iter().enumerate() { match by_pitch.iter_mut().find(|x| x.0 == sl.p) { Some(x) => x.1.push(i), None => by_pitch.push((sl.p, vec![i])) } }
        let mut sorted_pads: Vec<usize> = vec![];
        let mut of = vec![(0usize, 0i64, 0i64); slices.len()];
        for (_, idx) in &by_pitch {
            let (kp, ko) = kit::sort_kit(&idx.iter().map(|&i| sounds[i].clone()).collect::<Vec<_>>(), true, None, kit::LAST_KEY).map_err(|e| anyhow!("{e}"))?;
            let at = sorted_pads.len();
            sorted_pads.extend(kp.iter().map(|p| idx[p.piece]));
            for (j, &i) in idx.iter().enumerate() { of[i] = (at + ko[j].0, ko[j].1, ko[j].2); }
        }
        let base = pad_name(&t.name, kit_name);
        let first = pads.len();
        for (n, &piece) in sorted_pads.iter().enumerate() {
            if key > kit::LAST_KEY { bail!("That's more than {} pads: a kit's keys run out. Pick fewer tracks.", kit::LAST_KEY - kit::FIRST_KEY + 1); }
            let sl = &slices[piece];
            let name = if n > 0 { format!("{base} {}", n + 1) } else { base.clone() };
            pads.push(Pad { piece: pads.len(), key, name: name.clone(), label: None });
            audio.push(chs[piece].clone());
            from.push(KitSource { key, track: src.track.clone(), tick: sl.tick, frames: sl.b - sl.a, gain_db: js_round(t.volume_db * 10.0) / 10.0, name, hash: String::new() });
            key += 1;
        }
        for (i, sl) in slices.iter().enumerate() {
            let f0 = sl.a + src.at;
            let frames = sl.b - sl.a;
            let tick = frames_to_ticks(s, f0);
            lo = lo.min(tick);
            hi = hi.max(frames_to_ticks(s, f0 + frames));
            notes.push(KitNote { pad: first + of[i].0, tick, ticks: f64::max(1.0, ticks_for(s, tick, frames).ceil()), v: of[i].1, lag: of[i].2 });
        }
    }
    if pads.is_empty() { bail!("Nothing to make pads of."); }
    notes.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap());
    Ok(Made { layout: Layout { pads, notes, s: lo, e: hi }, audio, from, rings })
}

/// A pad's audio again from a fresh print of its source (Update Kit): the same place and length.
pub fn pad_again(s: &Song, src: &SourceAudio, k: &KitSource) -> Chs {
    let a = (ticks_to_frames(s, k.tick) - src.at - PRE).max(0.0);
    cut(&src.chs, a, (src.chs.first().map_or(0, |c| c.len()) as f64).min(a + k.frames))
}

/// The kit's state from its pads: each pad's file at its own level.
pub fn kit_state_of(from: &[KitSource]) -> Result<String> {
    kit::state(&from.iter().map(|k| Zone { key: k.key, hash: k.hash.clone(), gain_db: k.gain_db }).collect::<Vec<_>>()).map_err(|e| anyhow!("{e}"))
}

/// keepSources: the kit track remembers its pads and their sources; the sources go into a closed, inactive group.
pub fn keep_sources(o: &mut Open, kit_track: &str, slot: &str, pads: &[KitSource], hashes: &[String]) -> Result<Option<String>> {
    let from: Vec<KitSource> = pads.iter().enumerate().map(|(i, k)| KitSource { hash: hashes[i].clone(), ..k.clone() }).collect();
    o.ed.set_kit_sources(kit_track, &from, true);
    o.ed.set_kit(kit_track, slot, &kit_state_of(&from)?, true);
    let mut ids: Vec<String> = vec![];
    for k in &from { if !ids.contains(&k.track) { ids.push(k.track.clone()); } }
    let name = o.ed.song().tracks.iter().find(|t| t.id == kit_track).map_or("Kit".to_string(), |t| t.name.clone());
    let g = o.ed.group_tracks(&ids, &togeda_project::util::utf16_prefix(&format!("{name} Sources"), 64), true);
    let mut off = ids.clone();
    if let Some(g) = &g { off.insert(0, g.clone()); }
    o.ed.set_inactive(&off, true);
    Ok(g)
}

/// The sources a kit's Update Kit prints: its source tracks still here, and those gone.
pub fn kit_source_tracks(s: &Song, kit_track: &str) -> (Vec<String>, Vec<String>) {
    let from = s.tracks.iter().find(|t| t.id == kit_track).map(kit::sources_of).unwrap_or_default();
    let (mut ids, mut gone): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for k in &from {
        let list = if s.tracks.iter().any(|t| t.id == k.track) { &mut ids } else { &mut gone };
        if !list.contains(&k.track) { list.push(k.track.clone()); }
    }
    (ids, gone)
}

pub struct KitPad { pub key: i64, pub gain_db: f64, pub name: String, pub from: Option<String> }
/// kitPads: a kit's pads from its state, named as Combine into Kit named them, else by their file.
pub fn kit_pads(s: &Song, track_id: &str, state: Option<&str>) -> Vec<KitPad> {
    let t = s.tracks.iter().find(|t| t.id == track_id);
    let from = t.map(kit::sources_of).unwrap_or_default();
    let tn = t.map_or("", |t| t.name.as_str());
    let base = tn.strip_suffix(" Kit").unwrap_or(tn);
    kit::zones(state).into_iter().map(|z| {
        let src = from.iter().find(|k| k.key == z.key);
        let file = s.files.iter().find(|f| f.hash == z.hash).map(|f| {
            let n = f.name.as_str();
            if n.len() >= 4 && n.is_char_boundary(n.len() - 4) && n[n.len() - 4..].eq_ignore_ascii_case(".wav") { n[..n.len() - 4].to_string() } else { n.to_string() }
        }).unwrap_or_else(|| format!("Pad {}", z.key));
        let name = match src {
            Some(k) => k.name.clone(),
            None => if !base.is_empty() && file.starts_with(&format!("{base} ")) { file[base.len() + 1..].to_string() } else { file },
        };
        KitPad { key: z.key, gain_db: z.gain_db, name, from: src.map(|k| k.track.clone()) }
    }).collect()
}

/// setPadLevel: one pad's level (-60 to +12 dB), the kit's state written again, `kitFrom` too.
pub fn set_pad_level(o: &mut Open, track_id: &str, slot_key: &str, key: i64, db: f64) -> Result<bool> {
    let sg = o.ed.song();
    let Some(t) = sg.tracks.iter().find(|t| t.id == track_id) else { return Ok(false) };
    let Some(slot) = t.fx.iter().find(|x| x.key == slot_key) else { return Ok(false) };
    let mut zones = kit::zones(slot.state.as_deref());
    let Some(z) = zones.iter_mut().find(|x| x.key == key) else { return Ok(false) };
    z.gain_db = (js_round(db * 10.0) / 10.0).clamp(-60.0, 12.0);
    let gain = z.gain_db;
    let mut from = kit::sources_of(t);
    drop(sg);
    if let Some(k) = from.iter_mut().find(|x| x.key == key) { k.gain_db = gain; o.ed.set_kit_sources(track_id, &from, false); }
    let st = kit::state(&zones).map_err(|e| anyhow!("{e}"))?;
    Ok(o.ed.set_kit(track_id, slot_key, &st, true))
}
