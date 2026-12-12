//! Exports made in the Togeda app (web arrange/export.ts renderFiles and nativeExport.ts renderInApp): the editor
//! decides what plays, the range, file names and passes; the app renders them from the project's folder into its
//! Bounced Files (bridge Bridge.cpp handleExport, `exportRun`). A mix is one WAV; stems are a folder of WAVs, one
//! per track picked plus "00 Reference Mix.wav". Nothing here draws.
use project::{Song, PPQ};
use serde_json::{json, Value};

/// A tail rings out only what plug-ins print (10 s at most, as the web's TAIL_MAX).
pub const TAIL_MAX_SECONDS: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format { Int24, Int16, Float32 }
impl Format {
    /// The app's code (Bridge.cpp: 0 int24, 1 float32, 2 int16).
    pub fn code(self) -> u8 { match self { Format::Int24 => 0, Format::Float32 => 1, Format::Int16 => 2 } }
    fn tag(self) -> &'static str { match self { Format::Int24 => "24", Format::Int16 => "16", Format::Float32 => "32f" } }
}

/// What to export, in the editor's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub stems: bool,
    /// Ticks; None: the whole project.
    pub range: Option<(f64, f64)>,
    /// Stems after fader and pan (As Heard), else pre-fader at unity (For Mixing).
    pub heard: bool,
    pub format: Format,
    pub rate: u32,
    pub m4a: bool,
    /// The typed name without its extension; empty for the automatic one.
    pub name: String,
    /// The tracks with a stem, in the project's order.
    pub tracks: Vec<String>,
    /// The project's name, for the automatic file names.
    pub project: String,
    /// Plug-ins printed: each print copy loaded in the app (client.ts loadPrint) with its snapshot track (-1 Main).
    pub prints: Vec<(i64, String)>,
    /// Frames after the end where printed plug-ins ring out (48 kHz), cut where all falls silent when `until_silent`.
    pub tail: f64,
    pub until_silent: bool,
    /// Turn Down and Export: a pass's key ("mix" or a track id) and the dB it is lowered by (negative).
    pub gain_db: Vec<(String, f64)>,
}

/// A file or folder name with nothing a Mac or Windows refuses, at most 60 characters (export.ts safeName).
pub fn safe_name(s: &str, fallback: &str) -> String {
    let cleaned: String = s.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let spaced = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = spaced.trim_end_matches(['.', ' ']);
    let cut: String = trimmed.chars().take(60).collect();
    let out = cut.trim().to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

/// "NN Track Name.wav" per track in the project's order; a name used twice gets " 2" (export.ts stemNames).
pub fn stem_names(tracks: &[(String, String)]) -> Vec<(String, String)> {
    let width = tracks.len().to_string().len().max(2);
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    tracks.iter().enumerate().map(|(i, (id, name))| {
        let mut base = safe_name(name, "Track");
        let n = seen.entry(base.to_lowercase()).or_default();
        *n += 1;
        if *n > 1 { base = format!("{base} {n}"); }
        (id.clone(), format!("{:0width$} {base}.wav", i + 1))
    }).collect()
}

/// Why a track gets no stem in this mode, or None (export.ts stemSkip). Muted and Inactive tracks never do. As heard: a track that plays into another
/// track (its Output, or the group it's in) is inside that track's stem, so the stems still add up to the mix. For
/// mixing: a track others play into with no clips of its own would be silent. Returns always get one; VCAs never.
pub fn stem_skip(song: &Song, t: &project::types::Track, heard: bool) -> Option<String> {
    // A muted or Inactive track makes no sound in the mix, so it gets no stem either (Leo 2026-12-03: the muted
    // Synth's stem played its part, and the stems no longer added up to what he heard). Its plug-ins aren't printed.
    if t.mute { return Some("muted".into()); }
    if t.off { return Some("inactive".into()); }
    if let Some(g) = silenced_by(song, t) { return Some(format!("in {}, which is {}", g.name, if g.mute { "muted" } else { "inactive" })); }
    if t.kind == "return" { return None; }
    if t.vca { return Some("a VCA, no audio of its own".into()); }
    let to = song.routes.iter().find(|(id, _)| id == &t.id).and_then(|(_, r)| r.to.clone());
    if heard {
        if let Some(to) = to { return Some(format!("in {}", song.tracks.iter().find(|x| x.id == to).map_or("another track", |x| x.name.as_str()))); }
    } else {
        let fed = song.routes.iter().any(|(_, r)| r.to.as_deref() == Some(t.id.as_str()));
        if fed && !song.clips.iter().any(|c| c.span.t == t.id) { return Some("no clips".into()); }
    }
    None
}
/// The tracks whose plug-ins an export prints (`chains::print_tracks`): not a muted or Inactive track, which is
/// silent in the mix (sends included) and gets no stem, so printing it would only cost time. Main always.
pub fn export_print_tracks(song: &Song) -> Vec<String> {
    // Inside a muted group a track's sends still reach the returns (player.cpp sendsOn), so only one without sends
    // is skipped there.
    let silent = |id: &str| song.tracks.iter().chain(song.returns.iter()).any(|t| t.id == id
        && (t.mute || t.off || (silenced_by(song, t).is_some() && !t.sends.values().any(|(db, _)| db.is_finite() && *db > -150.0))));
    crate::chains::print_tracks(song).into_iter().filter(|id| !silent(id)).collect()
}
pub use project::silence::{no_stem, silenced_by};
/// Every track, then the returns named with their letter ("A Reverb"), in the project's order (model.ts allTracks):
/// what the stems are numbered and named from, whichever of them get one (`stem_skip`, the tracks picked).
pub fn stem_tracks(song: &Song) -> Vec<(String, String)> {
    song.tracks.iter().map(|t| (t.id.clone(), t.name.clone()))
        .chain(song.returns.iter().enumerate().map(|(i, r)| (r.id.clone(), format!("{} {}", return_letter(i), r.name))))
        .collect()
}
/// A return's letter: A, B, … (model.ts returnLetter).
pub fn return_letter(i: usize) -> char { (b'A' + (i % 26) as u8) as char }
/// The tracks that get a stem in this mode, numbered and named as `stem_names` of all of them: (id, file name).
pub fn stem_files(song: &Song, heard: bool) -> Vec<(String, String)> {
    let all: Vec<&project::types::Track> = song.tracks.iter().chain(song.returns.iter()).collect();
    stem_names(&stem_tracks(song)).into_iter().filter(|(id, _)| all.iter().find(|t| &t.id == id).is_some_and(|t| stem_skip(song, t, heard).is_none())).collect()
}

fn khz(rate: u32) -> String { if rate % 1000 == 0 { (rate / 1000).to_string() } else { format!("{:.1}", rate as f64 / 1000.0) } }
fn bpm_tag(bpm: f64) -> String {
    let r = (bpm * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{r:.0}bpm") } else { format!("{r}bpm") }
}

/// The automatic name (export.ts exportFileName): "Song - mix.wav", "Song - 120bpm - 48k24 - stems" (a folder).
pub fn auto_name(song: &Song, job: &Job) -> String {
    let project = safe_name(if job.project.trim().is_empty() { &song.name } else { &job.project }, "Project");
    if job.stems {
        format!("{project} - {} - {}k{} - stems", bpm_tag(song.bpm), khz(job.rate), job.format.tag())
    } else {
        format!("{project} - mix.wav")
    }
}
/// The mix's file name, or the stems' folder.
pub fn out_name(song: &Song, job: &Job) -> String {
    let typed = safe_name(job.name.trim().trim_end_matches(".wav").trim_end_matches(".zip"), "");
    match (typed.is_empty(), job.stems) {
        (true, _) => auto_name(song, job),
        (false, true) => typed,
        (false, false) => format!("{typed}.wav"),
    }
}

/// A pass's linear gain from Turn Down (1.0 when it wasn't turned down).
fn gain_of(job: &Job, key: &str) -> f64 {
    job.gain_db.iter().find(|(k, _)| k == key).map_or(1.0, |(_, db)| 10f64.powf(db / 20.0))
}

/// "12,345" (web toLocaleString).
pub fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { out.push(','); } out.push(c); }
    if n < 0 { format!("-{out}") } else { out }
}

/// The project's end in ticks: the end of the last clip (the Export sheet's Whole Project).
pub fn song_end_tick(song: &Song) -> f64 { song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max) }

/// The bar (0-based, fractional) a tick is in.
pub fn bar_at(song: &Song, tick: f64) -> f64 {
    match &song.tempo { Some(m) => m.bar_at(tick), None => tick / project::tempo::ticks_per_bar(song.sig.0, song.sig.1) }
}
/// Where bar `bar` (0-based) starts, in ticks.
pub fn tick_of_bar(song: &Song, bar: f64) -> f64 {
    match &song.tempo { Some(m) => m.tick_of_bar(bar), None => bar * project::tempo::ticks_per_bar(song.sig.0, song.sig.1) }
}

