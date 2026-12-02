//! Export Video › To Share, as the native editor asks the Togeda app for it (web arrange/ui/ExportDialog.tsx, export.ts
//! shareFrames/frameSpan/exportFileName, mp4share.ts shareSize/shareBitrate, nativeExport.ts). The app makes it with
//! AVFoundation (services/ShareVideo.mm) from the original in the project folder's Picture: the picture decoded, scaled,
//! the timecode burned in and written again as H.264 with the project's mix as AAC 256 kbps, into one .mp4 in
//! Bounced Files. This module decides which picture, which frames, the size, the bit rate and the file name, and builds
//! the `video` object of `exportRun`. Nothing here draws or talks to the app.
//! Also the other two Export Video bodies: a cut list's To Share (the app places the list and draws it, services/
//! CutRender.h, into a .mov) and For the Editor (only the mix, the picture's whole length, which ../movwrite.rs then
//! puts beside the picture copied as it is).
use crate::export::{frames_at, run_body, safe_name, Job};
use project::{Song, PPQ};
use serde_json::{json, Value};

/// The mix is 48 kHz stereo, AAC at this rate goes with the picture (mp4share.ts SHARE_AUDIO).
pub const SHARE_AUDIO: i64 = 256_000;

/// The frame rates a project's picture can have, as the web's RATES: a stored rate snaps to the nearest within 0.05.
const RATES: [f64; 9] = [24000.0 / 1001.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 48.0, 50.0, 60000.0 / 1001.0, 60.0];

/// What To Share reads of the project's picture (meta `video`, `videoRate`, `videoAt`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pic {
    /// The file in the project folder's Picture.
    pub name: String,
    pub w: u32,
    pub h: u32,
    /// Seconds of picture and the file's size in bytes (for the bit rate).
    pub dur: f64,
    pub size: f64,
    /// The first frame's timecode as a frame count at `fps`.
    pub tc: i64,
    pub fps: f64,
    pub df: bool,
    /// Where the picture's first frame plays, in seconds of the project.
    pub at: f64,
}

/// The options the Export sheet offers for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Opts {
    /// 1080 or 720 lines (never more than the file has).
    pub lines: u32,
    /// Timecode burned into every frame, where and as big as this person's timecode overlay (picture_edit Overlay).
    pub burn_in: bool,
    pub top: bool,
    /// 0 small, 1 medium, 2 large.
    pub size: u8,
    /// Ticks; None: the whole picture.
    pub range: Option<(f64, f64)>,
    /// The typed name without its extension; empty for the automatic one.
    pub name: String,
}
impl Default for Opts { fn default() -> Self { Opts { lines: 1080, burn_in: true, top: false, size: 1, range: None, name: String::new() } } }

/// The picture frames [first, first + count) To Share covers, counted from the picture's first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frames { pub first: i64, pub count: i64 }

fn nearest_rate(fps: f64) -> f64 {
    RATES.iter().copied().filter(|r| (r - fps).abs() < 0.05).min_by(|a, b| (a - fps).abs().total_cmp(&(b - fps).abs())).unwrap_or(fps)
}

/// The project's picture when To Share can make it: a linked video file (not an animated page or a cut list, which
/// the web draws itself).
pub fn picture_of(song: &Song) -> Result<Pic, String> {
    let p = &song.picture;
    let Some(v) = p.video.as_ref() else { return Err("This project has no picture. Add Video first.".into()) };
    if v.get("code").is_some_and(|c| !c.is_null()) {
        return Err("To Share is made from a video file; an animated page or cut list picture isn't one.".into());
    }
    // Only a file name: the picture is always in the project folder's Picture, whatever the project says.
    let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    if name.is_empty() { return Err("The picture has no file name.".into()); }
    if name.contains(['/', '\\']) || name == ".." || name == "." { return Err(format!("The picture's name {name} isn't a file name.")); }
    let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let (w, h) = (num("w") as u32, num("h") as u32);
    if w < 16 || h < 16 { return Err("The picture's size isn't known yet. Open the picture once.".into()); }
    let (fps, df) = match p.rate.as_ref().and_then(Value::as_array) {
        Some(a) if !a.is_empty() => (a[0].as_f64().unwrap_or(25.0), a.get(1).and_then(Value::as_bool).unwrap_or(false)),
        _ => (24000.0 / 1001.0, false),
    };
    Ok(Pic { name, w, h, dur: num("dur"), size: num("size"), tc: num("tc").round() as i64, fps: nearest_rate(fps.max(1.0)), df, at: p.at.max(0.0) })
}

