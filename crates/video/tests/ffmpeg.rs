//! The Linux picture source (src/ffmpeg.rs) on a real file: the fake source's numbered frames encoded by ffmpeg, then
//! read back frame by frame, by jumps, as thumbs, and the timecode track. Skipped where ffmpeg isn't installed.
#![cfg(target_os = "linux")]
use std::io::Write;
use std::process::{Command, Stdio};
use togeda_video::{FakeSource, FfSource, FrameSource, fake};

fn have_ffmpeg() -> bool { Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }

/// A movie of `frames` numbered frames at 24 fps, 01:00:00:00 at its start, with a tone as its sound.
fn movie(dir: &std::path::Path, frames: i64, ext: &str) -> std::path::PathBuf {
    let (w, h) = (320u32, 180u32);
    let path = dir.join(format!("numbers.{ext}"));
    let mut c = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", "24", "-i", "-"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-shortest"])
        .args(["-c:v", "mjpeg", "-q:v", "2", "-g", "12", "-c:a", "pcm_s16le", "-timecode", "01:00:00:00", "-y"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut src = FakeSource::new(w, h, 24.0, frames);
    let mut stdin = c.stdin.take().unwrap();
    for i in 0..frames {
        stdin.write_all(&src.frame_at(i as f64 / 24.0).unwrap().rgba).unwrap();
    }
    drop(stdin);
    assert!(c.wait().unwrap().success());
    path
}

#[test]
fn frames_jumps_thumbs_and_timecode() {
    if !have_ffmpeg() {
        eprintln!("skipped: no ffmpeg");
        return;
    }
    let dir = std::env::temp_dir().join(format!("togeda-ff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = movie(&dir, 96, "mov");
    let mut s = FfSource::open(&path).unwrap();
    let i = s.info().clone();
    assert_eq!((i.width, i.height), (320, 180));
    assert!((i.fps - 24.0).abs() < 1e-6, "fps {}", i.fps);
    assert_eq!(i.frames(), 96);
    assert_eq!(i.start_frame, 24 * 3600, "01:00:00:00 at 24 fps");
    assert_eq!(i.timecode(0), "01:00:00:00");
    // Forward, frame by frame.
    for n in 0..30 {
        let f = s.frame_at(n as f64 / 24.0).unwrap();
        assert_eq!(fake::read_number(&f), Some(n), "frame {n}");
    }
    // A jump back, a jump far ahead, the same frame again, past the end.
    for (t, n) in [(0.5, 12), (3.5, 84), (3.5, 84), (0.0, 0), (99.0, 95)] {
        let f = s.frame_at(t).unwrap();
        assert_eq!((f.index, fake::read_number(&f)), (n, Some(n)), "at {t}");
    }
    // A thumb at an exact size, opaque.
    let b = s.thumb_at(2.0, 0.0, 64, 36).unwrap();
    assert_eq!(b.len(), 64 * 36 * 4);
    assert!(b.chunks(4).all(|p| p[3] == 255));
    // A still as JPEG, the guide audio as a 24-bit WAV.
    let f = s.frame_at(1.0).unwrap();
    togeda_video::write_jpeg(&dir.join("still.jpg"), &f, 0.85).unwrap();
    assert!(std::fs::read(dir.join("still.jpg")).unwrap().starts_with(&[0xff, 0xd8]));
    togeda_video::export_sound(&path, &dir.join("guide.wav")).unwrap();
    let wav = std::fs::read(dir.join("guide.wav")).unwrap();
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 24, "24-bit");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playable_copy_keeps_frames_and_timecode() {
    if !have_ffmpeg() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("togeda-ff-copy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = movie(&dir, 48, "mov");
    let prog = std::sync::atomic::AtomicU64::new(0);
    let copy = match togeda_video::make_playable_copy(&path, &dir.join("Picture"), &prog) {
        Ok(c) => c,
        Err(togeda_video::Error::Unsupported(why)) => return eprintln!("skipped: {why}"),
        Err(e) => panic!("{e}"),
    };
    assert!(copy.ends_with("Picture/numbers (H.264).mov"), "{copy:?}");
    assert_eq!(f64::from_bits(prog.load(std::sync::atomic::Ordering::Relaxed)), 1.0);
    let mut s = FfSource::open(&copy).unwrap();
    assert_eq!(s.info().frames(), 48);
    assert_eq!(s.info().start_frame, 24 * 3600);
    for n in [0, 1, 23, 47] {
        assert_eq!(fake::read_number(&s.frame_at(n as f64 / 24.0).unwrap()), Some(n), "frame {n} after H.264");
    }
    // A second copy doesn't overwrite the first.
    let again = togeda_video::make_playable_copy(&path, &dir.join("Picture"), &prog).unwrap();
    assert!(again.ends_with("Picture/numbers (H.264 2).mov"), "{again:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
