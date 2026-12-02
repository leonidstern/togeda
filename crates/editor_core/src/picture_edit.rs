//! The picture's edits that draw nothing (web arrange/pictureEdit.ts, video.ts): what a video file becomes in the
//! project's meta, Spot Video and Offset for You readings, head and tail pops (where they go and the tone itself),
//! sections at the cut marks, and this person's picture settings (offset, timecode overlay, window size).
use crate::panels::timecode::{frames_to_tc, nominal, tc_to_frames, Rate, RATES};
use project::tempo::TempoMap;
use serde_json::{json, Value};

/// The picture's timecode with the song at `beat` (web ToolbarTimecode): the picture's first frame, timecode `tc` (in
/// frames), plays at the song's `videoAt` seconds.
pub fn tc_at_beat(song: &project::Song, rate: Rate, tc: f64, beat: f64) -> String {
    let secs = match &song.tempo { Some(m) => m.frame_at(beat * project::PPQ) / song.rate.max(1.0), None => beat * 60.0 / song.bpm.max(1.0) };
    crate::panels::timecode::tc_at(tc, song.picture.at, rate, secs)
}

/// The listed rate nearest `fps` (23.976 for 23.98, 25 for 25.0...), drop frame only where it can be.
pub fn nearest_rate(fps: f64, df: bool) -> Rate {
    let mut best = RATES[1].2;
    for (_, _, r) in RATES.iter() {
        if (r.fps - fps).abs() < (best.fps - fps).abs() - 1e-9 { best = *r; }
    }
    let dropable = nominal(best.fps) % 30 == 0 && (best.fps - nominal(best.fps) as f64).abs() > 0.01;
    Rate { fps: best.fps, df: df && dropable }
}

/// The project's picture rate (model.ts videoRate): the stored one nearest a listed rate, else 23.976.
pub fn picture_rate(p: &project::types::Picture) -> Rate {
    match p.rate.as_ref().and_then(Value::as_array) {
        Some(a) if !a.is_empty() => nearest_rate(a[0].as_f64().unwrap_or(24.0), a.get(1).and_then(Value::as_bool).unwrap_or(false)),
        _ => RATES[0].2,
    }
}

/// What a video file is to the project: the `video` key and the rate (video.ts describe).
#[derive(Clone, Debug, PartialEq)]
pub struct Described { pub video: Value, pub rate: Rate }

/// `start_frame` is the file's first timecode as a frame count at its rate; a file with none starts at 01:00:00:00
/// only when asked (`hour`), else at 0.
#[allow(clippy::too_many_arguments)] // every key of the video, from the file's own numbers
pub fn describe(id: &str, name: &str, size: u64, dur: f64, w: u32, h: u32, fps: f64, df: bool, start_frame: i64, by: &str) -> Described {
    let rate = nearest_rate(fps, df);
    let name: String = name.chars().take(255).collect();
    Described { video: json!({ "id": id, "name": name, "size": size, "dur": (dur * 1000.0).round() / 1000.0, "w": w, "h": h, "tc": start_frame.max(0), "by": by }), rate }
}

/// Whether a file name is one this app can show as a picture (Add Video…).
pub fn is_video_name(name: &str) -> bool {
    let n = name.to_lowercase();
    [".mp4", ".mov", ".m4v", ".mxf", ".mkv", ".webm"].iter().any(|e| n.ends_with(e))
}