/// "1:04.0" (the Export sheet's lengths, web ExportDialog `clock`).
pub fn clock(sec: f64) -> String {
    let m = (sec / 60.0).floor();
    format!("{}:{:0>4}", m as i64, format!("{:.1}", sec - m * 60.0))
}

/// "bars 5–13" (export.ts rangeLabel): the bar each end is in; an end on a bar line is the bar before.
pub fn bars_label(song: &Song, (s, e): (f64, f64)) -> String {
    let a = (bar_at(song, s) + 1e-9).floor() as i64 + 1;
    let b = a.max((bar_at(song, e) - 1e-9).ceil() as i64);
    if a == b { format!("bar {a}") } else { format!("bars {a}–{b}") }
}

/// Bars `first` to `last` (1-based, typed in the Export sheet) as ticks, at least one bar long.
pub fn bars_span(song: &Song, first: i64, last: i64) -> (f64, f64) {
    let first = first.max(1);
    let last = last.max(first);
    (tick_of_bar(song, (first - 1) as f64), tick_of_bar(song, last as f64))
}

/// The line under the Export sheet's Range (web ExportDialog `rangeText`): what is exported, how long, and why a
/// choice is off. `which` is "song", "loop", "selection" or "bars"; `span` the loop's, selection's or bars' ticks.
pub fn range_line(song: &Song, which: &str, span: Option<(f64, f64)>, loop_ok: bool, sel_ok: bool) -> String {
    let (s, e) = match (which, span) { ("song", _) | (_, None) => (0.0, song_end_tick(song)), (_, Some(r)) => r };
    let seconds = (frames_at(song, e) - frames_at(song, s)).max(0.0) / 48000.0;
    if which == "bars" { return clock(seconds); }
    let why = match which { "loop" => "the loop", "selection" => "the selection", _ => "from bar 1 to the end of the last clip" };
    let mut off = vec![];
    if !loop_ok { off.push("Loop is off: set a loop to use it."); }
    if !sel_ok { off.push("Selection needs selected clips or a range."); }
    let what = if which == "song" || span.is_none() { format!("Bars 1–{}", ((bar_at(song, e) - 1e-9).ceil() as i64).max(1)) } else { bars_label(song, (s, e)) };
    let off = if off.is_empty() { String::new() } else { format!(" {}", off.join(" ")) };
    format!("{what}, {}: {why}.{off}", clock(seconds))
}

/// What printed plug-ins hear before a range starts (prints.ts PREROLL): 2 s, in 48 kHz frames.
pub const PREROLL_FRAMES: f64 = 2.0 * 48000.0;

/// The tick at frame `f` (48 kHz), the inverse of `frames_at`.
pub fn tick_at_frames(song: &Song, f: f64) -> f64 {
    match &song.tempo {
        Some(m) => m.tick_at(f * if song.rate > 0.0 { song.rate } else { 48000.0 } / 48000.0),
        None => f / 48000.0 * song.bpm.max(1.0) / 60.0 * PPQ,
    }
}

/// Frames at 48 kHz (the app's rate) of a tick.
pub fn frames_at(song: &Song, tick: f64) -> f64 {
    match &song.tempo {
        Some(m) => m.frame_at(tick) * 48000.0 / if song.rate > 0.0 { song.rate } else { 48000.0 },
        None => tick / PPQ * 60.0 / song.bpm.max(1.0) * 48000.0,
    }
}

/// Where the snapshot's clips stop for an export (engine.ts `until`): the range's end, in frames at `rate`, when plug-ins
/// print a tail, so the tail rings out only what they print and not the bars after the range.
pub fn until_frames(song: &Song, job: &Job, printed: bool, rate: u32) -> Option<f64> {
    job.range.filter(|_| printed && job.tail > 0.0).map(|(_, e)| frames_at(song, e).round() * rate as f64 / 48000.0)
}

/// `exportRun`'s body (without `t` and `req`): the snapshot (ESN1 bytes, base64), its sources, the range, passes.
/// `index_of` is a track's index in the snapshot; `end_tick` the project's end.
pub fn run_body(song: &Song, job: &Job, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    stem_tracks: &[(String, String)], end_tick: f64) -> Result<Value, String> {
    let (s, e) = job.range.unwrap_or((0.0, end_tick));
    let (start, end) = (frames_at(song, s).round(), frames_at(song, e).round());
    if end <= start { return Err("There is no audio to export.".into()); }
    let out = out_name(song, job);
    let mut passes = vec![json!({"key": "mix", "name": if job.stems { "00 Reference Mix.wav".to_string() } else { out.clone() },
        "track": -1, "channels": 2, "measure": true, "gain": gain_of(job, "mix")})];
    if job.stems {
        let skipped = |id: &str| song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).is_some_and(|t| stem_skip(song, t, job.heard).is_some());
        for (id, name) in stem_names(stem_tracks) {
            if !job.tracks.contains(&id) || skipped(&id) { continue; }
            let Some(i) = index_of(&id) else { continue };
            // 0: the app gives the track its own channels; heard stems are stereo after pan.
            let printed = job.prints.iter().any(|(k, _)| *k == i as i64);
            passes.push(json!({"key": id, "name": name, "track": i, "channels": if job.heard || printed { 2 } else { 0 }, "measure": false, "gain": gain_of(job, &id)}));
        }
        if passes.len() == 1 { return Err("Pick at least one track.".into()); }
    }
    for p in passes.iter_mut() {
        let d = p["name"].as_str().unwrap_or("").trim_end_matches(".wav").to_string();
        p["description"] = d.into();
    }
    let map = song.tempo.as_ref();
    // Printed plug-ins hear from 2 s before the range (NativeExport.cpp preroll): their tempo and signature are
    // the ones there, where their input starts (nativeExport.ts renderInApp).
    let tick = if job.prints.is_empty() { s } else { tick_at_frames(song, (start - PREROLL_FRAMES).max(0.0)) };
    let (num, den) = map.map_or(song.sig, |m| m.sig_at(tick));
    let master = song.main.as_ref().map_or(0.0, |m| m.volume_db);
    use base64::Engine as _;
    Ok(json!({
        "project": project,
        "snap": base64::engine::general_purpose::STANDARD.encode(snap),
        "sources": sources.iter().map(|(i, h)| json!([i, h])).collect::<Vec<_>>(),
        "renders": renders,
        "start": start, "end": end,
        "tail": if job.prints.is_empty() { 0.0 } else { job.tail.round() }, "untilSilent": !job.prints.is_empty() && job.until_silent,
        "prints": job.prints.iter().map(|(i, id)| json!([i, id])).collect::<Vec<_>>(),
        "bpm": map.map_or(song.bpm, |m| m.bpm_at(tick)), "num": num, "den": den,
        "passes": passes,
        "heard": job.heard,
        "master": 10f64.powf(master / 20.0),
        "format": job.format.code(),
        "rate": job.rate,
        "bext": true,
        "stampAt": start_seconds(song) + start / 48000.0,
        "acid": acid(song, s, e), "tempoNote": tempo_note(song, s, e),
        "folder": if job.stems { out } else { String::new() },
        "m4a": job.m4a,
    }))
}

/// Consolidate's `exportRun` body: each track in `tracks` (id, the new file's name) between ticks `s` and `e`,
/// pre-fader, no plug-ins, 32-bit float, into the project's Audio Files (`to: "audio"`; web clipTools.ts).
pub fn audio_body(song: &Song, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    tracks: &[(String, String)], s: f64, e: f64) -> Result<Value, String> {
    sound_body(song, project, snap, sources, renders, index_of, tracks, s, e, &[], 0.0)
}

