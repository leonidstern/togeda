//! Open an .aaf as a new local project (web arrange/aaf/read.ts + apply.ts, import only). An editor's AAF (Premiere Pro,
//! Media Composer, Resolve, Pro Tools) becomes `<root>/<name>/<name>.togeda` with its sounds in Audio Files. What comes:
//! the top-level sequence's audio tracks (name, track gain), each clip where it plays with the part of its file it plays
//! (source offset, channel), clip gain and gain keyframes, fades and crossfades, muted clips, the sequence's markers and
//! its start timecode (Project Settings' Start Timecode). Audio embedded in the AAF or linked by path (WAV or AIFF, at
//! the path the AAF names, beside the AAF, or in the new project's Audio Files) comes in as WAV. What doesn't (the
//! status line says so): effects, clip pan, track automation, MXF media, linked files that can't be found. No window here.
//!
//! The other way, Export > AAF (web aaf/sequence.ts + write.ts): `sequence` decides what plays where (clips with their
//! source offsets, fades and crossfades, clip gain and gain lines, volume and pan with their automation, markers, the
//! start or picture timecode; warped clips as their renders), `write` lays it out as an AAF with the audio inside, a
//! mono 24-bit WAV per channel, and `export_line` is the status line. The audio itself comes from the Togeda app.
mod cfb;
mod cfbw;
mod metamodel;
mod objects;
mod objw;
pub(crate) mod pcm;
pub mod read;
pub mod sequence;
pub mod write;

use crate::{edit::EditDoc, import as imp, projects};
use anyhow::{anyhow, bail, Result};
use project::edit::{ClipFields, NewClip, TrackFields};
use read::{crop_gain, Clip, Part, Plan, Source};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// What the import made.
#[derive(Clone, Debug, Default)]
pub struct Report { pub file: PathBuf, pub name: String, pub app: String, pub tracks: usize, pub clips: usize, pub markers: usize, pub start_tc: Option<String>, pub notes: Vec<String>, pub skipped: Vec<String> }

impl Report {
    /// The status line: what came in, then what was left out.
    pub fn line(&self) -> String {
        let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
        let mut s = format!("Opened “{}” as a new project: {}, {}{}", self.name, n(self.tracks, "track"), n(self.clips, "clip"), if self.markers > 0 { format!(", {}", n(self.markers, "marker")) } else { String::new() });
        if let Some(tc) = &self.start_tc { s += &format!(", starting at {tc}"); }
        s.push('.');
        for n in &self.notes { s += &format!(" {n}"); }
        if !self.skipped.is_empty() { s += &format!(" Left out: {}.", self.skipped.join("; ")); }
        s
    }
}

