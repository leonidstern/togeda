//! Commands that render or write audio: `bounce` (the mix or stems through togeda-render) and, built on it,
//! `consolidate`, `commit` and `export`; `heal`, `cut`, `normalize` and `reverse` edit clips (togeda.ts `OPS`).
use togeda_project::util::plural_s as plural;
use crate::args::Args;
use crate::hits::{audio_paths, pcm_of};
use crate::json::*;
use crate::ops_core::{add_audio, Op, Out};
use crate::ops_edit::audio_clips_of;
use crate::project::Open;
use crate::render::{bounce, bounce_song, BounceOpts};
use crate::util::*;
use crate::view::*;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use togeda_project::edit::{auto::AutoPut, ClipFields, NewClip};
use togeda_project::tempo::WarpMarker;
use togeda_project::types::Clip;

fn range_of(a: &Args) -> (Option<String>, Option<String>) { (a.str("from"), a.str("to")) }
/// JS `Number(flag)`: a flag with no value is `true`, which is 1.
fn flag_num(a: &Args, k: &str) -> Result<f64> { match a.flags.get(k) { Some(None) => Ok(1.0), Some(Some(v)) => num_of(v, k), None => Ok(0.0) } }

fn bounce_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let (from, to) = range_of(a);
    let truthy = |k: &str| a.flags.get(k).is_some_and(|v| v.as_deref() != Some(""));
    let b = BounceOpts {
        out: a.pos.first().cloned(), tail: if truthy("tail") { flag_num(a, "tail")? } else { 0.0 }, tail_given: a.has("tail") || truthy("to"),
        from: from.filter(|x| !x.is_empty()), to: to.filter(|x| !x.is_empty()),
        track: a.flags.get("track").and_then(|v| v.clone()), stems: truthy("stems"), heard: truthy("heard"), dry: truthy("dry"),
        ..Default::default()
    };
    Ok(Out::Json(bounce(o, &b)?))
}

fn song(o: &Open) -> std::rc::Rc<togeda_project::Song> { o.ed.song() }
fn text(x: String) -> Result<Out> { Ok(Out::Text(x)) }

// ---------- heal, cut ----------

