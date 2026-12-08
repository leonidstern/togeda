//! The panels around the timeline in GPUI (the web editor's arrange/ui panels): the browser on the left, Chat/Notes
//! and History on the right, the device chain under the tracks, the project tab row. Each is a GPUI view reading
//! `state::Doc` (the open project through `project::edit::Editor`) and `state::Library` (what the Togeda app and the
//! computer offer: plug-ins, projects). The root view mounts them; nothing here draws the timeline.

pub mod agent_cards;
pub mod agent_state;
pub mod ask;
pub mod app_settings;
pub mod audio;
pub mod browser;
pub mod clip;
pub mod point_props;
pub mod clip_wave;
pub mod detail;
pub mod devices;
pub mod notes;
pub mod pin_card;
pub mod export;
pub mod quickwait;
pub mod feedback;
pub mod kit;
pub mod picture_ask;
pub mod conform;
pub mod presets;
pub mod review;
pub mod review_back;
pub mod surf;
pub mod theme_tuner;
pub mod settings;
pub mod shortcuts;
pub mod share;
pub mod side;
pub mod chat_text;
pub mod state;
pub mod tabs;
pub mod versions;
pub mod trackcopy;
pub use editor_core::panels::timecode;

pub use browser::BrowserPanel;
pub use devices::DevicePanel;
pub use side::SidePanel;
pub use state::{Doc, DocEvent, Library, ProjectEntry};
pub use tabs::TabRow;

/// Time like the web's `ago`: "now", "5 min ago", "3 h ago", else the date.
pub fn ago(ms: f64, now_ms: f64) -> String {
    let s = ((now_ms - ms) / 1000.0).max(0.0);
    if s < 60.0 {
        "now".into()
    } else if s < 3600.0 {
        format!("{} min ago", (s / 60.0) as i64)
    } else if s < 86400.0 {
        format!("{} h ago", (s / 3600.0) as i64)
    } else {
        let d = (s / 86400.0) as i64;
        if d == 1 { "yesterday".into() } else { format!("{d} days ago") }
    }
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ago_words() {
        let n = 1_000_000_000.0;
        assert_eq!(super::ago(n - 10_000.0, n), "now");
        assert_eq!(super::ago(n - 5.0 * 60_000.0, n), "5 min ago");
        assert_eq!(super::ago(n - 3.0 * 3_600_000.0, n), "3 h ago");
        assert_eq!(super::ago(n - 86_400_000.0, n), "yesterday");
    }
}