/// The size To Share makes: `lines` or fewer (never more than the file has), the width by the picture's shape, both even.
pub fn share_size(w: u32, h: u32, lines: u32) -> (u32, u32) {
    let hh = lines.min(h) & !1;
    let ww = ((w as f64 * hh as f64 / h as f64) / 2.0).round() as u32 * 2;
    (ww, hh)
}

/// 8 Mbps at 1920x1080 and 4 Mbps at 1280x720, by the pixels for other sizes, never more than the file itself spends on
/// that many pixels (size over length, sound included) less the AAC and about 2% for the container; at least 500 kbps.
pub fn bitrate(w: u32, h: u32, src: &Pic) -> i64 {
    let (wf, hf) = (w as f64, h as f64);
    let usual = (if h > 720 { 8e6 * wf * hf / (1920.0 * 1080.0) } else { 4e6 * wf * hf / (1280.0 * 720.0) }).round().max(1e6);
    if !(src.size > 0.0) || !(src.dur > 0.0) {
        return usual as i64;
    }
    let its = (src.size * 8.0 / src.dur) * 0.98 * ((wf * hf) / (src.w as f64 * src.h as f64)).min(1.0) - SHARE_AUDIO as f64;
    usual.min(its.max(500_000.0)).round() as i64
}

/// The frames the range covers, inside whole frames (shareFrames): all of them with no range; None with no overlap.
pub fn frames(song: &Song, pic: &Pic, range: Option<(f64, f64)>) -> Option<Frames> {
    let all = (pic.dur * pic.fps).round().max(0.0) as i64;
    let Some((s, e)) = range else { return (all > 0).then_some(Frames { first: 0, count: all }) };
    // A frame counts when the range covers all of it (a thousandth of a frame of slack for sample rounding).
    let at = |tick: f64| (frames_at(song, tick) / 48000.0 - pic.at) * pic.fps;
    let first = ((at(s) - 1e-3).ceil() as i64).max(0);
    let end = ((at(e) + 1e-3).floor() as i64).min(all);
    (end > first).then_some(Frames { first, count: end - first })
}

/// The mix's engine frames (48 kHz) for the picture frames (frameSpan).
pub fn span(pic: &Pic, f: Frames) -> (f64, f64) {
    ((((pic.at + f.first as f64 / pic.fps) * 48000.0).round()), (((pic.at + (f.first + f.count) as f64 / pic.fps) * 48000.0).round()))
}

fn bar_at(song: &Song, tick: f64) -> f64 {
    match &song.tempo {
        Some(m) => m.bar_at(tick),
        None => tick / project::tempo::ticks_per_bar(song.sig.0, song.sig.1),
    }
}
/// "bars 5-13" (the bar each end is in; an end on a bar line is the bar before), as export.ts rangeLabel.
pub fn range_label(song: &Song, (s, e): (f64, f64)) -> String {
    let a = (bar_at(song, s) + 1e-9).floor() as i64 + 1;
    let b = a.max((bar_at(song, e) - 1e-9).ceil() as i64);
    if a == b { format!("bar {a}") } else { format!("bars {a}-{b}") }
}

/// The file's name: the typed one, or "Project - bars 5-13 - Picture name.mp4" (exportFileName, outName).
pub fn out_name(song: &Song, project: &str, pic: &Pic, o: &Opts) -> String {
    let typed = safe_name(o.name.trim().trim_end_matches(".mp4"), "");
    if !typed.is_empty() { return format!("{typed}.mp4"); }
    let mut parts = vec![safe_name(if project.trim().is_empty() { &song.name } else { project }, "Project")];
    if let Some(r) = o.range { parts.push(range_label(song, r)); }
    let stem = pic.name.rsplit_once('.').map_or(pic.name.as_str(), |(s, _)| s);
    parts.push(safe_name(stem, "Picture"));
    parts.join(" - ") + ".mp4"
}