/// Share Copy's size and bitrate for a picture `w` x `h` (web video.ts shareCopy): at most 720 lines, even sizes,
/// 1.2 Mbps at 720p and in proportion below it, never under 300 kbps.
pub fn copy_size(w: f64, h: f64) -> (i64, i64, i64) {
    let ch = (h.min(720.0) as i64) & !1;
    let cw = ((w * ch as f64 / h.max(1.0)) / 2.0).round() as i64 * 2;
    (cw, ch, (300_000f64).max((1_200_000.0 * cw as f64 * ch as f64 / (1280.0 * 720.0)).round()) as i64)
}
/// What Share Picture Copy… says before it starts (web Picture.tsx ShareSheet): how big the copy is about to be.
pub fn share_copy_text(dur: f64, h: f64) -> String {
    let lines = h.min(720.0);
    let mb = (dur * 1.2e6 * (lines * lines * 16.0 / 9.0 / (1280.0 * 720.0)).max(0.25)) / 8.0 / 1e6;
    let size = if mb >= 1000.0 { format!("{:.1} GB", mb / 1000.0) } else { format!("{} MB", mb.max(1.0).round()) };
    let length = if dur < 90.0 { format!("{}-second", dur.round().max(1.0)) } else { format!("{}-minute", (dur / 60.0).round()) };
    format!("Togeda makes a {lines}p copy, about {size} for this {length} video, and uploads it. Everyone in this project then sees the picture without finding the file. Your original stays on this computer. You can stop sharing it later in File › Picture.")
}

/// Video from Link… (web pictureEdit.ts addFromLink): the address to download and the file's name in Picture, or why
/// not. Only https; players (YouTube, Vimeo) don't hand out the file; Dropbox's share pages do with dl=1. The native
/// app plays what this Mac plays, so the name must end in .mp4, .m4v or .mov.
pub fn link_video(text: &str) -> Result<(String, String), String> {
    let t = text.trim();
    let rest = match t.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err("Use an https:// address.".into()),
        None => return Err("That isn't a web address.".into()),
    };
    let (host_part, path_q) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host_part.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_lowercase();
    if host.is_empty() || t.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("That isn't a web address.".into()); }
    let under = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    if ["youtube.com", "youtu.be", "vimeo.com"].iter().any(|d| under(d)) {
        return Err("YouTube and Vimeo play videos but don't hand out the file. Download it from there, or use a direct link to the file (Dropbox, Frame.io and a web server give one).".into());
    }
    let (path, query) = match path_q.split_once('?') { Some((p, q)) => (p, Some(q)), None => (path_q, None) };
    let (path, frag) = match path.split_once('#') { Some((p, f)) => (p, Some(f)), None => (path, None) };
    let mut url = format!("https://{host_part}{path}");
    let query = query.map(|q| q.split('#').next().unwrap_or("").to_string());
    // Dropbox's share pages give the file itself with dl=1.
    let query = if under("dropbox.com") {
        let mut parts: Vec<String> = query.unwrap_or_default().split('&').filter(|p| !p.is_empty() && !p.starts_with("dl=")).map(str::to_string).collect();
        parts.push("dl=1".into());
        Some(parts.join("&"))
    } else { query };
    if let Some(q) = query.filter(|q| !q.is_empty()) { url = format!("{url}?{q}"); }
    if let Some(f) = frag.filter(|f| !f.is_empty()) { url = format!("{url}#{f}"); }
    let last = path.rsplit('/').next().unwrap_or("");
    let mut bytes = vec![];
    let b = last.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) { bytes.push((h * 16 + l) as u8); i += 3; continue; }
        }
        bytes.push(b[i]);
        i += 1;
    }
    let name: String = String::from_utf8_lossy(&bytes).chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect::<String>().trim().chars().take(200).collect();
    let lower = name.to_lowercase();
    if lower.ends_with(".webm") || lower.ends_with(".mkv") {
        return Err(format!("{name} is a WebM or MKV file, which the Mac doesn't play. Ask for an .mp4 or .mov, or download it and convert it first."));
    }
    if !is_video_name(&name) { return Err("The link doesn't end in a video file's name (.mp4, .mov or .m4v). Use the file's own address.".into()); }
    Ok((url, name))
}

/// Offset for You: frames, positive shows the picture later. None for anything that isn't a number up to 1000.
pub fn parse_offset(text: &str) -> Option<f64> {
    let n: f64 = text.trim().replace(',', ".").parse().ok()?;
    (n.is_finite() && n.abs() <= 1000.0).then_some(n)
}

