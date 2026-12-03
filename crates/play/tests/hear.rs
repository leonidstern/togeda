//! `togeda-play` heard, not guessed (Leo 2026-12-03, "need sound on linux for our tests"): the player runs a project
//! with no sound card (`TOGEDA_PLAY_NULL`, the null clock) and `TOGEDA_OUT_WAV` keeps what it played, so this test
//! listens to the output: the mix sounds, `--solo Bass` leaves only the bass (low and slow, no chords), and an edit
//! saved to the project file while it plays is heard (the bass muted goes silent).
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Player { child: Child, stdin: ChildStdin, lines: mpsc::Receiver<String> }

/// A test that fails before `quit` never leaves a player running.
impl Drop for Player {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) { let _ = self.child.kill(); let _ = self.child.wait(); }
    }
}

impl Player {
    fn start(project: &Path, wav: &Path, data: &Path, extra: &[&str]) -> Player {
        let mut child = Command::new(env!("CARGO_BIN_EXE_togeda-play"))
            .arg(project).arg("--json").args(extra)
            .env("TOGEDA_PLAY_NULL", "1").env("TOGEDA_PLAY_TEST", "1")
            .env("TOGEDA_PLUGIN_FORMATS", "test").env("DAW_BRIDGE_FORMATS", "test")
            .env("TOGEDA_OUT_WAV", wav).env("TOGEDA_PLAY_DATA", data).env("HOME", data)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
            .spawn().expect("togeda-play starts");
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) { if tx.send(l).is_err() { break; } });
        let mut p = Player { child, stdin, lines };
        p.wait_for("\"ready\"", 60);
        p
    }
    fn say(&mut self, cmd: &str) { writeln!(self.stdin, "{cmd}").unwrap(); self.stdin.flush().unwrap(); }
    fn wait_for(&mut self, what: &str, secs: u64) -> String {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(l) if l.contains(what) => return l,
                Ok(l) => assert!(!l.contains("\"error\""), "togeda-play said {l}"),
                Err(_) => panic!("togeda-play never said {what} in {secs} s"),
            }
        }
    }
    /// Plays for `secs` from `bar`, waiting until the transport really moves.
    fn play_for(&mut self, bar: u32, secs: f64) {
        self.say(&format!("play {bar}"));
        self.wait_for("\"playing\":true", 20);
        std::thread::sleep(Duration::from_secs_f64(secs));
    }
    fn quit(mut self) {
        self.say("stop");
        self.say("quit");
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Some(st) = self.child.try_wait().unwrap() { assert!(st.success(), "togeda-play quit with {st}"); return; }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        panic!("togeda-play didn't quit");
    }
}

/// The captured WAV (32-bit float, stereo): left + right per frame, and its rate.
fn read_wav(p: &Path) -> (Vec<f32>, u32) {
    let b = std::fs::read(p).unwrap();
    assert_eq!(&b[0..4], b"RIFF", "a WAV");
    let mut i = 12;
    let (mut rate, mut ch, mut data) = (0u32, 0u16, &b[0..0]);
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " { ch = u16::from_le_bytes(body[2..4].try_into().unwrap()); rate = u32::from_le_bytes(body[4..8].try_into().unwrap()); }
        if id == b"data" { data = body; }
        i += 8 + n + (n & 1);
    }
    assert!(ch >= 1 && rate > 0, "a format chunk");
    let s: Vec<f32> = data.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    (s.chunks_exact(ch as usize).map(|f| f.iter().sum::<f32>()).collect(), rate)
}

fn rms(s: &[f32]) -> f64 { (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
/// Sign changes a second over the loud part: about 2 x the main frequency.
fn crossings_per_s(s: &[f32], rate: u32) -> f64 {
    let n = s.windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count();
    n as f64 / (s.len() as f64 / rate as f64)
}
/// The part of the capture with sound in it (the null clock runs before Play too).
fn sounding(s: &[f32]) -> &[f32] {
    let a = s.iter().position(|x| x.abs() > 1e-3).unwrap_or(s.len());
    let b = s.iter().rposition(|x| x.abs() > 1e-3).map_or(a, |b| b + 1);
    &s[a..b]
}

#[test]
fn the_mix_sounds_solo_leaves_only_the_bass_and_a_saved_edit_is_heard() {
    let dir = tempfile::tempdir().unwrap();
    let f = editor_core::fixture::make_project(dir.path(), "Hear").unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();

    // The whole mix from bar 2: chords, pad and bass (220-330 Hz and 55-110 Hz).
    let mix = dir.path().join("mix.wav");
    let mut p = Player::start(&f.togeda, &mix, &data, &[]);
    p.play_for(2, 1.5);
    p.quit();
    let (all, rate) = read_wav(&mix);
    let mix_part = sounding(&all);
    assert!(mix_part.len() as f64 > rate as f64 * 0.8, "about 1.5 s of sound, got {:.2} s", mix_part.len() as f64 / rate as f64);
    let mix_rms = rms(mix_part);
    assert!(mix_rms > 0.05, "the mix is heard (rms {mix_rms:.4})");
    let mix_zc = crossings_per_s(mix_part, rate);

    // Bass soloed: still loud, and much lower (55 and 110 Hz: well under the chords' crossings).
    let solo = dir.path().join("solo.wav");
    let mut p = Player::start(&f.togeda, &solo, &data, &["--solo", "Bass"]);
    p.play_for(2, 1.5);
    p.quit();
    let (s, rate2) = read_wav(&solo);
    let solo_part = sounding(&s);
    assert!(rms(solo_part) > 0.05, "the bass is heard alone (rms {:.4})", rms(solo_part));
    let solo_zc = crossings_per_s(solo_part, rate2);
    assert!(solo_zc < 300.0 && solo_zc < mix_zc * 0.6, "only the bass: {solo_zc:.0} crossings a second, the mix {mix_zc:.0}");

    // An edit saved while it plays (an agent's, the window's Save) is heard: the soloed bass muted goes silent.
    let edit = dir.path().join("edit.wav");
    let mut p = Player::start(&f.togeda, &edit, &data, &["--solo", "Bass"]);
    p.play_for(2, 0.8);
    let mut doc = editor_core::edit::EditDoc::open(&f.togeda, "agent").unwrap();
    let bass = doc.ed.song().tracks.iter().find(|t| t.name == "Bass").unwrap().id.clone();
    doc.ed.set_track(&bass, project::edit::TrackFields { mute: Some(true), ..Default::default() });
    doc.save().unwrap();
    p.wait_for("\"edit\"", 10);
    // Heard from the next bar at the latest (2 s at 120 BPM); then 2 s more of play that should be silent.
    std::thread::sleep(Duration::from_millis(4000));
    p.quit();
    let (e, rate3) = read_wav(&edit);
    let first = e.iter().position(|x| x.abs() > 1e-3).expect("the bass played before the edit");
    let last = e.iter().rposition(|x| x.abs() > 1e-3).unwrap();
    assert!(rms(&e[first..(first + rate3 as usize / 2).min(e.len())]) > 0.05, "the bass played before the edit");
    let quiet = (e.len() - last) as f64 / rate3 as f64;
    let played = (last - first) as f64 / rate3 as f64;
    assert!(quiet > 1.5, "muted once the edit came in: {played:.2} s of sound, then only {quiet:.2} s quiet before the end");
    assert!(played < 3.0, "the edit is heard within a bar: {played:.2} s of sound");
}