/// The `video` object of `exportRun`; `token` is the picture the app offered for songPicture.
pub fn video_json(song: &Song, project: &str, pic: &Pic, o: &Opts, f: Frames, token: &str) -> Value {
    let (w, h) = share_size(pic.w, pic.h, o.lines);
    let mut v = json!({
        "picture": token, "name": out_name(song, project, pic, o), "first": f.first, "count": f.count, "fps": pic.fps,
        "w": w, "h": h, "bitrate": bitrate(w, h, pic),
    });
    // Burn-in: white on a dark box, placed and sized as this person's timecode overlay.
    if o.burn_in { v["tc"] = json!({ "start": pic.tc + f.first, "df": pic.df, "top": o.top, "size": o.size.min(2) }); }
    v
}

/// The mix for the picture's frames `f` alone (no tail, 48 kHz, one pass, no M4A, straight into Bounced Files):
/// `exportRun`'s body without `video`. Prints take the tempo and meter where the picture starts.
fn mix_body(song: &Song, job: &Job, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    (start, end): (f64, f64)) -> Result<Value, String> {
    let mut job = job.clone();
    job.stems = false;
    job.m4a = false;
    job.tail = 0.0;
    job.until_silent = false;
    job.rate = 48000;
    // run_body takes the pass and the settings; the picture's stretch replaces its range.
    job.range = Some((0.0, PPQ));
    let mut b = run_body(song, &job, project, snap, sources, renders, index_of, &[], PPQ)?;
    b["start"] = start.into();
    b["end"] = end.into();
    b["tail"] = 0.0.into();
    b["untilSilent"] = false.into();
    b["m4a"] = false.into();
    b["folder"] = "".into();
    b["stampAt"] = (crate::export::start_seconds(song) + start / 48000.0).into();
    if let Some(m) = &song.tempo {
        let at = m.tick_at(start * if song.rate > 0.0 { song.rate } else { 48000.0 } / 48000.0);
        let (num, den) = m.sig_at(at);
        b["bpm"] = m.bpm_at(at).into();
        b["num"] = num.into();
        b["den"] = den.into();
    }
    if let Some(p) = b["passes"].as_array_mut() { p.truncate(1); p[0]["name"] = "mix.wav".into(); p[0]["description"] = "mix".into(); }
    Ok(b)
}

/// The whole `exportRun` body: the mix for the picture's stretch (no tail, 48 kHz 32-bit float, the app names the
/// temporary file) with `video`. `project` is the project's id, `job.project` its name; `snap`, `sources`, `index_of`
/// as `run_body`; prints in `job`.
pub fn body(song: &Song, job: &Job, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    pic: &Pic, o: &Opts, token: &str) -> Result<Value, String> {
    let f = frames(song, pic, o.range).ok_or("The picture isn't inside the range.")?;
    let mut b = mix_body(song, job, project, snap, sources, renders, index_of, span(pic, f))?;
    b["video"] = video_json(song, &job.project, pic, o, f, token);
    Ok(b)
}

/// For the Editor's mix: the picture's whole length, from its first frame, 24 or 16-bit as `job.format` (never float;
/// the editor's .mov takes PCM), named "<the .mov's name>.wav" so a file left behind says what it was for.
pub fn editor_body(song: &Song, job: &Job, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    pic: &Pic) -> Result<Value, String> {
    let f = frames(song, pic, None).ok_or("The picture has no frames.")?;
    let mut job = job.clone();
    if job.format == crate::export::Format::Float32 { job.format = crate::export::Format::Int24; }
    let mut b = mix_body(song, &job, project, snap, sources, renders, index_of, span(pic, f))?;
    if let Some(p) = b["passes"].as_array_mut() { p[0]["name"] = format!("{}.wav", editor_name(song, &job.project, pic, &job.name).trim_end_matches(".mov")).into(); }
    Ok(b)
}