/// A sound made for the project in the app (`to: "audio"`): Consolidate's (no plug-ins) or Commit Track's (`prints`:
/// the tracks' print copies, stereo, with a `tail` in frames cut where it falls silent; web commit.ts).
#[allow(clippy::too_many_arguments)]
pub fn sound_body(song: &Song, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    tracks: &[(String, String)], s: f64, e: f64, prints: &[(i64, String)], tail: f64) -> Result<Value, String> {
    let (start, end) = (frames_at(song, s).round(), frames_at(song, e).round());
    if end <= start { return Err("There's no audio in the selection to consolidate.".into()); }
    let passes: Vec<Value> = tracks.iter().filter_map(|(id, name)| index_of(id).map(|i| {
        let d = name.trim_end_matches(".wav").to_string();
        json!({"key": id, "name": name, "track": i, "channels": if prints.is_empty() { 0 } else { 2 }, "measure": false, "gain": 1.0, "description": d})
    })).collect();
    if passes.is_empty() { return Err("There's no audio in the selection to consolidate.".into()); }
    let (num, den) = song.tempo.as_ref().map_or(song.sig, |m| m.sig_at(s));
    use base64::Engine as _;
    Ok(json!({
        "to": "audio", "project": project,
        "snap": base64::engine::general_purpose::STANDARD.encode(snap),
        "sources": sources.iter().map(|(i, h)| json!([i, h])).collect::<Vec<_>>(),
        "renders": renders, "start": start, "end": end, "tail": tail.round(), "untilSilent": tail > 0.0,
        "prints": prints.iter().map(|(i, id)| json!([i, id])).collect::<Vec<_>>(),
        "bpm": song.tempo.as_ref().map_or(song.bpm, |m| m.bpm_at(s)), "num": num, "den": den,
        "passes": passes, "heard": false, "master": 1.0, "format": Format::Float32.code(), "rate": 48000, "bext": true,
        "stampAt": start_seconds(song) + start / 48000.0, "folder": "", "m4a": false,
        "acid": acid(song, s, e), "tempoNote": tempo_note(song, s, e),
    }))
}

/// The one tempo and signature over ticks `s`..`e` (deeper recs 12): None when either changes there (a step, a
/// ramp, a new signature), so the files carry no tempo of their own.
pub fn fixed_tempo(song: &Song, s: f64, e: f64) -> Option<(f64, u32, u32)> {
    let Some(m) = song.tempo.as_ref() else { return Some((song.bpm, song.sig.0, song.sig.1)) };
    const EPS: f64 = 1e-6;
    let last = (e - EPS).max(s);
    let bpm = m.bpm_at(s);
    let same = |t: f64| (m.bpm_at(t) - bpm).abs() < 1e-9;
    if !same(last) || m.points.iter().any(|p| p.tick > s && p.tick < e && (!same(p.tick) || !same(p.tick - EPS))) { return None; }
    let sig = m.sig_at(s);
    let changes = m.sigs.iter().flat_map(|c| [m.tick_of_bar(c.bar), m.tick_of_bar(c.bar - 1.0)]);
    if m.sig_at(last) != sig || changes.into_iter().any(|t| t > s && t < e && m.sig_at(t) != sig) { return None; }
    Some((bpm, sig.0, sig.1))
}

/// The files' acid chunk (Live, Logic and Togeda read its tempo), only with one tempo over the range.
pub fn acid(song: &Song, s: f64, e: f64) -> Value {
    fixed_tempo(song, s, e).map_or(Value::Null, |(bpm, num, den)| json!({"bpm": bpm, "num": num, "den": den}))
}

/// The files' iXML note on the tempo and where they start on the grid, and the line the export says when there is none to write.
pub fn tempo_note(song: &Song, s: f64, e: f64) -> String {
    match fixed_tempo(song, s, e) {
        Some((bpm, num, den)) => {
            // Where the file starts on the grid, so a file dropped back in can land on its bar.
            let bar = bar_at(song, s);
            let on = (bar - bar.round()).abs() < 1e-6;
            let at = if on { format!("starts on bar {}", bar.round() as i64 + 1) } else { format!("starts in bar {}", bar.floor() as i64 + 1) };
            format!("Tempo {} BPM, {num}/{den}, {at}", (bpm * 100.0).round() / 100.0)
        }
        None => TEMPO_CHANGES.to_string(),
    }
}
/// What the files say, and the export after them, when the tempo or signature changes in the range.
pub const TEMPO_CHANGES: &str = "The tempo changes in this range, so the files carry no tempo.";

pub use project::import::start_seconds;

/// A file the app wrote, as `exportDone` names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub name: String,
    pub token: String,
    pub peak_db: Option<f64>,
    pub overs: f64,
    /// A sound made for the project (`to: "audio"`): its pass's key, hash and waveform (peaks-v1 bytes).
    pub key: String,
    pub hash: Option<String>,
    pub peaks: Option<Vec<u8>>,
    /// The file on this Mac, when the app says (Share Copy's copy, which the native app uploads itself).
    pub path: Option<String>,
    /// Its channels (1 or 2; 0 when the app didn't say).
    pub channels: u32,
}

/// How an export ended: the folder it wrote into, its files, and Main's loudness when measured.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Done {
    pub dir: String,
    /// Tracks whose plug-ins weren't printed because their chain has outboard gear (the native app's mix render).
    pub gear_left_out: Vec<String>,
    /// Frames each file has, at the file's rate (the body's `rate`; 48 kHz for a sound made for the project).
    pub frames: f64,
    /// Frames of tail after the end (48 kHz), where the printed plug-ins rang out.
    pub tail: f64,
    pub files: Vec<Made>,
    pub lufs: Option<f64>,
    pub true_peak: Option<f64>,
    /// Loudness range (LU) and the highest sample (dBFS), as Measure Loudness shows them.
    pub lra: Option<f64>,
    pub sample_peak: Option<f64>,
    /// The AAC copy's token and name (the app answers `m4a: {name, token, size}`).
    pub m4a: Option<String>,
    pub m4a_name: Option<String>,
    pub m4a_error: Option<String>,
    /// To Share's .mp4 (`exportDone` `video`): its name and token (to Show in Finder).
    pub video: Option<(String, String)>,
    /// Samples over 0 dB in the mix the .mp4 carries (its WAV is gone, so `files` is empty).
    pub video_overs: f64,
    /// The video's size in bytes (`video.size`): its export folder is gone by the time it's read.
    pub video_size: f64,
}

/// The app's refusal to start an export, Commit or Render, in one line: its own sentence when it gave one (the
/// pre-check's "Not enough room on the disk: …", "Omnisphere stopped working …", recs 14).
pub fn refusal(e: &applink::Error) -> String {
    match e {
        applink::Error::App { message, .. } if !message.is_empty() => message.clone(),
        e => format!("Togeda couldn't export: {e}."),
    }
}

/// Reads `exportDone` (an error comes back as Err with the app's sentence; "cancelled" for a Cancel).
pub fn read_done(v: &Value) -> Result<Done, String> {
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(match e {
            "missing" => "Some audio isn't in the project's folder yet. Try again in a moment.".into(),
            "cancelled" => "cancelled".into(),
            e => format!("Togeda couldn't export: {e}."),
        });
    }
    let files = v.get("files").and_then(Value::as_array).map(|a| a.iter().map(|f| Made {
        name: f.get("name").and_then(Value::as_str).unwrap_or("").into(),
        token: f.get("token").and_then(Value::as_str).unwrap_or("").into(),
        peak_db: f.get("peakDb").and_then(Value::as_f64),
        overs: f.get("overs").and_then(Value::as_f64).unwrap_or(0.0),
        key: f.get("key").and_then(Value::as_str).unwrap_or("").into(),
        hash: f.get("hash").and_then(Value::as_str).map(Into::into),
        peaks: f.get("peaks").and_then(Value::as_str).and_then(|b| { use base64::Engine as _; base64::engine::general_purpose::STANDARD.decode(b).ok() }),
        path: f.get("path").and_then(Value::as_str).map(Into::into),
        channels: f.get("channels").and_then(Value::as_u64).unwrap_or(0) as u32,
    }).collect()).unwrap_or_default();
    let l = v.get("loudness");
    Ok(Done {
        gear_left_out: vec![],
        dir: v.get("dir").and_then(Value::as_str).unwrap_or("").into(),
        // Render with Plug-in's answer has no total: its one file says its frames.
        frames: v.get("frames").and_then(Value::as_f64)
            .or_else(|| v.get("files").and_then(Value::as_array).and_then(|a| a.first()).and_then(|f| f.get("frames")).and_then(Value::as_f64)).unwrap_or(0.0),
        tail: v.get("tail").and_then(Value::as_f64).unwrap_or(0.0),
        files,
        lufs: l.and_then(|l| l.get("lufs")).and_then(Value::as_f64),
        true_peak: l.and_then(|l| l.get("truePeak")).and_then(Value::as_f64),
        lra: l.and_then(|l| l.get("lra")).and_then(Value::as_f64),
        sample_peak: l.and_then(|l| l.get("samplePeak")).and_then(Value::as_f64),
        m4a: v.get("m4a").and_then(|m| m.get("token").and_then(Value::as_str).or_else(|| m.as_str())).map(Into::into),
        m4a_name: v.get("m4a").and_then(|m| m.get("name")).and_then(Value::as_str).map(Into::into),
        m4a_error: v.get("m4aError").and_then(Value::as_str).map(Into::into),
        video: v.get("video").filter(|m| m.is_object()).map(|m| (
            m.get("name").and_then(Value::as_str).unwrap_or("").to_string(), m.get("token").and_then(Value::as_str).unwrap_or("").to_string())),
        video_overs: v.get("video").and_then(|m| m.get("overs")).and_then(Value::as_f64).unwrap_or(0.0),
        video_size: v.get("video").and_then(|m| m.get("size")).and_then(Value::as_f64).unwrap_or(0.0),
    })
}