/// Writes the sequence as `path` through a staging file of its own beside it (so a half-written .aaf is never left and
/// two exports to one name never write into each other's); its size in bytes. `canceled` is asked last, before the
/// file takes its name: a late Cancel keeps nothing.
pub fn write_file(seq: &sequence::Sequence, path: &Path, canceled: &dyn Fn() -> bool) -> Result<u64> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (mut tmp, mut f) = (PathBuf::new(), None);
    for _ in 0..100 {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tmp = path.with_extension(format!("aaf.{}-{n}.part", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => { f = Some(file); break; }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let f = f.ok_or_else(|| anyhow!("no free name for the staging file beside {}", path.display()))?;
    let result = (|| -> Result<u64> {
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        write::write_aaf(&seq.out, &mut w)?;
        std::io::Write::flush(&mut w)?;
        drop(w);
        if canceled() { bail!("cancel"); }
        let n = std::fs::metadata(&tmp)?.len();
        std::fs::rename(&tmp, path)?;
        Ok(n)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&tmp); }
    result
}

/// The status line after an export (ExportDialog.tsx goAaf): where it is, what it holds and what stayed behind.
pub fn export_line(seq: &sequence::Sequence, file: &str, size: u64) -> String {
    let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
    let clips: usize = seq.out.tracks.iter().map(|t| t.clips.len()).sum();
    let mb = if size >= 1_000_000_000 { format!("{:.1} GB", size as f64 / 1e9) } else { format!("{:.1} MB", size as f64 / 1e6) };
    let mut s = format!("{file} in Bounced Files: {}, {}, {mb}", n(seq.out.tracks.len(), "track"), n(clips, "clip"));
    if seq.out.tc.start != 0 {
        s += &format!(", starting at {}", crate::panels::timecode::frames_to_tc(seq.out.tc.start as f64, crate::panels::timecode::Rate { fps: seq.out.tc.fps, df: seq.out.tc.df }));
    }
    s.push('.');
    for r in &seq.report { s += &format!(" {r}"); }
    if !seq.missing.is_empty() {
        let list = seq.missing.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        s += &format!(" Left out, no audio: {list}{}.", if seq.missing.len() > 4 { format!(" and {} more", seq.missing.len() - 4) } else { String::new() });
    }
    if size > 2_000_000_000 { s += " It's over 2 GB, which some apps can't open. Export fewer tracks if it won't open."; }
    s
}

/// A linked file's URL as a path on this computer: file:///Volumes/x.wav, file://localhost/..., or a plain absolute path.
/// None for anything else (http, a share, relative, `..`).
pub fn linked_path(url: &str) -> Option<PathBuf> {
    let mut u = url.to_string();
    if let Some(rest) = u.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        if !rest.starts_with('/') { return None; }
        u = unescape(rest);
    }
    if u.is_empty() || u.contains('\0') { return None; }
    let p = PathBuf::from(&u);
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) { return None; }
    Some(p)
}

/// `%C3%A9` and the like as the characters they stand for.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { out.push(v); i += 3; continue; }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// The file name a link ends in, to look for beside the AAF: one plain name (a file: URL's %-escapes decoded).
fn name_in(url: &str) -> Option<String> {
    let n = url.rsplit(['/', '\\']).next()?;
    let n = if url.starts_with("file:") { unescape(n) } else { n.to_string() };
    if n.is_empty() || n == "." || n == ".." || n.contains(['\0', '/', '\\']) { None } else { Some(n) }
}

/// The first 12 bytes of a WAV (RIFF, RF64, BW64) or AIFF (FORM): the only kinds of file that are read whole.
fn audio_header(b: &[u8]) -> bool {
    b.len() >= 12 && matches!((&b[..4], &b[8..12]), (b"RIFF" | b"RF64" | b"BW64", b"WAVE") | (b"FORM", b"AIFF" | b"AIFC"))
}

/// A link's file, read only when its header says WAV or AIFF and the audio is one this import can bring in.
fn read_audio(f: &Path) -> std::result::Result<Vec<u8>, String> {
    use std::io::Read;
    let name = || f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut head = [0u8; 12];
    let mut file = std::fs::File::open(f).map_err(|e| e.to_string())?;
    if file.read_exact(&mut head).is_err() || !audio_header(&head) { return Err(format!("{} isn't an audio file Togeda reads", name())); }
    let mut b = head.to_vec();
    file.read_to_end(&mut b).map_err(|e| e.to_string())?;
    if pcm::pcm_of(&b).is_none() { return Err(format!("{} isn't WAV or AIFF audio Togeda reads (compressed audio isn't)", name())); }
    Ok(b)
}

/// The linked files of the plan read from disk: at the path the AAF names, then by name beside the AAF.
fn find_linked(plan: &mut Plan, beside: &Path) -> Vec<String> {
    let mut not_found = vec![];
    for src in plan.sources.values_mut().filter(|s| s.blob.is_none()) {
        let Some(url) = src.url.clone() else { continue };
        let mut look: Vec<PathBuf> = vec![];
        if let Some(p) = linked_path(&url) { look.push(p); }
        if let Some(n) = name_in(&url) { look.push(beside.join(n)); }
        let mut why = "the file isn't on this Mac where the AAF says".to_string();
        for f in look {
            if !f.is_file() { continue; }
            match read_audio(&f) {
                Ok(b) => { src.blob = Some(b); break; }
                Err(e) => why = e, // the next place (beside the AAF) may hold a usable copy
            }
        }
        if src.blob.is_none() { not_found.push(format!("{}: {why}", src.name)); }
    }
    not_found
}