/// For the Editor's file: the typed name, or "Project - Picture name.mov".
pub fn editor_name(song: &Song, project: &str, pic: &Pic, typed: &str) -> String {
    let typed = safe_name(typed.trim().trim_end_matches(".mov"), "");
    if !typed.is_empty() { return format!("{typed}.mov"); }
    let stem = pic.name.rsplit_once('.').map_or(pic.name.as_str(), |(s, _)| s);
    format!("{} - {}.mov", safe_name(if project.trim().is_empty() { &song.name } else { project }, "Project"), safe_name(stem, "Picture"))
}

/// A cut list as the picture (agent video): its own text, the picture's size, rate and length, and where it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct CutPic { pub name: String, pub list: String, pub w: u32, pub h: u32, pub fps: f64, pub dur: f64, pub at: f64 }

/// The project's picture when it is a cut list (meta `video` with `code: "cut"`, its text in `pictureCode`).
pub fn cut_of(song: &Song) -> Option<CutPic> {
    let p = &song.picture;
    let v = p.video.as_ref()?;
    if v.get("code").and_then(Value::as_str) != Some("cut") { return None; }
    let id = v.get("id").and_then(Value::as_str).unwrap_or("");
    let list = p.code_text.get(id).cloned().unwrap_or_default();
    let c: Value = serde_json::from_str(&list).unwrap_or(Value::Null);
    let num = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64);
    let fps = num(&c, "fps").or(p.rate.as_ref().and_then(|r| r.get(0)).and_then(Value::as_f64)).unwrap_or(25.0).max(1.0);
    Some(CutPic {
        name: v.get("name").and_then(Value::as_str).unwrap_or("Cut.cut").to_string(), list,
        w: num(&c, "w").or(num(v, "w")).unwrap_or(1920.0) as u32 & !1, h: num(&c, "h").or(num(v, "h")).unwrap_or(1080.0) as u32 & !1,
        fps: nearest_rate(fps), dur: cut_length(&c).unwrap_or_else(|| num(v, "dur").unwrap_or(0.0)), at: p.at.max(0.0),
    })
}

/// A cut list's length from its own text (cutList.ts cutLength): to the last shot's or layer's end. A shot with no
/// `at` follows the one before it, less its crossfade. None when the text has no shots or layers.
fn cut_length(c: &Value) -> Option<f64> {
    let r6 = |x: f64| (x * 1e6).round() / 1e6;
    let num = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64);
    let (shots, layers) = (c.get("shots").and_then(Value::as_array), c.get("layers").and_then(Value::as_array));
    if shots.is_none_or(|s| s.is_empty()) && layers.is_none_or(|l| l.is_empty()) { return None; }
    let (mut end, mut last, mut len_all) = (0.0f64, None::<(f64, f64)>, 0.0f64);
    for (i, shot) in shots.into_iter().flatten().enumerate() {
        let speed = num(shot, "speed").filter(|s| *s > 0.0).unwrap_or(1.0);
        let len = (num(shot, "out").unwrap_or(0.0) - num(shot, "in").unwrap_or(0.0)) / speed;
        let xf = match last { Some((s, e)) if i > 0 => num(shot, "xf").unwrap_or(0.0).min(len / 2.0).min((e - s) / 2.0), _ => 0.0 };
        let start = r6(num(shot, "at").unwrap_or((end - xf).max(0.0)));
        let e = r6(start + len);
        last = Some((start, e));
        end = end.max(e);
        len_all = len_all.max(e);
    }
    for l in layers.into_iter().flatten() { len_all = len_all.max(num(l, "to").unwrap_or(0.0)); }
    Some(r6(len_all.max(0.0)))
}

/// A cut list's file: the typed name, or "Project - Cut name.mov" (the app writes a cut list's video as .mov).
pub fn cut_name(song: &Song, project: &str, c: &CutPic, typed: &str) -> String {
    let pic = Pic { name: c.name.clone(), w: c.w, h: c.h, dur: c.dur, size: 0.0, tc: 0, fps: c.fps, df: false, at: c.at };
    editor_name(song, project, &pic, typed)
}