/// Measure Loudness's rows: integrated loudness, true peak, loudness range, sample peak ("–" for silence).
pub fn loudness_rows(d: &Done) -> Vec<(&'static str, String)> {
    let v = |x: Option<f64>, unit: &str| x.filter(|x| x.is_finite())
        .map_or("–".to_string(), |x| format!("{}{:.1} {unit}", if x < 0.0 { "−" } else if x > 0.0 && unit != "LU" { "+" } else { "" }, x.abs()));
    vec![
        ("Integrated", v(d.lufs, "LUFS")),
        ("True peak", v(d.true_peak, "dBTP")),
        ("Loudness range", v(d.lra, "LU")),
        ("Sample peak", v(d.sample_peak, "dBFS")),
    ]
}

/// What is running that Quit would cut off, in the words of macshell's question ("Playback", "Recording", "An export",
/// then each running job once: "Commit Track", "Render with Plug-in", "Combine into Kit", "Update Kit", "Import
/// Tracks", "An import").
pub fn busy_words(playing: bool, recording: bool, exporting: bool, jobs: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = [(playing, "Playback"), (recording, "Recording"), (exporting, "An export")].into_iter().filter(|(on, _)| *on).map(|(_, w)| w.to_string()).collect();
    for j in jobs { if !out.iter().any(|o| o == j) { out.push(j.to_string()); } }
    out
}

/// The files that clip in a 16 or 24-bit export (a float file keeps its overs): the question before keeping them.
pub fn clipped(d: &Done, format: Format) -> Vec<&Made> {
    if format == Format::Float32 { return vec![]; }
    d.files.iter().filter(|f| f.overs > 0.0).collect()
}

/// The clip question's words (ExportDialog.tsx stage "clipped"): the title, a line per file, and what each answer does.
pub fn clip_question(d: &Done, format: Format) -> Option<(String, Vec<String>, &'static str)> {
    let files = clipped(d, format);
    if files.is_empty() { return None; }
    let bits = if format == Format::Int16 { 16 } else { 24 };
    let title = format!("{} file{} would clip in {bits}-bit", files.len(), if files.len() > 1 { "s" } else { "" });
    let dbfs = |p: Option<f64>| p.map_or("?".to_string(), |p| format!("{}{:.1} dBFS", if p > 0.0 { "+" } else { "" }, p).replace('-', "\u{2212}"));
    let lines = files.iter().map(|f| format!("{} peaks at {} ({} samples over)", f.name, dbfs(f.peak_db), thousands(f.overs as i64))).collect();
    Some((title, lines, "32-bit Float keeps the overs. Turn Down lowers only these files and says so in Session info.txt."))
}

/// Turn Down and Export: each clipping file's pass lowered under 0 dBFS, by its peak plus 0.1 dB in tenths, on top of
/// what it was already turned down by (ExportDialog.tsx "down").
pub fn turned_down(gain_db: &[(String, f64)], d: &Done) -> Vec<(String, f64)> {
    let mut out = gain_db.to_vec();
    for f in d.files.iter().filter(|f| f.overs > 0.0) {
        let Some(peak) = f.peak_db else { continue };
        let was = out.iter().find(|(k, _)| *k == f.key).map_or(0.0, |g| g.1);
        let next = ((was - ((peak + 0.1) * 10.0).ceil() / 10.0) * 10.0).round() / 10.0;
        match out.iter_mut().find(|(k, _)| *k == f.key) { Some(g) => g.1 = next, None => out.push((f.key.clone(), next)) }
    }
    out
}

/// Every file an export wrote (the WAVs and the M4A copy): what goes when a clipping export isn't kept.
pub fn tokens(d: &Done) -> Vec<String> {
    d.files.iter().map(|f| f.token.clone()).chain(d.m4a.clone()).filter(|t| !t.is_empty()).collect()
}

/// The mix's file on disk (a mix export's one file, a stems export's reference mix), for the editor's .mov.
pub fn mix_path(d: &Done) -> Option<std::path::PathBuf> {
    let f = d.files.iter().find(|f| f.key == "mix").or_else(|| (d.files.len() == 1).then(|| &d.files[0]))?;
    (!d.dir.is_empty()).then(|| std::path::Path::new(&d.dir).join(&f.name))
}

/// The stems folder's name in Bounced Files (Session info.txt goes there), None for a mix.
pub fn stems_folder(d: &Done) -> Option<String> {
    let name = std::path::Path::new(&d.dir).file_name()?.to_string_lossy().to_string();
    (name != "Bounced Files").then_some(name)
}

/// Where an export went, in words: the folder it's in ("Bounced Files", "Desktop"), and for stems their own folder
/// in it ("Bounced Files › Song").
pub fn place_words(dir: &std::path::Path, stems: bool) -> String {
    let name = |p: Option<&std::path::Path>| p.and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    if stems { format!("{} › {}", name(dir.parent()), name(Some(dir))) } else { name(Some(dir)) }
}

/// The place the Export save panel picked (#905), with the kind's extension when it was left off (`ext` "" for a
/// stems folder, whose name is taken as typed).
pub fn export_target(picked: &std::path::Path, ext: &str) -> std::path::PathBuf {
    let has = picked.extension().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext));
    if ext.is_empty() || has { return picked.to_path_buf(); }
    let mut name = picked.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{ext}"));
    picked.with_file_name(name)
}

/// Moves a finished export (a file, or a stems folder) from Bounced Files to where the save panel said (#905). The
/// panel asked before replacing, so what is there already goes to the Trash first; another disk is copied, then the
/// first one goes. Nothing happens when it's there already.
pub fn place(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if canon(from) == canon(to) { return Ok(()); }
    let why = |e: &dyn std::fmt::Display| format!("Couldn't save it there: {e}");
    if let Some(d) = to.parent() { std::fs::create_dir_all(d).map_err(|e| why(&e))?; }
    if to.exists() { project::alt::to_trash(to).map_err(|e| why(&e))?; }
    if std::fs::rename(from, to).is_ok() { return Ok(()); }
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        if from.is_dir() {
            std::fs::create_dir_all(to)?;
            for e in std::fs::read_dir(from)?.flatten() { copy(&e.path(), &to.join(e.file_name()))?; }
            Ok(())
        } else { std::fs::copy(from, to).map(|_| ()) }
    }
    match copy(from, to) {
        Ok(()) => { let _ = if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }; Ok(()) }
        Err(e) => { let _ = if to.is_dir() { std::fs::remove_dir_all(to) } else { std::fs::remove_file(to) }; Err(why(&e)) }
    }
}

/// A mix or stems export moved to `to` (`place`): its M4A copy beside a mix goes along under the same name, and `d`
/// says where they are now (its line names that place).
pub fn place_done(d: &mut Done, stems: bool, to: &std::path::Path) -> Result<(), String> {
    let dir = std::path::PathBuf::from(&d.dir);
    if stems {
        place(&dir, to)?;
    } else {
        let Some(f) = d.files.first_mut() else { return Ok(()) };
        place(&dir.join(&f.name), to)?;
        f.name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if let Some(m) = d.m4a_name.as_mut() {
            let m4a = to.with_extension("m4a");
            if place(&dir.join(&*m), &m4a).is_ok() { *m = m4a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(); }
        }
    }
    d.dir = if stems { to.display().to_string() } else { to.parent().map(|p| p.display().to_string()).unwrap_or_default() };
    Ok(())
}

/// The line after an export: where it went, a warning when a file clips, and an M4A copy that couldn't be made.
pub fn done_line(d: &Done, stems: bool) -> String {
    let mut line = files_line(d, stems);
    if let Some(e) = &d.m4a_error { line = format!("{line} The M4A copy couldn't be made: {}.", e.trim_end_matches('.')); }
    if !d.gear_left_out.is_empty() {
        line = format!("{line} Exported without plug-ins (outboard gear prints only in real time, not yet in the app): {}.", d.gear_left_out.join(", "));
    }
    line
}
fn files_line(d: &Done, stems: bool) -> String {
    let what = if let Some((name, _)) = &d.video { format!("{name} in Bounced Files") } else if stems { format!("{} files in {}", d.files.len(), place_words(std::path::Path::new(&d.dir), true)) } else {
        format!("{} in {}", d.files.first().map_or("The mix", |f| f.name.as_str()), place_words(std::path::Path::new(&d.dir), false))
    };
    let clipped = d.files.iter().filter(|f| f.overs > 0.0).count() + usize::from(d.video_overs > 0.0);
    match clipped {
        0 => format!("{what}."),
        1 => format!("{what}. 1 file clips above 0 dB."),
        n => format!("{what}. {n} files clip above 0 dB."),
    }
}

