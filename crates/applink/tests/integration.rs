//! The whole slice against daw-bridge-headless: connect as the window with the app's link file, import a
//! generated WAV through the media socket (more than one 4 MB piece), read its peaks and samples back, hand
//! the fixture snapshot to Native, play one second and read the position stream.
//!
//! Needs the headless app built from this branch (it writes app-link.json and keeps media):
//!   DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless cargo test --release
//! Without the binary the test says so and passes (it can't run).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use togeda_applink::link::FILE_NAME;
use togeda_applink::msg::ServerMsg;
use togeda_applink::{AppLink, Client, Media};

const SNAPSHOT: &[u8] = include_bytes!("../../../native/tests/engine/snapshot_v1.bin");
const RATE: u32 = 48000;

struct Headless {
    child: Child,
    data: PathBuf,
    _tmp: tempfile::TempDir,
}
impl Drop for Headless {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn binary() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("DAW_BRIDGE_HEADLESS") {
        return Some(PathBuf::from(p));
    }
    for p in ["../../build-bridge/daw-bridge-headless"] {
        if PathBuf::from(p).exists() {
            return Some(PathBuf::from(p));
        }
    }
    None
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn start(bin: &PathBuf, origin: Option<&str>) -> Headless {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut cmd = Command::new(bin);
    cmd.env("DAW_BRIDGE_DATA", &data)
        .env("DAW_BRIDGE_PORT", free_port().to_string())
        .env("DAW_BRIDGE_FORMATS", "test")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(o) = origin {
        cmd.env("DAW_BRIDGE_APP_ORIGIN", o).env("DAW_BRIDGE_SONGS", tmp.path().join("Music").join("Togeda"));
    }
    let child = cmd.spawn().expect("starts daw-bridge-headless");
    Headless { child, data, _tmp: tmp }
}

/// A 16-bit stereo WAV: left a 440 Hz sine at half scale, right silent.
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
        b.extend_from_slice(&0i16.to_le_bytes());
    }
    b
}

