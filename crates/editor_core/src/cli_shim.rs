//! The `togeda` command for agents (Leo 2026-12-02, web removal step 4): the app carries the command line and its
//! tools in `Contents/Helpers/cli/` and keeps `~/.togeda/bin/togeda` pointing at them, so Ask Agent, the person's own
//! agents and a Terminal with that folder on its PATH run the app's copy. No Node and no checkout. The shim is a
//! two-line shell script, not a link: the command finds its tools beside its own real path.
use std::path::{Path, PathBuf};

/// Where the app's own command is, from the running program's path (`Togeda.app/Contents/MacOS/Togeda`).
pub fn bundled(exe: &Path) -> Option<PathBuf> {
    let cli = exe.parent()?.parent()?.join("Helpers/cli/togeda");
    cli.is_file().then_some(cli)
}

/// The shim's text for a command at `cli`.
pub fn text(cli: &Path) -> String {
    format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", cli.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`"))
}

/// What a shim runs: its last quoted path before `"$@"` (the old Node shim names Node first, then togeda.mjs).
fn target(shim: &str) -> Option<PathBuf> {
    let line = shim.lines().find(|l| l.starts_with("exec "))?;
    let before = line.rsplit_once("\"$@\"")?.0;
    let end = before.rfind('"')?;
    let start = before[..end].rfind('"')?;
    Some(PathBuf::from(&before[start + 1..end]))
}

/// Writes `<home>/.togeda/bin/togeda` for the command at `cli`. `take_over` (the released app) replaces whatever is
/// there; without it (Togeda Dev) only a missing shim or one whose target is gone is written, so a dev build never
/// takes the command from the installed app. True when it wrote.
pub fn install(home: &Path, cli: &Path, take_over: bool) -> std::io::Result<bool> {
    let bin = home.join(".togeda/bin");
    let shim = bin.join("togeda");
    let want = text(cli);
    let now = std::fs::read_to_string(&shim).unwrap_or_default();
    if now == want { return Ok(false); }
    let alive = target(&now).is_some_and(|t| t.is_file());
    if !take_over && alive { return Ok(false); }
    std::fs::create_dir_all(&bin)?;
    let tmp = bin.join(format!(".togeda.{}", std::process::id()));
    std::fs::write(&tmp, want)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, &shim)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &Path) { std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, "x").unwrap(); }

    #[test]
    fn the_app_finds_its_own_command() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("Togeda.app/Contents/MacOS/Togeda");
        file(&exe);
        assert_eq!(bundled(&exe), None);
        let cli = d.path().join("Togeda.app/Contents/Helpers/cli/togeda");
        file(&cli);
        assert_eq!(bundled(&exe), Some(cli));
    }

    #[test]
    fn a_missing_shim_is_written_and_runs_the_command() {
        let d = tempfile::tempdir().unwrap();
        let cli = d.path().join("My Apps/Togeda.app/Contents/Helpers/cli/togeda");
        file(&cli);
        assert!(install(d.path(), &cli, false).unwrap());
        let shim = d.path().join(".togeda/bin/togeda");
        let s = std::fs::read_to_string(&shim).unwrap();
        assert_eq!(s, format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", cli.display()));
        assert_eq!(target(&s), Some(cli.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&shim).unwrap().permissions().mode() & 0o777, 0o755);
        }
        assert!(!install(d.path(), &cli, true).unwrap(), "the same shim is left alone");
    }

    #[test]
    fn the_released_app_takes_over_and_a_dev_build_does_not() {
        let d = tempfile::tempdir().unwrap();
        let (node, mjs) = (d.path().join("node"), d.path().join("repo/web/scripts/headless/togeda.mjs"));
        file(&node);
        file(&mjs);
        let shim = d.path().join(".togeda/bin/togeda");
        file(&shim);
        let old = format!("#!/bin/sh\nexec \"{}\" \"{}\" \"$@\"\n", node.display(), mjs.display());
        std::fs::write(&shim, &old).unwrap();
        assert_eq!(target(&old), Some(mjs.clone()));
        let cli = d.path().join("Togeda Dev.app/Contents/Helpers/cli/togeda");
        file(&cli);
        assert!(!install(d.path(), &cli, false).unwrap(), "a dev build leaves a working shim");
        assert_eq!(std::fs::read_to_string(&shim).unwrap(), old);
        std::fs::remove_file(&mjs).unwrap();
        assert!(install(d.path(), &cli, false).unwrap(), "a shim whose target is gone is replaced");
        let app = d.path().join("Togeda.app/Contents/Helpers/cli/togeda");
        file(&app);
        assert!(install(d.path(), &app, true).unwrap(), "the released app takes the command");
        assert_eq!(target(&std::fs::read_to_string(&shim).unwrap()), Some(app));
    }
}
