//! Export Comments (web comment-export.ts, the CLI's `comments --csv|--mid`): the open comments as a spreadsheet, or
//! as markers in a Standard MIDI File that Pro Tools (memory locations), Cubase and Logic import. Both start at bar 1
//! with the project's tempo and signature. With a picture, the CSV has the timecode too (and where a pin on the
//! picture is), and the MIDI file the timecode of the project's start as an SMPTE offset (Logic and Cubase read it; Pro
//! Tools spots the file there). No window; the app writes the bytes into Bounced Files.
use crate::panels::timecode::{frames_to_tc, nominal, tc_at, Rate};
use crate::timefmt;
use project::types::{Song, Thread};
use project::PPQ;
use serde_json::Value;

fn f(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(Value::as_f64) }
fn name_of(id: &str) -> String { match id.strip_prefix("agent:") { Some(r) if !r.is_empty() => r.into(), Some(_) => "Agent".into(), None => id.into() } }
fn one_line(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }
fn vclock(s: f64) -> String { format!("{}:{:0>2}", (s / 60.0).floor(), (s % 60.0).floor()) }
fn spoken(body: &str, v: Option<f64>) -> String {
    match v { None => body.to_string(), Some(s) if !body.trim().is_empty() => format!("{body} (voice note {})", vclock(s)), Some(s) => format!("Voice note, {}", vclock(s)) }
}
fn open(t: &Thread) -> bool { t.resolved.as_ref().is_none_or(Value::is_null) }

/// A comment's anchor with its tick shifted by Delete Time and Insert Silence since it was written.
fn shifted(s: &Song, t: &Thread) -> Value {
    let mut a = t.anchor.clone();
    let d = if a["k"] == "time" { s.shifts.get(&t.id).copied().unwrap_or(0.0) } else { 0.0 };
    if d != 0.0 {
        a["s"] = Value::from(f(&a, "s").unwrap_or(0.0) + d);
        if let Some(e) = f(&t.anchor, "e") { a["e"] = Value::from(e + d); }
    }
    a
}
fn tick_of(s: &Song, a: &Value) -> f64 {
    match a["k"].as_str() {
        Some("song") => 0.0,
        Some("time") => f(a, "s").unwrap_or(0.0),
        _ => a["clip"].as_str().and_then(|id| s.clips.iter().find(|c| c.id == id)).map_or(0.0, |c| c.span.s) + f(a, "dt").unwrap_or(0.0),
    }
}
fn end_of(s: &Song, a: &Value) -> Option<f64> {
    match a["k"].as_str() { Some("time") => f(a, "e"), Some("clip") => f(a, "dl").filter(|d| *d != 0.0).map(|d| tick_of(s, a) + d), _ => None }
}
fn track_of(s: &Song, a: &Value) -> Option<String> {
    let id = match a["k"].as_str() {
        Some("song") => return None,
        Some("time") => a["track"].as_str().map(str::to_string)?,
        _ => a["clip"].as_str().and_then(|id| s.clips.iter().find(|c| c.id == id)).map(|c| c.span.t.clone())?,
    };
    s.tracks.iter().chain(s.returns.iter()).find(|t| t.id == id).map(|t| t.name.clone())
}
fn clock(s: &Song, map: &project::tempo::TempoMap, t: f64) -> String {
    let sec = timefmt::secs(map, s.rate, t);
    format!("{}:{:0>6}", (sec / 60.0).floor(), format!("{:.3}", sec % 60.0))
}
fn posted(at: f64) -> String {
    let secs = (at / 1000.0).floor() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm); }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}
/// The project's picture as everyone reads its timecode (no one's own offset): rate, first frame's timecode, where it
/// plays in seconds. None without a picture.
fn picture(s: &Song) -> Option<(Rate, f64, f64)> {
    let v = s.picture.video.as_ref().filter(|v| v.is_object())?;
    Some((crate::picture_edit::picture_rate(&s.picture), v["tc"].as_f64().unwrap_or(0.0), s.picture.at.max(0.0)))
}
fn tc_of(s: &Song, map: &project::tempo::TempoMap, p: (Rate, f64, f64), t: f64) -> String { tc_at(p.1, p.2, p.0, map.frame_at(t) / s.rate.max(1.0)) }

