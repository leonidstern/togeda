//! Pictures on a Chat message (Leo 2026-12-11, "do recs" 1-2 on the screenshots-in-chat answer): a screenshot pasted
//! or a picture dropped into the Chat's box is kept in the project's folder, `Chat Images/<name>`, and the message
//! (a comment or a reply, key `images`) names it, so the agent asked opens it. Only a bare file name of a picture kind
//! is kept: a name from another computer's comments can't point anywhere else.
use std::path::{Path, PathBuf};

/// The folder in the project's folder that holds them.
pub const DIR: &str = "Chat Images";
/// At most this many on one message.
pub const MAX: usize = 8;
/// At most this many bytes a picture (a Retina screenshot of a whole screen is about 10 MB).
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
/// The kinds kept: the ones every agent and the Chat can show.
pub const KINDS: [&str; 4] = ["png", "jpg", "gif", "webp"];

/// A kept name: letters, digits, `-` and `_` (1-64), then a dot and one of `KINDS`.
pub fn name_ok(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    (1..=64).contains(&stem.len()) && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && KINDS.contains(&ext)
}

/// The kind a file is kept as, from its name (`.jpeg` is `jpg`), None for anything else.
pub fn kind_of(path: &Path) -> Option<&'static str> {
    let e = path.extension()?.to_str()?.to_ascii_lowercase();
    let e = if e == "jpeg" { "jpg".to_string() } else { e };
    KINDS.into_iter().find(|k| *k == e)
}

/// Where a kept name is in `folder`.
pub fn path(folder: &Path, name: &str) -> PathBuf { folder.join(DIR).join(name) }

/// What an agent is told to open: the path from the project's folder.
pub fn relative(name: &str) -> String { format!("{DIR}/{name}") }

/// Keeps `bytes` as a new picture of `kind` in `folder`'s Chat Images and gives its name. `stem` makes it unique
/// (a new id); a name already there is never written over.
pub fn keep(folder: &Path, stem: &str, kind: &str, bytes: &[u8]) -> Result<String, String> {
    if !KINDS.contains(&kind) { return Err("Only PNG, JPEG, GIF and WebP pictures go in the Chat.".into()); }
    if bytes.len() > MAX_BYTES { return Err(format!("A picture can be at most {} MB.", MAX_BYTES / (1024 * 1024))); }
    let clean: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(56).collect();
    let dir = folder.join(DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {DIR}: {e}"))?;
    for n in 0..1000 {
        let name = if n == 0 { format!("{clean}.{kind}") } else { format!("{clean}-{n}.{kind}") };
        if !name_ok(&name) { return Err("That picture's name can't be kept.".into()); }
        let p = dir.join(&name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                use std::io::Write;
                return f.write_all(bytes).map(|_| name).map_err(|e| format!("Couldn't keep the picture: {e}"));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Couldn't keep the picture: {e}")),
        }
    }
    Err("Couldn't keep the picture.".into())
}

/// The kept names in a comment's or reply's `images` (anything else left out, at most `MAX`).
pub fn read(v: Option<&serde_json::Value>) -> Vec<String> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).filter(|s| name_ok(s)).take(MAX).map(str::to_string).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_picture_name_is_kept() {
        assert!(name_ok("c1a2-shot.png") && name_ok("x_1.jpg") && name_ok("a.webp"));
        for bad in ["../x.png", "a/b.png", "x.tiff", "x", ".png", "x.PNG", "x .png", "/etc/x.png", &format!("{}.png", "a".repeat(65))] {
            assert!(!name_ok(bad), "{bad}");
        }
        assert_eq!(read(Some(&serde_json::json!(["a.png", "../b.png", 3, "c.gif"]))), vec!["a.png", "c.gif"]);
    }
    #[test]
    fn a_kept_picture_never_writes_over_another() {
        let dir = std::env::temp_dir().join(format!("togeda-chat-images-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = keep(&dir, "c-1", "png", b"one").unwrap();
        let b = keep(&dir, "c-1", "png", b"two").unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("c-1.png", "c-1-1.png"));
        assert_eq!(std::fs::read(path(&dir, &a)).unwrap(), b"one");
        assert!(keep(&dir, "c", "tiff", b"x").is_err());
        assert_eq!(kind_of(Path::new("/a/Shot.JPEG")), Some("jpg"));
        assert_eq!(kind_of(Path::new("/a/x.heic")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
