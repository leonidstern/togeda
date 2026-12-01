//! cargo run --release --bin bench -- [file.togeda] [runs=5]
//! Cold open = read zip + import Loro snapshot + build Project. Peak RSS = VmHWM (Linux) / ru_maxrss (mac).
use std::{path::PathBuf, time::Instant};
fn peak_rss_mb() -> f64 {
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        if let Some(l) = s.lines().find(|l| l.starts_with("VmHWM:")) {
            return l.split_whitespace().nth(1).and_then(|k| k.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
        }
    }
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let r = u.ru_maxrss as f64;
    if cfg!(target_os = "macos") { r / 1048576.0 } else { r / 1024.0 }
}
fn main() {
    let mut a = std::env::args().skip(1);
    let path = a.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/big.togeda"));
    let runs: usize = a.next().and_then(|r| r.parse().ok()).unwrap_or(5);
    let mut times = vec![];
    let mut last = None;
    for i in 0..runs {
        let t = Instant::now();
        let p = togeda_project::open(&path).expect("open");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("run {}: {:.1} ms{}", i + 1, ms, if i == 0 { " (cold)" } else { "" });
        times.push(ms);
        last = Some(p);
    }
    let p = last.unwrap();
    let mut s = times.clone(); s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("rust: tracks={} clips={} cold_ms={:.1} median_ms={:.1} peak_rss_mb={:.1}", p.tracks.len(), p.clip_count(), times[0], s[s.len() / 2], peak_rss_mb());
}
