//! Old, broken and odd files through the editor's own readers (rec 12; the audio corpus is the engine's,
//! native/tests/media-corpus-test.cpp): random Standard MIDI Files (a fuzzer that writes plausible files, then
//! cuts and flips them), .dawproject and .aaf files cut short and with bytes flipped, .togeda projects the same, and
//! WAV headers through the editor's own reads (time stamp, ACID tempo, length). Every file here is made by the test or
//! comes from the repo's fixtures. Rules: each read returns (a result or an error with words), within its time
//! limit, without a panic; what a read returns is sane (MIDI notes in 0-127, finite, after 0); and a bad file read
//! between good ones changes nothing for them.
//!
//! `TOGEDA_CORPUS_ROUNDS` (default 1) multiplies the cases; `TOGEDA_CORPUS_SEED` picks another seed.
use editor_core::clip_edit::{midi_import_clips, read_smf};
use editor_core::edit::EditDoc;
use editor_core::{import, project_import, trackcopy};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 { if n == 0 { 0 } else { self.next() % n } }
    fn chance(&mut self, k: u64) -> bool { self.below(k) == 0 }
    fn byte(&mut self) -> u8 { self.next() as u8 }
}

fn rounds() -> u64 { std::env::var("TOGEDA_CORPUS_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1) }
fn seed() -> u64 { std::env::var("TOGEDA_CORPUS_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(12).max(1) }

/// Runs `f` on a thread of its own: Ok(its answer), or why not ("panicked: …", "took longer than …").
fn guarded<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        let _ = tx.send(r.map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
    });
    match rx.recv_timeout(limit) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(m)) => Err(format!("panicked: {m}")),
        Err(_) => Err(format!("took longer than {:.0} s", limit.as_secs_f64())),
    }
}

fn mutants(rng: &mut Rng, good: &[u8], flips: usize) -> Vec<(String, Vec<u8>)> {
    let mut v = vec![];
    for cut in [0, 3, 4, 13, 14, 22, good.len() / 3, good.len() / 2, good.len().saturating_sub(1)] {
        if cut < good.len() { v.push((format!("cut {cut}"), good[..cut].to_vec())); }
    }
    for f in 0..flips {
        let mut b = good.to_vec();
        if b.is_empty() { break; }
        let n = 1 + rng.below(12) as usize;
        let span = if f % 2 == 0 { b.len().min(256) } else { b.len() };
        for _ in 0..n { let i = rng.below(span as u64) as usize; b[i] ^= rng.byte().max(1); }
        v.push((format!("flip {f}"), b));
    }
    v
}

// ---------------- MIDI ----------------

fn vlq(o: &mut Vec<u8>, mut n: u32) {
    let mut bytes = vec![(n & 0x7f) as u8];
    n >>= 7;
    while n > 0 { bytes.push((n & 0x7f) as u8 | 0x80); n >>= 7; }
    bytes.reverse();
    o.extend(bytes);
}

