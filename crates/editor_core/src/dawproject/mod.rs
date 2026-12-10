//! Open a .dawproject as a new local project (web arrange/dawproject/read.ts + apply.ts, import only: Leo 2026-11-08,
//! "let dawproject be extra on import only"). The file is a zip with `project.xml` and the audio inside; it becomes
//! `<root>/<name>/<name>.togeda` with its sounds in Audio Files. What comes: tempo and signature (with tempo ramps and
//! signature changes), audio tracks with name, color, volume, pan and mute, returns with their sends, groups and each
//! track's Output, audio clips (where they play, how much of the file, fades, warping as warp markers), volume, pan and
//! plug-in automation, plug-ins with their settings, Session View scenes and clips, and the arrangement's markers. WAV
//! and AIFF audio is read here; other formats (FLAC, MP3, M4A, Ogg…) are kept in Audio Files and read by the app when
//! the project opens. MIDI tracks come with their notes and instrument plug-in. What doesn't come (the report says so): the other DAW's own devices, VCAs and video.
use crate::{edit::EditDoc, import as imp, projects};
use anyhow::{anyhow, bail, Result};
use project::edit::auto::AutoPut;
use project::edit::notes::NotePut;
use project::edit::{NewClip, NewFx, NewSlotClip, TempoPut, TrackFields};
use project::tempo::{ticks_per_bar, WarpMap, WarpMarker};
use project::PPQ;
use read::{build_plan, norm_path, El, Plan, PlanClip};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub mod read;

/// What the import made.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub file: PathBuf, pub name: String, pub app: String, pub tracks: usize, pub clips: usize, pub markers: usize,
    pub groups: usize, pub returns: usize, pub plugins: usize, pub lanes: usize, pub scenes: usize, pub slot_clips: usize,
    pub tempo_changes: usize, pub sig_changes: usize,
    /// What came in a different way than it was (warped clips, thinned automation…).
    pub changed: Vec<String>,
    pub skipped: Vec<String>,
}

impl Report {
    /// The status line: what came in, then what was left out.
    pub fn line(&self) -> String {
        let n = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
        let mut parts = vec![n(self.tracks, "track"), n(self.clips, "clip")];
        if self.returns > 0 { parts.push(n(self.returns, "return")); }
        if self.groups > 0 { parts.push(n(self.groups, "group")); }
        if self.plugins > 0 { parts.push(n(self.plugins, "plug-in")); }
        if self.lanes > 0 { parts.push(n(self.lanes, "automation lane")); }
        if self.markers > 0 { parts.push(n(self.markers, "marker")); }
        if self.scenes > 0 { parts.push(format!("{} with {}", n(self.scenes, "scene"), n(self.slot_clips, "Session View clip"))); }
        if self.tempo_changes > 0 { parts.push(n(self.tempo_changes, "tempo change")); }
        if self.sig_changes > 0 { parts.push(n(self.sig_changes, "time signature change")); }
        let mut s = format!("Opened “{}” as a new project: {}.", self.name, parts.join(", "));
        if !self.changed.is_empty() { s += &format!(" Changed: {}", self.changed.join(" ")); }
        if !self.skipped.is_empty() { s += &format!(" Left out: {}.", self.skipped.join("; ")); }
        s
    }
}

/// The file's zip: names found without regard to case, bytes read on demand.
struct Files { zip: RefCell<zip::ZipArchive<std::fs::File>>, names: HashMap<String, String> }
impl Files {
    fn find(&self, path: &str) -> Option<String> {
        let p = norm_path(path);
        self.names.get(&p).or_else(|| self.names.get(&p.to_lowercase())).cloned()
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let real = self.find(path)?;
        let mut z = self.zip.borrow_mut();
        let mut f = z.by_name(&real).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    }
}

