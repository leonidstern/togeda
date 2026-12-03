//! `togeda device test` through the real togeda-render (skipped when it isn't built): how long it listens, the cycles
//! it reads off a mod, and a measured CPU over budget.
use std::path::{Path, PathBuf};
use std::process::Command;

fn render() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build-bridge/togeda-render");
    p.is_file().then_some(p)
}
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("togeda-device-render-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// `device test` on a device file written from `src`, with more args.
fn test(tag: &str, src: &str, more: &[&str], render: &Path) -> String {
    let d = scratch(tag);
    let dev = d.join("x.togeda-device");
    std::fs::write(&dev, src).unwrap();
    let mut args = vec!["device", "test", dev.to_str().unwrap()];
    args.extend(more);
    let out = Command::new(env!("CARGO_BIN_EXE_togeda")).args(&args).env("TOGEDA_RENDER", render).env("TOGEDA_PLUGIN_FORMATS", "test").env("DAW_BRIDGE_FORMATS", "test")
        .env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "test").output().expect("togeda runs");
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&d);
    assert!(out.status.success(), "{said}");
    said
}

#[test]
fn a_long_tap_without_feedback_is_heard_out() {
    let Some(r) = render() else { eprintln!("skipped: build-bridge/togeda-render isn't built"); return };
    let said = test("tap", "name = \"Tap\"\n[blocks]\nd = { kind = \"delay\", max_ms = 20000, time = 18000 }\nout = { kind = \"mix\", dry = \"in\", wet = \"d\" }\n", &[], &r);
    assert!(!said.contains("never dies away"), "{said}");
    assert!(said.contains("rings 17.") || said.contains("rings 18."), "the tap lands 18 s after: {said}");
}

/// The cycle `test` reads off a mod output, as it says it.
fn cycle(said: &str, out: &str) -> String {
    let line = said.lines().find(|l| l.starts_with(&format!("output {out}:"))).unwrap_or_else(|| panic!("no output {out}: {said}"));
    line.split(", ").nth(1).unwrap_or("").to_string()
}

#[test]
fn a_mods_cycle_reads_in_whole_beats() {
    let Some(r) = render() else { eprintln!("skipped: build-bridge/togeda-render isn't built"); return };
    let said = test("cyc", "name = \"C\"\nkind = \"modulator\"\n[blocks]\nsaw = { kind = \"lfo\", shape = \"saw\", beats = 4 }\nslow = { kind = \"lfo\", shape = \"sine\", beats = 16 }\n\
        ca = { kind = \"lfo\", rate = 0.25, phase = 0.25 }\ncb = { kind = \"lfo\", rate = 0.5, phase = 0.25 }\nsa = { kind = \"lfo\", rate = 0.25 }\nsb = { kind = \"lfo\", rate = 0.5 }\n\
        x = { kind = \"mix\", dry = \"(40 * ca + 15 * cb) / 55\" }\ny = { kind = \"mix\", dry = \"(40 * sa - 15 * sb) / 55\" }\nlad = { kind = \"table\", table = \"shape\", at = \"beat * 2\" }\n[tables]\nshape = [1, -1, 0.5, -0.5, 0.75, -1, 0.25, -0.25]\n[mods]\nsaw = \"saw\"\nslow = \"slow\"\nx = \"x\"\ny = \"y\"\njump = \"beat > 2 ? 1 : -1\"\nlad = \"lad\"\n", &[], &r);
    assert_eq!(cycle(&said, "saw"), "about 4 beats a cycle at 120 BPM", "{said}");
    assert_eq!(cycle(&said, "slow"), "about 16 beats a cycle at 120 BPM", "{said}");
    // A cycloid: two sines at 0.25 and 0.5 Hz repeat every 4 s, 8 beats, on both outputs.
    assert_eq!(cycle(&said, "x"), "about 8 beats a cycle at 120 BPM", "{said}");
    assert_eq!(cycle(&said, "y"), "about 8 beats a cycle at 120 BPM", "{said}");
    // Eight steps of 1/8 whose halves nearly repeat: the whole 4 beats, not the half.
    assert_eq!(cycle(&said, "lad"), "about 4 beats a cycle at 120 BPM", "{said}");
    // A single step moves but has no cycle.
    assert!(cycle(&said, "jump").starts_with("moves but doesn't repeat"), "{said}");
}