/// Spot Video: where the picture starts, a bar position ("3.1.1") or a time ("0:04.5"), as seconds of the project.
pub fn parse_spot(text: &str, map: &TempoMap, rate: f64) -> Option<f64> {
    let t = text.trim();
    if let Some((m, s)) = t.split_once(':')
        && let (Ok(m), Ok(s)) = (m.trim().parse::<u32>(), s.trim().parse::<f64>())
        && s.is_finite() && s >= 0.0
    {
        return Some(m as f64 * 60.0 + s);
    }
    let tick = crate::timefmt::parse_pos(map, t)?;
    Some(crate::timefmt::secs(map, rate, tick))
}

// ---------- head and tail pops ----------

/// The first frame of action's default: the hour after a leader (01:00:00:00 after 00:59:52:00), else the first frame.
pub fn default_ffoa(first: f64, last: f64, r: Rate) -> f64 {
    let n = nominal(r.fps) as f64;
    let hour_at = |h: i64| tc_to_frames(&format!("{:02}:00:00:00", h.rem_euclid(24)), r);
    let h0: i64 = frames_to_tc(first, r)[..2].parse().unwrap_or(0);
    let mut hour = hour_at(h0).unwrap_or(first);
    if hour < first { hour = hour_at(h0 + 1).unwrap_or(first); }
    if hour > first && hour - first <= 60.0 * n && hour <= last { hour } else { first }
}

/// Where the pops and their sections go, in seconds of the project.
#[derive(Clone, Debug, PartialEq)]
pub struct PopPlan { pub head: f64, pub tail: f64, pub ffoa: f64, pub lfoa: f64 }

/// The 2-pop two seconds before FFOA and the tail pop two seconds after LFOA. `tc` is the picture's first frame's
/// timecode (a frame count), `at` where it plays (seconds). Err says what to type again.
pub fn plan_pops(tc: f64, at: f64, r: Rate, ffoa: &str, lfoa: &str) -> Result<PopPlan, String> {
    let (Some(f), Some(l)) = (tc_to_frames(ffoa, r), tc_to_frames(lfoa, r)) else { return Err("Type both as timecodes, such as 01:00:00:00.".into()) };
    if l < f { return Err("The last frame of action comes before the first. Type them again.".into()); }
    let n = nominal(r.fps) as f64;
    let secs = |frame: f64| at + (frame - tc) / r.fps;
    let head = secs(f - 2.0 * n);
    if head < 0.0 { return Err("The 2-pop would be before the start of the project. Spot the picture later (Spot Video…), then add the pops.".into()); }
    Ok(PopPlan { head, tail: secs(l + 2.0 * n), ffoa: secs(f), lfoa: secs(l) })
}

/// One frame of 1 kHz at -20 dBFS, mono, 24-bit WAV, as the 2-pop is made.
pub fn pop_wav(rate: f64, fps: f64) -> Vec<u8> {
    let n = (rate / fps).round() as usize;
    let mut out = Vec::with_capacity(44 + n * 3);
    let (data, sr) = ((n * 3) as u32, rate.round() as u32);
    out.extend(b"RIFF"); out.extend((36 + data).to_le_bytes()); out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); out.extend(1u16.to_le_bytes()); out.extend(1u16.to_le_bytes());
    out.extend(sr.to_le_bytes()); out.extend((sr * 3).to_le_bytes()); out.extend(3u16.to_le_bytes()); out.extend(24u16.to_le_bytes());
    out.extend(b"data"); out.extend(data.to_le_bytes());
    for i in 0..n {
        let v = ((2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate).sin() * 0.1 * 8388607.0).round() as i32;
        out.extend(&v.to_le_bytes()[..3]);
    }
    out
}

// ---------- cut marks ----------