/// A stereo pair's files are often named Name.L and Name.R (or A1, A2): joined, they're Name.
fn pair_name(name: &str) -> String {
    for suf in ["Left", "Right", "L", "R", "A1", "A2"] {
        for sep in ['.', '_', ' ', '-'] {
            let tail = format!("{sep}{suf}");
            if name.len() > tail.len() && name.to_ascii_lowercase().ends_with(&tail.to_ascii_lowercase()) { return name[..name.len() - tail.len()].to_string(); }
        }
    }
    name.to_string()
}
fn strip_ext(name: &str) -> String {
    let l = name.to_ascii_lowercase();
    for e in [".wav", ".aif", ".aiff", ".mxf"] { if l.ends_with(e) { return name[..name.len() - e.len()].to_string(); } }
    name.to_string()
}

fn key_of(parts: &[Part]) -> String {
    parts.iter().map(|p| format!("{}:{}", p.source, p.ch.map_or("*".to_string(), |c| c.to_string()))).collect::<Vec<_>>().join("+")
}
/// A clip's channels as the files to bring in: a stereo pair joins; more channels go to tracks of their own.
fn layouts(c: &Clip) -> Vec<Vec<Part>> {
    let ps = &c.parts;
    if ps.len() == 1 { return vec![ps.clone()]; }
    // Every channel from one multichannel file: play the file.
    if ps.iter().all(|p| p.source == ps[0].source) && ps.iter().enumerate().all(|(i, p)| p.ch == Some(i as u32)) { return vec![vec![Part { ch: None, ..ps[0].clone() }]]; }
    if ps.len() == 2 { vec![ps.clone()] } else { ps.iter().map(|p| vec![p.clone()]).collect() }
}

/// "10:00:00:00" for the sequence's start.
fn tc_text(plan: &Plan) -> Option<String> {
    let tc = plan.tc?;
    Some(crate::panels::timecode::frames_to_tc(tc as f64, crate::panels::timecode::Rate { fps: plan.fps, df: plan.df }))
}

