//! The GPUI editor's viewer core (M2b): open a project with the `project` crate's full reader, hand it to the Togeda
//! app (media, ESN1 snapshot, play/stop, position) through `applink`, no window needed.
// The parts without GPUI live in crates/editor_core; they keep their paths here.
pub use editor_core::navgrab;
pub use editor_core::{chat, comment_export, alternatives, audio, clipprops, drag_modes, edit, kitpads, offers, surf, fade_dialog, follow, gain_env, selhist, track_layout, grid, nav, export as export_job, fixture, header, import, inserts, missing, looping, overview, pins, prefs, projects, ranges, record, rows, ruler, safe, samples, sections, session, tempo_track, picture_row, timefmt, toolbar, warp_view};
/// Every file's peaks by hash, shared by the timeline, the Clip View and Session View (filled as files are read).
pub type PeakStore = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, project::Peaks>>>;

pub mod commands;
pub mod drags;
pub mod kit;
pub mod panels;
pub mod mixer;
pub mod session_view;
pub mod lanes;
pub mod filmstrip;
pub mod picture;
pub mod picture_mount;
pub mod roll;
pub mod push;
pub mod online;
pub mod info;
pub mod targets;
pub mod midimap_link;
pub mod mix_render;
pub mod agents;
pub mod housekeeping;
pub mod app;
pub mod lab;
#[cfg(test)]
mod view_tests;