#[tokio::test(flavor = "multi_thread")]
async fn slice_against_the_headless_app() {
    let Some(bin) = binary() else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS to a daw-bridge-headless built from this branch");
        return;
    };
    let app = start(&bin, Some("http://127.0.0.1:47801"));
    let link = AppLink::wait(&app.data, Duration::from_secs(15)).await.expect("the app writes its link file");
    assert!(app.data.join(FILE_NAME).exists());

    // Connection and auth: no pairing code, the link file is the way in.
    let client = Client::connect(&link).await.expect("auth as the window");
    assert!(client.hello().can.iter().any(|c| c == "exportRun"));
    let wrong = AppLink { token: "00".repeat(32), ..link.clone() };
    assert!(Client::connect(&wrong).await.is_err(), "a wrong token is refused");

    // Media: a second socket with the app's key.
    let media = Media::connect_via(&client).await.expect("media socket");
    let file = wav(44100 * 25, 44100); // 4.4 MB: two pieces
    assert!(file.len() > 4 << 20);
    let hash = hex::encode(Sha256::digest(&file));
    let t0 = Instant::now();
    let imp = media.import("Sine.wav", RATE, &file, None, false).await.expect("import");
    eprintln!("import of {} MB took {:?}", file.len() >> 20, t0.elapsed());
    assert_eq!(imp.meta.hash, hash);
    assert_eq!((imp.meta.rate, imp.meta.channels, imp.meta.frames), (44100, 2, 44100 * 25));
    assert!(imp.meta.decoded.contains(&RATE));
    assert_eq!(media.hash(&file[..1000]).await.unwrap(), hex::encode(Sha256::digest(&file[..1000])));
    assert!(media.import("x.wav", RATE, &file, Some(&"a".repeat(64)), true).await.is_err(), "bytes that aren't the hash they name are refused");

    let peaks = media.peaks(&hash).await.expect("peaks");
    assert_eq!(&peaks[..4], b"PKS1");
    assert_eq!(u32::from_le_bytes(peaks[8..12].try_into().unwrap()), 2, "two channels");
    let pcm = media.pcm(&hash, RATE, 0, 1 << 31).await.expect("pcm");
    assert_eq!(pcm.channels.len(), 2);
    assert!((pcm.channels[0].len() as i64 - RATE as i64 * 25).abs() <= 2);
    let peak = |c: &[f32]| c.iter().fold(0f32, |a, v| a.max(v.abs()));
    assert!((peak(&pcm.channels[0]) - 0.5).abs() < 0.01, "left is the sine");
    assert!(peak(&pcm.channels[1]) < 1e-4, "right is silent");
    let part = media.pcm(&hash, RATE, 1000, 10).await.unwrap();
    assert_eq!((part.channels[0].len(), part.channels[1].len()), (10, 10));
    assert_eq!(part.channels[0][..], pcm.channels[0][1000..1010]);
    assert_eq!(media.meta(&hash).await.unwrap().unwrap().frames, 44100 * 25);
    assert!(media.meta(&"b".repeat(64)).await.unwrap().is_none());
    assert_eq!(media.original(&hash).await.unwrap(), file, "the original comes back byte for byte");

    // Native: the fixture snapshot. Its clip 0 plays source 4 on track 0 from frame 48000 for 2 s; clip 1 (source 0) is
    // on a muted track. Both sources are the imported file.
    let folder = client.song_open("applink-test", "Applink Test").await.expect("song folder");
    assert!(matches!(folder, ServerMsg::Song { .. }));
    let (rate, out) = client.native_on("applink-test", Some(256), false).await.expect("native on");
    assert_eq!(rate, 48000);
    assert_eq!(out.unwrap().buffer, 256);
    let mut events = client.events();
    client.song(SNAPSHOT, &[(0, hash.clone()), (4, hash.clone())], &BTreeMap::new(), &[]).unwrap();
    client.play(48000, 120.0, 4, 4).unwrap();

    let started = Instant::now();
    let (mut first, mut last, mut loudest, mut states) = (None, 0.0f64, 0.0f64, 0);
    while started.elapsed() < Duration::from_millis(1100) {
        match tokio::time::timeout(Duration::from_millis(500), events.recv()).await {
            Ok(Ok(ServerMsg::NativeState { playing: true, pos, peaks, missing, .. })) => {
                assert!(missing.is_empty(), "the imported file is found by hash: {missing:?}");
                first.get_or_insert((pos, started.elapsed()));
                last = pos;
                loudest = loudest.max(peaks[0]);
                states += 1;
            }
            Ok(Ok(ServerMsg::Error { code, message, .. })) => panic!("the app said {code:?}: {message:?}"),
            _ => {}
        }
    }
    let (p0, _) = first.expect("a playing state arrived");
    eprintln!("{states} states, position {p0} -> {last}, track 0 peak {loudest:.3}");
    assert!(states >= 10, "the stream is about 20 a second");
    assert!(last - p0 > 48000.0 * 0.6 && last - p0 < 48000.0 * 1.3, "about a second of audio went by: {}", last - p0);
    assert!(loudest > 0.005, "track 0 plays the sine (the fixture fades and ducks it) (its peak {loudest})");
    assert!(client.transport().playing);

    client.stop().unwrap();
    let stopped = Client::wait_for(&mut events, "nativeStop", Duration::from_secs(3), |m| match m {
        ServerMsg::NativeState { playing: false, pos, .. } => Some(*pos),
        _ => None,
    })
    .await
    .expect("a stopped state");
    assert!(stopped >= 0.0);
    client.native_off().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_without_a_window_writes_no_link() {
    let Some(bin) = binary() else {
        eprintln!("SKIPPED: set DAW_BRIDGE_HEADLESS");
        return;
    };
    let app = start(&bin, None);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(AppLink::read(&app.data).is_err());
}
