//! Putting a downloaded, checked build in the running program's place.
//!
//! The new file is written next to the program (same folder, so the last step is a rename on one disk) as
//! `.<name>.next`. [`install`] then:
//! - Linux and other Unix: renames it over the program. The running process keeps the old file's inode, so nothing
//!   it has open breaks; the path is the same, so the menu entry, autostart and links keep pointing at it.
//! - Windows (the parked app's way): a running .exe can't be replaced but can be renamed, so the program goes to
//!   `<name>.old.exe` first and the new one takes its name; [`clean_old`] deletes the old one on the next start.
//!
//! Then the new program starts with `--updated` and the caller quits.
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A checked update waiting next to the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub version: String,
    pub file: PathBuf,
}

fn sibling(program: &Path, suffix: &str, hidden: bool) -> PathBuf {
    let name = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let dot = if hidden && cfg!(unix) { "." } else { "" };
    program.with_file_name(format!("{dot}{name}{suffix}"))
}

pub(crate) fn next_path(program: &Path) -> PathBuf {
    sibling(program, ".next", true)
}

fn old_path(program: &Path) -> PathBuf {
    sibling(program, ".old", false)
}

/// Writes checked bytes next to `program`, executable, flushed to disk. The caller has checked the signature.
pub fn stage(program: &Path, version: &str, data: &[u8]) -> std::io::Result<Staged> {
    let file = next_path(program);
    let part = sibling(program, ".part", true);
    {
        let mut f = fs::File::create(&part)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&part, &file)?;
    Ok(Staged { version: version.to_string(), file })
}

/// Puts the staged file in `program`'s place. On an error the program is where it was.
fn put_in_place(program: &Path, staged: &Staged) -> std::io::Result<()> {
    if cfg!(windows) {
        let old = old_path(program);
        let _ = fs::remove_file(&old);
        fs::rename(program, &old)?;
        if let Err(e) = fs::rename(&staged.file, program) {
            let _ = fs::rename(&old, program);
            return Err(e);
        }
        Ok(())
    } else {
        fs::rename(&staged.file, program)
    }
}

/// Puts the staged file in `program`'s place and starts it now with `--updated` (plus `args`): the parked Windows
/// app's way, where the new .exe starts beside the quitting one.
pub fn install(program: &Path, staged: &Staged, args: &[String]) -> std::io::Result<()> {
    put_in_place(program, staged)?;
    Command::new(program).arg("--updated").args(args).spawn()?;
    Ok(())
}

/// Puts the staged file in `program`'s place and starts it with `--updated` once process `pid` (this one) has ended,
/// so the new Togeda doesn't find the old one running and hand over to it. On Unix a plain `sh` waits; elsewhere it
/// starts at once, as [`install`].
pub fn install_after_exit(program: &Path, staged: &Staged, pid: u32) -> std::io::Result<()> {
    if !cfg!(unix) {
        return install(program, staged, &[]);
    }
    put_in_place(program, staged)?;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$0" --updated"#)
        .arg(program)
        .arg(pid.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}

/// At start: what an earlier update or a stopped download left next to the program.
pub fn clean_old(program: &Path) {
    for p in [old_path(program), sibling(program, ".part", true)] {
        let _ = fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn stage_then_install() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("Togeda.AppImage");
        let marker = dir.path().join("ran");
        fs::write(&program, "old").unwrap();
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display());
        let staged = stage(&program, "0.1.9", script.as_bytes()).unwrap();
        assert_eq!(staged.file, dir.path().join(".Togeda.AppImage.next"));
        assert_eq!(fs::read_to_string(&program).unwrap(), "old");
        install(&program, &staged, &["togeda-bridge://open".into()]).unwrap();
        assert_eq!(fs::read_to_string(&program).unwrap(), script);
        assert!(!staged.file.exists());
        for _ in 0..100 {
            if let Ok(s) = fs::read_to_string(&marker) {
                assert_eq!(s.trim(), "--updated togeda-bridge://open");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the new program didn't start");
    }

    #[cfg(unix)]
    #[test]
    fn starts_after_the_old_process_ends() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("Togeda.AppImage");
        let marker = dir.path().join("ran");
        fs::write(&program, "old").unwrap();
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display());
        let staged = stage(&program, "0.1.9", script.as_bytes()).unwrap();
        let mut old = Command::new("sleep").arg("1").spawn().unwrap();
        install_after_exit(&program, &staged, old.id()).unwrap();
        assert_eq!(fs::read_to_string(&program).unwrap(), script);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!marker.exists(), "started while the old one still ran");
        old.wait().unwrap();
        for _ in 0..100 {
            if let Ok(s) = fs::read_to_string(&marker) {
                assert_eq!(s.trim(), "--updated");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the new program didn't start");
    }

    #[test]
    fn missing_staged_file_keeps_program() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("Togeda.AppImage");
        fs::write(&program, "old").unwrap();
        let gone = Staged { version: "1".into(), file: dir.path().join("nope") };
        assert!(install(&program, &gone, &[]).is_err());
        assert_eq!(fs::read_to_string(&program).unwrap(), "old");
    }
}
