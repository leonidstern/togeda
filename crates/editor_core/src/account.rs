//! Who writes: the signed-in account's id, kept in a small file of the app's data folder so a project opens as that
//! person at once (the session itself is in the Mac's Keychain, reached through the app). "" when signed out, as the
//! old app did; comments, versions and protect marks carry it, and the relay takes a comment only from its author.
use std::path::{Path, PathBuf};

fn file() -> PathBuf { crate::session::default_data_dir().join("account-id") }

fn read_from(p: &Path) -> String { std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default() }

fn write_to(p: &Path, id: Option<&str>) {
    match id.filter(|i| !i.is_empty()) {
        Some(i) => { if read_from(p) != i { let _ = std::fs::write(p, i); } }
        None => { let _ = std::fs::remove_file(p); }
    }
}

/// The account id windows open projects as; "" when nobody is signed in.
pub fn id() -> String { read_from(&file()) }

/// Keeps the id a session lookup found (None: signed out).
pub fn remember(id: Option<&str>) { write_to(&file(), id) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_id_is_kept_and_cleared() {
        let p = std::env::temp_dir().join(format!("account-id-{}", std::process::id()));
        write_to(&p, None);
        assert_eq!(read_from(&p), "");
        write_to(&p, Some("u-1"));
        assert_eq!(read_from(&p), "u-1");
        write_to(&p, None);
        assert_eq!(read_from(&p), "");
    }
}
