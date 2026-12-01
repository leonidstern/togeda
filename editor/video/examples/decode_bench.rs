//! Decode timing for a picture file: `cargo run --release --example decode_bench -- movie.mov` (macOS), or `--fake`.
//! Prints the file's info, then ms per frame for sequential decoding, for jumps (seek + decode) and through the
//! FrameCache (how long `want` takes on the calling thread, which is what the render thread would pay).
use std::{path::Path, time::Instant};
use togeda_video::{FakeSource, FrameCache, FrameSource, open_native};

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "--fake".into());
    let mut src: Box<dyn FrameSource> = if arg == "--fake" {
        Box::new(FakeSource::new(1280, 720, 24.0, 2400))
    } else {
        match open_native(Path::new(&arg)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    };
    let info = src.info().clone();
    println!("{}x{} {:.3} fps{} {:.2} s, {} frames, starts at {}", info.width, info.height, info.fps, if info.drop_frame { " drop" } else { "" }, info.duration, info.frames(), info.timecode(0));

    let n = 120.min(info.frames());
    let t0 = Instant::now();
    let mut ok = 0;
    for i in 0..n {
        match src.frame_at(info.time_of(i) + 0.5 / info.fps) {
            Ok(f) => {
                assert_eq!(f.index, i);
                ok += 1;
            }
            Err(e) => {
                eprintln!("frame {i}: {e}");
                break;
            }
        }
    }
    println!("sequential: {ok} frames, {:.2} ms/frame", t0.elapsed().as_secs_f64() * 1000.0 / ok.max(1) as f64);

    let jumps = 12;
    let t0 = Instant::now();
    for k in 0..jumps {
        let i = (k * 7919) % info.frames().max(1);
        if let Err(e) = src.frame_at(info.time_of(i) + 0.5 / info.fps) {
            eprintln!("jump to {i}: {e}");
        }
    }
    println!("jumps: {jumps} seeks, {:.2} ms each", t0.elapsed().as_secs_f64() * 1000.0 / jumps as f64);

    let cache = FrameCache::new(src, 24, 6);
    let (mut worst, mut shown_exact) = (0.0f64, 0);
    let frames = n.min(96);
    for i in 0..frames {
        std::thread::sleep(std::time::Duration::from_secs_f64(1.0 / info.fps));
        let t0 = Instant::now();
        let s = cache.want(info.time_of(i), true);
        worst = worst.max(t0.elapsed().as_secs_f64() * 1000.0);
        shown_exact += s.is_some_and(|s| s.exact) as i64;
    }
    println!("cache, played in real time: {shown_exact}/{frames} frames exact, worst `want` {worst:.3} ms on the caller");
    if let Some(e) = cache.error() {
        eprintln!("decoder said: {e}");
    }
}