/// Reads `file` and makes a new project in `root` from it.
pub fn import_new(file: &Path, root: &Path) -> Result<Report> {
    let bytes = std::fs::read(file)?;
    let mut plan = read::read_aaf(bytes).map_err(|e| anyhow!("That isn't an AAF file Togeda reads: {e}."))?;
    let mut rep = Report { name: file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "AAF".into()), app: plan.app.clone(), skipped: std::mem::take(&mut plan.skipped), ..Default::default() };
    rep.skipped.extend(std::mem::take(&mut plan.changed));
    let not_found = find_linked(&mut plan, file.parent().unwrap_or(Path::new(".")));

    // Which files each clip needs; clips whose files aren't here are left out.
    let mut wants: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    for t in &plan.tracks { for c in &t.clips { for parts in layouts(c) { wants.entry(key_of(&parts)).or_insert(parts); } } }
    let mut missing: Vec<String> = vec![];
    wants.retain(|_, parts| {
        let gone: Vec<&String> = parts.iter().map(|p| &p.source).filter(|s| plan.sources.get(*s).is_none_or(|s| s.blob.is_none())).collect();
        for s in &gone { if !missing.contains(s) { missing.push((*s).clone()); } }
        gone.is_empty()
    });
    if !missing.is_empty() {
        let has_urls = missing.iter().any(|m| plan.sources.get(m).is_some_and(|s| s.url.is_some()));
        let n = missing.len();
        let what = format!("{n} audio file{} {}", if n == 1 { "" } else { "s" }, if n == 1 { "isn't" } else { "aren't" });
        let who = if n == 1 { "its clips were" } else { "their clips were" };
        if has_urls {
            let list: Vec<&String> = not_found.iter().take(5).collect();
            rep.skipped.push(format!("{what} on this Mac where the AAF says, so {who} left out: put the editor's media beside the AAF and open it again, or ask for an AAF with the audio embedded{}", if list.is_empty() { String::new() } else { format!(" ({}{})", list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; "), if not_found.len() > 5 { "; …" } else { "" }) }));
        } else {
            rep.skipped.push(format!("{what} linked, not inside the AAF, so {who} left out. Ask the editor to export the AAF again with the audio embedded (Premiere: Embed Audio; Media Composer: Embed Media; Resolve: Embed audio in AAF)"));
        }
    }
    if wants.is_empty() {
        bail!("{}", if plan.tracks.is_empty() { "its sequence has no audio tracks.".to_string() } else {
            format!("none of its clips have audio Togeda can reach{}. Put the editor's media beside the AAF, or ask for an AAF with the audio embedded.", if not_found.is_empty() { String::new() } else { format!(" ({})", not_found.iter().take(3).cloned().collect::<Vec<_>>().join("; ")) })
        });
    }

    // The project.
    let want = projects::free_name(root, &rep.name);
    let made = match projects::create(root, Some(&want)) {
        Ok(f) => f,
        Err(_) => {
            let f = projects::create(root, None)?;
            let mut half = HalfMade(Some(f.parent().map(Path::to_path_buf).unwrap_or_default()));
            let m = projects::rename(&f, &want)?;
            half.0 = None;
            m
        }
    };
    let folder = made.parent().map(Path::to_path_buf).unwrap_or_default();
    // Whatever ends the import early (an error, a panic) takes the unfinished project with it.
    let mut half = HalfMade(Some(folder.clone()));
    import_into(&made, &folder, plan, wants, &mut rep)?;
    half.0 = None;
    rep.file = made;
    Ok(rep)
}

/// The folder of a project the import has begun and not finished: removed when this goes out of scope.
pub(crate) struct HalfMade(pub(crate) Option<PathBuf>);
impl Drop for HalfMade { fn drop(&mut self) { if let Some(f) = self.0.take() { let _ = std::fs::remove_dir_all(f); } } }

fn import_into(made: &Path, folder: &Path, plan: Plan, wants: BTreeMap<String, Vec<Part>>, rep: &mut Report) -> Result<()> {
    let mut ed = EditDoc::open(made, "aaf")?;
    let song = ed.song();
    let rate = song.rate.max(1.0);
    let tick_per_sec = song.bpm / 60.0 * project::PPQ;

    // Audio: each file once, kept in Audio Files as WAV.
    let mut sounds: HashMap<String, imp::Sound> = HashMap::new();
    for (key, parts) in &wants {
        let srcs: Vec<&Source> = parts.iter().filter_map(|p| plan.sources.get(&p.source)).collect();
        let base = strip_ext(&srcs[0].name);
        let name = if parts.len() > 1 { pair_name(&base) } else { base };
        let name = if name.is_empty() { "Audio".to_string() } else { name };
        let blobs: Vec<&[u8]> = srcs.iter().map(|s| s.blob.as_deref().unwrap_or(&[])).collect();
        let wav = if parts.len() > 1 && srcs[0].key != srcs[1].key {
            pcm::interleave(&blobs).ok_or("its channels are in different formats")
        } else {
            pcm::to_wav(blobs[0]).ok_or("it isn't WAV or AIFF audio (MXF and compressed audio aren't read)")
        };
        let wav = match wav { Ok(w) => w, Err(why) => { rep.skipped.push(format!("Audio {name}: {why}")); continue } };
        let path = PathBuf::from(format!("{name}.wav"));
        match imp::local(&path, &wav, rate) {
            Ok(s) => { imp::keep(folder, &path, &wav)?; sounds.insert(key.clone(), s); }
            Err(e) => rep.skipped.push(format!("Audio {name}: {e}")),
        }
    }

    // Clips as the project's: on whole ticks, as the project places clips (a clip that ends at an edit then ends exactly
    // where the next starts, so their crossfade finds both).
    struct Made { track: usize, tick: f64, hash: String, name: String, frames: f64, offset: f64, fades: Option<serde_json::Value>, xf: Option<f64>, gain_db: f64, gp: Vec<(f64, f64)>, mute: bool, ch: Option<i64> }
    let mut tracks: Vec<(String, f64)> = vec![];
    let mut made_clips: Vec<Made> = vec![];
    let (mut cut, mut no_audio, mut past_end, mut too_short) = (0, 0, 0, 0);
    for t in &plan.tracks {
        // A clip with more channels than two puts each on a track of its own.
        let width = t.clips.iter().map(|c| layouts(c).len()).max().unwrap_or(1).max(1);
        for k in 0..width {
            let mut here = vec![];
            for c in &t.clips {
                let Some(parts) = layouts(c).into_iter().nth(k) else { continue };
                let Some(info) = sounds.get(&key_of(&parts)) else { if wants.contains_key(&key_of(&parts)) { no_audio += 1; } continue };
                let (mut start, mut offset, mut length) = (c.start, parts[0].offset, c.length);
                let (off0, len0) = (offset, length); // gain keyframes are fractions of the clip as read, before any trimming below
                if start < 0.0 { offset -= start; length += start; start = 0.0; cut += 1; } // before the project's start
                if offset < 0.0 { start -= offset; length += offset; offset = 0.0; }
                let (t0, t1) = ((start * tick_per_sec).round(), ((start + length) * tick_per_sec).round());
                offset += t0 / tick_per_sec - start;
                length = (t1 - t0) / tick_per_sec;
                let off = (offset * rate).round();
                let frames = (length * rate).round().min(info.frames - off);
                if frames <= 0.0 { if off >= info.frames { past_end += 1; } else { too_short += 1; } continue; }
                let fi = frames.min((c.fade_in * rate).round());
                let fo = frames.min((c.fade_out * rate).round());
                let xf = c.xf.map(|x| off.min((x * rate).round()));
                let has = fi > 0.0 || fo > 0.0 || xf.is_some_and(|x| x > 0.0);
                let shape = |lin: bool| if lin { "lin" } else { "eqp" };
                let fades = has.then(|| json!([fi, fo, shape(c.fade_in_lin), shape(c.fade_out_lin)]));
                let abs: Vec<(f64, f64)> = c.gain.iter().map(|(t, d)| ((off0 + t.clamp(0.0, 1.0) * len0) * rate, *d)).collect();
                let gp = crop_gain(&abs, off, off + frames).into_iter().map(|(x, d)| (x.round(), d)).collect();
                let name = strip_ext(&c.name);
                here.push(Made { track: tracks.len(), tick: t0, hash: info.hash.clone(), name: if parts.len() > 1 { pair_name(&name) } else { name }, frames, offset: off, fades: fades.clone(),
                    xf: if fades.is_some() { xf } else { None }, gain_db: c.gain_db, gp, mute: c.mute, ch: if parts.len() == 1 { parts[0].ch.map(i64::from) } else { None } });
            }
            if here.is_empty() && !t.clips.is_empty() { continue; }
            tracks.push((if width > 1 { format!("{} {}", t.name, k + 1) } else { t.name.clone() }, t.volume_db));
            made_clips.extend(here);
        }
    }
    if tracks.is_empty() || made_clips.is_empty() { bail!("none of its clips have audio inside the file. Ask the editor to export it again with the audio embedded."); }
    // Clips whose file was missing are named above; these are the others that didn't come in.
    let s = |k: usize| if k == 1 { "" } else { "s" };
    if no_audio > 0 { rep.skipped.push(format!("{no_audio} clip{} whose audio couldn't be brought in (see the audio lines)", s(no_audio))); }
    if too_short > 0 { rep.skipped.push(format!("{too_short} clip{} too short to place (under one tick after trimming)", s(too_short))); }
    if past_end > 0 { rep.skipped.push(format!("{past_end} clip{} that begin past the end of their audio file, with nothing to play", s(past_end))); }
    if cut > 0 { rep.notes.push(format!("{cut} clip{} started before the project's start and {} trimmed there.", if cut == 1 { "" } else { "s" }, if cut == 1 { "was" } else { "were" })); }
    let tc = plan.tc.map(|f| (f, plan.fps, plan.df));
    rep.start_tc = tc_text(&plan);
    let files: BTreeMap<String, (String, f64)> = sounds.values().map(|s| (s.hash.clone(), (s.name.clone(), s.frames))).collect();
    let markers: Vec<(f64, String)> = plan.markers.iter().filter(|m| m.0 >= 0.0).map(|m| ((m.0 * tick_per_sec).round(), m.1.chars().take(80).collect())).collect();
    let mut ids: Vec<String> = vec![];
    let mut count = 0;
    ed.ed.tx("Import AAF", |e| {
        if let Some((frames, fps, df)) = tc { e.set_start_tc(frames as f64, fps.clamp(10.0, 120.0), df); }
        // The new project's empty "Audio 1" makes way for the file's tracks.
        let starter: Vec<String> = e.song().tracks.iter().map(|t| t.id.clone()).collect();
        for (i, (name, vol)) in tracks.iter().enumerate() {
            let id = e.add_track(name, Some(project::next_color(i)), None);
            e.set_track(&id, TrackFields { name: None, volume_db: Some(vol.clamp(-96.0, 6.0)), pan: Some(0.0), mute: Some(false), color: None });
            ids.push(id);
        }
        for id in starter { e.delete_track(&id); }
        for (hash, (name, frames)) in &files { e.add_file(hash, name, *frames, None, false); }
        let (mut spot, mut muted) = (vec![], vec![]);
        for m in &made_clips {
            let id = e.add_clip(NewClip { track: ids[m.track].clone(), tick: m.tick, blob: Some(m.hash.clone()), frames: m.frames, name: m.name.clone(), offset: m.offset, lane: None, ch: m.ch }, false);
            if m.gain_db != 0.0 || !m.gp.is_empty() {
                e.set_clip(&id, ClipFields { gain_db: Some(m.gain_db), name: None, fades: None, gp: if m.gp.is_empty() { None } else { Some(m.gp.clone()) } });
            }
            if let Some(f) = &m.fades { e.set_fades(&[(id.clone(), f.clone(), m.xf, None)]); }
            if m.mute { muted.push(id.clone()); }
            spot.push(id);
            count += 1;
        }
        if !muted.is_empty() { e.set_clip_look(&muted, Some(true), None, None); }
        e.set_clip_spot(&spot, true);
        for (tick, name) in &markers { e.add_marker(*tick, name); }
    });
    ed.dirty = true;
    ed.save()?;
    rep.tracks = ids.len();
    rep.clips = count;
    rep.markers = markers.len();
    Ok(())
}

#[cfg(test)]
mod export_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use super::pcm::tests::{aiff_of, wav_of};

    const REEL: &[u8] = include_bytes!("../../tests/fixtures/reel.aaf");
    const LINKED: &[u8] = include_bytes!("../../tests/fixtures/linked.aaf");

    fn setup(name: &str, aaf: &[u8]) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join(name);
        std::fs::write(&f, aaf).unwrap();
        let root = dir.path().join("Projects");
        std::fs::create_dir_all(&root).unwrap();
        (dir, f, root)
    }

    #[test]
    fn an_aaf_becomes_a_new_project_with_tracks_clips_fades_gain_markers_and_start_timecode() {
        let (_dir, f, root) = setup("Reel 1.aaf", REEL);
        let r = import_new(&f, &root).unwrap();
        assert_eq!((r.tracks, r.clips, r.markers), (3, 4, 2));
        assert!(r.line().starts_with("Opened “Reel 1” as a new project: 3 tracks, 4 clips, 2 markers, starting at 10:00:00:00."), "{}", r.line());
        assert!(!r.line().contains("Left out"), "{}", r.line());
        assert!(root.join("Reel 1/Audio Files/Dialog 01.wav").is_file() && root.join("Reel 1/Audio Files/Score.wav").is_file(), "the pair is joined into one file");
        let d = EditDoc::open(&r.file, "t").unwrap();
        let s = d.song();
        assert_eq!(s.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Dialog", "Music", "FX"], "the starter track made way");
        assert!((s.tracks[1].volume_db - -3.0).abs() < 1e-6);
        assert_eq!(s.markers.iter().map(|m| (m.name.as_str(), m.tick)).collect::<Vec<_>>(), [("Scene 2", 2.0 * 2.0 * 960.0), ("Cut", 5.0 * 2.0 * 960.0)], "120 BPM: 2 s is 4 beats");
        let tc = s.picture.start_tc.as_ref().and_then(|v| v.as_array()).unwrap();
        assert_eq!((tc[0].as_f64(), tc[1].as_f64(), tc[2].as_bool()), (Some(900000.0), Some(25.0), Some(false)));
        let dialog = &s.tracks[0].id;
        let mut on: Vec<_> = s.clips.iter().filter(|c| &c.span.t == dialog).collect();
        on.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
        let (a, b) = (on[0], on[1]);
        assert_eq!(a.span.s, 960.0 * 2.0, "after a second of filler at 120 BPM");
        assert_eq!(a.span.o, 96000.0, "2 s into the file (48 kHz)");
        assert!((a.gain_db - -6.0).abs() < 1e-6, "{}", a.gain_db);
        assert!(a.spot);
        assert!((b.span.o - 8.48 * 48000.0).abs() <= 25.0, "within a tick of the cut: {}", b.span.o);
        let fd = b.fades.as_ref().and_then(|v| v.as_array()).unwrap();
        assert_eq!(fd[0].as_f64(), Some((0.52f64 * 48000.0).round()), "a crossfade runs on past the cut");
        assert_eq!(fd[1].as_f64(), Some((0.4f64 * 48000.0).round()));
        assert_eq!((fd[2].as_str(), fd[3].as_str()), (Some("eqp"), Some("lin")));
        assert_eq!(b.xf, Some((0.48f64 * 48000.0).round()));
        assert_eq!(b.gp.len(), 2, "gain keyframes: {:?}", b.gp);
        assert!((b.gp[0].1 - -1.92).abs() < 0.01 && (b.gp[1].1 - -12.0).abs() < 1e-6);
        let door = s.clips.iter().find(|c| c.name == "Door").unwrap();
        assert!(door.mute);
        let music = s.clips.iter().find(|c| c.span.t == s.tracks[1].id).unwrap();
        assert_eq!(music.ch, None, "both channels of the joined pair");
        // Opened again by name: a second project, never over the first.
        assert!(import_new(&f, &root).unwrap().file.to_string_lossy().contains("Reel 1 2"));
    }

    #[test]
    fn linked_audio_is_found_beside_the_aaf_wav_or_aiff_and_missing_audio_is_said() {
        let (dir, f, root) = setup("Linked.aaf", LINKED);
        let e = import_new(&f, &root).unwrap_err().to_string();
        assert!(e.contains("none of its clips have audio"), "{e}");
        assert!(std::fs::read_dir(&root).unwrap().next().is_none(), "no half-made project is left");
        // Beside the AAF, an AIFF under the linked name: turned into WAV.
        std::fs::write(dir.path().join("Linked Dialog.wav"), aiff_of(8000 * 4, 8000, 16, |i| (i % 100) as i32)).unwrap();
        let r = import_new(&f, &root).unwrap();
        assert_eq!((r.tracks, r.clips), (1, 1));
        assert_eq!(r.start_tc.as_deref(), Some("01:00:00:00"));
        let s = EditDoc::open(&r.file, "t").unwrap().song();
        let c = &s.clips[0];
        assert_eq!((c.span.o, c.span.n), (48000.0, 96000.0), "1 s in, 2 s long");
        let kept: Vec<_> = std::fs::read_dir(root.join("Linked/Audio Files")).unwrap().collect();
        assert_eq!(kept.len(), 1);
        let bytes = std::fs::read(kept[0].as_ref().unwrap().path()).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        // A WAV works too, and one that isn't audio is named.
        std::fs::write(dir.path().join("Linked Dialog.wav"), wav_of(8000 * 4, 8000, 16, |i| i as i32 % 50)).unwrap();
        assert_eq!(import_new(&f, &root).unwrap().clips, 1);
        std::fs::write(dir.path().join("Linked Dialog.wav"), b"hello, not audio").unwrap();
        assert!(import_new(&f, &root).unwrap_err().to_string().contains("isn't an audio file"));
    }

    #[test]
    fn a_link_reads_only_wav_or_aiff_headers_and_the_next_place_is_tried_when_a_file_is_not_usable_audio() {
        let dir = tempfile::tempdir().unwrap();
        let (riff, wav) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        std::fs::write(&riff, b"RIFF\0\0\0\0AVI LIST....").unwrap(); // starts like RIFF, is not WAVE
        std::fs::write(&wav, wav_of(100, 8000, 16, |i| i as i32)).unwrap();
        assert!(read_audio(&riff).unwrap_err().contains("isn't an audio file"));
        assert!(read_audio(&wav).is_ok());
        std::fs::write(dir.path().join("c.wav"), b"RIFF\0\0\0\0WAVEjunk").unwrap(); // WAVE without a fmt/data: not readable audio
        assert!(read_audio(&dir.path().join("c.wav")).unwrap_err().contains("isn't WAV or AIFF audio"));
        assert!(read_audio(&dir.path().join("none.wav")).is_err());
    }

    #[test]
    fn a_file_urls_name_is_decoded_to_one_plain_file_name() {
        assert_eq!(name_in("file:///old/Caf%C3%A9%20Take.wav").as_deref(), Some("Café Take.wav"));
        assert_eq!(name_in("file:///old/a%2Fb.wav"), None, "a decoded separator is no file name");
        assert_eq!(name_in("/old/100%.wav").as_deref(), Some("100%.wav"), "a plain path keeps its name literally");
        assert_eq!(name_in("file:///old/%2E%2E"), None);
    }

    #[test]
    fn a_failed_import_leaves_no_half_made_project() {
        let (_dir, f, root) = setup("Linked.aaf", LINKED);
        {
            let made = projects::create(&root, Some("Half")).unwrap();
            let _guard = HalfMade(made.parent().map(Path::to_path_buf));
            assert!(root.join("Half").is_dir());
        }
        assert!(!root.join("Half").exists(), "dropped with the import unfinished");
        assert!(import_new(&f, &root).is_err());
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
    }

    #[test]
    fn a_file_that_is_not_an_aaf_is_refused_and_a_status_line_lists_what_was_left_out() {
        let (_dir, f, root) = setup("x.aaf", b"nope");
        assert!(import_new(&f, &root).unwrap_err().to_string().contains("isn't an AAF"));
        let r = Report { name: "Cut".into(), tracks: 1, clips: 1, skipped: vec!["Audio effects on clips aren't carried".into(), "2 audio files aren't on this Mac".into()], ..Default::default() };
        assert_eq!(r.line(), "Opened “Cut” as a new project: 1 track, 1 clip. Left out: Audio effects on clips aren't carried; 2 audio files aren't on this Mac.");
    }

    #[test]
    fn links_become_paths_only_when_they_name_a_local_absolute_file() {
        assert_eq!(linked_path("file:///Volumes/Media/Linked%20Dialog.wav"), Some(PathBuf::from("/Volumes/Media/Linked Dialog.wav")));
        assert_eq!(linked_path("file://localhost/a/b.wav"), Some(PathBuf::from("/a/b.wav")));
        assert_eq!(linked_path("/a/b.wav"), Some(PathBuf::from("/a/b.wav")));
        for no in ["http://x/y.wav", "file://server/share/a.wav", "relative/a.wav", "/a/../etc/x.wav", ""] { assert_eq!(linked_path(no), None, "{no}"); }
        assert_eq!(pair_name("Score.L"), "Score");
        assert_eq!(pair_name("Boom_A2"), "Boom");
        assert_eq!(pair_name("L"), "L");
    }
}