/// The palette index nearest a "#rrggbb" color.
fn nearest_color(hex: Option<&str>, fallback: i64) -> i64 {
    let Some(h) = hex.map(|h| h.trim().trim_start_matches('#')).filter(|h| h.len() == 6) else { return fallback };
    let Ok(n) = u32::from_str_radix(h, 16) else { return fallback };
    let rgb = |c: u32| [(c >> 16 & 255) as i64, (c >> 8 & 255) as i64, (c & 255) as i64];
    let want = rgb(n);
    let d = |c: u32| rgb(c).iter().zip(want).map(|(a, b)| (a - b).pow(2)).sum::<i64>();
    project::KEPT.iter().min_by_key(|&&i| d(project::PALETTE[i as usize])).copied().unwrap_or(fallback) // only the kept colors (tokens.json)
}

/// A FLAC file's frames and rate from its STREAMINFO block.
fn flac_info(b: &[u8]) -> Option<(f64, f64)> {
    if b.len() < 42 || &b[..4] != b"fLaC" { return None; }
    let d = &b[8..42];
    let rate = ((d[10] as u32) << 12) | ((d[11] as u32) << 4) | ((d[12] as u32) >> 4);
    let total = (((d[13] & 15) as u64) << 32) | u32::from_be_bytes(d[14..18].try_into().ok()?) as u64;
    (rate > 0 && total > 0).then_some((total as f64, rate as f64))
}

/// A sound from the file's bytes: WAV and AIFF are read here; FLAC's length is in its header; any other format keeps the
/// length the DAWproject declares and is read by the app when the project opens. Kept in Audio Files first.
fn make_sound(folder: &Path, path: &str, bytes: &[u8], declared: Option<f64>, rate: f64) -> Result<imp::Sound> {
    let p = Path::new(path);
    if let Ok(s) = imp::local(p, bytes, rate) { imp::keep(folder, p, bytes)?; return Ok(s); }
    if let Some(wav) = crate::aaf::pcm::to_wav(bytes) {
        let wp = p.with_extension("wav");
        let s = imp::local(&wp, &wav, rate)?;
        imp::keep(folder, &wp, &wav)?;
        return Ok(s);
    }
    let frames = match flac_info(bytes) { Some((n, r)) => (n * rate / r).round(), None => (declared.filter(|d| *d > 0.0).ok_or_else(|| anyhow!("its length isn't in the file"))? * rate).round() };
    if frames <= 0.0 { bail!("it has no audio"); }
    imp::keep(folder, p, bytes)?;
    Ok(imp::Sound { hash: imp::sha256(bytes), frames, name: imp::name_of(p), stamp: None, acid: None })
}

/// The file's tempo map as ours: tempo points (a "linear" point glides to the next, a ramp on that next point) and
/// signature changes on whole bars counted through the signatures before them.
fn plan_map(plan: &Plan) -> (f64, Vec<(f64, f64, bool)>, (u32, u32), Vec<(f64, u32, u32)>) {
    let src = &plan.tempo;
    let at0 = src.iter().filter(|p| p.0 <= 0.0).last();
    let bpm0 = at0.map(|p| p.1).or(src.first().map(|p| p.1)).unwrap_or(plan.bpm).clamp(20.0, 999.0);
    let pts = src.iter().enumerate().filter(|(i, p)| p.0 > 0.0 && (*i == 0 || p.1 != src[i - 1].1 || p.2))
        .map(|(i, p)| ((p.0 * PPQ).round(), p.1.clamp(20.0, 999.0), i > 0 && src[i - 1].2)).collect();
    let (mut sig0, mut bar, mut beat) = (plan.sig, 0.0f64, 0.0f64);
    let (mut n, mut d) = plan.sig;
    let mut sigs = vec![];
    for s in &plan.sigs {
        if s.0 <= 1e-6 { sig0 = (s.1, s.2); (n, d) = sig0; continue; }
        let at = bar + ((s.0 - beat) / (ticks_per_bar(n, d) / PPQ)).round().max(1.0);
        if s.1 == n && s.2 == d { continue; }
        beat += (at - bar) * ticks_per_bar(n, d) / PPQ;
        bar = at; n = s.1; d = s.2;
        sigs.push((bar, n, d));
    }
    (bpm0, pts, sig0, sigs)
}