/// A timeline tick as the picture's timecode (roll pick 16), None without a picture.
pub fn tick_tc(s: &Song, t: f64) -> Option<String> {
    let p = picture(s)?;
    let map = s.tempo.as_ref()?;
    Some(tc_of(s, map, p, t))
}
/// Typed timecode as a timeline tick, None without a picture or when it doesn't read.
pub fn tc_tick(s: &Song, text: &str) -> Option<f64> {
    let (r, tc, at) = picture(s)?;
    let map = s.tempo.as_ref()?;
    let f = crate::panels::timecode::tc_to_frames(text.trim(), r)?;
    let sec = at + (f - tc) / r.fps;
    (sec >= 0.0).then(|| map.tick_at(sec * s.rate))
}

/// The timecode at the project's start (00:59:58:00 with the picture's first frame 01:00:01:00 3 s in) as its text
/// and h, m, s, f and hundredths of a frame, with the rate. None without a picture.
pub fn start_tc(s: &Song) -> Option<(String, [i64; 5], Rate)> {
    let (r, tc, at) = picture(s)?;
    let from = tc - at * r.fps;
    let whole = (from + 1e-6).floor();
    let sub = ((from - whole) * 100.0).round().min(99.0) as i64;
    let text = frames_to_tc(whole, r);
    let p: Vec<i64> = text.split([':', ';']).map(|x| x.parse().unwrap_or(0)).collect();
    Some((text, [p[0], p[1], p[2], p[3], sub], r))
}

fn cell(v: &str) -> String { if v.contains(['"', ',', '\n', '\r']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v.to_string() } }

/// The open comments in timeline order (whole-project ones first), with their anchors shifted.
fn list(s: &Song, threads: &[Thread], all: bool) -> Vec<(Thread, Value)> {
    let mut v: Vec<(Thread, Value)> = threads.iter().filter(|t| all || open(t)).map(|t| (t.clone(), shifted(s, t))).collect();
    v.sort_by(|a, b| tick_of(s, &a.1).partial_cmp(&tick_of(s, &b.1)).unwrap_or(std::cmp::Ordering::Equal).then(a.0.at.partial_cmp(&b.0.at).unwrap_or(std::cmp::Ordering::Equal)));
    v
}

/// How many comments an export takes.
pub fn count(threads: &[Thread], all: bool) -> usize { threads.iter().filter(|t| all || open(t)).count() }

