//! The person's own `ffmpeg` and `ffprobe` programs as the picture's decoder on Linux, where AVFoundation isn't. Run as
//! separate programs over pipes, never linked or loaded: Togeda takes permissive licences only, and FFmpeg is LGPL or
//! GPL (README.md "Linux"). `TOGEDA_FFMPEG` / `TOGEDA_FFPROBE` name other copies; else they are found on PATH.
//!
//! Frames come as RGBA from one `ffmpeg` that decodes forward from where it was started, as the Mac's AVAssetReader:
//! the next frame is one read, a jump back or more than 2 s ahead starts a new one there (FFmpeg decodes from the
//! keyframe before). Frame `i` is the one at `i / fps` after the picture's first: variable-rate files use their
//! average rate, as on the Mac.
use crate::{Error, Frame, FrameSource, Info, Result, timecode};
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

fn program(env: &str, name: &str) -> OsString {
    std::env::var_os(env).filter(|v| !v.is_empty()).unwrap_or_else(|| name.into())
}
fn ffmpeg() -> Command {
    let mut c = Command::new(program("TOGEDA_FFMPEG", "ffmpeg"));
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    c
}
fn ffprobe() -> Command { Command::new(program("TOGEDA_FFPROBE", "ffprobe")) }

/// The GPU decoder ffmpeg is asked for, found once: Vulkan Video, else VAAPI, else none (the CPU). `TOGEDA_HWACCEL`
/// names one (`none` for the CPU). A file the GPU can't decode (a codec or profile it lacks) still decodes: ffmpeg falls
/// back to the CPU by itself. Frames come back to memory either way, as RGBA.
pub(crate) fn hwaccel() -> Option<&'static str> {
    static FOUND: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let works = |kind: &str| {
            ffmpeg()
                .args(["-init_hw_device", kind, "-f", "lavfi", "-i", "nullsrc=s=16x16:d=0.04", "-frames:v", "1", "-f", "null", "-"])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .status().is_ok_and(|s| s.success())
        };
        match std::env::var("TOGEDA_HWACCEL").ok().as_deref() {
            Some("none") | Some("") => None,
            Some("vulkan") => Some("vulkan"),
            Some("vaapi") => Some("vaapi"),
            _ => ["vulkan", "vaapi"].into_iter().find(|k| works(k)),
        }
    })
}
/// `-hwaccel <kind>` for a decode, when there is a GPU decoder.
fn gpu(c: &mut Command) -> &mut Command {
    if let Some(k) = hwaccel() { c.args(["-hwaccel", k]); }
    c
}

/// What to tell a person when the program isn't there.
fn missing(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::NotFound {
        Error::Open("Togeda reads pictures with FFmpeg on Linux: install it (for example `sudo apt install ffmpeg`)".into())
    } else {
        Error::Open(format!("can't run ffmpeg: {e}"))
    }
}

/// The last line ffmpeg wrote on stderr, as the reason.
fn said(stderr: &[u8], what: &str) -> String {
    let s = String::from_utf8_lossy(stderr);
    s.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).unwrap_or_else(|| what.to_string())
}

fn ratio(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let (n, d): (f64, f64) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
    (n > 0.0 && d > 0.0).then(|| n / d)
}

/// The picture's size, rate, length, first frame time and start timecode, read with ffprobe.
pub(crate) struct Probe {
    pub info: Info,
    pub audio_tracks: usize,
}

