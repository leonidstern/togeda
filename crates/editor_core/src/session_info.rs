//! Session info.txt, written beside a stems export (web arrange/export.ts `sessionInfo`): the project, its Notes, the
//! format, the reference mix's loudness, each stem with its fader, pan and peak, routing, plug-ins, sends, sections,
//! open comments and the warnings (clipped files, quick copies). CRLF lines, as the web writes it. Draws nothing.
use crate::export::{Done, Format, Job, Made};
use project::tempo::ticks_per_bar;
use project::Song;
use std::collections::HashSet;

/// What the file says that the editor knows (the web's ExportContext).
pub struct Context<'a> {
    pub song: &'a Song,
    pub project: &'a str,
    /// The saved version being exported, as (name, ms), else the current state.
    pub version: Option<(&'a str, f64)>,
    pub user: &'a str,
    /// Now, in ms since 1970.
    pub now_ms: f64,
    /// Tracks whose plug-ins were printed (snapshot index known), for stereo and mono.
    pub printed: &'a HashSet<String>,
    /// Names of the files that played from quick copies when the export ran ("go ahead With Quick Copies").
    pub quick: &'a [String],
    /// The Engine Rate the export played at (Audio › Engine Rate, `Live::rate`).
    pub engine_rate: u32,
}

/// `1970-01-01 00:00 UTC` of a time in ms.
pub fn stamp(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

pub fn fmt_db(v: f64, unit: &str) -> String {
    if v.is_finite() { format!("{}{:.1} {unit}", if v > 0.0 { "+" } else { "" }, v).replace('-', "−") } else { format!("−∞ {unit}") }
}
fn clock(seconds: f64) -> String {
    let m = (seconds / 60.0).floor();
    format!("{}:{:0>6}", m as i64, format!("{:.3}", seconds - m * 60.0))
}
fn fmt_pan(p: f64) -> String {
    if p.abs() < 0.005 { "C".into() } else { format!("{}{}", if p < 0.0 { "L" } else { "R" }, (p.abs() * 100.0).round() as i64) }
}
fn khz(rate: f64) -> String { if rate % 1000.0 == 0.0 { format!("{}", rate / 1000.0) } else { format!("{:.1}", rate / 1000.0) } }
fn letter(i: usize) -> String { ((b'A' + (i % 26) as u8) as char).to_string() }

/// A stem is mono for mixing when its audio is all mono and nothing is printed on it (the sheet's and the app's rule).
/// A clip's `ch` is the one channel of its file it plays (so mono); with none it plays the file's own channels, which
/// `channels` says by hash when known (unknown counts as stereo).
pub fn stem_mono(song: &Song, id: &str, for_mixing: bool, printed: bool, channels: &dyn Fn(&str) -> Option<u32>) -> bool {
    if !for_mixing || printed { return false; }
    let mut any = false;
    song.clips.iter().filter(|c| c.span.t == id && !c.midi).all(|c| {
        any = true;
        c.ch.is_some() || c.blob.as_deref().and_then(channels) == Some(1)
    }) && any
}

/// The tracks and returns, in the project's order, as the web's `allTracks`.
fn all_tracks(song: &Song) -> Vec<&project::types::Track> {
    song.tracks.iter().chain(song.returns.iter()).filter(|t| !t.vca && !t.off).collect()
}

/// Names of tracks (and returns) with plug-ins, Main first as "Main" when it has some (the web's withPlugins).
fn with_plugins(song: &Song) -> Vec<String> {
    let mut out = vec![];
    for t in all_tracks(song).into_iter().chain(song.main.iter()) {
        if t.fx.is_empty() { continue; }
        let names: Vec<String> = t.fx.iter().map(|s| format!("{}{}", s.name, if s.bypass { " (off)" } else { "" })).collect();
        let who = if Some(&t.id) == song.main.as_ref().map(|m| &m.id) { "Main".to_string() } else { t.name.clone() };
        out.push(format!("{who}: {}", names.join(", ")));
    }
    out
}

/// The text of Session info.txt for an export that ended as `done`.
pub fn session_info(cx: &Context, job: &Job, done: &Done) -> String {
    let song = cx.song;
    // The stems' names as run_body gave them (the mode's tracks, numbered).
    let names: std::collections::HashMap<String, String> = crate::export::stem_names(&crate::export::stem_tracks(song)).into_iter().collect();
    let by_key: std::collections::HashMap<&str, &Made> = done.files.iter().map(|f| (f.key.as_str(), f)).collect();
    let map = song.tempo.as_ref();
    let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
    let tick_time = |t: f64| map.map_or(t / project::PPQ * 60.0 / song.bpm.max(1.0), |m| m.frame_at(t) / rate);
    let bar_of = |t: f64| map.map_or(t / ticks_per_bar(song.sig.0, song.sig.1), |m| m.bar_at(t));
    let (num, den) = map.map_or(song.sig, |m| m.sig_at(0.0));
    let key = song.meta_extra.get("key").and_then(|v| v.as_str()).filter(|k| !k.is_empty()).unwrap_or("not set").to_string();
    let mut l: Vec<String> = vec![];
    let h = |l: &mut Vec<String>, title: &str| { l.push(String::new()); l.push(title.into()); l.push("-".repeat(title.chars().count())); };
    let row = |l: &mut Vec<String>, k: &str, v: String| l.push(format!("{:<14}{v}", format!("{k}:")));

    l.push("Session info".into());
    l.push("============".into());
    row(&mut l, "Project", cx.project.into());
    row(&mut l, "Version", cx.version.map_or("current state (not a saved version)".into(), |(n, at)| format!("{n} ({})", stamp(at))));
    row(&mut l, "Exported", format!("{} by {}", stamp(cx.now_ms), cx.user));
    if !song.notes.trim().is_empty() {
        h(&mut l, "Notes");
        l.extend(song.notes.trim().lines().map(String::from));
    }

    h(&mut l, "Format");
    let steady = map.is_none_or(|m| m.steady() && m.sigs.is_empty());
    let bpm = (song.bpm * 100.0).round() / 100.0;
    row(&mut l, "Tempo", format!("{bpm} BPM, {num}/{den}{}", if steady { "" } else { " at the start; changes below" }));
    row(&mut l, "Key", key);
    let er = if cx.engine_rate > 0 { cx.engine_rate } else { 48000 };
    row(&mut l, "Sample rate", if job.rate != er {
        format!("{} kHz, resampled from the {} kHz Engine Rate (linear-phase low-pass, flat to 20 kHz, no delay)", khz(job.rate as f64), khz(er as f64))
    } else { format!("{} kHz, the Engine Rate, no resampling", khz(er as f64)) });
    row(&mut l, "Bit depth", match job.format {
        Format::Int24 => "24-bit integer WAV, no dither",
        Format::Int16 => "16-bit integer WAV, triangular (TPDF) dither, no noise shaping",
        Format::Float32 => "32-bit float WAV",
    }.into());
    row(&mut l, "Processing", format!("Togeda adds none: no limiter, no normalizing{}", if job.format == Format::Int16 { "; dither only for 16-bit" } else { ", no dither" }));
    row(&mut l, "Stem mode", if job.heard { "As heard (post-fader, post-pan, Main fader, stereo)" } else { "For mixing (pre-fader, pre-pan, unity gain)" }.into());
    row(&mut l, "Pan law", "balance (0 dB at center; the far side fades out; applies to as-heard stems and the mix)".into());
    match job.range {
        Some((s, _)) => row(&mut l, "Start", format!("bar {} of the project (the range exported), from {}, for every file", (bar_of(s) + 1e-9).floor() as i64 + 1, clock(tick_time(s)))),
        None => row(&mut l, "Start", "bar 1 (0:00.000) for every file".into()),
    }
    // The app counts the files' frames at their own rate.
    let file_rate = if job.rate > 0 { job.rate as f64 } else { 48000.0 };
    row(&mut l, "Length", format!("{} ({} samples at {} kHz) for every file", clock(done.frames / file_rate), crate::export::thousands(done.frames.round() as i64), khz(file_rate)));
    // `job` is the one asked for: its prints are filled in only while the app renders, so the shell's `printed` set says.
    let any_printed = !cx.printed.is_empty();
    // The tail the files have (`exportDone` tail: Until Silent cuts it where the prints fall silent).
    row(&mut l, "Tail", if !any_printed || done.tail <= 0.0 { "none: every file stops at the end".into() }
        else { format!("{:.1} s after the end, where the printed plug-ins ring out, in every file", done.tail / 48000.0) });

    h(&mut l, "Reference mix (00 Reference Mix.wav)");
    l.push("Shared mute is respected, everyone's solo is ignored.".into());
    let nan = f64::NEG_INFINITY;
    row(&mut l, "Integrated", fmt_db(done.lufs.unwrap_or(nan), "LUFS"));
    row(&mut l, "True peak", fmt_db(done.true_peak.unwrap_or(nan), "dBTP"));
    row(&mut l, "Range (LRA)", format!("{:.1} LU", done.lra.unwrap_or(0.0)));
    row(&mut l, "Sample peak", fmt_db(done.sample_peak.unwrap_or(nan), "dBFS"));
    if done.m4a.is_some() { l.push("00 Reference Mix.m4a is the same mix as AAC at 256 kbps, for listening only.".into()); }

    h(&mut l, "Tracks");
    let tracks = all_tracks(song);
    let width = tracks.iter().filter_map(|t| names.get(&t.id)).map(|n| n.chars().count()).max().unwrap_or(0).max(4);
    l.push(format!("{:<width$}  {:<6}  {:>9}  {:<4}  {:<9}  Peak", "File", "Ch", "Fader", "Pan", "Status"));
    for t in &tracks {
        let f = by_key.get(t.id.as_str());
        let skip = if job.stems && !job.tracks.contains(&t.id) { Some("left out") } else { None };
        let why = crate::export::silenced_by(song, t).map(|g| format!("in {}, which is {}", g.name, if g.mute { "muted" } else { "inactive" }));
        let status = [t.mute.then_some("muted"), t.off.then_some("inactive"), if f.is_some() || t.mute || t.off { None } else { Some(why.as_deref().or(skip).unwrap_or("left out")) }].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let status = if status.is_empty() { "-".to_string() } else { status };
        // What the app wrote (export.ts: the file's own channels), else the rule.
        let ch = match f {
            Some(f) if f.channels > 0 => if f.channels == 1 { "mono" } else { "stereo" },
            Some(_) => if job.heard || cx.printed.contains(&t.id) || !stem_mono(song, &t.id, true, false, &|_| None) { "stereo" } else { "mono" },
            None => "-",
        };
        let file = f.map_or_else(|| names.get(&t.id).cloned().unwrap_or_default(), |f| f.name.clone());
        let peak = f.and_then(|f| f.peak_db).map_or("-".to_string(), |p| fmt_db(p, "dBFS"));
        l.push(format!("{file:<width$}  {ch:<6}  {:>9}  {:<4}  {status:<9}  {peak}", fmt_db(t.volume_db, "dB"), fmt_pan(t.pan)));
    }
    l.push(format!("Main fader: {}{}", fmt_db(song.main.as_ref().map_or(0.0, |m| m.volume_db), "dB"), if job.heard { "" } else { " (in the reference mix only)" }));
    let routes: Vec<_> = song.routes.iter().filter(|(_, r)| r.to.is_some()).collect();
    if !routes.is_empty() {
        h(&mut l, "Routing");
        l.push(if job.heard { "These tracks play into another track; that track's stem includes them, so the stems add up to the mix." }
            else { "These tracks play into another track in the mix. Their stems are their own clips only." }.into());
        for (id, r) in routes {
            let n = |i: &str| names.get(i).cloned().unwrap_or_else(|| i.to_string());
            l.push(format!("{} -> {}", n(id), n(r.to.as_deref().unwrap_or(""))));
        }
    }
    let fx = with_plugins(song);
    if !fx.is_empty() {
        h(&mut l, "Plug-ins");
        if !any_printed {
            l.push("Left out at export. These play through plug-ins in Togeda but export without them:".into());
        } else {
            l.push("Printed through the Togeda app, as they play in Togeda:".into());
        }
        l.extend(fx.iter().cloned());
        if any_printed && fx.iter().any(|n| n.starts_with("Main:")) { l.push("Main's plug-ins are in the reference mix only; the stems leave them out.".into()); }
    }
    if !song.returns.is_empty() {
        h(&mut l, "Sends and returns");
        l.push(format!("A track's stem leaves out its sends. A return's stem is everything sent to it, through the return.{}", if job.heard { "" } else { " For mixing: return fader and pan at unity." }));
        for t in &song.tracks {
            let sends: Vec<String> = song.returns.iter().enumerate().filter_map(|(i, r)| {
                let s = t.sends.get(&r.id)?;
                (s.0 > -60.0).then(|| format!("{} {} {}", letter(i), fmt_db(s.0, "dB"), if s.1 { "pre" } else { "post" }))
            }).collect();
            if !sends.is_empty() { l.push(format!("{}: {}", names.get(&t.id).cloned().unwrap_or_else(|| t.name.clone()), sends.join(", "))); }
        }
    }

    h(&mut l, "Sections");
    if song.markers.is_empty() { l.push("None.".into()); }
    for m in &song.markers { l.push(format!("Bar {:<5} {}  {}", (bar_of(m.tick) + 1e-9).floor() as i64 + 1, clock(tick_time(m.tick)), m.name)); }
    if !steady {
        h(&mut l, "Tempo and signature changes");
        if let Some(m) = map {
            let mut rows: Vec<(f64, String)> = vec![];
            for p in &m.points {
                rows.push((p.tick, format!("Bar {:<9} {}  {} BPM{}", (bar_of(p.tick) + 1e-9).floor() as i64 + 1, clock(tick_time(p.tick)), (p.bpm * 100.0).round() / 100.0, if p.ramp { " (ramp from the point before)" } else { "" })));
            }
            for (bar, tick, n, d) in m.sig_starts().into_iter().skip(1) {
                rows.push((tick, format!("Bar {:<9} {}  {n}/{d}", bar.floor() as i64 + 1, clock(tick_time(tick)))));
            }
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            l.extend(rows.into_iter().map(|r| r.1));
        }
    }

    h(&mut l, "Open comments");
    let open: Vec<_> = song.comments.iter().filter(|c| c.resolved.as_ref().is_none_or(|v| v.is_null() || v == &serde_json::Value::Bool(false))).collect();
    if open.is_empty() { l.push("None.".into()); }
    for c in open {
        let tick = ["tick", "t", "s", "at"].iter().find_map(|k| c.anchor.get(*k).and_then(|v| v.as_f64())).unwrap_or(0.0);
        l.push(format!("Bar {:<5} {}  {}: {}", (bar_of(tick) + 1e-9).floor() as i64 + 1, clock(tick_time(tick)), c.author, c.body.split_whitespace().collect::<Vec<_>>().join(" ")));
    }

    h(&mut l, "Warnings");
    let mut warn: Vec<String> = vec![];
    for f in &done.files {
        if f.overs > 0.0 {
            let n = group(f.overs as i64);
            if job.format != Format::Float32 {
                warn.push(format!("{}: CLIPPED, {n} samples at full scale (peak {} before clipping).", f.name, fmt_db(f.peak_db.unwrap_or(0.0), "dBFS")));
            } else {
                warn.push(format!("{}: {n} samples above 0 dBFS, kept in the float file.", f.name));
            }
        }
    }
    if job.m4a { if let Some(e) = &done.m4a_error { warn.push(format!("The AAC copy of the reference mix couldn't be made: {e}")); } }
    for n in cx.quick { warn.push(format!("Quick copy, not the original: {n} (Opus, 80 kbps a channel), exported before its original was here.")); }
    if warn.is_empty() { l.push("None.".into()); } else { l.extend(warn); }
    l.join("\r\n") + "\r\n"
}

/// 1,234,567
fn group(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { out.push(','); } out.push(c); }
    if n < 0 { format!("-{out}") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> std::rc::Rc<Song> {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        crate::edit::EditDoc::open(&file, "t").unwrap().song()
    }

    #[test]
    fn dates_and_numbers() {
        assert_eq!(stamp(0.0), "1970-01-01 00:00 UTC");
        assert_eq!(stamp(1_700_000_000_000.0), "2023-11-14 22:13 UTC");
        assert_eq!(fmt_db(-3.04, "dB"), "−3.0 dB");
        assert_eq!(fmt_db(0.4, "dBFS"), "+0.4 dBFS");
        assert_eq!(fmt_db(f64::NEG_INFINITY, "LUFS"), "−∞ LUFS");
        assert_eq!(clock(75.5), "1:15.500");
        assert_eq!(fmt_pan(-0.5), "L50");
        assert_eq!(group(1234567), "1,234,567");
    }

    #[test]
    fn the_file_carries_notes_and_quick_copies() {
        let mut song = (*fixture()).clone();
        song.notes = "Bass is DI.\nKeep the intro dry.".into();
        let first = song.tracks[0].clone();
        let job = Job { gain_db: vec![], stems: true, range: None, heard: false, format: Format::Int16, rate: 44100, m4a: true, name: String::new(),
            tracks: vec![first.id.clone()], project: "Demo".into(), prints: vec![], tail: 0.0, until_silent: false };
        let done = Done { frames: 88200.0, lufs: Some(-14.0), true_peak: Some(-1.0), lra: Some(6.0), sample_peak: Some(-2.0),
            files: vec![Made { name: "01 A.wav".into(), token: "t".into(), peak_db: Some(0.5), overs: 1200.0, key: first.id.clone(), hash: None, peaks: None, path: None, channels: 1 }], ..Done::default() };
        let printed = HashSet::new();
        let quick = vec!["Pad.wav".to_string()];
        let text = session_info(&Context { song: &song, project: "Demo", version: None, user: "Leo", now_ms: 0.0, printed: &printed, quick: &quick, engine_rate: 48000 }, &job, &done);
        assert!(text.starts_with("Session info\r\n============\r\n"));
        assert!(text.contains("Project:      Demo\r\n"));
        assert!(text.contains("\r\nNotes\r\n-----\r\nBass is DI.\r\nKeep the intro dry.\r\n"));
        assert!(text.contains("Exported:     1970-01-01 00:00 UTC by Leo"));
        assert!(text.contains("16-bit integer WAV, triangular (TPDF) dither"));
        assert!(text.contains("44.1 kHz, resampled from the 48 kHz Engine Rate"));
        assert!(text.contains("0:02.000 (88,200 samples at 44.1 kHz)"), "the app's frames are at the file's rate");
        assert!(text.contains("Integrated:   −14.0 LUFS"));
        assert!(text.contains("01 A.wav: CLIPPED, 1,200 samples at full scale (peak +0.5 dBFS before clipping)."));
        assert!(text.contains("Quick copy, not the original: Pad.wav (Opus, 80 kbps a channel), exported before its original was here.\r\n"));
        assert!(text.ends_with("\r\n") && !text.contains("\n\n\r"));
        let _ = json!(null);
    }

    #[test]
    fn the_m4a_line_follows_what_was_made_and_printing_follows_the_shell() {
        let song = fixture();
        let job = Job { gain_db: vec![], stems: true, range: None, heard: true, format: Format::Int24, rate: 48000, m4a: true, name: String::new(),
            tracks: vec![], project: "Demo".into(), prints: vec![], tail: 4800.0, until_silent: false };
        let none = HashSet::new();
        let failed = Done { m4a_error: Some("encoder busy".into()), ..Done::default() };
        let t = session_info(&Context { song: &song, project: "Demo", version: None, user: "Leo", now_ms: 0.0, printed: &none, quick: &[], engine_rate: 48000 }, &job, &failed);
        assert!(!t.contains("Reference Mix.m4a"));
        assert!(t.contains("The AAC copy of the reference mix couldn't be made: encoder busy"));
        assert!(t.contains("Tail:         none"));
        let ok = Done { m4a: Some("tok".into()), tail: 4800.0, ..Done::default() };
        let printed: HashSet<String> = ["x".to_string()].into();
        let t = session_info(&Context { song: &song, project: "Demo", version: None, user: "Leo", now_ms: 0.0, printed: &printed, quick: &[], engine_rate: 48000 }, &job, &ok);
        assert!(t.contains("00 Reference Mix.m4a is the same mix as AAC"));
        assert!(t.contains("0.1 s after the end"), "the tail the app reports");
    }

    #[test]
    fn no_notes_no_quick_says_none() {
        let song = fixture();
        let job = Job { gain_db: vec![], stems: true, range: None, heard: true, format: Format::Int24, rate: 48000, m4a: false, name: String::new(),
            tracks: vec![], project: "Demo".into(), prints: vec![], tail: 0.0, until_silent: false };
        let printed = HashSet::new();
        let text = session_info(&Context { song: &song, project: "Demo", version: Some(("Mix 2", 0.0)), user: "Leo", now_ms: 0.0, printed: &printed, quick: &[], engine_rate: 48000 }, &job, &Done::default());
        assert!(!text.contains("\r\nNotes\r\n"));
        assert!(text.contains("Version:      Mix 2 (1970-01-01 00:00 UTC)"));
        assert!(text.ends_with("Warnings\r\n--------\r\nNone.\r\n"));
    }
}