/// The spreadsheet: one row per comment with its place, author, words and replies.
pub fn csv(s: &Song, threads: &[Thread], all: bool) -> Vec<u8> {
    let Some(map) = s.tempo.as_ref() else { return vec![] };
    let pic = picture(s);
    let tc = |t: Option<f64>| -> Vec<String> { match pic { None => vec![], Some(p) => vec![t.map_or(String::new(), |t| tc_of(s, map, p, t))] } };
    let mut head: Vec<&str> = vec!["Number", "Status", "Start (Bars)", "Start (Time)"];
    if pic.is_some() { head.push("Start (Timecode)"); }
    head.extend(["End (Bars)", "End (Time)"]);
    if pic.is_some() { head.push("End (Timecode)"); }
    head.extend(["Track", "From", "Comment", "Voice Note", "Replies", "Posted"]);
    // A pin on the picture: where, as parts of the frame from the top left (0 to 1).
    if pic.is_some() { head.extend(["Picture X", "Picture Y", "Picture Width", "Picture Height"]); }
    let mut rows: Vec<Vec<String>> = vec![head.iter().map(|x| x.to_string()).collect()];
    for (i, (t, a)) in list(s, threads, all).iter().enumerate() {
        let whole = a["k"] == "song";
        let (st, e) = (tick_of(s, a), end_of(s, a));
        let vs = |v: &Option<Value>| v.as_ref().and_then(|v| f(v, "s"));
        let replies = t.replies.iter().map(|r| format!("{}: {}", name_of(&r.author), one_line(&spoken(&r.body, vs(&r.voice))))).collect::<Vec<_>>().join("\n");
        let mut row = vec![
            (i + 1).to_string(), if open(t) { "Open" } else { "Resolved" }.into(),
            if whole { "Whole project".into() } else { timefmt::pos(map, st) }, if whole { String::new() } else { clock(s, map, st) },
        ];
        row.extend(tc(if whole { None } else { Some(st) }));
        row.extend([e.map_or(String::new(), |e| timefmt::pos(map, e)), e.map_or(String::new(), |e| clock(s, map, e))]);
        row.extend(tc(e));
        row.extend([track_of(s, a).unwrap_or_default(), name_of(&t.author), t.body.clone(), vs(&t.voice).map_or(String::new(), vclock), replies, posted(t.at)]);
        if pic.is_some() {
            let spot = t.anchor.get("piece").filter(|p| p["k"] == "spot");
            row.extend(["x", "y", "w", "h"].map(|k| spot.and_then(|p| p.get(k)).map_or(String::new(), |v| v.to_string())));
        }
        rows.push(row);
    }
    let text = rows.iter().map(|r| r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n");
    format!("\u{feff}{text}\r\n").into_bytes()
}

fn vlq(mut n: i64) -> Vec<u8> {
    let mut out = vec![(n & 0x7f) as u8];
    n >>= 7;
    while n != 0 { out.insert(0, ((n & 0x7f) | 0x80) as u8); n >>= 7; }
    out
}
fn meta(ty: u8, data: &[u8]) -> Vec<u8> { let mut v = vec![0xff, ty]; v.extend(vlq(data.len() as i64)); v.extend_from_slice(data); v }

/// A Standard MIDI File with one marker per comment, at its tick, under the project's tempo map and signatures.
pub fn midi(s: &Song, threads: &[Thread], all: bool) -> Vec<u8> {
    let Some(map) = s.tempo.as_ref() else { return vec![] };
    let tempo = |bpm: f64| { let us = (60_000_000.0 / bpm).round() as i64; meta(0x51, &[((us >> 16) & 0xff) as u8, ((us >> 8) & 0xff) as u8, (us & 0xff) as u8]) };
    let mut events: Vec<(f64, Vec<u8>)> = vec![(0.0, meta(0x03, b"Comments")), (0.0, tempo(map.bpm0))];
    if let Some((_, [h, m, sec, f, sub], r)) = start_tc(s) {
        // SMPTE offset: the rate in the hour byte (24, 25, 30 drop, 30); 23.976 counts as 24 and 29.97 as 30, as DAWs
        // write it; 50 and 60 count frames in pairs.
        let n = nominal(r.fps);
        let half = if n > 30 { 2 } else { 1 };
        let code = match n / half { 24 => 0, 25 => 1, _ if r.df => 2, _ => 3 };
        events.push((0.0, meta(0x54, &[((code << 5) | h) as u8, m as u8, sec as u8, (f / half) as u8, sub as u8])));
    }
    let mut from = 0.0;
    for p in &map.points {
        if p.ramp { let mut t = from + PPQ / 4.0; while t < p.tick { events.push((t.round(), tempo(map.bpm_at(t)))); t += PPQ / 4.0; } }
        events.push((p.tick, tempo(p.bpm)));
        from = p.tick;
    }
    for (_, tick, n, d) in map.sig_starts() { events.push((tick.round(), meta(0x58, &[n as u8, (d as f64).log2().round() as u8, 24, 8]))); }
    for (i, (t, a)) in list(s, threads, all).iter().enumerate() {
        let range = match end_of(s, a) {
            Some(e) => format!(" (to {})", timefmt::pos(map, e)),
            None if a["k"] == "song" => " (whole project)".into(),
            None => String::new(),
        };
        let v = t.voice.as_ref().and_then(|v| f(v, "s"));
        let full = format!("{} {}: {}", i + 1, name_of(&t.author), one_line(&spoken(&t.body, v)));
        // A marker is at most 120 UTF-16 units.
        let (mut cut, mut units) = (String::new(), 0);
        for c in full.chars() { units += c.len_utf16(); if units > 120 { break; } cut.push(c); }
        events.push((tick_of(s, a).round(), meta(0x06, format!("{cut}{range}").as_bytes())));
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut track: Vec<u8> = vec![];
    let mut last = 0.0;
    for (at, ev) in &events { track.extend(vlq((at - last) as i64)); track.extend_from_slice(ev); last = *at; }
    track.push(0);
    track.extend(meta(0x2f, &[]));
    let mut out = b"MThd".to_vec();
    out.extend([0, 0, 0, 6, 0, 0, 0, 1, (PPQ as i64 >> 8) as u8, (PPQ as i64 & 0xff) as u8]);
    out.extend(b"MTrk");
    out.extend((track.len() as u32).to_be_bytes());
    out.extend(track);
    out
}

/// Where an export goes: `<project folder>/Bounced Files/<project> Comments.csv|mid`, then its words for the status line.
pub fn path_in(folder: &std::path::Path, name: &str, mid: bool) -> std::path::PathBuf {
    folder.join("Bounced Files").join(format!("{name} Comments.{}", if mid { "mid" } else { "csv" }))
}

/// Writes the export and says where and how many.
pub fn write(folder: &std::path::Path, name: &str, s: &Song, threads: &[Thread], mid: bool, all: bool) -> std::io::Result<(std::path::PathBuf, usize)> {
    let p = path_in(folder, name, mid);
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    std::fs::write(&p, if mid { midi(s, threads, all) } else { csv(s, threads, all) })?;
    Ok((p, count(threads, all)))
}

#[cfg(test)]
mod tc_tests {
    #[test]
    fn a_project_without_a_picture_has_no_timecode_for_its_clips() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let ed = project::edit::Editor::new(doc, None, "ben", project::edit::Env::fixed(0.0));
        let song = ed.song();
        assert_eq!(super::tick_tc(&song, 0.0), None);
        assert_eq!(super::tc_tick(&song, "01:00:00:00"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project() -> (tempfile::TempDir, crate::edit::EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        (dir, crate::edit::EditDoc::open(&file, "Anna").unwrap())
    }

    #[test]
    fn the_spreadsheet_lists_open_comments_in_timeline_order() {
        let (_d, mut doc) = project();
        let t = doc.song().tracks[0].clone();
        let bar = |n: f64| n * 4.0 * PPQ;
        let a = doc.ed.add_comment(&json!({"k":"time","s":bar(8.0),"e":bar(10.0),"track":t.id}), "Too, \"loud\"", &[], None).unwrap();
        doc.ed.add_comment(&json!({"k":"song"}), "Great", &[], None);
        let done = doc.ed.add_comment(&json!({"k":"time","s":bar(1.0),"e":null,"track":null}), "done", &[], None).unwrap();
        doc.ed.resolve_comment(&done);
        doc.ed.reply(&a, "Fixed", &[]);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        assert_eq!(count(&threads, false), 2);
        let text = String::from_utf8(csv(&song, &threads, false)).unwrap();
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert!(lines[0].starts_with("Number,Status,Start (Bars)"));
        assert!(lines[1].starts_with("1,Open,Whole project,,,,,Anna,Great"), "{}", lines[1]);
        assert!(lines[2].starts_with("2,Open,9.1.1,"), "{}", lines[2]);
        assert!(text.contains("\"Too, \"\"loud\"\"\""), "quoted cells");
        assert!(text.contains("Anna: Fixed"));
        assert!(!text.contains(",done,"), "resolved ones stay out");
        assert!(String::from_utf8(csv(&song, &threads, true)).unwrap().contains("Resolved"));
    }

    #[test]
    fn the_midi_file_has_one_marker_per_comment() {
        let (_d, mut doc) = project();
        doc.ed.add_comment(&json!({"k":"time","s":3840.0,"e":null,"track":null}), "Here", &[], None);
        doc.ed.add_comment(&json!({"k":"song"}), "All", &[], None);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        let b = midi(&song, &threads, false);
        assert_eq!(&b[..4], b"MThd");
        let s = String::from_utf8_lossy(&b).to_string();
        assert!(s.contains("1 Anna: All (whole project)") && s.contains("2 Anna: Here"), "{s:?}");
        assert!(s.contains("Comments"));
        assert_eq!(u32::from_be_bytes(b[18..22].try_into().unwrap()) as usize, b.len() - 22);
    }

    /// With a picture (its first frame 01:00:01:00 at 24 fps, 3 s into the project), the CSV has timecode columns and
    /// pins' places, and the .mid starts at 00:59:58:00; without one, neither.
    #[test]
    fn with_a_picture_both_carry_its_timecode() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut ed = project::edit::Editor::new(doc, None, "ben", project::edit::Env::fixed(0.0));
        ed.add_comment(&json!({"k":"time","s":0.0,"e":null,"track":null}), "Door slam late", &[], None);
        // 10 s to 12 s at 120 BPM, a box on the frame.
        ed.add_comment(&json!({"k":"time","s":19200.0,"e":23040.0,"track":null,"piece":{"k":"spot","x":0.25,"y":0.5,"w":0.1,"h":0.2}}), "Logo", &[], None);
        let plain = (ed.song(), ed.threads());
        let text = String::from_utf8(csv(&plain.0, &plain.1, false)).unwrap();
        assert!(!text.contains("Timecode") && !text.contains("Picture X"));
        let mid = midi(&plain.0, &plain.1, false);
        assert!(!mid.windows(2).any(|w| w == [0xff, 0x54]), "no SMPTE offset");
        ed.add_video_version(&json!({ "id": "v1", "name": "film.mp4", "size": 1, "dur": 120, "w": 1920, "h": 1080, "tc": 86424, "by": "ben" }), Some((24.0, false)));
        ed.set_video_at(3.0);
        let (song, threads) = (ed.song(), ed.threads());
        assert_eq!(start_tc(&song).map(|x| x.0).as_deref(), Some("00:59:58:00"));
        let text = String::from_utf8(csv(&song, &threads, false)).unwrap();
        let rows: Vec<Vec<&str>> = text.trim_start_matches('\u{feff}').trim_end().split("\r\n").map(|r| r.split(',').collect()).collect();
        let col = |n: &str| rows[0].iter().position(|c| *c == n).unwrap();
        assert_eq!((rows[1][col("Start (Timecode)")], rows[1][col("End (Timecode)")]), ("00:59:58:00", ""));
        assert_eq!((rows[2][col("Start (Timecode)")], rows[2][col("End (Timecode)")]), ("01:00:08:00", "01:00:10:00"));
        assert_eq!((rows[2][col("Picture X")], rows[2][col("Picture Height")]), ("0.25", "0.2"));
        assert_eq!(rows[1][col("Picture X")], "");
        let mid = midi(&song, &threads, false);
        let at = mid.windows(3).position(|w| w == [0xff, 0x54, 5]).expect("an SMPTE offset");
        assert_eq!(&mid[at + 3..at + 8], &[0, 59, 58, 0, 0], "00:59:58:00 at 24 fps");
    }

    #[test]
    fn write_puts_the_file_in_bounced_files() {
        let (d, mut doc) = project();
        doc.ed.add_comment(&json!({"k":"song"}), "Hi", &[], None);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        let (p, n) = write(d.path(), "Demo", &song, &threads, false, false).unwrap();
        assert_eq!(n, 1);
        assert!(p.ends_with("Bounced Files/Demo Comments.csv") && std::fs::read(&p).unwrap().len() > 20);
    }

    #[test]
    fn files_go_into_bounced_files() {
        assert_eq!(path_in(std::path::Path::new("/p/Song"), "Song", true), std::path::PathBuf::from("/p/Song/Bounced Files/Song Comments.mid"));
    }
}