/// What Consolidate makes (web main.tsx consolidateSel + clipTools.ts consolidate): ticks `s`..`e` and, per audio
/// track, its id, the new file's name, the clip name and the one color its clips share; `midi` the MIDI tracks whose
/// clips join into one MIDI clip there (Live's Cmd+J on MIDI, #839; `Editor::join_midi`), nothing rendered.
#[derive(Clone, Debug, PartialEq)]
pub struct Consolidate { pub s: f64, pub e: f64, pub tracks: Vec<ConsolidateTrack>, pub midi: Vec<String>, pub left_out: usize }
#[derive(Clone, Debug, PartialEq)]
pub struct ConsolidateTrack { pub id: String, pub file: String, pub name: String, pub color: Option<i64> }

/// The selected time, else the span of the selected clips, on each of its tracks that has clips there: audio tracks
/// render, MIDI tracks join their clips; tracks with takes are left out (Commit them). Err is the sentence to show.
pub fn consolidate_plan(song: &Song, range: Option<(f64, f64, &[String])>, selected: &[String]) -> Result<Consolidate, String> {
    let (s, e, tracks): (f64, f64, Vec<String>) = match range {
        Some((s, e, t)) => (s, e, t.to_vec()),
        None => {
            let sel: Vec<_> = song.clips.iter().filter(|c| c.lane.is_none() && selected.contains(&c.id)).collect();
            if sel.is_empty() { return Err("Select clips, or a range of time, to consolidate.".into()); }
            let mut t: Vec<String> = vec![];
            for c in &sel { if !t.contains(&c.span.t) { t.push(c.span.t.clone()); } }
            (sel.iter().map(|c| c.span.s).fold(f64::MAX, f64::min), sel.iter().map(|c| c.end_tick).fold(0.0, f64::max), t)
        }
    };
    let takes = |t: &str| song.tracks.iter().any(|x| x.id == t && !x.lanes.is_empty());
    let left_out = tracks.iter().filter(|t| takes(t)).count();
    if left_out == tracks.len() && !tracks.is_empty() {
        return Err("Consolidate works on tracks without takes: use the takes you want, then Commit the track.".into());
    }
    let mut out = vec![];
    let mut midi = vec![];
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for t in tracks.iter().filter(|t| !takes(t)) {
        if song.tracks.iter().any(|x| &x.id == t && x.midi) {
            if song.clips.iter().any(|c| &c.span.t == t && c.lane.is_none() && !c.mute && c.notes.is_some() && c.span.s < e && c.end_tick > s) { midi.push(t.clone()); }
            continue;
        }
        let mut inside: Vec<_> = song.clips.iter().filter(|c| &c.span.t == t && c.lane.is_none() && !c.mute && !c.midi && c.span.s < e && c.end_tick > s).collect();
        if inside.is_empty() { continue; }
        inside.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
        let track_name = song.tracks.iter().find(|x| &x.id == t).map(|x| x.name.as_str()).unwrap_or("");
        let name: String = [inside[0].name.as_str(), track_name, "Audio"].into_iter().find(|n| !n.is_empty()).unwrap().chars().take(64).collect();
        let color = inside[0].color.filter(|c| inside.iter().all(|x| x.color == Some(*c)));
        // A name the disk takes, and one per track even where names differ only in case (a Mac's disk keeps "Bass" and
        // "bass" as one file): the second gets " 2", as stem_names.
        let mut stem = safe_name(&name.chars().take(50).collect::<String>(), "Audio");
        let n = seen.entry(stem.to_lowercase()).or_default();
        *n += 1;
        if *n > 1 { stem = format!("{stem} {n}"); }
        out.push(ConsolidateTrack { id: t.clone(), file: format!("{stem} Consolidated.wav"), name, color });
    }
    if (out.is_empty() && midi.is_empty()) || e <= s { return Err("There are no clips in the selection to consolidate.".into()); }
    Ok(Consolidate { s, e, tracks: out, midi, left_out })
}

/// Puts the made files in (one Undo step around it, "Consolidate"): what played between `s` and `e` comes out and
/// each track gets its one new clip, its file listed with its time stamp. `made` is (track, hash, frames at the
/// song's rate). The plan's MIDI tracks join their clips in the same step. Returns the new clips.
pub fn place_consolidated(ed: &mut project::edit::Editor, plan: &Consolidate, made: &[(String, String, f64)], stamp: f64) -> Vec<String> {
    let mut ids: Vec<String> = plan.midi.iter().filter_map(|t| ed.join_midi(t, plan.s, plan.e)).collect();
    let tracks: Vec<String> = made.iter().map(|m| m.0.clone()).collect();
    if !tracks.is_empty() { ed.clear_range(&tracks, plan.s, plan.e); }
    for (t, hash, frames) in made {
        let Some(p) = plan.tracks.iter().find(|p| &p.id == t) else { continue };
        ed.add_file(hash, &p.file, *frames, None, true); // committed, so the stamp finds it
        ed.set_file_stamp(hash, stamp, false);
        let id = ed.add_clip(project::edit::NewClip::audio(t, plan.s, hash, *frames, &p.name), false);
        if let Some(c) = p.color { ed.set_clip_look(&[id.clone()], None, Some(Some(c)), None); }
        ids.push(id);
    }
    ed.commit();
    ids
}

#[cfg(test)]
mod tests {
    #[test]
    fn range_lines_read_as_the_web() {
        assert_eq!(super::clock(64.0), "1:04.0");
        assert_eq!(super::clock(8.04), "0:08.0");
        let s = song();
        let whole = super::range_line(&s, "song", None, false, true);
        assert!(whole.starts_with("Bars 1–") && whole.contains(": from bar 1 to the end of the last clip. Loop is off: set a loop to use it."), "{whole}");
        let bars = super::bars_span(&s, 5, 8);
        assert_eq!(super::bars_label(&s, bars), "bars 5–8");
        assert!(super::range_line(&s, "loop", Some(bars), true, true).starts_with("bars 5–8, "));
        assert!(!super::range_line(&s, "bars", Some(bars), true, true).contains("bars"));
    }

    use super::*;

    /// BWF stamps count from the project's start as Pro Tools does: 01:00:00:00 at 29.97 is 3603.6 s from midnight,
    /// and a picture sets the start (its first frame 01:00:01:00 at 24 fps, 3 s into the project: 00:59:58:00).
    #[test]
    fn the_start_in_seconds_follows_the_rate_and_the_picture() {
        let doc = loro::LoroDoc::new();
        let mut e = project::edit::Editor::new(doc, None, "t", project::edit::Env::fixed(0.0));
        assert_eq!(start_seconds(&e.song()), 0.0);
        e.set_start_tc(108_000.0, 29.97, false);
        assert!((start_seconds(&e.song()) - 3603.6).abs() < 1e-9, "{}", start_seconds(&e.song()));
        e.set_start_tc(25.0 * 86_400.0 + 25.0, 25.0, false);
        assert!((start_seconds(&e.song()) - 1.0).abs() < 1e-9, "a day wraps");
        e.add_video_version(&json!({ "id": "v1", "name": "film.mp4", "size": 1, "dur": 120, "w": 1920, "h": 1080, "tc": 86424, "by": "t" }), Some((24.0, false)));
        e.set_video_at(3.0);
        assert!((start_seconds(&e.song()) - 3598.0).abs() < 1e-9, "{}", start_seconds(&e.song()));
    }

    #[test]
    fn consolidate_body() {
        let s = song();
        let ids: Vec<String> = s.tracks.iter().map(|t| t.id.clone()).collect();
        let b = audio_body(&s, "p1", b"ESN1", &[], &[], &|id| ids.iter().position(|t| t == id), &[(ids[0].clone(), "Chords A Consolidated.wav".into())], 0.0, PPQ * 4.0).unwrap();
        assert_eq!(b["to"], json!("audio"));
        assert_eq!(b["format"], json!(1));
        assert_eq!(b["passes"][0]["description"], json!("Chords A Consolidated"));
        assert!(audio_body(&s, "p1", b"", &[], &[], &|_| None, &[(ids[0].clone(), "x.wav".into())], 0.0, PPQ).is_err());
        let d = read_done(&json!({"frames": 96000, "files": [{"key": "t1", "name": "a.wav", "hash": "ab", "peaks": "AAE="}]})).unwrap();
        assert_eq!((d.frames, d.files[0].key.as_str(), d.files[0].hash.as_deref(), d.files[0].peaks.as_deref()), (96000.0, "t1", Some("ab"), Some(&[0u8, 1][..])));
    }