fn heal(o: &mut Open, a: &Args) -> Result<Out> {
    let ids: Vec<String> = audio_clips_of(o, &a.pos, "heal")?.into_iter().map(|c| c.id).collect();
    let out = o.ed.heal(&ids);
    if out.is_empty() { return crate::util::nothing_because("nothing to heal: no pieces of one clip end to end with the same gain".into()); }
    text(format!("healed into {} clip{}: {}", out.len(), plural(out.len()), out.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ")))
}

fn cut(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let ts: Vec<String> = a.pos.iter().map(|r| find_track(&sg, r).map(|t| t.id.clone())).collect::<Result<_>>()?;
    if ts.is_empty() || !a.has("from") || !a.has("to") { return Err(crate::util::usage("cut <project> <track…> --from <bar> --to <bar>")); }
    let (s, e) = (tick(&sg, &a.str("from").unwrap())?, tick(&sg, &a.str("to").unwrap())?);
    if e <= s { return Err(crate::util::usage("cut: --to must be after --from")); }
    let shut: Vec<String> = ts.iter().filter(|t| o.ed.shut(t)).map(|t| track_by_id(&sg, t).map_or("undefined".to_string(), |x| x.name.clone())).collect();
    if !shut.is_empty() { bail!("{}: protected", shut.join(", ")); }
    let close = a.has("close");
    if close { o.ed.delete_time_on(&ts, s, e); } else { o.ed.clear_range(&ts, s, e); }
    let sg = song(o);
    text(format!("{} {} to {} on {}", if close { "deleted and closed the gap" } else { "cleared" }, bar(&sg, s), bar(&sg, e),
        ts.iter().map(|t| track_by_id(&sg, t).map_or("undefined".to_string(), |x| x.name.clone())).collect::<Vec<_>>().join(", ")))
}

// ---------- normalize, reverse ----------

/// A clip's audio as float channels: its `ch` alone, else the first two.
fn clip_chans(o: &Open, c: &Clip, cache: &mut HashMap<std::path::PathBuf, Vec<Vec<f32>>>) -> Result<Vec<Vec<f32>>> {
    let path = c.blob.as_ref().and_then(|b| audio_paths(o).remove(b)).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?;
    if !cache.contains_key(&path) { cache.insert(path.clone(), pcm_of(&path)?); }
    let all = &cache[&path];
    Ok(match c.ch { Some(k) => vec![all.get(k as usize).or(all.first()).cloned().unwrap_or_default()], None => all.iter().take(2).cloned().collect() })
}

fn gain_line_db(gain_db: f64, gp: &[(f64, f64)], f: f64) -> f64 {
    if gp.is_empty() { return gain_db; }
    if f <= gp[0].0 { return gain_db + gp[0].1; }
    for i in 1..gp.len() { if f < gp[i].0 { return gain_db + gp[i - 1].1 + ((gp[i].1 - gp[i - 1].1) * (f - gp[i - 1].0)) / (gp[i].0 - gp[i - 1].0); } }
    gain_db + gp[gp.len() - 1].1
}

/// cutting.ts peakDb: the clip's peak in dB with its gain line but without its Gain, over the part it plays.
fn peak_db(chans: &[Vec<f32>], c: &Clip) -> f64 {
    let mut peak = 0f64;
    let end = (c.span.o + c.span.n).min(chans.first().map_or(0.0, |x| x.len() as f64));
    let mut f0 = c.span.o.max(0.0);
    while f0 < end {
        let f1 = end.min(f0 + 256.0);
        let mut m = 0f64;
        for ch in chans { for v in &ch[f0 as usize..f1 as usize] { let v = (*v as f64).abs(); if v > m { m = v; } } }
        if m != 0.0 {
            let g = if c.gp.is_empty() { 1.0 } else { 10f64.powf(gain_line_db(0.0, &c.gp, f0).max(gain_line_db(0.0, &c.gp, f1)) / 20.0) };
            if m * g > peak { peak = m * g; }
        }
        f0 += 256.0;
    }
    if peak > 0.0 { 20.0 * peak.log10() } else { f64::NEG_INFINITY }
}

fn normal_gains(clips: &[Clip], peaks: &[f64], target: f64, each: bool) -> Vec<f64> {
    let clamp = |db: f64| js_round(db.clamp(-60.0, 36.0) * 10.0) / 10.0;
    let loud = peaks.iter().enumerate().map(|(i, p)| p + clips[i].gain_db).fold(f64::NEG_INFINITY, f64::max);
    clips.iter().enumerate().map(|(i, c)| if !peaks[i].is_finite() || !loud.is_finite() { c.gain_db } else { clamp(if each { target - peaks[i] } else { c.gain_db + target - loud }) }).collect()
}

fn normalize(o: &mut Open, a: &Args) -> Result<Out> {
    let cs = audio_clips_of(o, &a.pos, "normalize")?;
    let target = if a.has("peak") { flag_num(a, "peak")? } else { -1.0 };
    if target > 0.0 || target < -60.0 { bail!("--peak: -60 to 0 dBFS"); }
    let mut cache = HashMap::new();
    let mut peaks = vec![];
    for c in &cs { let ch = clip_chans(o, c, &mut cache)?; peaks.push(peak_db(&ch, c)); }
    if !peaks.iter().any(|p| p.is_finite()) { bail!("those clips are silent: nothing to normalize"); }
    let gains = normal_gains(&cs, &peaks, target, !a.has("loudest"));
    for (i, c) in cs.iter().enumerate() { if gains[i] != c.gain_db { o.ed.set_clip(&c.id, ClipFields { gain_db: Some(gains[i]), ..Default::default() }); } }
    text(cs.iter().enumerate().map(|(i, c)| format!("{}  clip gain {}{} dB{}", c.name, if gains[i] > 0.0 { "+" } else { "" }, to_fixed(gains[i], 1),
        if peaks[i].is_finite() { format!(" (peaks at {} dBFS)", num(round_to(peaks[i] + gains[i], 1))) } else { " (silent)".into() })).collect::<Vec<_>>().join("\n"))
}

/// togeda.ts floatWav: a 32-bit float WAV at 48 kHz.
pub fn float_wav(chs: &[Vec<f32>]) -> Vec<u8> {
    let (k, n) = (chs.len(), chs[0].len());
    let data = n * 4 * k;
    let mut b = Vec::with_capacity(44 + data);
    b.extend(b"RIFF"); b.extend(((36 + data) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend((k as u16).to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend((48000u32 * 4 * k as u32).to_le_bytes()); b.extend((4 * k as u16).to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(b"data"); b.extend((data as u32).to_le_bytes());
    for i in 0..n { for c in chs { b.extend(c[i].to_le_bytes()); } }
    b
}

fn scratch(what: &str) -> Result<std::path::PathBuf> {
    let d = std::env::temp_dir().join(format!("togeda-{what}-{}", &uuid().replace('-', "")[..6]));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
fn safe_file(n: &str) -> String { n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect() }
fn slice_chars(n: &str, k: usize) -> String { let u: Vec<u16> = n.encode_utf16().take(k).collect(); String::from_utf16_lossy(&u) }

fn reverse(o: &mut Open, a: &Args) -> Result<Out> {
    let cs: Vec<Clip> = audio_clips_of(o, &a.pos, "reverse")?.into_iter().filter(|c| c.lane.is_none()).collect();
    let mut groups: Vec<(String, Vec<Clip>)> = vec![];
    for c in cs {
        let k = format!("{}:{}", c.blob.clone().unwrap_or_default(), c.ch.map_or(String::new(), |x| x.to_string()));
        match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(c), None => groups.push((k, vec![c])) }
    }
    let tmp = scratch("reverse")?;
    let mut done: Vec<String> = vec![];
    let mut cache = HashMap::new();
    let r = (|| -> Result<()> {
        for (_, list) in &groups {
            let first = &list[0];
            let src = clip_chans(o, first, &mut cache)?;
            let frames = src[0].len() as f64;
            let (mut lo, mut hi) = (f64::INFINITY, 0f64);
            for c in list { lo = lo.min(c.span.o); hi = frames.min(hi.max(c.span.o + c.span.n)); }
            lo = (lo - 2.0 * RATE).max(0.0); hi = frames.min(hi + 2.0 * RATE);
            let out_ch: Vec<Vec<f32>> = src.iter().map(|ch| (0..(hi - lo) as usize).map(|i| ch[hi as usize - 1 - i]).collect()).collect();
            let path = tmp.join(format!("{} Reversed.wav", safe_file(&slice_chars(&first.name, 50))));
            std::fs::write(&path, float_wav(&out_ch))?;
            let file = add_audio(o, &path.to_string_lossy())?;
            for c in list {
                // cutting.ts reversedPlace
                let at = |f: f64| hi - f;
                let mut gp: Vec<(f64, f64)> = c.gp.iter().filter(|(f, _)| *f >= lo && *f <= hi).map(|(f, db)| (at(*f), *db)).collect();
                gp.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
                let inside: Vec<&WarpMarker> = c.wm.iter().filter(|w| w.f >= lo && w.f <= hi).collect();
                let k = if inside.is_empty() { 0.0 } else { inside[0].b + inside[inside.len() - 1].b };
                let mut wm: Vec<WarpMarker> = inside.iter().map(|w| WarpMarker { f: at(w.f), b: k - w.b }).collect();
                wm.sort_by(|x, y| x.f.partial_cmp(&y.f).unwrap());
                o.ed.reverse_clip(&c.id, &file.hash, at(c.span.o + c.span.n), &gp, &wm);
                done.push(format!("{} #{}", c.name, c.id));
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r?;
    text(format!("reversed {} clip{}: {}", done.len(), plural(done.len()), done.join(", ")))
}

// ---------- consolidate, commit, export ----------

fn consolidate(o: &mut Open, a: &Args) -> Result<Out> {
    let mut out: Vec<String> = vec![];
    let tmp = scratch("consolidate")?;
    let r = (|| -> Result<()> {
        for r in &a.pos {
            let sg = song(o);
            let t = find_track(&sg, r)?.clone();
            if t.kind != "audio" || t.midi || t.group || t.vca { bail!("{}: Consolidate is for audio tracks", t.name); }
            if !t.lanes.is_empty() { bail!("{} has takes: use the takes you want, then commit the track", t.name); }
            if o.ed.shut(&t.id) { bail!("{} is protected", t.name); }
            let own: Vec<Clip> = sg.clips.iter().map(|c| Clip::clone(c)).filter(|c| c.span.t == t.id && c.lane.is_none() && !c.mute && c.blob.is_some()).collect();
            if own.is_empty() { bail!("{} has no audio clips", t.name); }
            let s = match a.str("from") { Some(x) => tick(&sg, &x)?, None => own.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min) };
            let e = match a.str("to") { Some(x) => tick(&sg, &x)?, None => own.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max) };
            let mut inside: Vec<&Clip> = own.iter().filter(|c| c.span.s < e && c.end_tick > s).collect();
            inside.sort_by(|x, y| x.span.s.partial_cmp(&y.span.s).unwrap());
            if inside.is_empty() || e <= s { bail!("{}: no audio between {} and {}", t.name, bar(&sg, s), bar(&sg, e)); }
            let first_name = inside[0].name.clone();
            let name = slice_chars(if first_name.is_empty() { &t.name } else { &first_name }, 50);
            let file = tmp.join(format!("{} Consolidated.wav", safe_file(&name)));
            // The track alone, before its fader and plug-ins: the track at unity, centered, unmuted, no automation.
            let mut copy = (*sg).clone();
            if let Some(ct) = copy.tracks.iter_mut().find(|x| x.id == t.id) { ct.volume_db = 0.0; ct.pan = 0.0; ct.mute = false; }
            for l in copy.auto_lanes.iter_mut() { if l.node == t.id && (l.target == "vol" || l.target == "pan") { l.read = false; } }
            bounce_song(o, &copy, &BounceOpts { out: Some(file.to_string_lossy().into()), tail: 0.0, tail_given: true, from_tick: Some(s), to_tick: Some(e), from: Some(bar(&sg, s)), to: Some(bar(&sg, e)), track: Some(t.id.clone()), dry: true, ..Default::default() })?;
            let got = add_audio(o, &file.to_string_lossy())?;
            o.ed.clear_range_with(std::slice::from_ref(&t.id), s, e, false);
            let id = o.ed.add_clip(NewClip::audio(&t.id, s, &got.hash, got.frames, if first_name.is_empty() { &t.name } else { &first_name }), false);
            o.ed.commit();
            out.push(format!("{}: {} clip{} from {} to {} → #{id} (Audio Files/{})", t.name, inside.len(), plural(inside.len()), bar(&sg, s), bar(&sg, e), basename(&file)));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r?;
    text(out.join("\n"))
}

fn fx_off(t: &togeda_project::types::Track, s: &togeda_project::types::FxSlot) -> bool { t.off || s.bypass || s.rack.as_ref().is_some_and(|r| t.racks.iter().any(|x| &x.id == r && x.bypass)) }

/// Commit Track headless (togeda.ts `commitTrack`, as arrange/commit.ts): the track's stem For Mixing (its plug-ins printed,
/// pre-fader) from its first clip to where its tail falls silent, onto a new track under it that takes over its volume,
/// pan, sends, Output and automation; the original is muted with its plug-ins off.
fn commit(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let t = find_track(&sg, a.pos.first().map_or("", |x| x))?.clone();
    if t.kind != "audio" || t.group || t.vca { bail!("{}: only audio and MIDI tracks can be committed", t.name); }
    if !t.fx.iter().any(|f| !fx_off(&t, f)) { bail!("{} has no plug-ins on, so there is nothing to commit", t.name); }
    if sg.routes.iter().any(|(_, r)| r.to.as_deref() == Some(t.id.as_str())) { bail!("other tracks play into {}: commit those first, or change their Output", t.name); }
    let own: Vec<&Clip> = sg.clips.iter().map(|c| &**c).filter(|c| c.span.t == t.id && c.lane.is_none()).collect();
    if own.is_empty() { bail!("{} has no clips to commit", t.name); }
    let s = own.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min);
    let e = own.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max);
    let name = slice_chars(&format!("{} Committed", t.name), 64);
    let tmp = scratch("commit")?;
    let r = (|| -> Result<String> {
        let out = tmp.join(format!("{}.wav", safe_file(&name)));
        bounce(o, &BounceOpts { out: Some(out.to_string_lossy().into()), tail: 0.0, tail_given: false, from_tick: Some(s), to_tick: Some(e), from: Some(bar(&sg, s)), to: Some(bar(&sg, e)), track: Some(t.id.clone()), ..Default::default() })?;
        let file = add_audio(o, &out.to_string_lossy())?;
        let now = song(o);
        let nt = now.tracks.iter().chain(now.returns.iter()).find(|x| x.id == t.id).cloned().unwrap_or_else(|| t.clone());
        let id = o.ed.add_track(&crate::util::free_track_name(&o.ed.song(), &name), Some(nt.color), None);
        let after = song(o).tracks.iter().position(|x| x.id == t.id).and_then(|i| song(o).tracks.get(i + 1).map(|x| x.id.clone()));
        o.ed.move_track(&id, after.as_deref().filter(|x| *x != id));
        o.ed.set_track(&id, togeda_project::edit::TrackFields { volume_db: Some(nt.volume_db), pan: Some(nt.pan), ..Default::default() });
        for (ret, (db, pre)) in &nt.sends { o.ed.set_send(&id, ret, *db, *pre); }
        if let Some(to) = &nt.out { o.ed.set_audio_to(&id, Some(to)); }
        for target in ["vol", "pan"] {
            let lane = now.auto_lanes.iter().find(|l| l.node == t.id && l.target == target);
            let Some(lane) = lane else { continue };
            if !lane.pts.is_empty() {
                let put: Vec<AutoPut> = lane.pts.iter().map(|p| AutoPut { id: None, tick: p.tick, v: p.v, sub: Some(p.sub as f64) }).collect();
                o.ed.edit_auto(&id, target, &[], &put);
            }
            if !lane.read { o.ed.set_auto_read(&id, target, false); }
        }
        o.ed.add_clip(NewClip::audio(&id, s, &file.hash, file.frames, &name), true);
        o.ed.set_track(&t.id, togeda_project::edit::TrackFields { mute: Some(true), ..Default::default() });
        for slot in &nt.fx { if !fx_off(&nt, slot) { o.ed.set_fx_bypass(&t.id, &slot.key, true); } }
        Ok(format!("{} committed to {name} ({} s, Audio Files/{}); {} is muted with its plug-ins off", t.name, to_fixed(file.frames / RATE, 1), basename(&out), t.name))
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    text(r?)
}

fn export(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    if a.has("m4a") {
        if !cfg!(target_os = "macos") { bail!("export --m4a uses the Mac's own AAC encoder (afconvert); on this computer bounce a WAV instead"); }
        let wav = o.dir.join("Bounced Files").join(".render").join("for-m4a.wav");
        let (from, to) = range_of(a);
        let r = bounce(o, &BounceOpts { out: Some(wav.to_string_lossy().into()), tail: 0.0, tail_given: false, from: from.filter(|x| !x.is_empty()), to: to.filter(|x| !x.is_empty()), ..Default::default() })?;
        let out = match a.pos.first() { Some(p) => resolve(p), None => o.dir.join("Bounced Files").join(format!("{} - mix.m4a", o.out_name())) };
        let st = std::process::Command::new("/usr/bin/afconvert").args(["-f", "m4af", "-d", "aac", "-b", "256000"]).arg(&wav).arg(&out).status()?;
        if !st.success() { bail!("Command failed: /usr/bin/afconvert"); }
        let _ = std::fs::remove_file(&wav);
        let mut v = vec![("file", s(out.to_string_lossy().to_string()))];
        if let Some(l) = r.get("lufs").filter(|l| !matches!(l, J::Null)) { v.push(("lufs", l.clone())); }
        v.push(("kbps", n(256.0)));
        return text(obj(v).pretty());
    }
    if a.has("dawproject") {
        if a.has("from") || a.has("to") { return Err(crate::util::usage("export --dawproject: a DAWproject is the whole project (--from and --to are for --m4a)")); }
        // The path may follow the flag (`--dawproject out.dawproject`) or come before it (DAWP-2).
        let after = a.flags.get("dawproject").cloned().flatten();
        let out = a.pos.first().cloned().or(after);
        return Ok(Out::Json(crate::dawproject::export_dawproject(o, out.as_deref())?));
    }
    return Err(crate::util::usage("export: --m4a or --dawproject"))
}

pub const OPS_RENDER: &[Op] = &[
    Op { name: "warm", usage: "warm <project>", write: false,
        help: "the project's plug-ins printed now, silently, into the print cache (and kept loaded under serve), so the next bounce is quick; serve does it by itself for a project it opens", run: warm },
    Op { name: "heal", usage: "heal <project> <#clip|track…>", write: true, help: "Heal (Pro Tools' Heal Separation): joins pieces of one clip that still sit end to end with the same gain", run: heal },
    Op { name: "cut", usage: "cut <project> <track…> --from <bar> --to <bar> [--close]", write: true,
        help: "Delete on a range: the audio between the bars goes from those tracks only, clips cut at its edges; --close also moves their later clips up (Delete and Close Gap, Pro Tools' Shuffle). For the whole project: time delete", run: cut },
    Op { name: "normalize", usage: "normalize <project> <#clip|track…> [--peak -1] [--loudest]", write: true,
        help: "Normalize: clip gain so each clip peaks at --peak dBFS (or, --loudest, the loudest of them, the rest keeping their balance); the file stays as it is", run: normalize },
    Op { name: "reverse", usage: "reverse <project> <#clip…>", write: true,
        help: "Reverse: the clips play their audio backwards from a new file in Audio Files (2 s handles either side, so they still trim); where they sit and how long they last stay", run: reverse },
    Op { name: "consolidate", usage: "consolidate <project> <track…> [--from <bar> --to <bar>]", write: true,
        help: "Consolidate: what plays on each track between the bars (its clips' gain, fades, crossfades and warping; not the fader or plug-ins) becomes one new clip there, gaps as silence; whole clips' span when no bars are given; tracks with takes are left out", run: consolidate },
    Op { name: "commit", usage: "commit <project> <track>", write: true,
        help: "Commit Track (Pro Tools): prints the track through its plug-ins to a new audio track right under it, which takes over its volume, pan, sends, Output and automation; the original stays, muted with its plug-ins off", run: commit },
    Op { name: "export", usage: "export <project> --m4a [<out>] [--from <bar>] [--to <bar>] | --dawproject [<out>]",
        help: "the mix as M4A (AAC 256 kbps, for listening; the Mac's own encoder) or the project as a .dawproject (its audio inside, 24-bit), as the app's Export", write: false, run: export },
    Op { name: "bounce", usage: "bounce <project> [<out>] [--from <bar>] [--to <bar>] [--track <track> | --stems] [--heard] [--tail s] [--dry]",
        help: "the mix (or a track's stem, or every track's) as 24-bit WAV in Bounced Files/, with LUFS and true peak; a range with --from/--to. Stems are For Mixing (pre-fader, centered) unless --heard (faders, pan, Main's fader), as Export; an alternative's files are named \"<project> (<alternative>)\"", write: false, run: bounce_op },
];

/// togeda.ts `warmUp`: the chains printed into the print cache over a plain bounce's range, so the next bounce is quick.
fn warm(o: &mut Open, _a: &Args) -> Result<Out> { text(warm_text(o)?) }

/// The line `warm` says (and a serve's warm-up logs).
pub fn warm_text(o: &Open) -> Result<String> {
    if crate::host::host_bin().is_none() { return Ok("nothing to warm: no plug-in host built".into()); }
    let sg = song(o);
    let n = crate::render::playing_plugins(&sg, None).len();
    if n == 0 { return Ok("nothing to warm: no plug-ins play".into()); }
    let t0 = std::time::Instant::now();
    match crate::print::print_plugins(o, &sg, 0.0, crate::render::song_end(&sg) + 10.0 * RATE, true, None, true) {
        Ok(pr) => {
            let _ = std::fs::remove_dir_all(&pr.scratch);
            Ok(format!("warm: {n} plug-ins printed and kept in the print cache ({} s)", to_fixed(t0.elapsed().as_secs_f64(), 1)))
        }
        Err(e) if e.downcast_ref::<crate::print::HostTaken>().is_some() => Ok("not warmed: the Omnisphere host is taken (the first bounce waits for it)".into()),
        Err(e) => Err(e),
    }
}
