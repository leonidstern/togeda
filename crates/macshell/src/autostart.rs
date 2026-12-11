//! Open at Login where the app keeps it itself (Linux: an XDG autostart entry; the Mac uses its login items,
//! Shell.swift). The app started this way gets `--at-login` and waits with no window, as the Mac's does.
use std::path::{Path, PathBuf};

/// The argument an autostart entry passes: `launched_at_login` looks for it.
pub const AT_LOGIN_ARG: &str = "--at-login";

/// This launch came from the login entry.
pub fn launched_at_login() -> bool {
    std::env::args().skip(1).any(|a| a == AT_LOGIN_ARG)
}

/// The program the entry starts: the AppImage the person keeps (its runtime sets $APPIMAGE; an update replaces it in
/// place), else this program.
pub fn program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::current_exe().ok()
}

/// An argument for a .desktop file's Exec line, quoted as the Desktop Entry spec asks.
pub fn exec_quote(arg: &str) -> String {
    let plain = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@".contains(c));
    if plain {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    // The file format escapes backslashes once more (the spec's "string" type).
    out.replace('\\', "\\\\")
}

/// The autostart entry for `program`.
pub fn entry(program: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Togeda\nIcon=togeda\nExec={} {AT_LOGIN_ARG}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(&program.to_string_lossy())
    )
}

/// Whether an entry's text still starts Togeda (the desktop's settings can turn it off without deleting it).
pub fn entry_is_on(text: &str) -> bool {
    let mut on = true;
    for line in text.lines().map(str::trim) {
        match line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("Hidden", "true")) => on = false,
            Some(("X-GNOME-Autostart-enabled", "false")) => on = false,
            _ => {}
        }
    }
    on
}

/// $XDG_CONFIG_HOME/autostart/togeda.desktop (~/.config when unset).
pub fn xdg_entry_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| Path::new(p).is_absolute())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("autostart").join("togeda.desktop"))
}

/// The entry at `file` is there and on.
pub fn is_on(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|t| entry_is_on(&t))
}

/// Writes (on) or deletes (off) the entry at `file`; true when it took.
pub fn set(file: &Path, program: &Path, on: bool) -> bool {
    if !on {
        return match std::fs::remove_file(file) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
    }
    let Some(dir) = file.parent() else { return false };
    std::fs::create_dir_all(dir).is_ok() && std::fs::write(file, entry(program)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(exec_quote("/opt/Togeda.AppImage"), "/opt/Togeda.AppImage");
        assert_eq!(exec_quote("/home/leo/Apps/Togeda 1.AppImage"), "\"/home/leo/Apps/Togeda 1.AppImage\"");
        assert_eq!(exec_quote("/a/$x"), "\"/a/\\\\$x\"");
    }

    #[test]
    fn write_read_remove() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("autostart/togeda.desktop");
        assert!(!is_on(&f));
        assert!(set(&f, Path::new("/home/leo/Togeda.AppImage"), true));
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains("Exec=/home/leo/Togeda.AppImage --at-login\n"), "{text}");
        assert!(is_on(&f));
        std::fs::write(&f, text.replace("X-GNOME-Autostart-enabled=true", "X-GNOME-Autostart-enabled=false")).unwrap();
        assert!(!is_on(&f));
        assert!(set(&f, Path::new("/x"), false));
        assert!(!f.exists());
        assert!(set(&f, Path::new("/x"), false));
        assert!(!entry_is_on("[Desktop Entry]\nHidden=true\n"));
    }
}
