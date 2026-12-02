//! "Session info.txt" beside a stems export (web arrange/export.ts sessionInfo): what was exported and how, the
//! project's Notes, the reference mix's loudness, each track's fader, pan and peak, the plug-ins, the sections and
//! any warnings, for whoever mixes the stems next. Plain text, CRLF lines. Nothing here draws.
use crate::export::{frames_at, stem_names, Done, Format, Job};
use project::{Song, PPQ};

fn db(v: f64, unit: &str) -> String {
    if v.is_finite() { format!("{}{:.1} {unit}", if v > 0.0 { "+" } else { "" }, v).replace('-', "\u{2212}") } else { format!("\u{2212}\u{221e} {unit}") }
}
fn clock(seconds: f64) -> String {
    let m = (seconds / 60.0).floor();
    format!("{}:{:06.3}", m as i64, seconds - m * 60.0)
}
fn pan(p: f64) -> String {
    if p.abs() < 0.005 { "C".into() } else { format!("{}{}", if p < 0.0 { "L" } else { "R" }, (p.abs() * 100.0).round() as i64) }
}
fn khz(rate: u32) -> String { if rate.is_multiple_of(1000) { (rate / 1000).to_string() } else { format!("{:.1}", rate as f64 / 1000.0) } }
/// "2026-12-02 14:05 UTC" from a Unix time in ms.
pub fn stamp(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let (y, doy) = (yoe + era * 400, doe - (365 * yoe + yoe / 4 - yoe / 100));
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC", y + i64::from(m <= 2), m, d, rem / 3600, rem % 3600 / 60)
}

/// The names of the tracks (and Main) whose plug-ins are in the print, as the Export sheet lists them.
fn with_plugins(song: &Song) -> Vec<String> {
    let live = |t: &project::types::Track| t.fx.iter().any(|s| !s.bypass);
    let mut v: Vec<String> = song.tracks.iter().chain(song.returns.iter()).filter(|t| live(t)).map(|t| t.name.clone()).collect();
    if song.main.as_ref().is_some_and(live) { v.push("Main".into()); }
    v
}