/// Sections at the cut marks: (seconds of the project, name "Shot n"), the picture's start first, only the ones inside
/// `within` (seconds) and not where a section already starts (`have`, seconds). The numbering counts every shot.
pub fn shots(cuts: &[f64], at: f64, within: Option<(f64, f64)>, have: &[f64]) -> Vec<(f64, String)> {
    std::iter::once(0.0).chain(cuts.iter().copied()).enumerate()
        .map(|(i, c)| (at + c, format!("Shot {}", i + 1)))
        .filter(|(t, _)| within.is_none_or(|(s, e)| *t >= s && *t < e))
        .filter(|(t, _)| !have.iter().any(|h| (h - t).abs() < 1e-3))
        .collect()
}

// ---------- this person's picture settings ----------

/// The timecode overlay (video.ts Overlay): on, at the top, its size, the box's opacity in percent, color bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay { pub on: bool, pub top: bool, pub size: Size, pub box_pct: f64, pub bars: bool }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size { Small, Medium, Large }
impl Size {
    /// The overlay's type as a share of the picture's height, percent.
    pub fn pct(self) -> f32 { match self { Size::Small => 4.5, Size::Medium => 6.5, Size::Large => 9.0 } }
    pub fn name(self) -> &'static str { match self { Size::Small => "small", Size::Medium => "medium", Size::Large => "large" } }
    pub fn label(self) -> &'static str { match self { Size::Small => "Small", Size::Medium => "Medium", Size::Large => "Large" } }
    fn from(s: &str) -> Size { match s { "small" => Size::Small, "large" => Size::Large, _ => Size::Medium } }
}
impl Default for Overlay { fn default() -> Self { Overlay { on: true, top: false, size: Size::Medium, box_pct: 65.0, bars: false } } }

/// This person's picture window: offset in frames, the overlay, the window's size, whether it sits in the Detail View
/// (`dock`) or floats over the timeline, and the floating window's place (`win`: x, y, width; x below 0 is the right edge).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Person { pub offset: f64, pub overlay: Overlay, pub scale: Option<f64>, pub dock: bool, pub win: Option<(f32, f32, f32)> }
const KEY: &str = "picture";
impl Person {
    pub fn from_json(v: &Value) -> Person {
        let mut p = Person::default();
        if let Some(o) = v.get("offset").and_then(Value::as_f64).filter(|o| o.abs() <= 1000.0) { p.offset = o; }
        if let Some(o) = v.get("overlay") {
            if let Some(b) = o.get("on").and_then(Value::as_bool) { p.overlay.on = b; }
            if let Some(b) = o.get("top").and_then(Value::as_bool) { p.overlay.top = b; }
            if let Some(s) = o.get("size").and_then(Value::as_str) { p.overlay.size = Size::from(s); }
            if let Some(b) = o.get("box").and_then(Value::as_f64) { p.overlay.box_pct = b.clamp(0.0, 100.0); }
            if let Some(b) = o.get("bars").and_then(Value::as_bool) { p.overlay.bars = b; }
        }
        p.scale = v.get("scale").and_then(Value::as_f64).filter(|s| *s > 0.0);
        p.dock = v.get("dock").and_then(Value::as_bool).unwrap_or(false);
        p.win = v.get("win").and_then(Value::as_array).filter(|a| a.len() == 3)
            .and_then(|a| Some((a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32)));
        p
    }
    pub fn to_json(&self) -> Value {
        let o = &self.overlay;
        json!({ "offset": self.offset, "scale": self.scale, "dock": self.dock, "win": self.win.map(|(x, y, w)| [x, y, w]), "overlay": { "on": o.on, "top": o.top, "size": o.size.name(), "box": o.box_pct, "bars": o.bars } })
    }
    pub fn load() -> Person { crate::prefs::get(KEY).map(|v| Person::from_json(&v)).unwrap_or_default() }
    pub fn save(&self) { crate::prefs::set(KEY, self.to_json()); }
}

