//! Times a write of a real project at each `Pack` (real-use profile rec 10): `PACK_FILE=<a .togeda> cargo test
//! -p togeda-project --release --test pack_speed -- --ignored --nocapture`.
use togeda_project::file::{read_parts, write_parts_packed, Pack};

#[test]
#[ignore]
fn working_copy_writes_quicker_than_a_file() {
    let Ok(src) = std::env::var("PACK_FILE") else { return };
    let parts = read_parts(std::path::Path::new(&src)).unwrap();
    let dir = std::env::temp_dir().join(format!("pack-speed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut best = |pack| {
        let out = dir.join("x.togeda");
        let mut ms = f64::MAX;
        for _ in 0..9 {
            let t = std::time::Instant::now();
            write_parts_packed(&out, &parts, 0.0, &[], pack).unwrap();
            ms = ms.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        (ms, std::fs::metadata(&out).unwrap().len())
    };
    let (f, fs) = best(Pack::File);
    let (w, ws) = best(Pack::Working);
    let _ = std::fs::remove_dir_all(&dir);
    println!("file {f:.1} ms {fs} bytes; working {w:.1} ms {ws} bytes");
    assert!(w < f, "the working copy writes quicker");
}