/// The text. `notes` is the project's Notes, `user` who exported, `now` the time in ms; `done` is what the app wrote.
pub fn session_info(song: &Song, job: &Job, done: &Done, project: &str, user: &str, now: f64) -> String {
    let mut l: Vec<String> = vec![];
    let head = |l: &mut Vec<String>, t: &str| { l.push(String::new()); l.push(t.to_string()); l.push("-".repeat(t.chars().count())); };
    let row = |l: &mut Vec<String>, k: &str, v: String| l.push(format!("{:<14}{v}", format!("{k}:")));
    l.push("Session info".into());
    l.push("============".into());
    row(&mut l, "Project", project.to_string());
    row(&mut l, "Exported", format!("{} by {user}", stamp(now)));
    if !song.notes.trim().is_empty() {
        head(&mut l, "Notes");
        l.extend(song.notes.trim().lines().map(str::to_string));
    }
    head(&mut l, "Format");
    let (num, den) = song.tempo.as_ref().map_or(song.sig, |m| m.sig_at(0.0));
    let steady = song.tempo_points.len() <= 1 && song.sig_changes.is_empty();
    row(&mut l, "Tempo", format!("{} BPM, {num}/{den}{}", (song.bpm * 100.0).round() / 100.0, if steady { "" } else { " at the start; changes below" }));
    row(&mut l, "Sample rate", if job.rate != 48000 {
        format!("{} kHz, resampled from Togeda's 48 kHz (linear-phase low-pass, flat to 20 kHz, no delay)", khz(job.rate))
    } else { "48 kHz, project rate, no resampling".into() });
    row(&mut l, "Bit depth", match job.format {
        Format::Int24 => "24-bit integer WAV, no dither".into(),
        Format::Int16 => "16-bit integer WAV, triangular (TPDF) dither, no noise shaping".into(),
        Format::Float32 => "32-bit float WAV".into(),
    });
    row(&mut l, "Processing", format!("Togeda adds none: no limiter, no normalizing{}", if job.format == Format::Int16 { "; dither only for 16-bit" } else { ", no dither" }));
    row(&mut l, "Stem mode", if job.heard { "As heard (post-fader, post-pan, Main fader, stereo)".into() } else { "For mixing (pre-fader, pre-pan, unity gain)".into() });
    row(&mut l, "Pan law", "balance (0 dB at center; the far side fades out; applies to as-heard stems and the mix)".into());
    let bar = |tick: f64| song.tempo.as_ref().map_or(tick / PPQ / (song.sig.0.max(1) as f64), |m| m.bar_at(tick)).floor() as i64 + 1;
    row(&mut l, "Start", match job.range {
        Some((s, e)) => format!("bars {}\u{2013}{} of the project, from {}, for every file", bar(s), bar(e - 1.0).max(bar(s)), clock(frames_at(song, s) / 48000.0)),
        None => "bar 1 (0:00.000) for every file".into(),
    });
    row(&mut l, "Length", format!("{} ({} samples) for every file", clock(done.frames / 48000.0), done.frames as i64));
    row(&mut l, "Tail", if job.prints.is_empty() || job.tail <= 0.0 { "none: every file stops at the end".into() }
        else { format!("up to {:.1} s after the end, where the printed plug-ins ring out, in every file", job.tail / 48000.0) });

    head(&mut l, "Reference mix (00 Reference Mix.wav)");
    l.push("Shared mute is respected, everyone's solo is ignored.".into());
    if let Some(v) = done.lufs { row(&mut l, "Integrated", db(v, "LUFS")); }
    if let Some(v) = done.true_peak { row(&mut l, "True peak", db(v, "dBTP")); }
    if let Some(v) = done.lra { row(&mut l, "Range (LRA)", format!("{v:.1} LU")); }
    if let Some(v) = done.sample_peak { row(&mut l, "Sample peak", db(v, "dBFS")); }
    if job.m4a { l.push("00 Reference Mix.m4a is the same mix as AAC at 256 kbps, for listening only.".into()); }

    head(&mut l, "Tracks");
    let all: Vec<&project::types::Track> = song.tracks.iter().chain(song.returns.iter()).collect();
    let names = stem_names(&all.iter().map(|t| (t.id.clone(), t.name.clone())).collect::<Vec<_>>());
    let file_of = |id: &str| names.iter().find(|(i, _)| i == id).map(|(_, n)| n.clone()).unwrap_or_default();
    let width = names.iter().map(|(_, n)| n.chars().count()).max().unwrap_or(4).max(4);
    l.push(format!("{:<width$}  {:<9}  {:<4}  {:<9}  Peak", "File", "Fader", "Pan", "Status"));
    for t in &all {
        let made = done.files.iter().find(|f| f.key == t.id);
        let status = [t.mute.then_some("muted"), made.is_none().then_some("left out")].into_iter().flatten().collect::<Vec<_>>().join(", ");
        l.push(format!("{:<width$}  {:>9}  {:<4}  {:<9}  {}", made.map_or_else(|| file_of(&t.id), |f| f.name.clone()), db(t.volume_db, "dB"), pan(t.pan),
            if status.is_empty() { "-" } else { &status }, made.and_then(|f| f.peak_db).map_or("-".into(), |p| db(p, "dBFS"))));
    }
    l.push(format!("Main fader: {}{}", db(song.main.as_ref().map_or(0.0, |m| m.volume_db), "dB"), if job.heard { "" } else { " (in the reference mix only)" }));

    let fx = with_plugins(song);
    if !fx.is_empty() {
        head(&mut l, "Plug-ins");
        if job.prints.is_empty() {
            l.push("Left out at export. These play through plug-ins in Togeda but export without them:".into());
        } else {
            l.push("Printed through the Togeda app, as they play in Togeda:".into());
        }
        l.extend(fx.iter().cloned());
        if !job.prints.is_empty() && fx.iter().any(|n| n == "Main") { l.push("Main's plug-ins are in the reference mix only; the stems leave them out.".into()); }
    }

    head(&mut l, "Sections");
    if song.markers.is_empty() { l.push("None.".into()); }
    for m in &song.markers { l.push(format!("Bar {:<5} {}  {}", bar(m.tick), clock(frames_at(song, m.tick) / 48000.0), m.name)); }

    head(&mut l, "Warnings");
    let mut warn: Vec<String> = vec![];
    for f in &done.files {
        let g = job.gain_db.iter().find(|(k, _)| *k == f.key).map_or(0.0, |g| g.1);
        if g != 0.0 { warn.push(format!("{}: turned down {:.1} dB at export to avoid clipping.", f.name, g.abs())); }
        if f.overs > 0.0 {
            let n = crate::export::thousands(f.overs as i64);
            if job.format == Format::Float32 { warn.push(format!("{}: {n} samples above 0 dBFS, kept in the float file.", f.name)); }
            else { warn.push(format!("{}: CLIPPED, {n} samples at full scale (peak {} before clipping).", f.name, f.peak_db.map_or("?".into(), |p| db(p, "dBFS")))); }
        }
    }
    l.extend(if warn.is_empty() { vec!["None.".into()] } else { warn });
    l.join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Made;

    #[test]
    fn dates_and_numbers() {
        assert_eq!(stamp(1_700_000_000_000.0), "2023-11-14 22:13 UTC");
        assert_eq!(clock(75.5), "1:15.500");
        assert_eq!(db(-3.04, "dB"), "\u{2212}3.0 dB");
        assert_eq!(db(0.4, "dBFS"), "+0.4 dBFS");
        assert_eq!(pan(-0.5), "L50");
    }

    #[test]
    fn the_text_of_a_stems_export() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&file, "t").unwrap();
        doc.ed.tx("Notes", |e| e.set_song_notes("Mic: SM7\nKey: Am"));
        let song = doc.song();
        let t = &song.tracks[0];
        let job = Job { stems: true, range: None, heard: false, format: Format::Int24, rate: 48000, m4a: true, name: String::new(), tracks: vec![t.id.clone()],
            project: "Demo".into(), prints: vec![], tail: 0.0, until_silent: false, gain_db: vec![(t.id.clone(), -1.5)] };
        let done = Done { frames: 96000.0, lufs: Some(-14.2), files: vec![Made { name: "01 Kick.wav".into(), token: String::new(), peak_db: Some(-0.2), overs: 3.0, key: t.id.clone(), hash: None, peaks: None }], ..Default::default() };
        let s = session_info(&song, &job, &done, "Demo", "Anna", 1_700_000_000_000.0);
        assert!(s.starts_with("Session info\r\n============\r\n"));
        assert!(s.contains("Exported:     2023-11-14 22:13 UTC by Anna"));
        assert!(s.contains("\r\nNotes\r\n-----\r\nMic: SM7\r\nKey: Am\r\n"));
        assert!(s.contains("Integrated:   \u{2212}14.2 LUFS"));
        assert!(s.contains("00 Reference Mix.m4a"));
        assert!(s.contains("01 Kick.wav: turned down 1.5 dB at export to avoid clipping."));
        assert!(s.contains("01 Kick.wav: CLIPPED, 3 samples at full scale (peak \u{2212}0.2 dBFS before clipping)."));
        assert!(s.ends_with("\r\n"));
    }
}
