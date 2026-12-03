//! `togeda device test --out` through the real togeda-render (skipped when it isn't built): what it writes is at the
//! input's own sample rate, or at `--sr`.
use std::path::{Path, PathBuf};
use std::process::Command;

fn render() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build-bridge/togeda-render");
    p.is_file().then_some(p)
}
fn togeda(args: &[&str], render: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_togeda")).args(args).env("TOGEDA_RENDER", render)
        .env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "test").output().expect("togeda runs");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}
/// A 16-bit mono WAV of a sine.
fn wav(rate: u32, frames: usize) -> Vec<u8> {
    let mut o = b"RIFF".to_vec();
    o.extend((36 + frames as u32 * 2).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(rate.to_le_bytes());
    o.extend((rate * 2).to_le_bytes()); o.extend(2u16.to_le_bytes()); o.extend(16u16.to_le_bytes());
    o.extend(b"data"); o.extend((frames as u32 * 2).to_le_bytes());
    for i in 0..frames { o.extend((((i as f64 * 0.05).sin() * 8000.0) as i16).to_le_bytes()); }
    o
}
/// The rate in a WAV's fmt chunk (after the JUNK chunk a streamed file has).
fn rate_of(file: &Path) -> u32 {
    let b = std::fs::read(file).unwrap();
    let at = b.windows(4).position(|w| w == b"fmt ").expect("a fmt chunk");
    u32::from_le_bytes(b[at + 12..at + 16].try_into().unwrap())
}

#[test]
fn device_test_writes_at_the_inputs_rate_or_the_one_asked() {
    let Some(r) = render() else { eprintln!("skipped: build-bridge/togeda-render isn't built"); return };
    let d = std::env::temp_dir().join(format!("togeda-device-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let dev = d.join("half.togeda-device");
    std::fs::write(&dev, "name = \"Half\"\n[blocks]\nout = { kind = \"gain\", db = -6 }\n").unwrap();
    let input = d.join("in.wav");
    std::fs::write(&input, wav(44_100, 4410)).unwrap();
    let (dev, input) = (dev.to_str().unwrap(), input.to_str().unwrap());
    let out = d.join("out.wav");
    let (ok, said) = togeda(&["device", "test", dev, "--in", input, "--out", out.to_str().unwrap()], &r);
    assert!(ok, "{said}");
    assert_eq!(rate_of(&out), 44_100, "{said}");
    assert!(said.contains("at 44.1 kHz") && said.contains("(44.1 kHz stereo"), "{said}");
    let (ok, said) = togeda(&["device", "test", dev, "--in", input, "--sr", "96000", "--out", out.to_str().unwrap()], &r);
    assert!(ok, "{said}");
    assert_eq!(rate_of(&out), 96_000, "{said}");
    let (ok, _) = togeda(&["device", "test", dev, "--out", out.to_str().unwrap()], &r);
    assert!(ok);
    assert_eq!(rate_of(&out), 48_000, "the test set stays at 48 kHz");
    let _ = std::fs::remove_dir_all(&d);
}
