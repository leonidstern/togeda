//! Time of one engine snapshot of a project: `cargo run --release -p togeda-snapshot --example bench -- file.togeda`.
use std::time::Instant;
fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/big.togeda").into());
    let song = togeda_project::open_song(std::path::Path::new(&path)).expect("open");
    let med = |f: &mut dyn FnMut()| { let mut v: Vec<f64> = (0..15).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).collect(); v.sort_by(|a, b| a.total_cmp(b)); v[7] };
    let tl = song.timeline();
    let timeline = med(&mut || { std::hint::black_box(song.timeline()); });
    let mut input = togeda_snapshot::adapter::from_project(&tl, 48000.0, &|_| Some(4.8e6));
    let adapter = med(&mut || { input = togeda_snapshot::adapter::from_project(&tl, 48000.0, &|_| Some(4.8e6)); });
    let mut bytes = 0;
    let build = med(&mut || { bytes = togeda_snapshot::build(&input).bytes.len(); });
    println!("snapshot: clips={} files={} timeline_ms={timeline:.2} adapter_ms={adapter:.2} build_ms={build:.2} bytes={bytes}", input.clips.len(), input.files.len());
}
