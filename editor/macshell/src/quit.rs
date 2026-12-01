//! Asking before Quit or an update's restart cuts something off: the wording of App.mm/AppBasics.mm
//! `confirmStopping`, kept in Rust so Linux tests check it; the Mac shows it as an alert (mac.rs `confirm`).

/// What the question says, or None when nothing would stop (go ahead without asking).
/// `busy`: what's running in the editor and the engine ("Playback", "An export"); `uploads`: files the app still
/// has to upload (they go on next time).
pub fn stopping_text(busy: &[String], uploads: u32) -> Option<String> {
    if busy.is_empty() && uploads == 0 {
        return None;
    }
    let paused = match uploads {
        0 => String::new(),
        1 => "A file is still uploading. It goes on when you open Togeda again.".into(),
        n => format!("{n} files are still uploading. They go on when you open Togeda again."),
    };
    if busy.is_empty() {
        return Some(paused);
    }
    let what = match busy {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => unreachable!(),
    };
    let (is, them) = if busy.len() == 1 { ("is", "it") } else { ("are", "them") };
    let sep = if paused.is_empty() { "" } else { " " };
    Some(format!("{what} {is} still running, and this stops {them}.{sep}{paused}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn wording() {
        assert_eq!(stopping_text(&[], 0), None);
        assert_eq!(
            stopping_text(&s(&["Playback"]), 0).unwrap(),
            "Playback is still running, and this stops it."
        );
        assert_eq!(
            stopping_text(&s(&["Playback", "Recording", "An export"]), 0).unwrap(),
            "Playback, Recording and An export are still running, and this stops them."
        );
        assert_eq!(
            stopping_text(&[], 1).unwrap(),
            "A file is still uploading. It goes on when you open Togeda again."
        );
        assert_eq!(
            stopping_text(&s(&["An export"]), 3).unwrap(),
            "An export is still running, and this stops it. 3 files are still uploading. They go on when you open Togeda again."
        );
    }
}