pub(crate) fn probe(path: &Path) -> Result<Probe> {
    let out = ffprobe()
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_type,width,height,avg_frame_rate,r_frame_rate,start_time,duration:stream_tags=timecode:format=duration,start_time:format_tags=timecode")
        .args(["-of", "flat=s=_"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(missing)?;
    if !out.status.success() {
        return Err(Error::Open(said(&out.stderr, "ffprobe can't read the file")));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Lines like streams_stream_0_width=1920, format_duration="12.5", streams_stream_0_tags_timecode="01:00:00:00".
    let mut streams: Vec<std::collections::HashMap<String, String>> = Vec::new();
    let mut format = std::collections::HashMap::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim_matches('"').to_string();
        if let Some(rest) = k.strip_prefix("streams_stream_") {
            let Some((n, key)) = rest.split_once('_') else { continue };
            let Ok(n) = n.parse::<usize>() else { continue };
            if streams.len() <= n { streams.resize_with(n + 1, Default::default); }
            streams[n].insert(key.to_string(), v);
        } else if let Some(key) = k.strip_prefix("format_") {
            format.insert(key.to_string(), v);
        }
    }
    let audio_tracks = streams.iter().filter(|s| s.get("codec_type").is_some_and(|t| t == "audio")).count();
    let v = streams.iter().find(|s| s.get("codec_type").is_some_and(|t| t == "video")).ok_or_else(|| Error::Open("no video track (not a movie, or a codec this FFmpeg can't read)".into()))?;
    let num = |m: &std::collections::HashMap<String, String>, k: &str| m.get(k).and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite());
    let (width, height) = (num(v, "width").unwrap_or(0.0) as u32, num(v, "height").unwrap_or(0.0) as u32);
    if width == 0 || height == 0 {
        return Err(Error::Open("the video track has no size".into()));
    }
    let fps = v.get("avg_frame_rate").and_then(|r| ratio(r)).or_else(|| v.get("r_frame_rate").and_then(|r| ratio(r))).filter(|f| *f < 1000.0).unwrap_or(25.0);
    let first_pts = num(v, "start_time").or_else(|| num(&format, "start_time")).unwrap_or(0.0);
    let duration = num(v, "duration").or_else(|| num(&format, "duration").map(|d| d - (first_pts - num(&format, "start_time").unwrap_or(0.0)))).unwrap_or(0.0).max(1.0 / fps);
    // The start timecode as the file's timecode track (mov/mp4 tmcd) or tag says it; ";" is drop frame.
    let tc = v.get("tags_timecode").or_else(|| streams.iter().find_map(|s| s.get("tags_timecode"))).or_else(|| format.get("tags_timecode"));
    let drop_frame = tc.is_some_and(|t| t.contains(';') || t.contains('.'));
    let rate = timecode::Rate { fps, df: drop_frame };
    let start_frame = tc.and_then(|t| timecode::tc_to_frames(&t.replace('.', ";"), rate)).unwrap_or(0);
    Ok(Probe { info: Info { width, height, duration, fps, drop_frame, start_frame }, audio_tracks })
}

/// One ffmpeg decoding forward from frame `next`, RGBA at the picture's size.
struct Reader {
    child: Child,
    out: ChildStdout,
    next: i64,
}

impl Reader {
    fn start(path: &Path, info: &Info, from: i64) -> Result<Reader> {
        // Seek a quarter frame before frame `from`, so it is the first out (ffmpeg drops what comes before -ss).
        let at = ((from as f64 - 0.25) / info.fps).max(0.0);
        let mut c = ffmpeg();
        let mut child = gpu(&mut c)
            .args(["-ss", &format!("{at:.6}")])
            .arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-an", "-sn", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-vf", &format!("scale={}:{}:flags=bicubic", info.width, info.height), "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(missing)?;
        let out = child.stdout.take().ok_or_else(|| Error::Decode("ffmpeg gave no output".into()))?;
        Ok(Reader { child, out, next: from })
    }
    /// The next frame's pixels, or None at the end.
    fn read(&mut self, buf: &mut [u8]) -> Result<bool> {
        let mut got = 0;
        while got < buf.len() {
            match self.out.read(&mut buf[got..]) {
                Ok(0) => return if got == 0 { Ok(false) } else { Err(Error::Decode("the picture stopped part way through a frame".into())) },
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Decode(e.to_string())),
            }
        }
        self.next += 1;
        Ok(true)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A picture file decoded by ffmpeg.
pub struct FfSource {
    path: PathBuf,
    info: Info,
    reader: Option<Reader>,
    /// The frame last read (`cur.0` its index) and its pixels: a request for it again costs nothing.
    cur: Option<(i64, Vec<u8>)>,
    /// The index past the last frame, once the reader has met the end.
    end: Option<i64>,
}

impl FfSource {
    fn bytes(&self) -> usize { self.info.width as usize * self.info.height as usize * 4 }
}

impl FrameSource for FfSource {
    fn open(path: &Path) -> Result<Self> {
        let p = probe(path)?;
        Ok(FfSource { path: path.to_path_buf(), info: p.info, reader: None, cur: None, end: None })
    }
    fn info(&self) -> &Info { &self.info }
    fn seek(&mut self, _t: f64) -> Result<()> {
        // The next frame_at starts its own reader where it needs one.
        self.reader = None;
        Ok(())
    }
    fn frame_at(&mut self, t: f64) -> Result<Frame> {
        let mut want = self.info.index_at(t);
        if let Some(e) = self.end { want = want.min(e - 1).max(0); }
        if let Some((i, px)) = &self.cur && *i == want {
            return Ok(Frame { index: want, width: self.info.width, height: self.info.height, rgba: px.clone() });
        }
        let ahead = (2.0 * self.info.fps).ceil() as i64;
        let fits = self.reader.as_ref().is_some_and(|r| r.next <= want && want <= r.next + ahead);
        if !fits {
            self.reader = None;
            self.reader = Some(Reader::start(&self.path, &self.info, want)?);
        }
        let mut px = self.cur.take().map(|c| c.1).filter(|b| b.len() == self.bytes()).unwrap_or_else(|| vec![0; self.bytes()]);
        let mut have: Option<i64> = None;
        let mut tries = 0;
        loop {
            let r = self.reader.as_mut().expect("started above");
            if r.next > want { break; }
            let idx = r.next;
            if r.read(&mut px)? {
                have = Some(idx);
            } else {
                // The end: the last frame stays. A jump past it (the file is shorter than it said) reads a second
                // before it again, a few times at most.
                self.end = Some(self.end.map_or(idx, |e| e.min(idx)));
                self.reader = None;
                if have.is_none() && idx > 0 && tries < 4 {
                    tries += 1;
                    let back = (idx - self.info.fps.ceil() as i64).max(0);
                    self.reader = Some(Reader::start(&self.path, &self.info, back)?);
                    want = i64::MAX; // read to the end: the last frame is the one
                    continue;
                }
                break;
            }
        }
        let index = have.ok_or_else(|| Error::Decode("no frame at that time".into()))?;
        self.cur = Some((index, px.clone()));
        Ok(Frame { index, width: self.info.width, height: self.info.height, rgba: px })
    }
    fn thumb_at(&mut self, t: f64, tolerance: f64, w: u32, h: u32) -> Option<Vec<u8>> {
        if w == 0 || h == 0 { return None; }
        let t = t.clamp(0.0, (self.info.duration - 0.5 / self.info.fps).max(0.0));
        let mut c = ffmpeg();
        // Within half a second or so the keyframe before will do: decode keyframes only, much quicker.
        if tolerance >= 0.5 { c.args(["-skip_frame", "nokey", "-noaccurate_seek"]); }
        let out = gpu(&mut c)
            .args(["-ss", &format!("{t:.6}")])
            .arg("-i")
            .arg(&self.path)
            .args(["-map", "0:v:0", "-frames:v", "1", "-an", "-sn", "-f", "rawvideo", "-pix_fmt", "bgra"])
            .args(["-vf", &format!("scale={w}:{h}:flags=area")])
            .arg("-")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let n = w as usize * h as usize * 4;
        (out.status.success() && out.stdout.len() >= n).then(|| {
            let mut b = out.stdout;
            b.truncate(n);
            // Opaque, as the promise says.
            b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            b
        })
    }
}

/// A frame as a JPEG (ffmpeg's own MJPEG encoder), `quality` 0..1.
pub fn write_jpeg(path: &Path, f: &Frame, quality: f64) -> Result<()> {
    if f.rgba.len() < f.width as usize * f.height as usize * 4 || f.width == 0 || f.height == 0 {
        return Err(Error::Decode("frame smaller than its size".into()));
    }
    // qscale 2 is the best, 31 the worst.
    let q = (2.0 + (1.0 - quality.clamp(0.0, 1.0)) * 29.0).round() as i64;
    let mut child = ffmpeg()
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", f.width, f.height), "-i", "-"])
        .args(["-frames:v", "1", "-q:v", &q.to_string(), "-pix_fmt", "yuvj444p", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(missing)?;
    let wrote = child.stdin.take().map(|mut i| i.write_all(&f.rgba[..f.width as usize * f.height as usize * 4]));
    let out = child.wait_with_output().map_err(|e| Error::Decode(e.to_string()))?;
    if !out.status.success() || !matches!(wrote, Some(Ok(()))) {
        return Err(Error::Decode(said(&out.stderr, &format!("can't write {}", path.display()))));
    }
    Ok(())
}

/// The first H.264 encoder this ffmpeg has and its options: libx264, else OpenH264. The person's own program, so its
/// licence is theirs; Togeda ships neither.
pub(crate) fn h264(quality_args: bool) -> Result<Vec<String>> {
    let out = ffmpeg().args(["-encoders"]).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(missing)?;
    let list = String::from_utf8_lossy(&out.stdout);
    let has = |n: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(n));
    let args: &[&str] = if has("libx264") {
        if quality_args { &["-c:v", "libx264", "-preset", "medium", "-crf", "16"] } else { &["-c:v", "libx264", "-preset", "medium"] }
    } else if has("libopenh264") {
        if quality_args { &["-c:v", "libopenh264", "-b:v", "20M"] } else { &["-c:v", "libopenh264"] }
    } else {
        return Err(Error::Unsupported("this FFmpeg has no H.264 encoder (libx264 or OpenH264)"));
    };
    Ok(args.iter().map(|s| s.to_string()).collect())
}

/// Runs ffmpeg with `-progress` on stdout and reports how far it got against `seconds` (0..1, `f64` bits).
fn run_with_progress(mut c: Command, seconds: f64, progress: Option<&AtomicU64>) -> std::result::Result<(), String> {
    let mut child = c
        .args(["-progress", "pipe:1", "-nostats"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing(e).to_string())?;
    let stderr = child.stderr.take();
    let errs = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(mut e) = stderr { let _ = e.read_to_end(&mut s); }
        s
    });
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(|l| l.ok()) {
            if let (Some(us), Some(p)) = (line.strip_prefix("out_time_us="), progress)
                && let Ok(us) = us.trim().parse::<f64>()
                && seconds > 0.0
            {
                p.store((us / 1e6 / seconds).clamp(0.0, 0.99).to_bits(), Ordering::Relaxed);
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errs = errs.join().unwrap_or_default();
    if status.success() { Ok(()) } else { Err(said(&errs, "ffmpeg stopped")) }
}

/// Make Playable Copy: an H.264 `.mov` of `src` (same frames, its sound as AAC, same timecode) into `dir` as
/// "<name> (H.264).mov", never over an earlier copy. Blocks until done.
pub fn make_playable_copy(src: &Path, dir: &Path, progress: &AtomicU64) -> Result<PathBuf> {
    let p = probe(src)?;
    let enc = h264(true)?;
    std::fs::create_dir_all(dir).map_err(|e| Error::Open(e.to_string()))?;
    let base = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Picture".into());
    let mut to = dir.join(format!("{base} (H.264).mov"));
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{base} (H.264 {n}).mov"));
        n += 1;
    }
    let mut c = ffmpeg();
    c.arg("-i").arg(src).args(["-map", "0:v:0", "-map", "0:a?", "-map_metadata", "0", "-pix_fmt", "yuv420p"]).args(&enc);
    c.args(["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]);
    // The timecode track: ffmpeg writes one when the video stream says where it starts.
    if p.info.start_frame > 0 { c.args(["-timecode", &p.info.timecode(0)]); }
    c.arg(&to);
    if let Err(why) = run_with_progress(c, p.info.duration, Some(progress)) {
        let _ = std::fs::remove_file(&to);
        return Err(Error::Decode(why));
    }
    progress.store(1.0f64.to_bits(), Ordering::Relaxed);
    Ok(to)
}

/// The video's own sound as a 24-bit WAV at `dst`, at its own rate and channels (every audio track mixed).
pub fn export_sound(src: &Path, dst: &Path) -> Result<()> {
    let p = probe(src)?;
    if p.audio_tracks == 0 { return Err(Error::Decode("the video has no sound".into())); }
    let mut c = ffmpeg();
    c.arg("-i").arg(src).arg("-vn");
    if p.audio_tracks > 1 {
        c.args(["-filter_complex", &format!("amix=inputs={}:normalize=0", p.audio_tracks)]);
    } else {
        c.args(["-map", "0:a:0"]);
    }
    c.args(["-c:a", "pcm_s24le", "-y"]).arg(dst);
    if let Err(why) = run_with_progress(c, p.info.duration, None) {
        let _ = std::fs::remove_file(dst);
        return Err(Error::Decode(why));
    }
    Ok(())
}
