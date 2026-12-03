//! `kit` (togeda.ts OPS.kit): a drum kit in Apple's AUSampler on a new MIDI track, from clips, hits or grid slices of
//! audio, or combined from MIDI tracks of one-shots (`--tracks`); `kit <project> <kit track>` lists, levels, mutes and
//! updates the pads. Also `kit_from_tracks`, which `tidy` uses.
use togeda_project::util::plural_s as plural;
use crate::args::Args;
use crate::hits::{pcm_of, RATE};
use crate::kit_make::*;
use crate::kit_tracks::{tidy_plan, track_hits};
use crate::ops_core::{add_audio, Op, Out};
use crate::project::Open;
use crate::render::{bounce, BounceOpts};
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use togeda_project::edit::kit::{self, Mode, Piece};
use togeda_project::edit::{length_ticks, src_to_ticks};
use togeda_project::tempo::PPQ;
use togeda_project::types::Clip;

fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }
fn tmp_dir(what: &str) -> Result<std::path::PathBuf> {
    let d = std::env::temp_dir().join(format!("{what}-{}-{}", std::process::id(), uuid().replace('-', "")));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
fn safe_file(n: &str) -> String { n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect() }

/// The Mac check and the AUSampler line: Node's `process.platform !== "darwin"`.
fn on_mac() -> bool { cfg!(target_os = "macos") }

/// Source tracks' prints: each track's stem pre-fader through its plug-ins, from just before its first note to 6 s
/// after its last. Inactive tracks (a kit's kept sources, for Update Kit) play for the print and go back.
pub fn source_prints(o: &mut Open, ids: &[String]) -> Result<Vec<SourceAudio>> {
    let sg = song(o);
    let mut hits: Vec<(f64, f64)> = vec![];
    for id in ids { hits.extend(track_hits(&sg, id).iter().map(|h| (h.tick, h.end))); }
    if hits.is_empty() {
        bail!("{}: no notes to make pads of", ids.iter().map(|id| sg.tracks.iter().find(|t| &t.id == id).map_or("undefined".to_string(), |t| t.name.clone())).collect::<Vec<_>>().join(", "));
    }
    let s = f64::max(0.0, hits.iter().fold(f64::INFINITY, |m, h| m.min(h.0)) - PPQ);
    let e = hits.iter().fold(0f64, |m, h| m.max(h.1));
    let to = frames_to_ticks(&sg, ticks_to_frames(&sg, e) + 6.0 * RATE);
    let mut off: Vec<String> = vec![];
    for id in ids {
        let mut x = Some(id.clone());
        let mut k = 0;
        while let Some(cur) = x.clone() {
            if k >= 16 { break; }
            let t = sg.tracks.iter().find(|t| t.id == cur);
            if t.is_some_and(|t| t.off) && !off.contains(&cur) { off.push(cur.clone()); }
            x = t.and_then(|t| t.parent.clone());
            k += 1;
        }
    }
    drop(sg);
    if !off.is_empty() { o.ed.set_inactive(&off, false); }
    let tmp = tmp_dir("togeda-kitsrc")?;
    let r = (|| -> Result<Vec<SourceAudio>> {
        let single = ids.len() == 1;
        bounce(o, &BounceOpts {
            out: Some(if single { tmp.join("stem.wav") } else { tmp.clone() }.to_string_lossy().to_string()),
            tail: 0.0, tail_given: true, from_tick: Some(s), to_tick: Some(to), tracks: Some(ids.to_vec()), print_only: Some(ids.to_vec()), ..Default::default()
        })?;
        let files: Vec<String> = std::fs::read_dir(&tmp)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".wav")).collect();
        let sg = song(o);
        let at = ticks_to_frames(&sg, s);
        let mut out = vec![];
        for id in ids {
            let t = sg.tracks.iter().find(|t| &t.id == id).ok_or_else(|| anyhow!("no track"))?;
            let safe = { let n = safe_file(&t.name); let n = n.trim().to_string(); if n.is_empty() { "Track".to_string() } else { n } };
            let f = if single { Some("stem.wav".to_string()) } else {
                files.iter().find(|n| **n == format!("{} - {safe}.wav", o.name) || strip_digits(n) == format!("{safe}.wav")).cloned()
            };
            let Some(f) = f else { bail!("no print of {} ({})", t.name, files.join(", ")) };
            let chs = pcm_of(&tmp.join(f))?;
            out.push(SourceAudio { track: id.clone(), at, chs: if chs.len() > 1 { chs[..2].to_vec() } else { vec![chs[0].clone(), chs[0].clone()] } });
        }
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if !off.is_empty() { o.ed.set_inactive(&off, true); }
    r
}
/// `n.replace(/^\d+ /, "")`
fn strip_digits(n: &str) -> String {
    let d = n.bytes().take_while(|b| b.is_ascii_digit()).count();
    if d > 0 && n.as_bytes().get(d) == Some(&b' ') { n[d + 1..].to_string() } else { n.to_string() }
}

/// Pads' files into Audio Files (24-bit, as AUSampler wants), named "<kit> <pad>.wav"; their hashes in order.
fn pad_hashes(o: &mut Open, kit_name: &str, pads: &[(String, Chs)]) -> Result<Vec<String>> {
    let tmp = tmp_dir("togeda-kit")?;
    let r = (|| -> Result<Vec<String>> {
        let mut out = vec![];
        for (name, chs) in pads {
            let full = format!("{kit_name} {name}");
            let path = tmp.join(format!("{}.wav", safe_file(&togeda_project::util::utf16_prefix(&full, 60))));
            std::fs::write(&path, kit::pad_wav(chs, 48000))?;
            out.push(add_audio(o, &path.to_string_lossy())?.hash);
        }
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// Combine into Kit from the command line: the tracks' prints cut at their notes into pads of one AUSampler kit on a
/// new MIDI track, the sources kept in a closed, inactive group. `one_shots` (tidy) leaves out a track whose hits ring
/// longer than MAX_RING_MS and says so; with fewer than two left there's no kit.
pub fn kit_from_tracks(o: &mut Open, ids: &[String], name: &str, one_shots: bool) -> Result<(Vec<String>, Option<String>, Vec<String>)> {
    {
        let sg = song(o);
        for id in ids {
            let t = sg.tracks.iter().find(|t| &t.id == id).ok_or_else(|| anyhow!("no track"))?;
            if !t.midi || t.group || t.vca { bail!("{}: only MIDI tracks become pads (their notes cut the print)", t.name); }
        }
    }
    for id in ids {
        if o.ed.shut(id) { let n = song(o).tracks.iter().find(|t| &t.id == id).map_or(String::new(), |t| t.name.clone()); bail!("{n} is protected"); }
    }
    let mut prints = source_prints(o, ids)?;
    let mut made = kit_from_audio(&song(o), &prints, name, RATE)?;
    let (mut left, mut lines): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let tname = |o: &Open, id: &str| song(o).tracks.iter().find(|t| t.id == id).map_or("undefined".to_string(), |t| t.name.clone());
    if one_shots {
        let ring = |m: &Made, id: &str| m.rings.iter().find(|r| r.0 == id).map_or(0.0, |r| r.1);
        for id in ids { if ring(&made, id) > MAX_RING_MS { left.push(id.clone()); } }
        if !left.is_empty() {
            lines.push(format!("  not one-shots (ring over {} s): {}", crate::json::num(MAX_RING_MS / 1000.0),
                left.iter().map(|id| format!("{} {} s", tname(o, id), to_fixed(ring(&made, id) / 1000.0, 1))).collect::<Vec<_>>().join(", ")));
            prints.retain(|p| !left.contains(&p.track));
            if prints.len() < 2 { return Ok((lines, None, ids.to_vec())); }
            made = kit_from_audio(&song(o), &prints, name, RATE)?;
        }
    }
    let hashes = pad_hashes(o, name, &made.layout.pads.iter().enumerate().map(|(i, p)| (p.name.clone(), made.audio[i].clone())).collect::<Vec<_>>())?;
    let (first_id, first_color) = { let sg = song(o); let t = sg.tracks.iter().find(|t| t.id == prints[0].track).ok_or_else(|| anyhow!("no track"))?; (t.id.clone(), t.color) };
    let (track, key, clip) = o.ed.place_kit(&made.layout, &hashes, &crate::util::free_track_name(&song(o), name), Some(&first_id), false, Some(first_color)).map_err(|e| anyhow!("{e}"))?;
    let group = keep_sources(o, &track, &key, &made.from, &hashes)?;
    let used: Vec<String> = prints.iter().map(|p| tname(o, &p.track)).collect();
    let np = made.layout.pads.len();
    let mut head = vec![format!("{name} (kit, {np} pad{} {}): {}; {} notes in #{clip}", plural(np), kit::keys_text(&made.layout), used.join(", "), made.layout.notes.len())];
    for k in &made.from {
        let n = made.layout.notes.iter().filter(|x| made.layout.pads[x.pad].key == k.key).count();
        head.push(format!("  {:>3}  {}  {n} hit{}  {}{} dB", k.key, k.name, plural(n), if k.gain_db > 0.0 { "+" } else { "" }, crate::json::num(k.gain_db)));
    }
    head.push(format!("  sources kept in {}, inactive (togeda kit <project> \"{name}\" --update prints them again)", match &group { Some(g) => tname(o, g), None => "place".into() }));
    head.extend(lines);
    let mut lines = head;
    if !on_mac() { lines.push("  AUSampler is a Mac plug-in: the kit plays on a Mac".into()); }
    Ok((lines, Some(track), left))
}

fn db_text(x: f64) -> String { format!("{}{} dB", if x > 0.0 { "+" } else { "" }, crate::json::num(x)) }

/// `kit <project> <kit track>`: its pads, --pad levels (any kit), --mute/--solo, --update from the sources.
fn kit_of_tracks(o: &mut Open, kit_id: &str, a: &Args) -> Result<Out> {
    let (kname, slot_key, from) = {
        let sg = song(o);
        let t = sg.tracks.iter().find(|t| t.id == kit_id).unwrap();
        let slot = t.fx.iter().find(|x| x.kit && x.plugin == kit::SAMPLER_ID);
        let Some(slot) = slot else { bail!("{} has no kit (AUSampler with Togeda's pads)", t.name) };
        (t.name.clone(), slot.key.clone(), kit::sources_of(t))
    };
    let list = |o: &Open| -> Vec<String> {
        let sg = song(o);
        let t = sg.tracks.iter().find(|t| t.id == kit_id).unwrap();
        let now = t.fx.iter().find(|x| x.key == slot_key).unwrap();
        let (mu, so) = now.pads.as_ref().map_or((vec![], vec![]), |p| (p.mute.clone(), p.solo.clone()));
        kit_pads(&sg, kit_id, now.state.as_deref()).iter().map(|k| format!("  {:>3}  {}{}  {}{}{}", k.key, k.name,
            k.from.as_ref().map_or(String::new(), |f| format!("  from {}", sg.tracks.iter().find(|t| &t.id == f).map_or("(deleted track)".to_string(), |t| t.name.clone()))),
            db_text(k.gain_db), if mu.contains(&k.key) { "  muted" } else { "" }, if so.contains(&k.key) { "  soloed" } else { "" })).collect()
    };
    let pads_now = |o: &Open| { let sg = song(o); let st = sg.tracks.iter().find(|t| t.id == kit_id).and_then(|t| t.fx.iter().find(|x| x.key == slot_key)).and_then(|x| x.state.clone()); kit_pads(&sg, kit_id, st.as_deref()) };
    let find_pad = |o: &Open, name: &str| -> Result<i64> {
        let pads = pads_now(o);
        pads.iter().find(|y| y.name.to_lowercase() == name.to_lowercase()).map(|k| k.key)
            .ok_or_else(|| anyhow!("{kname} has no pad {name} ({})", pads.iter().map(|y| y.name.clone()).collect::<Vec<_>>().join(", ")))
    };
    let flips: Vec<&str> = ["mute", "unmute", "solo", "unsolo"].into_iter().filter(|x| a.has(x)).collect();
    if !flips.is_empty() {
        for x in &flips {
            for name in a.str(x).unwrap().split(',').map(|y| y.trim()).filter(|y| !y.is_empty()) {
                let key = find_pad(o, name)?;
                o.ed.set_pad_switch(kit_id, &slot_key, key, x.ends_with("solo"), !x.starts_with("un"));
            }
        }
        if !a.has("pad") { return Ok(Out::Text([vec![format!("{kname}:")], list(o)].concat().join("\n"))); }
    }
    if let Some(v) = a.str("pad") {
        for x in v.split(',') {
            let x = x.trim();
            let bad = || anyhow!("--pad {x}: <pad name>=<dB>, like Tap=-3");
            let (name, db) = x.rsplit_once('=').ok_or_else(bad)?;
            let db_ok = { let d = db.strip_prefix(['+', '-']).unwrap_or(db); let (i, f) = d.split_once('.').map_or((d, None), |(i, f)| (i, Some(f))); !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()) && f.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit())) };
            // the name is lazy up to the last "=" that leaves a number after it
            if !db_ok || name.is_empty() { return Err(bad()); }
            let key = find_pad(o, name.trim())?;
            set_pad_level(o, kit_id, &slot_key, key, js_number(db))?;
        }
        return Ok(Out::Text([vec![format!("{kname}:")], list(o)].concat().join("\n")));
    }
    if a.has("update") {
        let (ids, gone) = kit_source_tracks(&song(o), kit_id);
        if ids.is_empty() {
            bail!(if from.is_empty() { format!("{kname} wasn't made from tracks: --update prints a kit's source tracks again") } else { format!("{kname}: its source tracks are gone, so there's nothing to print again") });
        }
        let prints = source_prints(o, &ids)?;
        let mut fresh: Vec<kit::KitSource> = from.iter().filter(|k| ids.contains(&k.track)).cloned().collect();
        let sg = song(o);
        let pads: Vec<(String, Chs)> = fresh.iter().map(|k| (k.name.clone(), pad_again(&sg, prints.iter().find(|p| p.track == k.track).unwrap(), k))).collect();
        drop(sg);
        let made = pad_hashes(o, &kname, &pads)?;
        for (i, k) in fresh.iter_mut().enumerate() { k.hash = made[i].clone(); }
        let mut all = from.clone();
        for k in &fresh { if let Some(x) = all.iter_mut().find(|x| x.key == k.key) { x.hash = k.hash.clone(); } }
        o.ed.set_kit_sources(kit_id, &all, true);
        o.ed.set_kit(kit_id, &slot_key, &kit_state_of(&all)?, true);
        let sg = song(o);
        let nm = |id: &str| sg.tracks.iter().find(|t| t.id == id).map_or("undefined".to_string(), |t| t.name.clone());
        let mut out = vec![format!("{kname}: {} pad{} printed again from {}; notes as they were", fresh.len(), plural(fresh.len()), ids.iter().map(|i| nm(i)).collect::<Vec<_>>().join(", "))];
        if !gone.is_empty() { out.push(format!("  {}: source deleted, kept as they were", from.iter().filter(|k| gone.contains(&k.track)).map(|k| k.name.clone()).collect::<Vec<_>>().join(", "))); }
        return Ok(Out::Text(out.join("\n")));
    }
    o.read_only = true;
    Ok(Out::Text([vec![format!("{kname}: {} pads", from.len())], list(o)].concat().join("\n")))
}

/// A kit against the audio it came from: the kit's track bounced silently and each hit's own audio laid where it sat,
/// compared for timing (each hit's best lag within 15 ms), level (its first 30 ms) and the null of the whole.
struct CheckHit { tick: f64, pad: String, ms: f64, db: f64 }
pub fn check_lines(o: &Open, hits: &[CheckHit], kit: &[f32], rf: &[f32], shared: bool) -> Vec<String> {
    let (mut rk, mut kk, mut rr) = (0f64, 0f64, 0f64);
    for i in 0..rf.len() { rk += rf[i] as f64 * kit[i] as f64; kk += kit[i] as f64 * kit[i] as f64; rr += rf[i] as f64 * rf[i] as f64; }
    if !(kk > 0.0) { return vec!["  check: the kit bounced silent (AUSampler couldn't read its pads?)".into()]; }
    let g = rk / kk;
    let mut res = 0f64;
    for i in 0..rf.len() { let d = rf[i] as f64 - g * kit[i] as f64; res += d * d; }
    let rr1 = if rr == 0.0 { 1.0 } else { rr };
    let null_db = 10.0 * (res / rr1 + 1e-12).log10();
    let level = 20.0 * (kk / rr1).sqrt().log10();
    let mut wt = &hits[0];
    for y in hits { if y.ms.abs() > wt.ms.abs() { wt = y; } }
    let mut wl = &hits[0];
    for y in hits { if y.db.abs() > wl.db.abs() { wl = y; } }
    let sg = o.ed.song();
    let sign = |x: f64| if x > 0.0 { "+" } else { "" };
    let mut out = vec![format!("  check (bounced silently): timing within {} ms (worst {} at {}), hits' level within {} dB (worst {} at {}, {}{}), whole {}{} dB, null {} dB{}",
        to_fixed(wt.ms.abs(), 1), wt.pad, bar(&sg, wt.tick), to_fixed(wl.db.abs(), 1), wl.pad, bar(&sg, wl.tick), sign(wl.db), to_fixed(wl.db, 1),
        if level >= 0.0 { "+" } else { "" }, to_fixed(level, 1), to_fixed(null_db, 1),
        if shared { " (alike hits share a pad, so the null also says how alike they were)" } else { "" })];
    if wt.ms.abs() > 2.0 { out.push(format!("  WARNING: {} hits land over 2 ms off", hits.iter().filter(|h| h.ms.abs() > 2.0).count())); }
    if wl.db.abs() > 3.0 { out.push(format!("  WARNING: {} hits play over 3 dB from their audio{}", hits.iter().filter(|h| h.db.abs() > 3.0).count(), if shared { ": a higher --alike keeps them apart" } else { "" })); }
    if null_db > if shared { -6.0 } else { -20.0 } { out.push(format!("  WARNING: the kit plays far from the audio (null {} dB){}", to_fixed(null_db, 1), if shared { ": a higher --alike keeps more pads" } else { "" })); }
    out
}
fn rms(x: &[f32], a: f64, b: f64) -> f64 {
    let mut q = 0f64;
    let mut i = a.max(0.0) as usize;
    while (i as f64) < b.min(x.len() as f64) { q += x[i] as f64 * x[i] as f64; i += 1; }
    (q / f64::max(1.0, b - a)).sqrt()
}
/// The lag and level of each hit against the audio it came from.
pub fn check_hits(rf: &[f32], kit: &[f32], at: &[f64], notes: &[(f64, String)]) -> Vec<CheckHit> {
    let (w, l) = (js_round(RATE * 0.03) as i64, js_round(RATE * 0.015) as i64);
    let get = |x: &[f32], i: i64| if i < 0 { 0.0 } else { x.get(i as usize).map_or(0.0, |v| *v as f64) };
    notes.iter().enumerate().map(|(i, (tick, pad))| {
        let f = at[i] as i64;
        let (mut best, mut lag) = (0f64, 0i64);
        for d in -l..=l {
            let mut q = 0f64;
            for k in 0..w { q += get(rf, f + k) * get(kit, f + k + d); }
            if q > best { best = q; lag = d; }
        }
        let (r, k2) = (rms(rf, f as f64, (f + w) as f64), rms(kit, (f + lag) as f64, (f + lag + w) as f64));
        CheckHit { tick: *tick, pad: pad.clone(), ms: lag as f64 / RATE * 1000.0, db: if r > 1e-6 && k2 > 1e-6 { 20.0 * (k2 / r).log10() } else { 0.0 } }
    }).collect()
}

fn kit_check(o: &mut Open, made: &(String, String, String), layout: &kit::Layout, plan: &kit::Plan, src_of: &mut dyn FnMut(&Clip) -> Result<Vec<Vec<f32>>>) -> Result<Vec<String>> {
    let sg = song(o);
    let Some(c) = sg.clips.iter().find(|c| c.id == made.2).cloned() else { return Ok(vec![]) };
    let s = c.span.s;
    let e = s + length_ticks(&sg, &c);
    let f0 = ticks_to_frames(&sg, s);
    let len = (ticks_to_frames(&sg, e) - f0).max(0.0) as usize;
    drop(sg);
    let tmp = tmp_dir("togeda-kitcheck")?;
    let file = tmp.join("kit.wav");
    let kit_sig = (|| -> Result<Vec<f32>> {
        bounce(o, &BounceOpts { out: Some(file.to_string_lossy().to_string()), tail: 0.0, tail_given: true, from_tick: Some(s), to_tick: Some(e), track: Some(made.0.clone()), ..Default::default() })?;
        let chs = pcm_of(&file)?;
        let mut k = vec![0f32; len];
        for ch in &chs { for i in 0..len.min(ch.len()) { k[i] = (k[i] as f64 + ch[i] as f64 / chs.len() as f64) as f32; } }
        Ok(k)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    let kit_sig = kit_sig?;
    let sg = song(o);
    let mut rf = vec![0f32; len];
    let mut at: Vec<f64> = vec![];
    for n in &plan.notes {
        let p = &plan.pieces[n.0];
        let clip = sg.clips.iter().find(|c| c.id == p.clip).cloned().ok_or_else(|| anyhow!("A clip went away."))?;
        let src = src_of(&clip)?;
        let f = ticks_to_frames(&sg, n.1) - f0;
        at.push(f);
        for ch in &src {
            let mut k = 0f64;
            while k < p.b - p.a && f + k < len as f64 {
                if f + k >= 0.0 { let i = (f + k) as usize; rf[i] = (rf[i] as f64 + ch.get((p.a + k) as usize).map_or(0.0, |v| *v as f64) / src.len() as f64) as f32; }
                k += 1.0;
            }
        }
    }
    drop(sg);
    let notes: Vec<(f64, String)> = layout.notes.iter().map(|n| (n.tick, layout.pads[n.pad].name.clone())).collect();
    let hits = check_hits(&rf, &kit_sig, &at, &notes);
    if hits.is_empty() { return Ok(vec![]); }
    Ok(check_lines(o, &hits, &kit_sig, &rf, layout.pads.len() < plan.pieces.len()))
}

pub fn kit(o: &mut Open, a: &Args) -> Result<Out> {
    let f = &a.flags;
    // From tracks: the tracks' prints cut at their notes; a kit made so: its pads, levels, Update.
    if f.get("tracks").is_some_and(|v| v.is_some()) {
        let mut ids: Vec<String> = vec![];
        for x in a.str("tracks").unwrap().split(',') {
            let id = find_track(&song(o), x.trim())?.id.clone();
            if !ids.contains(&id) { ids.push(id); }
        }
        let name = match f.get("name") {
            Some(Some(n)) => togeda_project::util::utf16_prefix(n, 64),
            _ => tidy_plan(&song(o), true).kit.map(|k| k.0).unwrap_or_else(|| "One-Shots".into()),
        };
        return Ok(Out::Text(kit_from_tracks(o, &ids, &name, false)?.0.join("\n")));
    }
    if a.pos.len() == 1 && !a.pos[0].starts_with('#') {
        let id = song(o).tracks.iter().find(|x| x.name.to_lowercase() == a.pos[0].to_lowercase()).filter(|t| t.fx.iter().any(|x| x.kit && x.plugin == kit::SAMPLER_ID)).map(|t| t.id.clone());
        if let Some(id) = id { return kit_of_tracks(o, &id, a); }
    }
    if a.pos.is_empty() { bail!("kit: which clips (#id) or tracks"); }
    let slicing = a.has("hits") || a.has("every") || a.has("at");
    let mut pieces: Vec<Piece> = vec![];
    if slicing {
        let spec = crate::ops_edit::cut_spec(o, a, "kit")?;
        let sg = song(o);
        let cut = togeda_project::edit::cutting::pieces_at(&sg, spec.cs.iter(), |c| spec.at(c), spec.r);
        for c in &spec.cs {
            let whole = vec![(c.span.o, c.span.o + c.span.n)];
            let list = cut.iter().find(|x| x.0 == c.id).map_or(&whole, |x| &x.1);
            for &(x, y) in list {
                let t = c.span.s + src_to_ticks(&sg, c, x - c.span.o, c.span.o);
                if spec.r.is_none_or(|r| t >= r.0 - 1.0 && t < r.1) { pieces.push(Piece { clip: c.id.clone(), a: x, b: y }); }
            }
        }
    } else {
        for c in crate::ops_edit::audio_clips_of(o, &a.pos, "kit")?.into_iter().filter(|c| c.lane.as_deref().unwrap_or("").is_empty()) {
            pieces.push(Piece { clip: c.id.clone(), a: c.span.o, b: c.span.o + c.span.n });
        }
    }
    let mode = if a.has("hits") { Mode::Drums } else if slicing { Mode::Chops } else { Mode::Clips };
    let alike = match a.str("alike") { Some(v) => Some(num_of(&v, "alike")?), None => None };
    if alike.is_some_and(|x| !(0.0..=1.0).contains(&x)) { bail!("--alike: 0 to 1 (1 keeps a pad a hit)"); }
    let sg = song(o);
    let plan = kit::plan(&sg, &pieces).map_err(|e| anyhow!("{e}"))?;
    let first = sg.clips.iter().find(|c| c.id == plan.pieces[0].clip).unwrap().clone();
    let mut cache: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
    let files = crate::hits::audio_paths(o);
    let mut src_of = |c: &Clip| -> Result<Vec<Vec<f32>>> {
        if let Some(v) = cache.get(&c.id) { return Ok(v.clone()); }
        let path = c.blob.as_ref().and_then(|b| files.get(b)).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?;
        let all = pcm_of(path)?;
        let v = match c.ch { Some(ch) => vec![all.get(ch as usize).unwrap_or(&all[0]).clone()], None => all.iter().take(2).cloned().collect() };
        cache.insert(c.id.clone(), v.clone());
        Ok(v)
    };
    let mut audio: Vec<Vec<Vec<f32>>> = vec![];
    for p in &plan.pieces {
        let c = sg.clips.iter().find(|c| c.id == p.clip).unwrap();
        audio.push(kit::pad_slice(&src_of(c)?, c.span.o, c.span.n, p.a, p.b));
    }
    let sounds: Option<Vec<kit::HitSound>> = if mode == Mode::Chops { None } else {
        let mut v = vec![];
        for (i, p) in plan.pieces.iter().enumerate() {
            let c = sg.clips.iter().find(|c| c.id == p.clip).unwrap();
            v.push(kit::hit_sound(&audio[i], RATE, Some(&kit::before_of(&src_of(c)?, p.a))));
        }
        Some(v)
    };
    let layout = kit::layout(&plan, mode, sounds.as_deref(), alike).map_err(|e| anyhow!("{e}"))?;
    let name = match f.get("name") { Some(Some(n)) => togeda_project::util::utf16_prefix(n, 64), _ => format!("{} Kit", strip_slice_suffix(&first.name)) };
    drop(sg);
    let tmp = tmp_dir("togeda-kit")?;
    let hashes = (|| -> Result<Vec<String>> {
        let mut hashes = vec![];
        for p in &layout.pads {
            let path = tmp.join(format!("{} {}.wav", safe_file(&togeda_project::util::utf16_prefix(&first.name, 40)), p.name));
            std::fs::write(&path, kit::pad_wav(&audio[p.piece], 48000))?;
            hashes.push(add_audio(o, &path.to_string_lossy())?.hash);
        }
        Ok(hashes)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    let hashes = hashes?;
    let made = o.ed.place_kit(&layout, &hashes, &crate::util::free_track_name(&song(o), &name), Some(&first.span.t), true, None).map_err(|e| anyhow!("{e}"))?;
    let what = kit::pads_text(&layout);
    let nn = layout.notes.len();
    let mut out = vec![format!("{name}: {} pad{}{} in AUSampler {}, {nn} note{} in #{} where the audio was (now muted)", layout.pads.len(), plural(layout.pads.len()),
        what.map_or(String::new(), |w| format!(" ({w})")), kit::keys_text(&layout), plural(nn), made.2)];
    // Pads are cut from the file as it is: a warped clip's pads play at the file's own speed.
    let sg = song(o);
    let mut warped: Vec<Clip> = vec![];
    for p in &plan.pieces {
        let c = sg.clips.iter().find(|c| c.id == p.clip).unwrap();
        if !warped.iter().any(|w| w.id == c.id) && c.warp.as_ref().is_some_and(|w| w.on) && c.wb.is_some_and(|b| b != 0.0 && (togeda_project::edit::map_of(&sg).bpm_at(c.span.s) - b).abs() > 0.01) { warped.push((**c).clone()); }
    }
    if !warped.is_empty() {
        out.push(format!("  {}: warped ({}), the pads play at the file's own speed, so hits may leave gaps or cut early; set the project's tempo to the file's first for a kit that fits",
            warped.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", "), warped.iter().map(|c| format!("{} BPM", crate::json::num(c.wb.unwrap()))).collect::<Vec<_>>().join(", ")));
    }
    drop(sg);
    if mode != Mode::Chops {
        for p in &layout.pads {
            let n = layout.notes.iter().filter(|x| layout.pads[x.pad].key == p.key).count();
            out.push(format!("  {:>3}  {}  {n} hit{}", p.key, p.name, plural(n)));
        }
    }
    if a.has("no-check") { out.push("  check skipped (--no-check)".into()); }
    else if !on_mac() || crate::host::host_bin().is_none() { out.push("  AUSampler is a Mac plug-in: the kit plays (and is checked) on a Mac".into()); }
    else {
        match kit_check(o, &made, &layout, &plan, &mut src_of) { Ok(l) => out.extend(l), Err(e) => out.push(format!("  check failed: {e}")) }
    }
    let mut ids: Vec<String> = vec![];
    for p in &pieces { if !ids.contains(&p.clip) { ids.push(p.clip.clone()); } }
    o.ed.set_clip_look(&ids, Some(true), None, None);
    Ok(Out::Text(out.join("\n")))
}
/// `name.replace(/ Slice \d+$/, "")`
fn strip_slice_suffix(n: &str) -> String {
    if let Some(i) = n.rfind(" Slice ") { let d = &n[i + 7..]; if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) { return n[..i].to_string(); } }
    n.to_string()
}

pub const OPS_KIT: &[Op] = &[
    Op { name: "kit", usage: "kit <project> <#clip|track…> [--hits [--sensitivity 50] [--add …] [--remove …] [--alike 0.88] | --every 1/16|beat|bar | --at <bar,…>] [--from <bar> --to <bar>] [--name …] [--no-check] | kit <project> --tracks <MIDI track,…> [--name …] | kit <project> <kit track> [--pad Tap=-3,…] [--mute|--unmute|--solo|--unsolo Tap,…] [--update]", write: true,
        help: "a drum kit in Apple's AUSampler (Mac) on a new MIDI track whose MIDI clip plays it where the audio was (the audio clips are muted), each pad a WAV in Audio Files. --hits slices at the hits and sorts them: named Kick, Snare, Hat, Open Hat, Tom, Cymbal or Perc on General MIDI's keys, hits that sound alike (--alike 0-1, 1 keeps a pad a hit) one pad played at each hit's velocity; --every or --at slice there and keep the chops in order from key 36; neither makes a named pad a clip. On a Mac it then bounces the kit silently and says how close it plays to the audio (timing, level, null; --no-check skips it). Then move, quantize or rewrite the notes (togeda notes, midi). --tracks (Combine into Kit): MIDI tracks of one-shots printed through their instruments and cut at their own notes, alike hits of a track one pad, a pad named after its track at its fader's level, the sources kept in a closed, inactive \"<kit> Sources\" group; then `kit <project> <kit>` lists the pads, --pad sets a pad's level (any kit), --mute and --solo a pad's M and S (its notes left out, for everyone), --update prints the sources again into the same pads (notes stay)", run: kit },
];
