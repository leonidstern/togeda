//! The two commands ported for the Mac (`split --hits`, `comments --frames`), run through the built `togeda`.
//! split --hits: a stand-in togeda-render answers `onsets` with known frames (any platform; a real togeda-render is
//! used too when TOGEDA_RENDER_REAL names one). comments --frames: a movie made by ffmpeg, read by AVFoundation
//! (macOS with ffmpeg on the PATH; skipped elsewhere, with a line saying so).
use std::path::{Path, PathBuf};
use std::process::Command;

fn togeda(args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_togeda"));
    c.args(args).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "test");
    for (k, v) in env { c.env(k, v); }
    let out = c.output().expect("togeda runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text.trim().to_string())
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("togeda-cli-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 48 kHz 16-bit mono WAV of `secs` seconds with full-scale clicks at these frames and a quiet one at `quiet`.
fn clicks_wav(path: &Path, secs: f64, at: &[usize], quiet: usize) {
    let n = (secs * 48000.0) as usize;
    let mut s = vec![0i16; n];
    for &f in at { for i in 0..200 { s[f + i] = (30000.0 * (1.0 - i as f64 / 200.0)) as i16; } }
    for i in 0..200 { s[quiet + i] = 300; }
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n as u32 * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
    b.extend(48000u32.to_le_bytes()); b.extend(96000u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
    b.extend(b"data"); b.extend((n as u32 * 2).to_le_bytes());
    for x in s { b.extend(x.to_le_bytes()); }
    std::fs::write(path, b).unwrap();
}

/// A stand-in togeda-render whose `onsets` gives these frames (and fails anything else).
#[cfg(unix)]
fn fake_render(dir: &Path, onsets: &[usize]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("togeda-render");
    let list = onsets.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    std::fs::write(&p, format!("#!/bin/sh\n[ \"$1\" = onsets ] || {{ echo '{{\"error\":\"not here\"}}'; exit 2; }}\necho '{{\"frames\":96000,\"onsets\":[{list}]}}'\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A new project with one track holding `wav` at bar 1; its folder.
fn project_with(dir: &Path, wav: &Path) -> String {
    let p = dir.join("Hits").to_string_lossy().to_string();
    assert!(togeda(&["new", &p], &[]).0);
    let (ok, out) = togeda(&["import", &p, &wav.to_string_lossy()], &[]);
    assert!(ok, "{out}");
    p
}

/// Clip ids from "…: #a #b #c".
fn ids(out: &str) -> Vec<String> { out.split_whitespace().filter_map(|w| w.strip_prefix('#')).map(str::to_string).collect() }

#[cfg(unix)]
#[test]
fn split_hits_cuts_just_before_each_hit() {
    let d = scratch("hits");
    let wav = d.join("Drums.wav");
    // Loud hits at 0.5, 1.0 and 1.5 s; a quiet one (-41 dB) at 1.25 s that sensitivity 50 leaves out.
    clicks_wav(&wav, 2.0, &[24000, 48000, 72000], 60000);
    let render = fake_render(&d, &[0, 24000, 48000, 60000, 72000]);
    let env = [("TOGEDA_RENDER", render.to_str().unwrap())];
    let p = project_with(&d, &wav);

    // A dry run lists the new clips ("+ …"), one per cut.
    let cuts = |extra: &[&str]| {
        let (ok, out) = togeda(&[&["split", &p, "Drums", "--hits", "--dry-run"], extra].concat(), &env);
        assert!(ok, "{out}");
        (out.lines().filter(|l| l.starts_with("+ ")).count(), out)
    };
    // The hit at the clip's very start makes no cut (a piece under 10 ms); the quiet one is dropped.
    let (n, out) = cuts(&[]);
    assert_eq!(n, 3, "{out}");
    assert!(out.contains("at 1.1.4 ") && out.contains("at 1.2.4 ") && out.contains("at 1.3.4 "), "{out}");
    assert_eq!(cuts(&["--sensitivity", "100"]).0, 4);
    // --remove takes the hit at bar 1.3.1 (1 s at 120 BPM) out; --add puts one at 1.1.3 (0.25 s).
    let (n, out) = cuts(&["--remove", "1.3.1", "--add", "1.1.3"]);
    assert_eq!(n, 3, "{out}");
    assert!(out.contains("at 1.1.2 ") && !out.contains("at 1.2.4 "), "{out}");

    let (ok, out) = togeda(&["split", &p, "Drums", "--hits", "--lead", "Nope"], &env);
    assert!(!ok && out.contains("no track \"Nope\""), "{out}");

    // Written: four clips that start 2 ms (96 frames) before each hit, as the window's Separate at Transients.
    let (ok, out) = togeda(&["split", &p, "Drums", "--hits"], &env);
    assert!(ok && out.starts_with("separated 1 clip into 4 at 3 hits: "), "{out}");
    assert_eq!(ids(&out).len(), 4, "{out}");
    let (_, json) = togeda(&["json", &p], &[]);
    let song: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut starts: Vec<f64> = song["tracks"][0]["clips"].as_array().unwrap().iter().map(|c| c["start"].as_f64().unwrap_or(f64::NAN)).collect();
    starts.sort_by(f64::total_cmp);
    let want = [0.0, (24000.0 - 96.0) / 48000.0, (48000.0 - 96.0) / 48000.0, (72000.0 - 96.0) / 48000.0];
    for (got, want) in starts.iter().zip(want) { assert!((got - want).abs() < 1e-3, "clip starts {starts:?}"); }
}

/// The same project through a real togeda-render (findHits): the three loud clicks are found.
#[test]
fn split_hits_with_real_togeda_render() {
    let Ok(real) = std::env::var("TOGEDA_RENDER_REAL") else {
        eprintln!("skipped: set TOGEDA_RENDER_REAL to a built togeda-render");
        return;
    };
    let d = scratch("hits-real");
    let wav = d.join("Drums.wav");
    clicks_wav(&wav, 2.0, &[24000, 48000, 72000], 60000);
    let p = project_with(&d, &wav);
    let (ok, out) = togeda(&["split", &p, "Drums", "--hits"], &[("TOGEDA_RENDER", &real)]);
    assert!(ok && out.starts_with("separated 1 clip into 4 at 3 hits"), "{out}");
}

/// Sets the project's picture (meta `video`, `videoRate`) as `togeda picture --attach` would.
fn attach_picture(file: &Path, name: &str, fps: f64, tc: f64) {
    use loro::{LoroDoc, LoroValue};
    let mut parts = togeda_project::read_parts(file).unwrap();
    let doc = LoroDoc::new();
    doc.import(&parts.song).unwrap();
    let meta = doc.get_map("meta");
    let mut v = std::collections::HashMap::<String, LoroValue>::new();
    for (k, x) in [("id", LoroValue::from("v1")), ("name", name.into()), ("size", 1i64.into()), ("dur", 5.0.into()), ("w", 640i64.into()),
        ("h", 360i64.into()), ("tc", tc.into()), ("by", "test".into())] { v.insert(k.into(), x); }
    meta.insert("video", LoroValue::from(v)).unwrap();
    meta.insert("videoRate", LoroValue::from(vec![LoroValue::from(fps), LoroValue::from(false)])).unwrap();
    doc.commit();
    parts.song = doc.export(loro::ExportMode::Snapshot).unwrap();
    togeda_project::file::write_parts(file, &parts, 0.0).unwrap();
}

#[test]
fn comments_frames_draws_each_pin_on_its_frame() {
    if !cfg!(target_os = "macos") || Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: needs macOS (AVFoundation) and ffmpeg to make the test movie");
        return;
    }
    let d = scratch("frames");
    let p = d.join("Film");
    let ps = p.to_string_lossy().to_string();
    assert!(togeda(&["new", &ps], &[]).0);
    let (ok, out) = togeda(&["comments", &ps, "--frames", &d.join("none").to_string_lossy()], &[]);
    assert!(!ok && out.contains("the project has no picture"), "{out}");

    std::fs::create_dir_all(p.join("Picture")).unwrap();
    let movie = p.join("Picture/Cut 1.mov");
    let made = Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=24:duration=5",
        "-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(&movie).status().unwrap();
    assert!(made.success());
    let file = std::fs::read_dir(&p).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).find(|x| x.extension().is_some_and(|e| e == "togeda")).unwrap();
    attach_picture(&file, "Cut 1.mov", 24.0, 86400.0);

    let (ok, out) = togeda(&["comments", &ps, "--frames", &d.join("none").to_string_lossy()], &[]);
    assert!(ok && out == "no comments with a pin on the picture", "{out}");

    // Bar 2 at 120 BPM is 2 s: frame 48, 01:00:02:00. A ring there, a box at bar 3 (4 s).
    assert!(togeda(&["comment", &ps, "this spot", "--spot", "0.5,0.5", "--at", "2"], &[]).0);
    assert!(togeda(&["comment", &ps, "this corner", "--spot", "0.1,0.1,0.3,0.2", "--at", "3"], &[]).0);
    let (ok, json) = togeda(&["comments", &ps, "--json"], &[]);
    assert!(ok, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let list = v["result"].as_array().unwrap();
    assert_eq!(list[0]["spot"]["frame"], 48);
    assert_eq!(list[0]["spot"]["timecode"], "01:00:02:00");
    assert_eq!(list[0]["piece"], "a spot on the picture at 01:00:02:00: 50% across, 50% down");
    assert_eq!(list[1]["piece"], "a box on the picture at 01:00:04:00: 10% to 40% across, 10% to 30% down");

    let out_dir = d.join("stills");
    let (ok, out) = togeda(&["comments", &ps, "--frames", &out_dir.to_string_lossy()], &[]);
    assert!(ok, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].ends_with("-01-00-02-00.jpg  01:00:02:00  this spot"), "{out}");
    assert!(!out.contains("couldn't make"), "{out}");
    for l in lines {
        let path = l.split("  ").next().unwrap();
        let b = std::fs::read(path).unwrap();
        assert!(b.len() > 2000 && b[..2] == [0xff, 0xd8], "{path}: not a JPEG");
    }
}