/// A cut list's To Share: the mix for its whole length and `video` with the list's own text (the app places it, draws
/// each stretch on the GPU and keeps it in Picture/Render Cache). No burn-in: a cut list has no timecode.
pub fn cut_body(song: &Song, job: &Job, project: &str, snap: &[u8], sources: &[(u32, String)], renders: &[applink::msg::RenderSpec], index_of: &dyn Fn(&str) -> Option<usize>,
    c: &CutPic) -> Result<Value, String> {
    let count = (c.dur * c.fps).round() as i64;
    if count <= 0 { return Err("The cut list is empty.".into()); }
    let pic = Pic { name: c.name.clone(), w: c.w, h: c.h, dur: c.dur, size: 0.0, tc: 0, fps: c.fps, df: false, at: c.at };
    let f = Frames { first: 0, count };
    let mut b = mix_body(song, job, project, snap, sources, renders, index_of, span(&pic, f))?;
    b["video"] = json!({ "cut": { "list": c.list }, "name": cut_name(song, &job.project, c, &job.name), "first": 0, "count": count,
        "fps": c.fps, "w": c.w, "h": c.h, "bitrate": 0 });
    Ok(b)
}

/// Why To Share can't be made, or None when it can: the picture's file must be one the app can offer.
pub fn blocked(song: &Song, o: &Opts) -> Option<String> {
    let pic = match picture_of(song) { Ok(p) => p, Err(e) => return Some(e) };
    if frames(song, &pic, o.range).is_none() { return Some("The picture isn't inside the range.".into()); }
    None
}

