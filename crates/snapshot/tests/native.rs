//! Native plays a snapshot this crate wrote: a project (one audio track with a sine file, one MIDI track) goes
//! through `adapter::from_project` and `build`, the bytes through crates/applink's `song()`, and the headless app's
//! Native engine plays it for one second: the position stream moves and the meters read sound.
//!
//!   DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless cargo test --release --test native
//! Without the binary the test says SKIPPED and passes. The binary must be built from a tree with
//! `Bridge::publishAppLink` (the editor branches).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use togeda_applink::msg::ServerMsg;
use togeda_applink::{AppLink, Client, Media};
use togeda_project::{Clip, Project, Track, PALETTE};
use togeda_snapshot::{adapter::from_project, build};

const RATE: u32 = 48000;

struct Headless { child: Child, data: PathBuf, _tmp: tempfile::TempDir }
impl Drop for Headless { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

fn binary() -> Option<PathBuf> {
    std::env::var("DAW_BRIDGE_HEADLESS").ok().map(PathBuf::from)
}

fn start(bin: &PathBuf) -> Headless { start_with(bin, &[]) }

fn start_with(bin: &PathBuf, env: &[(&str, String)]) -> Headless {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(bin)
        .env("DAW_BRIDGE_DATA", &data).env("DAW_BRIDGE_PORT", port.to_string()).env("DAW_BRIDGE_FORMATS", "test")
        .env("DAW_BRIDGE_APP_ORIGIN", "http://127.0.0.1:47801").env("DAW_BRIDGE_SONGS", tmp.path().join("Music").join("Togeda"))
        .envs(env.iter().map(|(k, v)| (k.to_string(), v.clone())))
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("starts daw-bridge-headless");
    Headless { child, data, _tmp: tmp }
}

/// A 16-bit stereo WAV of a 440 Hz sine at half scale in both channels.
fn wav(frames: usize, rate: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(44 + frames * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + frames as u32 * 4).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(frames as u32 * 4).to_le_bytes());
    for i in 0..frames {
        let s = (16384.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin()).round() as i16;
        b.extend_from_slice(&s.to_le_bytes());
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[tokio::test(flavor = "multi_thread")]
async fn native_plays_the_rust_snapshot() {
    let Some(bin) = binary() else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin);
    let link = AppLink::wait(&app.data, Duration::from_secs(15)).await.expect("the app writes its link file");
    let client = Client::connect(&link).await.expect("auth as the window");
    let media = Media::connect_via(&client).await.expect("media socket");

    let file = wav(RATE as usize * 8, RATE);
    let hash = hex::encode(Sha256::digest(&file));
    media.import("Sine.wav", RATE, &file, None, false).await.expect("import");

    // The project: 120 BPM; "Sine" plays the file from the start for 4 bars (8 s); "Lead" is a MIDI clip of 4 notes.
    let project = Project {
        name: "native".into(), bpm: 120.0,
        tracks: vec![
            Track { id: "t0".into(), name: "Sine".into(), color: PALETTE[0], midi: false, lanes: vec![], comp: vec![], clips: vec![Clip {
                id: "c0".into(), name: "sine".into(), start_beats: 0.0, len_beats: 16.0, hash: Some(hash.clone()), notes: vec![], vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false }], ..Default::default() },
            Track { id: "t1".into(), name: "Lead".into(), color: PALETTE[1], midi: true, lanes: vec![], comp: vec![], clips: vec![Clip {
                id: "c1".into(), name: "riff".into(), start_beats: 0.0, len_beats: 8.0, hash: None,
                notes: vec![(60, 0.0, 1.0), (64, 1.0, 1.0), (67, 2.0, 1.0), (72, 3.0, 1.0)], vel: vec![100; 4], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false }], ..Default::default() },
        ],
        returns: vec![],
    };
    let input = from_project(&project, RATE as f64, &|h| (h == hash).then_some(RATE as f64 * 8.0));
    let built = build(&input);
    assert_eq!(built.sources, vec![(0, hash.clone())]);
    eprintln!("snapshot: {} bytes", built.bytes.len());

    client.song_open("snap-test", "Snapshot Test").await.expect("song folder");
    let (rate, _) = client.native_on("snap-test", Some(256), false).await.expect("native on");
    assert_eq!(rate, RATE as i64);
    let mut events = client.events();
    client.song(&built.bytes, &built.sources, &BTreeMap::new(), &[]).unwrap();
    client.play(0, 120.0, 4, 4).unwrap();

    let started = Instant::now();
    let (mut first, mut last, mut loud, mut states) = (None, 0.0f64, [0.0f64; 2], 0);
    while started.elapsed() < Duration::from_millis(1100) {
        match tokio::time::timeout(Duration::from_millis(500), events.recv()).await {
            Ok(Ok(ServerMsg::NativeState { playing: true, pos, peaks, missing, .. })) => {
                assert!(missing.is_empty(), "the file is found by hash: {missing:?}");
                first.get_or_insert(pos);
                last = pos;
                for k in 0..2 { loud[k] = loud[k].max(peaks.get(k).copied().unwrap_or(0.0)); }
                states += 1;
            }
            Ok(Ok(ServerMsg::Error { code, message, .. })) => panic!("the app said {code:?}: {message:?}"),
            _ => {}
        }
    }
    let p0 = first.expect("a playing state arrived");
    eprintln!("{states} states, position {p0} -> {last}, peaks: audio track {:.3}, MIDI track {:.3}", loud[0], loud[1]);
    assert!(states >= 10, "about 20 states a second");
    assert!(last - p0 > RATE as f64 * 0.6 && last - p0 < RATE as f64 * 1.3, "about a second went by: {}", last - p0);
    assert!(loud[0] > 0.1, "the audio track plays the sine ({})", loud[0]);
    assert!(loud[1] > 0.01, "the MIDI track's test tone sounds ({})", loud[1]);
    client.stop().unwrap();
    client.native_off().unwrap();
}

/// The loudest sample of a 32-bit float WAV's data chunk (0 when the file isn't there).
fn wav_peak(path: &std::path::Path) -> (f32, usize) {
    let Ok(b) = std::fs::read(path) else { return (0.0, 0) };
    let Some(at) = b.windows(4).position(|w| w == b"data") else { return (0.0, 0) };
    let data = &b[(at + 8).min(b.len())..];
    let n = data.len() / 4;
    (data.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]).abs()).fold(0.0, f32::max), n / 2)
}

