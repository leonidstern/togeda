//! `togeda device check|test|blocks` need no project: they start no background `togeda serve` (one would stay up
//! for its idle minutes after a file check).
use std::path::Path;
use std::process::Command;

/// The serve files under an isolated HOME's .togeda (a launcher's lock and log, a server's note).
fn serve_files(home: &Path) -> Vec<String> {
    std::fs::read_dir(home.join(".togeda")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("serve-")).collect()).unwrap_or_default()
}
/// Stops a serve that did start (so a failing run leaves none behind).
fn stop_any(home: &Path) {
    for _ in 0..30 {
        for n in serve_files(home).iter().filter(|n| n.ends_with(".json")) {
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(home.join(".togeda").join(n)).unwrap_or_default()).unwrap_or_default();
            if let Some(pid) = v["pid"].as_i64() { unsafe { libc::kill(pid as i32, libc::SIGTERM); } return; }
        }
        if serve_files(home).is_empty() { return; }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn device_check_and_blocks_start_no_serve() {
    let home = std::env::temp_dir().join(format!("togeda-device-noserve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let dev = home.join("half.togeda-device");
    std::fs::write(&dev, "name = \"Half\"\n[blocks]\nout = { kind = \"gain\", db = -6 }\n").unwrap();
    for args in [vec!["device", "check", dev.to_str().unwrap()], vec!["device", "blocks"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_togeda")).args(&args).env("HOME", &home).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_NO_WARM", "1")
            .env("TOGEDA_SERVE_IDLE", "0.05").env_remove("TOGEDA_NO_SERVE").env_remove("TOGEDA_AUTOSERVE").env_remove("TOGEDA_GUARD").env("TOGEDA_AGENT", "test").output().expect("togeda runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let left = serve_files(&home);
        stop_any(&home);
        assert!(left.is_empty(), "`togeda {}` started a serve: {left:?}", args.join(" "));
    }
    let _ = std::fs::remove_dir_all(&home);
}
