//! Lock to This Mac (web songFolder.ts lockProject, Browser.tsx lock; cloud upload pick 8): a locked project never goes
//! online and the app uploads nothing of it. The app keeps the flag by project id in song-folders.json in its data
//! folder (`songLock`); the editor reads it from there and asks the app to change it (applink `song_lock`).
//! (`lock.rs` is the file lock, a different thing.)
use std::path::Path;

/// Is the project locked, by the app's song-folders.json in `data_dir`? Not locked when the file or the entry is missing.
pub fn is_locked(data_dir: &Path, project: &str) -> bool {
    std::fs::read_to_string(data_dir.join("song-folders.json")).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get(project)?.get("locked")?.as_bool())
        .unwrap_or(false)
}

/// Does this Mac keep a folder for the project (an entry with a "folder" in song-folders.json)? Copy Link for Agent
/// adds a line to open it in the app once first when it doesn't.
pub fn has_folder(data_dir: &Path, project: &str) -> bool {
    std::fs::read_to_string(data_dir.join("song-folders.json")).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get(project)?.get("folder")?.as_str().map(|f| !f.is_empty()))
        .unwrap_or(false)
}

/// What File › Lock to This Mac does next: the project's id and the state to ask for (the opposite of now).
pub fn plan(project: Option<&str>, now_locked: bool) -> Result<(String, bool), String> {
    let id = project.filter(|p| !p.is_empty()).ok_or("This project has no folder on this Mac yet.")?;
    Ok((id.to_string(), !now_locked))
}

/// The status line once the app answered, in the web's words (its Lock and Unlock questions).
pub fn said(locked: bool) -> &'static str {
    if locked {
        "Locked to this Mac. Togeda won't put it online or upload any of its audio until you unlock it. Send for Review still sends only the mix."
    } else {
        "Unlocked. Share can put it online again."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_apps_flag() {
        let d = std::env::temp_dir().join(format!("togeda-lock-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(!is_locked(&d, "a"));
        std::fs::write(d.join("song-folders.json"), r#"{"a":{"folder":"A","locked":true},"b":{"folder":"B","locked":false},"c":{"folder":"C"}}"#).unwrap();
        assert!(is_locked(&d, "a"));
        assert!(!is_locked(&d, "b") && !is_locked(&d, "c") && !is_locked(&d, "zzz"));
        assert!(has_folder(&d, "c") && !has_folder(&d, "zzz"));
        std::fs::write(d.join("song-folders.json"), "not json").unwrap();
        assert!(!is_locked(&d, "a"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn toggles_the_state() {
        assert_eq!(plan(Some("p1"), false), Ok(("p1".into(), true)));
        assert_eq!(plan(Some("p1"), true), Ok(("p1".into(), false)));
        assert!(plan(None, false).is_err() && plan(Some(""), true).is_err());
        assert!(said(true).starts_with("Locked") && said(false).starts_with("Unlocked"));
    }
}