    #[test]
    fn consolidate_on_a_midi_track_joins_its_clips_and_renders_nothing() {
        // #839: Cmd+J over two MIDI clips said "no audio" and did nothing.
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&file, "t").unwrap();
        let t = doc.ed.add_midi_track("Keys", None, None);
        let bar = PPQ * 4.0;
        let a = doc.ed.add_midi_clip(&t, 0.0, bar, None, &[(60, 0.0, PPQ, 100)], None, true).unwrap();
        let b = doc.ed.add_midi_clip(&t, 2.0 * bar, bar, None, &[(62, 0.0, PPQ, 100)], None, true).unwrap();
        let song = doc.ed.song();
        let plan = consolidate_plan(&song, None, &[a, b]).unwrap();
        assert_eq!((plan.tracks.len(), plan.midi.clone()), (0, vec![t.clone()]), "nothing to render, one MIDI track to join");
        let ids = doc.ed.tx("Consolidate", |ed| place_consolidated(ed, &plan, &[], 0.0));
        let after = doc.ed.song();
        let on: Vec<_> = after.clips.iter().filter(|c| c.span.t == t).collect();
        assert_eq!((ids.len(), on.len()), (1, 1));
        assert_eq!(on[0].notes.as_ref().map(|n| n.len()), Some(2));
        let empty = consolidate_plan(&song, Some((8.0 * bar, 9.0 * bar, &[t.clone()])), &[]);
        assert_eq!(empty, Err("There are no clips in the selection to consolidate.".into()));
    }

    #[test]
    fn consolidate_places_one_clip() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&file, "t").unwrap();
        let song = doc.song();
        let t0 = song.clips.iter().find(|c| c.lane.is_none() && !c.midi).unwrap().clone();
        assert!(consolidate_plan(&song, None, &[]).is_err());
        let plan = consolidate_plan(&song, None, &[t0.id.clone()]).unwrap();
        assert_eq!((plan.s, plan.e, plan.tracks.len()), (t0.span.s, t0.end_tick, 1));
        assert_eq!(plan.tracks[0].file, format!("{} Consolidated.wav", t0.name));
        let ids = doc.ed.tx("Consolidate", |ed| place_consolidated(ed, &plan, &[(t0.span.t.clone(), "ab".repeat(32), 96000.0)], 12.5));
        let after = doc.ed.song();
        let on: Vec<_> = after.clips.iter().filter(|c| c.span.t == t0.span.t && c.lane.is_none() && c.span.s < plan.e && c.end_tick > plan.s).collect();
        assert_eq!((ids.len(), on.len(), on[0].id.as_str()), (1, 1, ids[0].as_str()));
        let f = after.files.iter().find(|f| f.hash == "ab".repeat(32)).unwrap();
        assert_eq!((f.name.as_str(), f.stamp), (plan.tracks[0].file.as_str(), Some(12.5)));
    }

    #[test]
    fn loudness_as_shown() {
        let d = read_done(&json!({"files": [], "loudness": {"lufs": -14.25, "truePeak": -1.0, "lra": 6.1, "samplePeak": null}})).unwrap();
        let rows = loudness_rows(&d);
        assert_eq!(rows[0], ("Integrated", "−14.2 LUFS".into()));
        assert_eq!(rows[2].1, "6.1 LU");
        assert_eq!(loudness_rows(&Done { true_peak: Some(1.4), ..d.clone() })[1].1, "+1.4 dBTP");
        assert_eq!(rows[3].1, "–");
    }

    fn song() -> std::rc::Rc<Song> {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        crate::edit::EditDoc::open(&file, "t").unwrap().song()
    }

    #[test]
    fn names_as_the_web() {
        assert_eq!(safe_name("A/B: c.. ", "x"), "A_B_ c");
        let n = stem_names(&[("a".into(), "Bass".into()), ("b".into(), "bass".into()), ("c".into(), "".into())]);
        assert_eq!(n.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["01 Bass.wav", "02 bass 2.wav", "03 Track.wav"]);
        let s = song();
        let mut j = Job { stems: false, range: None, heard: false, format: Format::Int24, rate: 48000, m4a: false, name: String::new(), tracks: vec![], project: String::new(), prints: vec![], tail: 0.0, until_silent: false, gain_db: vec![] };
        assert_eq!(out_name(&s, &j), format!("{} - mix.wav", safe_name(&s.name, "Project")));
        j.stems = true;
        j.rate = 44100;
        assert!(out_name(&s, &j).ends_with("bpm - 44.1k24 - stems"), "{}", out_name(&s, &j));
        j.name = "Final".into();
        assert_eq!(out_name(&s, &j), "Final");
    }

    #[test]
    fn the_body_the_app_takes() {
        let s = song();
        let tracks: Vec<(String, String)> = s.tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        let j = Job { stems: true, range: Some((0.0, PPQ * 4.0)), heard: false, format: Format::Int16, rate: 48000, m4a: false, name: "Take".into(),
            tracks: vec![tracks[1].0.clone()], project: String::new(), prints: vec![(-1, "render:0:m".into())], tail: 480000.0, until_silent: true, gain_db: vec![("mix".into(), -6.0)] };
        let b = run_body(&s, &j, "p1", b"ESN1", &[(0, "ab".into())], &[], &|id| tracks.iter().position(|(t, _)| t == id), &tracks, PPQ * 32.0).unwrap();
        assert_eq!(b["end"], json!(96000.0)); // one bar at 120 BPM
        assert_eq!(b["format"], json!(2));
        assert_eq!(b["folder"], json!("Take"));
        let p = b["passes"].as_array().unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0]["name"], json!("00 Reference Mix.wav"));
        assert_eq!(p[1]["track"], json!(1));
        assert!(p[1]["name"].as_str().unwrap().starts_with("02 "));
        assert_eq!((b["prints"][0][0].clone(), b["tail"].clone(), b["untilSilent"].clone()), (json!(-1), json!(480000.0), json!(true)));
        let none = Job { tracks: vec![], ..j };
        assert!(run_body(&s, &none, "p1", b"", &[], &[], &|_| None, &tracks, PPQ).is_err());
    }

    #[test]
    fn the_body_carries_the_warp_renders_and_mains_fader() {
        let mut s = song();
        let tracks: Vec<(String, String)> = s.tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        let mut main = s.tracks[0].clone();
        main.id = "main".into();
        main.volume_db = -6.0;
        std::rc::Rc::make_mut(&mut s).main = Some(main);
        let j = Job { stems: false, range: None, heard: false, format: Format::Int24, rate: 48000, m4a: false, name: String::new(), tracks: vec![],
            project: String::new(), prints: vec![], tail: 0.0, until_silent: false, gain_db: vec![] };
        let r = vec![applink::msg::RenderSpec { key: "warp:ab:1".into(), blob: "ab".into(), map: vec![0.0, 0.0, 96000.0, 96000.0], mode: 0, transpose: 0.0, formants: false }];
        let idx = |id: &str| tracks.iter().position(|(t, _)| t == id);
        let b = run_body(&s, &j, "p1", b"ESN1", &[(0, "warp:ab:1".into())], &r, &idx, &tracks, PPQ * 4.0).unwrap();
        assert_eq!(b["renders"][0]["key"], json!("warp:ab:1"));
        assert_eq!(b["renders"][0]["map"], json!([0.0, 0.0, 96000.0, 96000.0]));
        assert!((b["master"].as_f64().unwrap() - 0.501187).abs() < 1e-5, "Main at -6 dB: {}", b["master"]);
        let c = sound_body(&s, "p1", b"ESN1", &[], &r, &idx, &tracks[..1], 0.0, PPQ * 4.0, &[], 0.0).unwrap();
        assert_eq!(c["renders"][0]["key"], json!("warp:ab:1"));
    }

    #[test]
    fn a_range_export_with_prints_stops_its_clips_at_the_range_end() {
        let s = song();
        let mut j = Job { stems: false, range: Some((0.0, PPQ * 4.0)), heard: false, format: Format::Int24, rate: 48000, m4a: false, name: String::new(),
            tracks: vec![], project: String::new(), prints: vec![], tail: 480000.0, until_silent: true, gain_db: vec![] };
        assert_eq!(until_frames(&s, &j, true, 48000), Some(96000.0)); // one bar at 120 BPM
        assert_eq!(until_frames(&s, &j, true, 96000), Some(192000.0));
        assert_eq!(until_frames(&s, &j, false, 48000), None, "nothing printed: no tail");
        j.range = None;
        assert_eq!(until_frames(&s, &j, true, 48000), None, "the whole project has nothing after it");
        j.range = Some((0.0, PPQ * 4.0));
        j.tail = 0.0;
        assert_eq!(until_frames(&s, &j, true, 48000), None);
    }

    #[test]
    fn printed_plug_ins_take_the_tempo_where_their_preroll_starts() {
        let mut s = song();
        let m = std::rc::Rc::make_mut(&mut s);
        m.bpm = 120.0;
        m.tempo = None;
        let j = Job { stems: false, range: Some((PPQ * 16.0, PPQ * 20.0)), heard: false, format: Format::Int24, rate: 48000, m4a: false, name: String::new(),
            tracks: vec![], project: String::new(), prints: vec![(-1, "render:0:m".into())], tail: 0.0, until_silent: false, gain_db: vec![] };
        // Bar 5 at 120 BPM is 8 s in; the prints start 2 s before it, 4 beats earlier.
        assert!((tick_at_frames(&s, frames_at(&s, PPQ * 16.0) - PREROLL_FRAMES) - PPQ * 12.0).abs() < 1e-6);
        let b = run_body(&s, &j, "p1", b"ESN1", &[], &[], &|_| None, &[], PPQ * 32.0).unwrap();
        assert_eq!((b["bpm"].clone(), b["start"].clone()), (json!(120.0), json!(384000.0)));
    }

    #[test]
    fn the_tempo_goes_into_the_files_only_when_it_holds() {
        use project::tempo::{SigChange, TempoMap, TempoPoint};
        let mut s = song();
        let m = std::rc::Rc::make_mut(&mut s);
        m.bpm = 120.0;
        m.sig = (4, 4);
        m.tempo = None;
        assert_eq!(acid(&s, 0.0, PPQ * 16.0), json!({"bpm": 120.0, "num": 4, "den": 4}));
        assert_eq!(tempo_note(&s, 0.0, PPQ * 16.0), "Tempo 120 BPM, 4/4, starts on bar 1");
        assert_eq!(tempo_note(&s, PPQ * 6.0, PPQ * 16.0), "Tempo 120 BPM, 4/4, starts in bar 2");
        // A step to 90 at bar 5 and 6/8 from bar 9 (0-based 8).
        let pt = |id: &str, tick: f64, bpm: f64, ramp: bool| TempoPoint { id: id.into(), tick, bpm, ramp };
        let sigs = [SigChange { id: "s".into(), bar: 8.0, n: 6, d: 8 }];
        let m = std::rc::Rc::make_mut(&mut s);
        m.tempo = Some(TempoMap::new(120.0, &[pt("a", PPQ * 16.0, 90.0, false)], 48000.0, (4, 4), &sigs));
        assert_eq!(fixed_tempo(&s, 0.0, PPQ * 16.0), Some((120.0, 4, 4)), "up to the step");
        assert_eq!(fixed_tempo(&s, PPQ * 16.0, PPQ * 32.0), Some((90.0, 4, 4)), "after it, to the new signature");
        assert_eq!(fixed_tempo(&s, PPQ * 8.0, PPQ * 24.0), None, "across the step");
        assert_eq!(fixed_tempo(&s, PPQ * 24.0, PPQ * 40.0), None, "across the signature");
        assert!(acid(&s, PPQ * 8.0, PPQ * 24.0).is_null());
        assert_eq!(tempo_note(&s, PPQ * 8.0, PPQ * 24.0), TEMPO_CHANGES);
        // A ramp from bar 1 to bar 5 (the ramp is on the point it ends at): no one tempo anywhere along it.
        let m = std::rc::Rc::make_mut(&mut s);
        m.tempo = Some(TempoMap::new(100.0, &[pt("b", PPQ * 16.0, 140.0, true)], 48000.0, (4, 4), &[]));
        assert_eq!(fixed_tempo(&s, PPQ * 4.0, PPQ * 8.0), None);
        assert_eq!(fixed_tempo(&s, PPQ * 16.0, PPQ * 20.0), Some((140.0, 4, 4)));
        let j = Job { stems: false, range: Some((PPQ * 16.0, PPQ * 20.0)), heard: false, format: Format::Int24, rate: 48000, m4a: false, name: String::new(),
            tracks: vec![], project: String::new(), prints: vec![], tail: 0.0, until_silent: false, gain_db: vec![] };
        let b = run_body(&s, &j, "p1", b"ESN1", &[], &[], &|_| None, &[], PPQ * 32.0).unwrap();
        assert_eq!((b["acid"]["bpm"].clone(), b["tempoNote"].clone()), (json!(140.0), json!("Tempo 140 BPM, 4/4, starts on bar 5")));
    }

    #[test]
    fn stems_leave_out_what_another_stem_holds() {
        let mut s = song();
        let (a, b) = (s.tracks[0].id.clone(), s.tracks[1].id.clone());
        let m = std::rc::Rc::make_mut(&mut s);
        m.routes = vec![(b.clone(), project::types::Route { to: Some(a.clone()), wanted: Some(a.clone()), problem: None })];
        let ids = |heard| stem_files(&s, heard).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert!(ids(true).contains(&a) && !ids(true).contains(&b), "as heard: b is inside a's stem");
        assert!(ids(false).contains(&a) && ids(false).contains(&b), "for mixing: a has clips of its own");
        std::rc::Rc::make_mut(&mut s).clips.retain(|c| c.span.t != a);
        assert_eq!(stem_skip(&s, &s.tracks[0], false).as_deref(), Some("no clips"), "for mixing: a holds nothing of its own");
    }

    #[test]
    fn muted_and_inactive_tracks_get_no_stem_and_no_print() {
        let mut s = song();
        let (a, b) = (s.tracks[0].id.clone(), s.tracks[1].id.clone());
        let m = std::rc::Rc::make_mut(&mut s);
        m.tracks[0].mute = true;
        m.tracks[1].off = true;
        for t in m.tracks.iter_mut() { t.fx = vec![project::types::FxSlot { key: "s1".into(), plugin: "AU:x".into(), name: "X".into(), ..Default::default() }]; }
        for heard in [true, false] {
            let ids: Vec<String> = stem_files(&s, heard).into_iter().map(|(id, _)| id).collect();
            assert!(!ids.contains(&a) && !ids.contains(&b), "heard {heard}: the muted and the inactive track get no file");
        }
        assert_eq!(stem_skip(&s, &s.tracks[0], true).as_deref(), Some("muted"));
        assert_eq!(stem_skip(&s, &s.tracks[1], true).as_deref(), Some("inactive"));
        assert!(no_stem(&s, &s.tracks[0]) && no_stem(&s, &s.tracks[1]) && !no_stem(&s, &s.tracks[2]));
        // Picked anyway (a saved pick from before the mute): the export leaves them out, and with nothing else picked says so.
        let j = Job { stems: true, range: None, heard: true, format: Format::Int24, rate: 48000, m4a: false, name: String::new(),
            tracks: vec![a.clone(), b.clone()], project: String::new(), prints: vec![], tail: 0.0, until_silent: false, gain_db: vec![] };
        let idx = |id: &str| s.tracks.iter().position(|t| t.id == id);
        assert_eq!(run_body(&s, &j, "p1", b"ESN1", &[], &[], &idx, &stem_tracks(&s), song_end_tick(&s)).unwrap_err(), "Pick at least one track.");
        // A track inside a muted group gets no stem either, for mixing too.
        let m = std::rc::Rc::make_mut(&mut s);
        m.tracks[1].off = false;
        m.tracks[1].group = true;
        let c = m.tracks.len() - 1;
        m.tracks[c].parent = Some(b.clone());
        let child = m.tracks[c].id.clone();
        std::rc::Rc::make_mut(&mut s).tracks[1].mute = true;
        assert_eq!(stem_skip(&s, &s.tracks[c], false).as_deref(), Some(format!("in {}, which is muted", s.tracks[1].name).as_str()));
        assert!(!stem_files(&s, false).iter().any(|(id, _)| id == &child));
        assert!(!export_print_tracks(&s).contains(&child), "no sends: not printed");
        std::rc::Rc::make_mut(&mut s).tracks[c].sends.insert("r1".into(), (-6.0, false));
        assert!(export_print_tracks(&s).contains(&child), "a send still reaches its return");
        std::rc::Rc::make_mut(&mut s).tracks[1].off = true;
        std::rc::Rc::make_mut(&mut s).tracks[1].mute = false;
        // Their plug-ins aren't printed: the mix doesn't hear them.
        let printed = export_print_tracks(&s);
        assert!(!printed.contains(&a) && !printed.contains(&b), "{printed:?}");
        assert!(crate::chains::print_tracks(&s).contains(&a), "Commit Track still prints a muted track");
    }

    #[test]
    fn consolidated_files_differ_on_a_mac_disk() {
        let mut s = song();
        let m = std::rc::Rc::make_mut(&mut s);
        let (a, b) = (m.tracks[0].id.clone(), m.tracks[1].id.clone());
        for c in m.clips.iter_mut() {
            let c = std::sync::Arc::make_mut(c);
            if c.span.t == a { c.name = "Bass".into() } else if c.span.t == b { c.name = "bass/DI".into() }
        }
        let e = song_end_tick(&s);
        let plan = consolidate_plan(&s, Some((0.0, e, &[a, b])), &[]).unwrap();
        let files: Vec<_> = plan.tracks.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["Bass Consolidated.wav", "bass_DI Consolidated.wav"]);
        let m = std::rc::Rc::make_mut(&mut s);
        for c in m.clips.iter_mut() { let c = std::sync::Arc::make_mut(c); if c.name == "bass/DI" { c.name = "bass".into() } }
        let plan = consolidate_plan(&s, Some((0.0, e, &[s.tracks[0].id.clone(), s.tracks[1].id.clone()])), &[]).unwrap();
        let files: Vec<_> = plan.tracks.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["Bass Consolidated.wav", "bass 2 Consolidated.wav"]);
    }

    #[test]
    fn quit_lists_what_runs() {
        assert!(busy_words(false, false, false, &[]).is_empty());
        assert_eq!(busy_words(true, false, true, &[]), ["Playback", "An export"]);
        assert_eq!(busy_words(true, true, true, &[]), ["Playback", "Recording", "An export"]);
        assert_eq!(busy_words(false, false, false, &["Commit Track", "Commit Track", "Update Kit"]), ["Commit Track", "Update Kit"]);
    }

    #[test]
    fn a_refused_export_says_the_apps_own_line() {
        let e = applink::Error::App { code: "preflight".into(), message: "Not enough room on the disk: it needs about 1.2 GB, 340 MB is free.".into() };
        assert_eq!(refusal(&e), "Not enough room on the disk: it needs about 1.2 GB, 340 MB is free.");
        assert_eq!(refusal(&applink::Error::Closed), "Togeda couldn't export: the app closed the connection.");
    }

    #[test]
    fn done_words() {
        let d = read_done(&json!({"t":"exportDone","job":3,"dir":"/x/Bounced Files/Song - stems","files":[{"name":"a.wav","token":"ab","overs":2,"peakDb":0.4},{"name":"b.wav","token":"cd","overs":0,"peakDb":-3}]})).unwrap();
        assert_eq!(done_line(&d, true), "2 files in Bounced Files › Song - stems. 1 file clips above 0 dB.");
        assert_eq!(read_done(&json!({"error":"cancelled"})), Err("cancelled".into()));
        let v = read_done(&json!({"files": [], "video": {"name": "Ep 3 - Cut.mp4", "token": "t9", "size": 5}})).unwrap();
        assert_eq!(v.video, Some(("Ep 3 - Cut.mp4".into(), "t9".into())));
        assert_eq!(v.video_size, 5.0);
        assert_eq!(done_line(&v, false), "Ep 3 - Cut.mp4 in Bounced Files.");
        let hot = read_done(&json!({"files": [], "video": {"name": "Ep 3 - Cut.mp4", "token": "t9", "overs": 12}})).unwrap();
        assert_eq!(done_line(&hot, false), "Ep 3 - Cut.mp4 in Bounced Files. 1 file clips above 0 dB.");
        assert_eq!(done_line(&v, false), "Ep 3 - Cut.mp4 in Bounced Files.");
        let no_m4a = Done { m4a_error: Some("encoder busy".into()), ..v.clone() };
        assert_eq!(done_line(&no_m4a, false), "Ep 3 - Cut.mp4 in Bounced Files. The M4A copy couldn't be made: encoder busy.");
        let gear = Done { gear_left_out: vec!["Bass".into()], ..v.clone() };
        assert!(done_line(&gear, false).ends_with("not yet in the app): Bass."));
    }

    /// #905: the save panel's pick is where an export ends up: a mix and its M4A copy under the picked name (the
    /// extension added when it was left off), a stems folder as a whole, something already there to the Trash; the
    /// line names the new place.
    #[test]
    fn an_export_goes_where_the_panel_picked() {
        let dir = tempfile::tempdir().unwrap();
        let bounced = dir.path().join("Song").join("Bounced Files");
        std::fs::create_dir_all(&bounced).unwrap();
        std::fs::write(bounced.join("Song.wav"), b"mix").unwrap();
        std::fs::write(bounced.join("Song.m4a"), b"aac").unwrap();
        let out = dir.path().join("Desktop");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("Final.wav"), b"old").unwrap();
        let to = export_target(&out.join("Final"), "wav");
        assert_eq!(to, out.join("Final.wav"), "the extension it was left without");
        assert_eq!(export_target(&out.join("Final.WAV"), "wav"), out.join("Final.WAV"));
        assert_eq!(export_target(&out.join("Song v2"), ""), out.join("Song v2"), "a stems folder as typed");
        let mut d = read_done(&json!({"dir": bounced.display().to_string(), "m4a": {"token": "m", "name": "Song.m4a"},
            "files": [{"name": "Song.wav", "token": "z", "key": "mix"}]})).unwrap();
        place_done(&mut d, false, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"mix", "the mix is there, the old one replaced");
        assert_eq!(std::fs::read(out.join("Final.m4a")).unwrap(), b"aac", "its M4A copy beside it");
        assert!(!bounced.join("Song.wav").exists() && !bounced.join("Song.m4a").exists(), "moved, not copied");
        assert!(out.join(".Trash").exists(), "the old one went to the Trash");
        assert_eq!(done_line(&d, false), "Final.wav in Desktop.");
        // Stems: the folder as a whole.
        let stems = bounced.join("Song - stems");
        std::fs::create_dir_all(&stems).unwrap();
        std::fs::write(stems.join("01 Bass.wav"), b"b").unwrap();
        let mut d = read_done(&json!({"dir": stems.display().to_string(), "files": [{"name": "01 Bass.wav", "token": "b"}]})).unwrap();
        place_done(&mut d, true, &out.join("Song")).unwrap();
        assert!(out.join("Song").join("01 Bass.wav").exists() && !stems.exists());
        assert_eq!(done_line(&d, true), "1 files in Desktop › Song.");
        // Where it is already: nothing moves.
        place(&out.join("Final.wav"), &out.join("Final.wav")).unwrap();
        assert!(out.join("Final.wav").exists());
    }

    #[test]
    fn the_clip_question_and_turn_down() {
        let d = read_done(&json!({"t":"exportDone","dir":"/x/Bounced Files/Song - stems","m4a":{"token":"mm","name":"m.m4a"},"files":[
            {"name":"00 Reference Mix.wav","token":"ab","key":"mix","overs":1234,"peakDb":0.43},
            {"name":"01 Bass.wav","token":"cd","key":"t1","overs":0,"peakDb":-3}]})).unwrap();
        let (title, lines, _) = clip_question(&d, Format::Int24).unwrap();
        assert_eq!(title, "1 file would clip in 24-bit");
        assert_eq!(lines, ["00 Reference Mix.wav peaks at +0.4 dBFS (1,234 samples over)"]);
        assert!(clip_question(&d, Format::Float32).is_none(), "a float file keeps its overs");
        // 0.43 + 0.1 → 0.6 dB down; a second pass adds to the first.
        assert_eq!(turned_down(&[], &d), [("mix".to_string(), -0.6)]);
        assert_eq!(turned_down(&[("mix".into(), -0.6)], &d), [("mix".to_string(), -1.2)]);
        assert_eq!(tokens(&d), ["ab", "cd", "mm"]);
        assert_eq!(mix_path(&d).unwrap(), std::path::Path::new("/x/Bounced Files/Song - stems/00 Reference Mix.wav"));
        assert_eq!(stems_folder(&d).as_deref(), Some("Song - stems"));
        let mix = read_done(&json!({"dir":"/x/Bounced Files","files":[{"name":"Song - mix.wav","token":"z","key":"mix"}]})).unwrap();
        assert_eq!(stems_folder(&mix), None);
        assert!(clip_question(&mix, Format::Int16).is_none());
    }
}