/// The picture window's sizes (Quarter, Half, Actual, Double): a share of the picture's own width.
pub const SIZES: [(&str, f64); 4] = [("Quarter Size", 0.25), ("Half Size", 0.5), ("Actual Size", 1.0), ("Double Size", 2.0)];
/// The docked picture's height for a size: the picture's own height times the scale, kept between 120 px and what's
/// left of the window (`room`).
pub fn dock_height(pic_h: u32, scale: f64, room: f32) -> f32 { ((pic_h as f64 * scale) as f32).clamp(120.0, room.max(120.0)) }

#[cfg(test)]
mod tests {
    #[test]
    fn the_toolbars_timecode_counts_from_where_the_picture_starts_in_seconds() {
        let mut ed = project::edit::Editor::new(loro::LoroDoc::new(), None, "anna", project::edit::Env::fixed(1_700_000_000_000.0));
        ed.set_meta("videoAt", Some(&serde_json::json!(2.0)));
        let song = ed.song();
        let r = super::RATES[2].2; // 25 fps, 120 BPM: a beat is half a second
        assert_eq!(super::tc_at_beat(&song, r, 25.0 * 3600.0, 4.0), "01:00:00:00", "the picture starts 2 s in");
        assert_eq!(super::tc_at_beat(&song, r, 25.0 * 3600.0, 6.0), "01:00:01:00");
        assert_eq!(super::tc_at_beat(&song, r, 25.0 * 3600.0, 4.0 + 1.5 / 12.5), "01:00:00:01", "half way through a frame is that frame");
    }

    use super::*;

    const R24: Rate = Rate { fps: 24.0, df: false };

    #[test]
    fn rates_snap_to_the_listed_ones() {
        assert_eq!(nearest_rate(23.976, false), RATES[0].2);
        assert_eq!(nearest_rate(25.0, true), RATES[2].2); // 25 can't drop
        assert_eq!(nearest_rate(29.97, true), RATES[4].2);
        assert_eq!(nearest_rate(60.0, false).fps, 60.0);
    }

    #[test]
    fn a_file_is_described_for_the_project() {
        let d = describe("a1", "Reel 1.mov", 5, 120.0004, 1920, 1080, 23.976, false, 86400, "leo");
        assert_eq!(d.video["dur"], 120.0);
        assert_eq!(d.video["tc"], 86400);
        assert_eq!(d.rate, RATES[0].2);
        assert!(is_video_name("A.MKV") && !is_video_name("a.wav"));
    }

    #[test]
    fn offset_and_spot_readings() {
        assert_eq!(parse_offset("-2"), Some(-2.0));
        assert_eq!(parse_offset("1,5"), Some(1.5));
        assert_eq!(parse_offset("abc"), None);
        assert_eq!(parse_offset("5000"), None);
        let map = TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        assert_eq!(parse_spot("0:04.5", &map, 48000.0), Some(4.5));
        // Bar 3 at 120 bpm in 4/4 starts at 4 seconds.
        assert!((parse_spot("3.1.1", &map, 48000.0).unwrap() - 4.0).abs() < 1e-6);
        assert_eq!(parse_spot("nonsense", &map, 48000.0), None);
    }

    #[test]
    fn ffoa_is_the_hour_after_a_leader() {
        let hour = tc_to_frames("01:00:00:00", R24).unwrap();
        // 00:59:52:00 start: the hour is 8 seconds in.
        let first = hour - 8.0 * 24.0;
        assert_eq!(default_ffoa(first, first + 5000.0, R24), hour);
        // A picture starting on the hour keeps it; one with a long leader falls back to its first frame.
        assert_eq!(default_ffoa(hour, hour + 5000.0, R24), hour);
        let far = hour - 120.0 * 24.0;
        assert_eq!(default_ffoa(far, far + 9000.0, R24), far);
    }