/// A Standard MIDI File as a sequencer might write one, with the odd corners: running status, note on at
/// velocity 0, notes never let go, long deltas, sysex, metas with odd names, chunks of other kinds, chunk lengths
/// that lie, SMPTE or zero division.
fn smf(rng: &mut Rng) -> Vec<u8> {
    let mut f = b"MThd".to_vec();
    f.extend(6u32.to_be_bytes());
    let tracks = 1 + rng.below(5) as u16;
    f.extend((rng.below(3) as u16).to_be_bytes());
    f.extend(tracks.to_be_bytes());
    let division: u16 = match rng.below(12) { 0 => 0, 1 => 0xE728, 2 => 1, 3 => 0x7FFF, _ => [96, 192, 480, 960][rng.below(4) as usize] };
    f.extend(division.to_be_bytes());
    for _ in 0..tracks {
        if rng.chance(8) {
            f.extend(b"XFIH");
            f.extend(5u32.to_be_bytes());
            f.extend([1, 2, 3, 4, 5]);
        }
        let mut t = vec![];
        let mut running = 0u8;
        for _ in 0..rng.below(200) {
            let delta = match rng.below(20) { 0 => 0x0FFF_FFFF, 1 => rng.below(1 << 21) as u32, _ => rng.below(500) as u32 };
            vlq(&mut t, delta);
            let ch = rng.below(16) as u8;
            match rng.below(14) {
                0..=5 => {
                    let status = 0x90 | ch;
                    if status != running || rng.chance(2) { t.push(status); running = status; }
                    t.push(rng.below(128) as u8);
                    t.push(if rng.chance(4) { 0 } else { 1 + rng.below(127) as u8 });
                }
                6..=8 => {
                    let status = 0x80 | ch;
                    if status != running || rng.chance(2) { t.push(status); running = status; }
                    t.push(rng.below(128) as u8);
                    t.push(rng.below(128) as u8);
                }
                9 => { t.extend([0xB0 | ch, rng.below(128) as u8, rng.below(128) as u8]); running = 0xB0 | ch; }
                10 => { t.extend([0xC0 | ch, rng.below(128) as u8]); running = 0xC0 | ch; }
                11 => { t.extend([0xE0 | ch, rng.byte() & 0x7f, rng.byte() & 0x7f]); running = 0xE0 | ch; }
                12 => {
                    let n = rng.below(40) as u32;
                    t.push(if rng.chance(2) { 0xF0 } else { 0xF7 });
                    vlq(&mut t, if rng.chance(10) { 0x0FFF_FFFF } else { n });
                    for _ in 0..n { t.push(rng.byte() & 0x7f); }
                    running = 0;
                }
                _ => {
                    let kind = [0x01, 0x03, 0x51, 0x58, 0x59, 0x7F][rng.below(6) as usize];
                    let body: Vec<u8> = match kind {
                        0x03 => (0..rng.below(30)).map(|_| if rng.chance(5) { 0 } else { rng.byte() }).collect(),
                        0x51 => vec![rng.byte(), rng.byte(), rng.byte()],
                        _ => (0..rng.below(8)).map(|_| rng.byte()).collect(),
                    };
                    t.extend([0xFF, kind]);
                    vlq(&mut t, body.len() as u32);
                    t.extend(body);
                    running = 0;
                }
            }
        }
        if !rng.chance(6) { t.extend([0x00, 0xFF, 0x2F, 0x00]); }
        f.extend(b"MTrk");
        let len = match rng.below(15) { 0 => t.len() as u32 + 1000, 1 => (t.len() as u32) / 2, 2 => u32::MAX, _ => t.len() as u32 };
        f.extend(len.to_be_bytes());
        f.extend(t);
    }
    f
}

#[test]
fn midi_files_read_or_say_why() {
    let mut rng = Rng(seed());
    let (mut read, mut refused, mut cases) = (0usize, 0usize, 0usize);
    let mut problems: Vec<String> = vec![];
    let began = Instant::now();
    for i in 0..(1500 * rounds()) {
        let good = smf(&mut rng);
        let mut set = vec![("as written".to_string(), good.clone())];
        if i % 5 == 0 { set.extend(mutants(&mut rng, &good, 2)); }
        for (how, b) in set {
            cases += 1;
            let what = format!("file {i} ({how}, {} bytes)", b.len());
            match guarded(Duration::from_secs(10), move || {
                let parts = read_smf(&b)?;
                let clips = midi_import_clips(&parts, 3840.0);
                Ok::<_, String>((parts, clips))
            }) {
                Err(why) => problems.push(format!("{what}: {why}")),
                Ok(Err(e)) => { refused += 1; if e.trim().is_empty() { problems.push(format!("{what}: refused without a reason")); } }
                Ok(Ok((parts, clips))) => {
                    read += 1;
                    for p in &parts {
                        for n in &p.notes {
                            if !(0..=127).contains(&n.p) || !(0..=127).contains(&n.v) || !n.t.is_finite() || n.t < 0.0 || !n.d.is_finite() || n.d <= 0.0 {
                                problems.push(format!("{what}: a note out of range in \"{}\": pitch {}, velocity {}, at {}, {} long", p.name, n.p, n.v, n.t, n.d));
                                break;
                            }
                        }
                    }
                    for (name, ticks, notes) in &clips {
                        if !ticks.is_finite() || *ticks <= 0.0 || notes.iter().any(|n| !n.1.is_finite() || !n.2.is_finite()) {
                            problems.push(format!("{what}: clip \"{name}\" {ticks} ticks long with numbers that aren't"));
                        }
                    }
                }
            }
        }
    }
    eprintln!("MIDI: {cases} files, {read} read, {refused} refused with a reason, {:.1} s", began.elapsed().as_secs_f64());
    problems.truncate(20);
    assert!(problems.is_empty(), "MIDI files that broke the reader:\n{}", problems.join("\n"));
}

// ---------------- WAV headers the editor reads itself ----------------

fn wav(bits: u16, ch: u16, rate: u32, frames: u32, extra: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    let mut fmt = vec![];
    fmt.extend(if bits == 32 { 3u16 } else { 1u16 }.to_le_bytes());
    fmt.extend(ch.to_le_bytes());
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * ch as u32 * bits as u32 / 8).to_le_bytes());
    fmt.extend((ch * bits / 8).to_le_bytes());
    fmt.extend(bits.to_le_bytes());
    let mut chunk = |id: &[u8; 4], b: &[u8]| {
        body.extend(id);
        body.extend((b.len() as u32).to_le_bytes());
        body.extend(b);
        if b.len() % 2 == 1 { body.push(0); }
    };
    chunk(b"fmt ", &fmt);
    for (id, b) in extra { chunk(id, b); }
    chunk(b"data", &vec![0x11; (frames * ch as u32 * bits as u32 / 8) as usize]);
    let mut f = b"RIFF".to_vec();
    f.extend((body.len() as u32).to_le_bytes());
    f.extend(body);
    f
}