/// A clip's warp map as warp markers: each point's source frame on its beat from the clip's start, and a Seg. BPM from
/// the whole map. None when it has fewer than two usable points, goes back, has a segment warping can't play (past 8x or
/// under 1/8x) or too many points.
fn live_warp(warp: &[(f64, f64)], beats: &dyn Fn(f64) -> f64, rate: f64) -> Option<(f64, Vec<WarpMarker>, f64, f64)> {
    let (mut wm, mut at): (Vec<WarpMarker>, Vec<f64>) = (vec![], vec![]);
    for &(t, src) in warp {
        let m = WarpMarker { f: (src * rate).round(), b: beats(t) };
        if let Some(last) = wm.last() {
            if m.f < last.f { return None; }
            if m.f == last.f || m.b <= last.b { continue; }
            let speed = (m.f - last.f) / rate / (t - at[at.len() - 1]);
            if !(1.0 / 8.0..=8.0).contains(&speed) { return None; }
        }
        wm.push(m); at.push(t);
    }
    if wm.len() < 2 || wm.len() > project::tempo::MAX_MARKERS { return None; }
    let (first, last) = (wm[0], wm[wm.len() - 1]);
    let wb = (60.0 * (last.b - first.b) / ((last.f - first.f) / rate)).clamp(20.0, 999.0);
    Some((wb, wm, first.f, last.f - first.f))
}

/// One clip as the project's.
struct MClip { tick: f64, hash: String, frames: f64, offset: f64, name: String, fades: Option<(f64, f64)>, warp: Option<(f64, Vec<WarpMarker>, &'static str)>,
    /// A looping clip's loop in source frames.
    lp: Option<(f64, f64)> }

/// A looping clip's warp markers from (beats, source seconds) and its Seg. BPM; None when they go back or are too many.
fn loop_warp(marks: &[(f64, f64)], rate: f64) -> Option<(f64, Vec<WarpMarker>)> {
    let mut wm: Vec<WarpMarker> = vec![];
    for &(b, src) in marks {
        let m = WarpMarker { f: (src * rate).round(), b };
        if let Some(last) = wm.last() {
            if m.f < last.f { return None; }
            if m.f == last.f || m.b <= last.b { continue; }
        }
        wm.push(m);
    }
    if wm.len() < 2 || wm.len() > project::tempo::MAX_MARKERS { return None; }
    let (first, last) = (wm[0], wm[wm.len() - 1]);
    Some(((60.0 * (last.b - first.b) / ((last.f - first.f) / rate)).clamp(20.0, 999.0), wm))
}

/// Reads `file` and makes a new project in `root` from it.
pub fn import_new(file: &Path, root: &Path) -> Result<Report> {
    let zip = zip::ZipArchive::new(std::fs::File::open(file)?).map_err(|_| anyhow!("That isn't a DAWproject file (a zip with project.xml)."))?;
    let mut names = HashMap::new();
    for n in zip.file_names() { if !n.ends_with('/') { names.insert(norm_path(n), n.to_string()); names.insert(norm_path(n).to_lowercase(), n.to_string()); } }
    let files = Files { zip: RefCell::new(zip), names };
    let xml = String::from_utf8(files.read("project.xml").ok_or_else(|| anyhow!("That DAWproject has no project.xml."))?).map_err(|_| anyhow!("project.xml isn't text."))?;
    let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() }).map_err(|e| anyhow!("project.xml: {e}"))?;
    if doc.root_element().tag_name().name() != "Project" { bail!("project.xml isn't a DAWproject."); }
    let project = El::from(doc.root_element());
    let have = |p: &str| files.find(p).is_some();
    let readf = |p: &str| files.read(p);
    let plan = build_plan(&project, &have, &readf);
    if !plan.tracks.iter().any(|t| !t.is_return) { bail!("That DAWproject has no tracks."); }
    let name = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "DAWproject".into());
    apply_plan(&plan, &name, root, "Import DAWproject", "audio stored outside the file", &readf)
}