    #[test]
    fn pops_land_two_seconds_around_the_action() {
        let tc = tc_to_frames("00:59:52:00", R24).unwrap();
        let p = plan_pops(tc, 10.0, R24, "01:00:00:00", "01:01:00:00").unwrap();
        assert_eq!((p.ffoa, p.lfoa), (18.0, 78.0));
        assert_eq!((p.head, p.tail), (16.0, 80.0));
        // Before the project's start: say so.
        assert!(plan_pops(tc, 0.0, R24, "00:59:52:00", "01:01:00:00").unwrap_err().contains("before the start"));
        assert!(plan_pops(tc, 10.0, R24, "x", "01:01:00:00").is_err());
        assert!(plan_pops(tc, 10.0, R24, "01:01:00:00", "01:00:00:00").unwrap_err().contains("comes before"));
    }

    #[test]
    fn the_pop_is_one_frame_of_tone() {
        let w = pop_wav(48000.0, 24.0);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 2000 * 3);
        // -20 dBFS peak is 0.1 of full scale.
        let peak = (0..2000).map(|i| { let b = &w[44 + i * 3..47 + i * 3]; (i32::from_le_bytes([b[0], b[1], b[2], if b[2] & 0x80 != 0 { 0xff } else { 0 }])).abs() }).max().unwrap();
        assert!((peak as f64 / 8388607.0 - 0.1).abs() < 0.005);
    }

    #[test]
    fn shots_name_every_cut_and_skip_what_has_a_section() {
        let all = shots(&[2.0, 5.0], 10.0, None, &[]);
        assert_eq!(all, vec![(10.0, "Shot 1".into()), (12.0, "Shot 2".into()), (15.0, "Shot 3".into())]);
        let some = shots(&[2.0, 5.0], 10.0, Some((11.0, 20.0)), &[15.0]);
        assert_eq!(some, vec![(12.0, "Shot 2".into())]);
    }

    #[test]
    fn a_person_keeps_their_offset_and_overlay() {
        let mut p = Person::default();
        assert!(p.overlay.on && p.overlay.size == Size::Medium);
        p.offset = 2.0;
        p.overlay.size = Size::Large;
        p.overlay.top = true;
        p.scale = Some(0.5);
        assert_eq!(Person::from_json(&p.to_json()), p);
        assert_eq!(Person::from_json(&json!({ "offset": 99999 })).offset, 0.0);
        assert_eq!(dock_height(1080, 0.25, 800.0), 270.0);
        assert_eq!(dock_height(1080, 2.0, 800.0), 800.0);
    }

    #[test]
    fn copy_sizes() {
        assert_eq!(copy_size(1920.0, 1080.0), (1280, 720, 1_200_000));
        assert_eq!(copy_size(640.0, 360.0), (640, 360, 300_000));
        assert!(share_copy_text(60.0, 1080.0).contains("720p copy, about 9 MB for this 60-second video"));
    }
    #[test]
    fn links_to_video_files() {
        assert_eq!(link_video(" https://example.com/cuts/Ep%203%20v12.mov ").unwrap(), ("https://example.com/cuts/Ep%203%20v12.mov".into(), "Ep 3 v12.mov".into()));
        assert_eq!(link_video("https://www.dropbox.com/s/abc/cut.mp4?dl=0").unwrap().0, "https://www.dropbox.com/s/abc/cut.mp4?dl=1");
        assert_eq!(link_video("https://dl.dropboxusercontent.com/x/cut.mp4").unwrap().0, "https://dl.dropboxusercontent.com/x/cut.mp4");
        assert!(link_video("http://example.com/a.mov").unwrap_err().contains("https"));
        assert!(link_video("https://youtu.be/xyz").unwrap_err().contains("YouTube"));
        assert!(link_video("https://www.youtube.com/watch?v=1").unwrap_err().contains("YouTube"));
        assert!(link_video("https://example.com/page").unwrap_err().contains("doesn't end"));
        assert!(link_video("https://example.com/a.webm").unwrap_err().contains("WebM"));
        assert!(link_video("cut.mov").unwrap_err().contains("web address"));
    }
}