/// The grey line under To Share: what comes out.
pub fn line(song: &Song, o: &Opts) -> String {
    let Ok(pic) = picture_of(song) else { return "A smaller .mp4 that plays anywhere, for a director or client. Made from the project's picture.".into() };
    let (w, h) = share_size(pic.w, pic.h, o.lines);
    let secs = frames(song, &pic, o.range).map_or(0.0, |f| f.count as f64 / pic.fps);
    let mb = ((bitrate(w, h, &pic) + SHARE_AUDIO) as f64 / 8.0 * secs / 1e6).round();
    format!("A smaller .mp4 of {} at {w}x{h}, AAC 256 kbps, about {mb} MB. Made in the Togeda app.", pic.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pic() -> Pic { Pic { name: "Ep3_v12.mov".into(), w: 1920, h: 1080, dur: 60.0, size: 600e6, tc: 86400, fps: 24.0, df: false, at: 2.0 } }
    fn song() -> Song {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut s = (*crate::edit::EditDoc::open(&file, "t").unwrap().song()).clone();
        s.bpm = 120.0;
        s.sig = (4, 4);
        s.tempo = None;
        s.picture.video = Some(json!({"id": "v1", "name": "Ep3_v12.mov", "size": 600e6, "dur": 60.0, "w": 1920, "h": 1080, "tc": 86400}));
        s.picture.rate = Some(json!([24.0, false]));
        s.picture.at = 2.0;
        s
    }

    #[test]
    fn size_and_bitrate() {
        assert_eq!(share_size(1920, 1080, 720), (1280, 720));
        assert_eq!(share_size(1920, 800, 1080), (1920, 800));
        assert_eq!(share_size(1280, 720, 1080), (1280, 720));
        let p = pic();
        assert_eq!(bitrate(1920, 1080, &p), 8_000_000);
        assert_eq!(bitrate(1280, 720, &p), 4_000_000);
        // a small original: no more than it spends itself
        let small = Pic { size: 20e6, dur: 120.0, ..pic() };
        let b = bitrate(1920, 1080, &small);
        assert!(b < 2_000_000 && b >= 500_000, "{b}");
    }

    #[test]
    fn picture_found_or_why_not() {
        let p = picture_of(&song()).unwrap();
        assert_eq!((p.name.as_str(), p.fps, p.tc, p.at), ("Ep3_v12.mov", 24.0, 86400, 2.0));
        let mut s = song();
        s.picture.rate = Some(json!([23.976, false]));
        assert!((picture_of(&s).unwrap().fps - 24000.0 / 1001.0).abs() < 1e-9);
        s.picture.video = None;
        assert!(picture_of(&s).unwrap_err().contains("no picture"));
        s.picture.video = Some(json!({"name": "x.svg", "code": "svg"}));
        assert!(picture_of(&s).is_err());
    }

    #[test]
    fn frames_of_a_range() {
        let s = song();
        let p = pic();
        assert_eq!(frames(&s, &p, None), Some(Frames { first: 0, count: 1440 }));
        // 120 bpm: a beat is 0.5 s. Ticks of beat 8 (4 s) to beat 16 (8 s): picture time 2 s to 6 s = frames 48..144.
        let r = (8.0 * PPQ, 16.0 * PPQ);
        assert_eq!(frames(&s, &p, Some(r)), Some(Frames { first: 48, count: 96 }));
        // before the picture starts: only the part inside
        assert_eq!(frames(&s, &p, Some((0.0, 4.0 * PPQ))), Some(Frames { first: 0, count: 0 }).filter(|f| f.count > 0));
        assert_eq!(frames(&s, &p, Some((200.0 * PPQ, 210.0 * PPQ))), None);
        assert_eq!(span(&p, Frames { first: 48, count: 96 }), (192000.0, 384000.0));
    }

    #[test]
    fn names() {
        let s = song();
        let p = pic();
        assert_eq!(out_name(&s, "Ep 3", &p, &Opts::default()), "Ep 3 - Ep3_v12.mp4");
        let o = Opts { range: Some((16.0 * PPQ, 32.0 * PPQ)), ..Opts::default() };
        assert_eq!(out_name(&s, "Ep 3", &p, &o), "Ep 3 - bars 5-8 - Ep3_v12.mp4");
        let t = Opts { name: "For client.mp4".into(), ..Opts::default() };
        assert_eq!(out_name(&s, "Ep 3", &p, &t), "For client.mp4");
        assert_eq!(range_label(&s, (0.0, 4.0 * PPQ)), "bar 1");
    }

    #[test]
    fn video_object() {
        let s = song();
        let p = pic();
        let f = Frames { first: 48, count: 96 };
        let v = video_json(&s, "Ep 3", &p, &Opts { lines: 720, ..Opts::default() }, f, "tok");
        assert_eq!((v["picture"].as_str(), v["w"].as_i64(), v["h"].as_i64(), v["bitrate"].as_i64()), (Some("tok"), Some(1280), Some(720), Some(4_000_000)));
        assert_eq!(v["tc"], json!({"start": 86448, "df": false, "top": false, "size": 1}));
        // the person's overlay: at the top, large
        let top = video_json(&s, "Ep 3", &p, &Opts { top: true, size: 2, ..Opts::default() }, f, "tok");
        assert_eq!((top["tc"]["top"].as_bool(), top["tc"]["size"].as_i64()), (Some(true), Some(2)));
        let clean = video_json(&s, "Ep 3", &p, &Opts { burn_in: false, ..Opts::default() }, f, "tok");
        assert!(clean.get("tc").is_none());
    }

    #[test]
    fn body_has_the_stretch_and_one_mix_pass() {
        let s = song();
        let p = pic();
        let job = Job { stems: true, range: None, heard: false, format: crate::export::Format::Int24, rate: 44100, m4a: true, name: "x".into(), tracks: vec![],
            project: "Ep 3".into(), prints: vec![], tail: 96000.0, until_silent: true, gain_db: vec![] };
        let b = body(&s, &job, "pid", &[0u8; 4], &[], &[], &|_| None, &p, &Opts::default(), "tok").unwrap();
        assert_eq!((b["start"].as_f64(), b["end"].as_f64()), (Some(96000.0), Some(96000.0 + 60.0 * 48000.0)));
        assert_eq!(b["passes"].as_array().unwrap().len(), 1);
        assert_eq!(b["passes"][0]["name"], "mix.wav");
        assert_eq!((b["m4a"].as_bool(), b["tail"].as_f64(), b["video"]["name"].as_str()), (Some(false), Some(0.0), Some("Ep 3 - Ep3_v12.mp4")));
        assert_eq!(blocked(&s, &Opts::default()), None);
    }

    fn job() -> Job {
        Job { stems: true, range: Some((0.0, PPQ)), heard: false, format: crate::export::Format::Float32, rate: 44100, m4a: true, name: String::new(), tracks: vec![],
            project: "Ep 3".into(), prints: vec![], tail: 96000.0, until_silent: true, gain_db: vec![] }
    }

    #[test]
    fn for_the_editor_is_the_whole_picture_in_pcm() {
        let s = song();
        let p = pic();
        let b = editor_body(&s, &job(), "pid", &[0u8; 4], &[], &[], &|_| None, &p).unwrap();
        assert_eq!((b["start"].as_f64(), b["end"].as_f64()), (Some(96000.0), Some(96000.0 + 60.0 * 48000.0)));
        // float asked: 24-bit, 48 kHz, no tail, no M4A, no video object (the .mov is written beside it)
        assert_eq!((b["format"].as_u64(), b["rate"].as_u64(), b["m4a"].as_bool(), b["tail"].as_f64()), (Some(0), Some(48000), Some(false), Some(0.0)));
        assert!(b.get("video").is_none());
        assert_eq!(b["passes"][0]["name"], "Ep 3 - Ep3_v12.wav");
        assert_eq!(editor_name(&s, "Ep 3", &p, ""), "Ep 3 - Ep3_v12.mov");
        assert_eq!(editor_name(&s, "Ep 3", &p, "To Anna.mov"), "To Anna.mov");
        let j16 = Job { format: crate::export::Format::Int16, ..job() };
        assert_eq!(editor_body(&s, &j16, "pid", &[0u8; 4], &[], &[], &|_| None, &p).unwrap()["format"].as_u64(), Some(2));
    }

    #[test]
    fn a_cut_list_goes_to_the_app_as_its_text() {
        let mut s = song();
        let list = r#"{"w": 1280, "h": 720, "fps": 30, "shots": [{"src": "a.mov", "in": 0, "out": 4}], "layers": []}"#;
        s.picture.video = Some(json!({"id": "c1", "name": "Teaser.cut", "code": "cut", "dur": 4.0, "w": 1280, "h": 720}));
        s.picture.code_text.insert("c1".into(), list.into());
        assert!(picture_of(&s).is_err());
        let c = cut_of(&s).unwrap();
        assert_eq!((c.w, c.h, c.fps, c.dur, c.at), (1280, 720, 30.0, 4.0, 2.0));
        let b = cut_body(&s, &job(), "pid", &[0u8; 4], &[], &[], &|_| None, &c).unwrap();
        assert_eq!(b["video"]["cut"]["list"].as_str(), Some(list));
        assert_eq!((b["video"]["count"].as_i64(), b["video"]["name"].as_str()), (Some(120), Some("Ep 3 - Teaser.mov")));
        assert!(b["video"].get("tc").is_none());
        assert_eq!((b["start"].as_f64(), b["end"].as_f64()), (Some(96000.0), Some(96000.0 + 4.0 * 48000.0)));
        assert_eq!(cut_of(&song()), None);
        // An edited list's length is its text's, not the length kept when the cut was made.
        let longer = r#"{"w": 1280, "h": 720, "fps": 30, "shots": [{"src": "a.mov", "in": 0, "out": 4}, {"src": "b.mov", "in": 1, "out": 5, "xf": 1}],
            "layers": [{"kind": "text", "text": "End", "from": 6, "to": 9}]}"#;
        s.picture.code_text.insert("c1".into(), longer.into());
        assert_eq!(cut_of(&s).unwrap().dur, 9.0);
        s.picture.code_text.insert("c1".into(), longer.replace(", \"to\": 9", ", \"to\": 1"));
        assert_eq!(cut_of(&s).unwrap().dur, 7.0); // 4 s, then 4 s less the 1 s crossfade
    }
}