/// Makes a new project in `root` named after `name` from a plan (a DAWproject's or a Live Set's): `step` names the
/// edit, `read` gives a clip's file bytes by its path in the plan, `unread` says why a file it can't give is missing.
pub(crate) fn apply_plan(plan: &Plan, name: &str, root: &Path, step: &str, unread: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Report> {
    let name = name.to_string();
    let mut rep = Report { name: name.clone(), app: plan.app.clone(), changed: plan.changed.clone(), skipped: plan.skipped.clone(), ..Default::default() };

    // The project.
    let want = projects::free_name(root, &name);
    let made = match projects::create(root, Some(&want)) {
        Ok(f) => f,
        Err(_) => { let f = projects::create(root, None)?; projects::rename(&f, &want)? }
    };
    rep.name = want.clone();
    let folder = made.parent().map(Path::to_path_buf).unwrap_or_default();
    // Whatever ends the import early takes the unfinished project with it.
    let mut half = crate::aaf::HalfMade(Some(folder.clone()));
    let mut ed = EditDoc::open(&made, "dawproject")?;
    let rate = ed.song().rate.max(1.0);

    // Audio: every file once, kept in Audio Files.
    let all_clips = || plan.tracks.iter().flat_map(|t| t.clips.iter().chain(t.slots.iter().map(|s| &s.clip)));
    let mut sounds: HashMap<String, Option<imp::Sound>> = HashMap::new();
    for c in all_clips() {
        if sounds.contains_key(&c.file) { continue; }
        let short = c.file.rsplit('/').next().unwrap_or(&c.file).to_string();
        let s = match read(&c.file) {
            None => { rep.skipped.push(format!("{unread}: {short}")); None }
            Some(b) => match make_sound(&folder, &c.file, &b, c.declared, rate) {
                Ok(s) => Some(s),
                Err(e) => { rep.skipped.push(format!("{short} ({e})")); None }
            },
        };
        sounds.insert(c.file.clone(), s);
    }

    let (bpm0, tpts, sig0, sigs) = plan_map(&plan);
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut fx_count = 0;
    let mut lane_count = 0;
    let mut note_unplayable = 0;
    let mut short_notes = 0usize;
    ed.ed.tx(step, |e| {
        e.set_tempo(bpm0, 0.0);
        if !tpts.is_empty() { let _ = e.edit_tempo(&tpts.iter().map(|p| TempoPut { id: None, tick: Some(p.0), bpm: Some(p.1), ramp: Some(p.2) }).collect::<Vec<_>>(), &[]); }
        e.set_sig(sig0.0, sig0.1);
        if !sigs.is_empty() { e.edit_sigs(&sigs.iter().map(|s| (None, s.0, s.1 as f64, s.2)).collect::<Vec<_>>(), &[]); }
        rep.tempo_changes = tpts.len();
        rep.sig_changes = sigs.len();
        let song = e.song();
        let map = project::edit::map_of(&song);
        let ticks = |sec: f64| map.tick_at(sec * rate);
        let beats_in = |start: f64| move |t: f64| (ticks(start + t) - ticks(start)) / PPQ;

        // The new project's empty "Audio 1" makes way for the file's tracks.
        let starter: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
        for (i, t) in plan.tracks.iter().enumerate() {
            if t.group { continue; }
            let color = nearest_color(t.color.as_deref(), project::next_color(i));
            let id = if t.is_return { match e.add_return(&t.name) { Some(id) => id, None => continue } }
                else if t.midi { e.add_midi_track(&t.name, Some(color), None) } else { e.add_track(&t.name, Some(color), None) };
            e.set_track(&id, TrackFields { name: None, volume_db: Some(t.volume_db), pan: Some(t.pan), mute: Some(t.mute), color: Some(color) });
            ids.insert(t.key.clone(), id);
        }
        for id in starter { e.delete_track(&id); }

        // Clips, with fades and warp markers.
        let model_clip = |c: &PlanClip, warn: &mut usize| -> Option<MClip> {
            let s = sounds.get(&c.file)?.as_ref()?;
            if let Some(lp) = &c.lp {
                // One clip that loops: it may run past the file's end (it plays the loop again).
                let warp = if lp.marks.is_empty() { None } else {
                    let w = loop_warp(&lp.marks, rate);
                    if w.is_none() { *warn += 1; }
                    w.map(|(wb, wm)| (wb, wm, c.mode))
                };
                let frames = (lp.played * rate).round();
                if frames < 1.0 { return None; }
                let (fi, fo) = ((c.fade_in * rate).round(), (c.fade_out * rate).round());
                return Some(MClip { tick: ticks(c.start.max(0.0)), hash: s.hash.clone(), frames, offset: (c.offset * rate).round().max(0.0), name: c.name.clone(),
                    fades: (fi > 0.0 || fo > 0.0).then(|| (fi.min(frames), fo.min(frames))), warp, lp: Some(((lp.a * rate).round(), (lp.len * rate).round())) });
            }
            let live = c.warp.as_ref().and_then(|w| live_warp(w, &beats_in(c.start), rate));
            if c.warp.is_some() && live.is_none() { *warn += 1; }
            if let Some((wb, wm, o, n)) = live {
                // The clip starts on its first marker's frame; a part before the project's start is cut off.
                let wmap = WarpMap::new(&wm, wb, rate);
                let beats = beats_in(c.start);
                let src_of = |sec: f64| (wmap.frame(wmap.beat(o) + beats(sec)) - o).round();
                let cut = if c.start < 0.0 { src_of(-c.start) } else { 0.0 };
                let off = o + cut;
                let n2 = (n - cut).min(s.frames - off);
                if n2 <= 0.0 { return None; }
                let fi = if cut > 0.0 { 0.0 } else { src_of(c.fade_in) };
                let fo = n - src_of(c.length - c.fade_out);
                let fades = (fi > 0.0 || fo > 0.0).then(|| (fi.clamp(0.0, n2), fo.clamp(0.0, n2)));
                return Some(MClip { tick: ticks(c.start.max(0.0)), hash: s.hash.clone(), frames: n2, offset: off, name: c.name.clone(), fades, warp: Some((wb, wm, c.mode)), lp: None });
            }
            let (mut start, mut offset, mut length) = (c.start, c.offset, c.length);
            if start < 0.0 { offset -= start; length += start; start = 0.0; }
            if offset < 0.0 { start -= offset; length += offset; offset = 0.0; }
            let off = (offset * rate).round();
            let frames = (length * rate).round().min(s.frames - off);
            if frames <= 0.0 { return None; }
            let (fi, fo) = ((c.fade_in * rate).round(), (c.fade_out * rate).round());
            Some(MClip { tick: ticks(start), hash: s.hash.clone(), frames, offset: off, name: c.name.clone(), fades: (fi > 0.0 || fo > 0.0).then(|| (fi.min(frames), fo.min(frames))), warp: None, lp: None })
        };
        let s_of = |hash: &str| sounds.values().flatten().find(|s| s.hash == hash).cloned();
        for t in &plan.tracks {
            let Some(id) = ids.get(&t.key) else { continue };
            // Take lanes first; the track's own clips play over all of them (Live plays the comp it made).
            let lanes: Vec<String> = t.lanes.iter().map(|n| e.add_lane(id, n, "import", &plan.app, false)).collect();
            let lane_of = |l: Option<usize>| l.and_then(|i| lanes.get(i).cloned());
            // Main plays everywhere before any take goes in, so a take edited here (fades) isn't copied to Main.
            if !lanes.is_empty() { e.comp_main_everywhere(id); }
            for c in &t.clips {
                let Some(m) = model_clip(c, &mut note_unplayable) else { continue };
                if let Some(s) = s_of(&m.hash) { e.add_file(&s.hash, &s.name, s.frames, None, false); }
                let cid = e.add_clip(NewClip { track: id.clone(), tick: m.tick.max(0.0), blob: Some(m.hash.clone()), frames: m.frames, name: m.name.clone(), offset: m.offset, lane: lane_of(c.lane), ch: None }, false);
                if let Some((wb, wm, mode)) = &m.warp {
                    e.import_warp(&cid, mode, *wb, wm);
                    if c.transpose != 0.0 { e.set_warp(&cid, &project::types::Warp { on: true, mode: (*mode).into(), transpose: c.transpose.clamp(-48.0, 48.0), formants: false }, None); }
                }
                if let Some(lp) = m.lp { e.set_audio_loop(&cid, Some(lp), false); }
                if let Some((fi, fo)) = m.fades { e.set_fades(&[(cid.clone(), serde_json::json!([fi, fo, "lin", "lin"]), None, None)]); }
                let gp: Vec<(f64, f64)> = c.gp.iter().map(|p| ((p.0 * rate).round(), p.1.clamp(-96.0, 24.0))).collect();
                if c.gain_db != 0.0 || !gp.is_empty() {
                    e.set_clip(&cid, project::edit::ClipFields { gain_db: (c.gain_db != 0.0).then(|| c.gain_db.clamp(-96.0, 24.0)), name: None, fades: None, gp: (!gp.is_empty()).then_some(gp) });
                }
                if c.mute { e.set_clip_look(std::slice::from_ref(&cid), Some(true), None, None); }
                rep.clips += 1;
            }
            for c in &t.midi_clips {
                let n = (c.beats * PPQ).round();
                let Some(cid) = e.add_midi_clip(id, ticks(c.start).round().max(0.0), n, Some(&c.name), &[], lane_of(c.lane).as_deref(), true) else { continue };
                let put: Vec<NotePut> = c.notes.iter().map(|n| NotePut { p: n.p as f64, t: (n.t * PPQ).round(), d: (n.d * PPQ).round().max(1.0), v: n.v as f64, c: n.c, r: None, op: None }).collect();
                if !put.is_empty() {
                    let kept = e.edit_notes(&cid, &put, &[], false, false).map_or(0, |r| r.0.len());
                    if kept < put.len() { short_notes += put.len() - kept; }
                }
                if c.mute { e.set_clip_look(std::slice::from_ref(&cid), Some(true), None, None); }
                rep.clips += 1;
            }
        }

        // Plug-ins, groups, outputs and sends.
        let add_fx = |e: &mut project::edit::Editor, node: &str, fx: &[read::PlanFx], n: &mut usize| {
            for f in fx {
                let s = NewFx { key: f.key.clone(), plugin: f.plugin.clone(), name: f.name.clone(), vendor: f.vendor.clone(), format: f.format.clone(), inst: f.inst };
                if e.import_fx(node, &s, f.bypass, f.state.as_deref(), &f.params) { *n += 1; }
            }
        };
        let add_racks = |e: &mut project::edit::Editor, node: &str, racks: &[(String, Vec<String>)]| {
            let have: Vec<String> = e.song().tracks.iter().chain(e.song().main.iter()).find(|t| t.id == node).map(|t| t.fx.iter().map(|f| f.key.clone()).collect()).unwrap_or_default();
            for (rname, keys) in racks {
                let keys: Vec<String> = keys.iter().filter(|k| have.contains(k)).cloned().collect();
                if keys.is_empty() { continue; }
                if let Some(r) = e.group_fx(node, &keys) { e.set_rack(node, &r, project::edit::RackFields { name: Some(rname.clone()), ..Default::default() }); }
            }
        };
        for t in &plan.tracks { if let Some(id) = ids.get(&t.key) { add_fx(e, id, &t.fx, &mut fx_count); add_racks(e, id, &t.racks); } }
        // A group is made from the tracks it holds, inner ones first.
        for t in plan.tracks.iter().rev().filter(|t| t.group) {
            let members: Vec<String> = plan.tracks.iter().filter(|m| m.parent.as_deref() == Some(&t.key)).filter_map(|m| ids.get(&m.key).cloned()).collect();
            let Some(gid) = e.group_tracks(&members, &t.name, false) else { continue };
            let color = nearest_color(t.color.as_deref(), 0);
            e.set_track(&gid, TrackFields { name: None, volume_db: Some(t.volume_db), pan: Some(t.pan), mute: Some(t.mute), color: t.color.as_ref().map(|_| color) });
            add_fx(e, &gid, &t.fx, &mut fx_count);
            add_racks(e, &gid, &t.racks);
            ids.insert(t.key.clone(), gid);
            rep.groups += 1;
        }
        for t in &plan.tracks {
            let Some(id) = ids.get(&t.key).cloned() else { continue };
            if let Some(to) = t.out.as_ref().and_then(|o| ids.get(o)) { e.set_audio_to(&id, Some(to)); }
            for s in &t.sends { if let Some(r) = ids.get(&s.to) { e.set_send(&id, r, s.db, s.pre); } }
        }

        // Automation.
        let put_lanes = |e: &mut project::edit::Editor, node: &str, lanes: &[read::PlanAuto], fx: &[read::PlanFx], n: &mut usize| {
            for a in lanes {
                let mut put: Vec<AutoPut> = vec![];
                for (i, p) in a.points.iter().enumerate() {
                    let t = ticks(p.0).round().max(0.0);
                    put.push(AutoPut { id: None, tick: t, v: p.1, sub: None });
                    // A hold is a step: the value stays until the next point's tick.
                    if let Some(nx) = a.points.get(i + 1) { if p.2 && nx.1 != p.1 { let nt = ticks(nx.0).round().max(0.0); if nt > t { put.push(AutoPut { id: None, tick: nt, v: p.1, sub: None }); } } }
                }
                // Points that share a tick are numbered in order.
                let mut last: Option<(f64, f64)> = None;
                for p in put.iter_mut() { let k = if last.is_some_and(|l| l.0 == p.tick) { (last.unwrap().1 + 1.0).min(3.0) } else { 0.0 }; p.sub = Some(k); last = Some((p.tick, k)); }
                if !e.edit_auto(node, &a.target, &[], &put) { continue; }
                if let Some(rest) = a.target.strip_prefix("fx:") {
                    let key = rest.split(':').next().unwrap_or("");
                    let plugin = fx.iter().find(|f| f.key == key).map_or("", |f| f.plugin.as_str());
                    e.set_lane_meta(node, &a.target, &a.name, plugin, a.points.first().map_or(0.0, |p| p.1));
                }
                *n += 1;
            }
        };
        for t in &plan.tracks { if let Some(id) = ids.get(&t.key) { put_lanes(e, id, &t.auto, &t.fx, &mut lane_count); } }
        if let Some(mid) = song.master_id.clone() {
            if plan.main.volume_db != 0.0 { e.set_master_volume(plan.main.volume_db.clamp(-96.0, 6.0)); }
            add_fx(e, &mid, &plan.main.fx, &mut fx_count);
            put_lanes(e, &mid, &plan.main.auto, &plan.main.fx, &mut lane_count);
        }

        // Session View: new scenes, each slot's clip in it. Slot clips play at the project's first tempo.
        // Scenes that hold a clip, made in the file's order before any clip goes in.
        let used: std::collections::BTreeSet<usize> = plan.tracks.iter().filter(|t| ids.contains_key(&t.key)).flat_map(|t| t.slots.iter().map(|s| s.scene)).collect();
        let mut scene_ids: HashMap<usize, String> = HashMap::new();
        for i in used { scene_ids.insert(i, e.add_scene(plan.scenes.get(i).map_or("", |s| s.as_str()), None, false)); }
        for t in &plan.tracks {
            let Some(id) = ids.get(&t.key) else { continue };
            for sl in &t.slots {
                if let Some(mc) = &sl.midi {
                    let scene = scene_ids.entry(sl.scene).or_insert_with(|| e.add_scene(plan.scenes.get(sl.scene).map_or("", |s| s.as_str()), None, false)).clone();
                    let notes: Vec<project::types::Note> = mc.notes.iter().map(|n| project::types::Note { id: String::new(), p: n.p.clamp(0, 127), t: (n.t * PPQ).round().max(0.0), d: (n.d * PPQ).round().max(1.0), v: n.v.clamp(1, 127), lk: false, c: n.c, r: None, off: false, op: None }).collect();
                    let ticks = (mc.beats * PPQ).round().max(1.0);
                    if let Some(cid) = e.add_slot_midi(id, &scene, ticks, &mc.name, &notes, Some(ticks), false) {
                        rep.slot_clips += 1;
                        if !sl.looped { e.set_slot_clip(&cid, project::edit::SlotFields { r#loop: Some(false), ..Default::default() }); }
                    }
                    continue;
                }
                let mut w = 0;
                let Some(m) = model_clip(&sl.clip, &mut w) else { continue };
                let scene = scene_ids.entry(sl.scene).or_insert_with(|| e.add_scene(plan.scenes.get(sl.scene).map_or("", |s| s.as_str()), None, false)).clone();
                if let Some(s) = s_of(&m.hash) { e.add_file(&s.hash, &s.name, s.frames, None, false); }
                let len = (sl.len * (map.bpm0 / 60.0) * PPQ).round().max(1.0);
                let mut c = NewSlotClip::audio(id, &scene, &m.hash, m.frames, &m.name);
                c.offset = m.offset; c.len = Some(len); c.r#loop = sl.looped;
                if let Some((wb, wm, mode)) = &m.warp { c.warp = Some(project::types::Warp { on: true, mode: (*mode).into(), transpose: sl.clip.transpose.clamp(-48.0, 48.0), formants: false }); c.wb = Some(*wb); c.wm = wm.clone(); }
                if e.add_slot_clip(c, false).is_some() { rep.slot_clips += 1; }
            }
        }
        rep.scenes = scene_ids.len();
        for (t, n) in &plan.markers { e.add_marker(ticks(*t).max(0.0), n); rep.markers += 1; }
        if !plan.grooves.is_empty() { e.set_meta("grooves", Some(&serde_json::Value::Array(plan.grooves.clone()))); }
    });
    if short_notes > 0 { rep.changed.push(format!("{short_notes} notes past {} in one clip were left out.", project::edit::notes::NOTES_PER_CLIP_MAX)); }
    if note_unplayable > 0 { rep.changed.push(format!("{} with warping past what Warp can play (8 times faster or slower) play without it.", if note_unplayable == 1 { "One clip".to_string() } else { format!("{note_unplayable} clips") })); }
    ed.dirty = true;
    ed.save()?;
    half.0 = None;
    rep.tracks = plan.tracks.iter().filter(|t| !t.is_return && !t.group && ids.contains_key(&t.key)).count();
    rep.returns = plan.tracks.iter().filter(|t| t.is_return && ids.contains_key(&t.key)).count();
    rep.plugins = fx_count;
    rep.lanes = lane_count;
    rep.file = made;
    Ok(rep)
}
#[cfg(test)]
mod tests;