#[test]
fn wav_headers_the_editor_reads_never_panic() {
    let mut rng = Rng(seed() ^ 0x5157);
    let mut bext = vec![0u8; 602];
    bext[338..346].copy_from_slice(&(3600u64 * 48000).to_le_bytes());
    let mut acid = vec![0u8; 24];
    acid[20..24].copy_from_slice(&120f32.to_le_bytes());
    let goods = [
        wav(16, 2, 48000, 4800, &[]),
        wav(24, 1, 44100, 4410, &[(b"bext", bext.clone())]),
        wav(32, 6, 96000, 960, &[(b"acid", acid.clone()), (b"LIST", b"INFOINAM\x03\0\0\0ab\0\0".to_vec())]),
        wav(8, 1, 8000, 0, &[]),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut problems = vec![];
    let mut cases = 0;
    for (k, good) in goods.iter().enumerate() {
        let mut set = vec![("whole".to_string(), good.clone())];
        set.extend(mutants(&mut rng, good, 40 * rounds() as usize));
        for (how, b) in set {
            cases += 1;
            let p = dir.path().join(format!("w{k}-{cases}.wav"));
            std::fs::write(&p, &b).unwrap();
            let what = format!("wav {k} ({how})");
            let got = guarded(Duration::from_secs(5), move || {
                let _ = import::stamp_of(&b);
                let _ = editor_core::warp_plan::bpm_from_acid(&b);
                let _ = import::wav_frames(&b);
                import::local(&p, &b, 48000.0).map(|s| s.frames)
            });
            match got {
                Err(why) => problems.push(format!("{what}: {why}")),
                Ok(Ok(frames)) if !frames.is_finite() || frames < 0.0 => problems.push(format!("{what}: {frames} frames")),
                Ok(Err(e)) if e.to_string().trim().is_empty() => problems.push(format!("{what}: refused without a reason")),
                _ => {}
            }
        }
    }
    assert!(problems.is_empty(), "{cases} WAV files; these broke the editor's own reads:\n{}", problems.join("\n"));
}

// ---------------- Projects: .dawproject, .aaf, .togeda ----------------

fn fixtures() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures") }

fn dawproject() -> Vec<u8> {
    use std::io::Write;
    let xml = r##"<?xml version="1.0"?>
<Project version="1.0"><Application name="Bitwig Studio" version="5"/>
<Transport><Tempo unit="bpm" value="100"/><TimeSignature numerator="4" denominator="4"/></Transport>
<Structure><Track contentType="audio" id="t1" name="Drums"><Channel role="regular" volume="0.8"/></Track>
<Track contentType="notes" id="t2" name="Keys"><Channel role="regular"/></Track></Structure>
<Arrangement><Lanes timeUnit="beats"><Lanes track="t1"><Clips><Clip time="4" duration="4" name="Beat"><Audio><File path="audio/beat.wav"/></Audio></Clip></Clips></Lanes>
<Lanes track="t2"><Clips><Clip time="0" duration="4"><Notes><Note time="0" duration="1" key="60" vel="0.8"/><Note time="1" duration="1" key="64" vel="0.5"/></Notes></Clip></Clips></Lanes></Lanes></Arrangement></Project>"##;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("project.xml", o).unwrap();
    z.write_all(xml.as_bytes()).unwrap();
    z.start_file("audio/beat.wav", o).unwrap();
    z.write_all(&wav(16, 1, 48000, 48000, &[])).unwrap();
    z.finish().unwrap().into_inner()
}

/// Reads each file the way File › Import Audio… does (prepare, open, plan, copy the audio, place into a project);
/// Ok(tracks placed) or the error's words.
fn import_into(file: PathBuf, dest: PathBuf) -> Result<usize, String> {
    let mut d = EditDoc::open(&dest, "t").map_err(|e| format!("the test's project: {e}"))?;
    let mut inc = project_import::read(&file).map_err(|e| e.to_string())?;
    let plan = inc.plan();
    let folder = d.path.parent().unwrap().to_path_buf();
    let (kept, missing) = trackcopy::copy_files(&inc.dirs(), &plan.need.blobs, &folder).map_err(|e| e.to_string())?;
    let done = project_import::place(&mut d, &mut inc, &plan, None, kept, missing);
    Ok(done.got.tracks.len())
}

#[test]
fn project_files_import_or_say_why_and_a_bad_one_leaves_the_rest() {
    let mut rng = Rng(seed() ^ 0xDA0);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Projects");
    std::fs::create_dir_all(&root).unwrap();
    let mut goods: Vec<(String, Vec<u8>)> = vec![("Band.dawproject".into(), dawproject())];
    goods.push(("reel.aaf".into(), std::fs::read(fixtures().join("reel.aaf")).unwrap()));
    // An AAF whose media lives elsewhere: refused with words whole (no audio reachable), and its damaged copies too.
    goods.push(("linked.aaf".into(), std::fs::read(fixtures().join("linked.aaf")).unwrap()));
    let (mut problems, mut cases, mut imported, mut refused) = (vec![], 0, 0, 0);
    let began = Instant::now();
    let mut bad_files: Vec<PathBuf> = vec![];
    let mut good_files: Vec<PathBuf> = vec![];
    for (name, good) in &goods {
        let linked = name == "linked.aaf";
        let mut set = vec![((if linked { "whole, media elsewhere" } else { "whole" }).to_string(), good.clone())];
        set.extend(mutants(&mut rng, good, 6 * rounds() as usize));
        for (how, b) in set {
            cases += 1;
            let f = dir.path().join(format!("{cases}-{name}"));
            std::fs::write(&f, &b).unwrap();
            if how == "whole" { good_files.push(f.clone()); } else { bad_files.push(f.clone()); }
            let dest = editor_core::projects::create(&root, Some(&format!("P{cases}"))).unwrap();
            let what = format!("{name} ({how})");
            match guarded(Duration::from_secs(30), move || import_into(f, dest)) {
                Err(why) => problems.push(format!("{what}: {why}")),
                Ok(Ok(n)) => {
                    imported += 1;
                    if how == "whole" && n == 0 { problems.push(format!("{what}: a whole file placed no tracks")); }
                    if linked && how.starts_with("whole") { problems.push(format!("{what}: imported though its media is elsewhere")); }
                }
                Ok(Err(e)) => {
                    refused += 1;
                    if how == "whole" { problems.push(format!("{what}: a whole file was refused: {e}")); }
                    if e.trim().is_empty() { problems.push(format!("{what}: refused without a reason")); }
                }
            }
        }
    }
    // One project takes them all in a row, the bad among the good (the app goes on past a file that fails).
    let dest = editor_core::projects::create(&root, Some("All")).unwrap();
    let order: Vec<PathBuf> = bad_files.iter().take(12).cloned().chain(good_files.iter().cloned()).collect();
    let goods_n = good_files.len();
    match guarded(Duration::from_secs(120), move || {
        let mut ok = 0;
        for (i, f) in order.iter().enumerate() {
            let r = import_into(f.clone(), dest.clone());
            if i >= order.len() - goods_n && r.is_ok_and(|n| n > 0) { ok += 1; }
        }
        ok
    }) {
        Ok(n) if n == goods_n => {}
        Ok(n) => problems.push(format!("after bad files, only {n} of {goods_n} good ones imported into one project")),
        Err(why) => problems.push(format!("bad and good files into one project: {why}")),
    }
    eprintln!("projects: {cases} files, {imported} imported, {refused} refused with a reason, {:.1} s", began.elapsed().as_secs_f64());
    assert!(problems.is_empty(), "project files that broke the import:\n{}", problems.join("\n"));
}

#[test]
fn togeda_files_open_or_say_why() {
    let mut rng = Rng(seed() ^ 0x7064);
    let dir = tempfile::tempdir().unwrap();
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
    let (mut problems, mut cases, mut opened) = (vec![], 0, 0);
    for f in ["format/full.togeda", "parity/hostile.togeda", "parity/tempo.togeda"] {
        let good = std::fs::read(fx.join(f)).unwrap();
        let mut set = vec![("whole".to_string(), good.clone())];
        set.extend(mutants(&mut rng, &good, 8 * rounds() as usize));
        for (how, b) in set {
            cases += 1;
            let p = dir.path().join(format!("{cases}.togeda"));
            std::fs::write(&p, &b).unwrap();
            let what = format!("{f} ({how})");
            match guarded(Duration::from_secs(20), move || EditDoc::open(&p, "t").map(|d| d.song().tracks.len()).map_err(|e| e.to_string())) {
                Err(why) => problems.push(format!("{what}: {why}")),
                Ok(Ok(_)) => opened += 1,
                Ok(Err(e)) => {
                    if how == "whole" { problems.push(format!("{what}: a whole project didn't open: {e}")); }
                    if e.trim().is_empty() { problems.push(format!("{what}: refused without a reason")); }
                }
            }
        }
    }
    eprintln!(".togeda: {cases} files, {opened} opened");
    assert!(problems.is_empty(), ".togeda files that broke opening:\n{}", problems.join("\n"));
}