/// Cue Out (Leo 2026-12-04, G1 of the cue options; EB-R11): a cued track with its fader all the way down plays on the
/// output's cue pair (outputs 3/4 of a 4-out output), before its fader, while Main stays silent. TOGEDA_OUT_WAV keeps
/// Main in out.wav and the cue pair in out-cue.wav; the null clock plays nothing out loud.
#[tokio::test(flavor = "multi_thread")]
async fn cue_out_plays_a_cued_track_pre_fader_on_its_own_pair() {
    let Some(bin) = binary() else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let wavs = tempfile::tempdir().unwrap();
    let out = wavs.path().join("out.wav");
    let app = start_with(&bin, &[("TOGEDA_OUT_WAV", out.to_string_lossy().into_owned()), ("TOGEDA_OUT_CHANNELS", "4".into())]);
    let link = AppLink::wait(&app.data, Duration::from_secs(15)).await.expect("the app writes its link file");
    let client = Client::connect(&link).await.expect("auth as the window");
    let media = Media::connect_via(&client).await.expect("media socket");
    let file = wav(RATE as usize * 8, RATE);
    let hash = hex::encode(Sha256::digest(&file));
    media.import("Sine.wav", RATE, &file, None, false).await.expect("import");
    let project = Project {
        name: "cue".into(), bpm: 120.0,
        tracks: vec![Track { id: "t0".into(), name: "Sine".into(), color: PALETTE[0], midi: false, lanes: vec![], comp: vec![], clips: vec![Clip {
            id: "c0".into(), name: "sine".into(), start_beats: 0.0, len_beats: 16.0, hash: Some(hash.clone()), notes: vec![], vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false }], ..Default::default() }],
        returns: vec![],
    };
    let mut input = from_project(&project, RATE as f64, &|h| (h == hash).then_some(RATE as f64 * 8.0));
    input.tracks[0].volume_db = -60.0; // its fader all the way down: Main hears nothing of it
    input.cue = vec!["t0".into()];
    input.cue_db = 0.0;
    let built = build(&input);

    client.song_open("cue-test", "Cue Test").await.expect("song folder");
    client.native_on("cue-test", Some(256), false).await.expect("native on");
    let o = client.native_cue(1, false, false).await.expect("nativeCue answers");
    assert_eq!((o.channels, o.cue_pair), (4, 1), "the 4-out null clock takes Cue Out on 3/4");
    let mut events = client.events();
    client.song(&built.bytes, &built.sources, &BTreeMap::new(), &[]).unwrap();
    client.play(0, 120.0, 4, 4).unwrap();
    let started = Instant::now();
    let mut cue_meter = 0.0f64;
    while started.elapsed() < Duration::from_millis(1100) {
        if let Ok(Ok(ServerMsg::NativeState { playing: true, cue, .. })) = tokio::time::timeout(Duration::from_millis(500), events.recv()).await {
            cue_meter = cue_meter.max(cue.unwrap_or(0.0));
        }
    }
    client.stop().unwrap();
    client.native_off().unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await; // the output stops and the files are closed
    let (main, main_frames) = wav_peak(&out);
    let (cue, cue_frames) = wav_peak(&wavs.path().join("out-cue.wav"));
    eprintln!("Main peak {main:.4} over {main_frames} frames, cue peak {cue:.4} over {cue_frames} frames, Cue meter {cue_meter:.3}");
    assert!(main_frames > RATE as usize / 2 && cue_frames == main_frames, "both files hold the same frames");
    assert!(main < 0.001, "Main stays silent: the fader is down ({main})");
    assert!(cue > 0.3, "the cue pair plays the sine before the fader ({cue})");
    assert!(cue_meter > 0.3, "the state's Cue meter reads it ({cue_meter})");
}
