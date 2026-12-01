//! The GPUI editor's viewer core (M2b): open a project with the `project` crate's full reader, hand it to the Togeda
//! app (media, ESN1 snapshot, play/stop, position) through `applink`, no window needed.
pub mod fixture;
pub mod session;
pub mod samples;
pub mod commands;
pub mod edit;
pub mod kit;
pub mod panels;
pub mod mixer;
pub mod session_view;
pub mod prefs;
pub mod import;
pub mod lanes;
pub mod picture;
pub mod picture_mount;
pub mod roll;
pub mod collab;
pub mod info;
pub mod timefmt;
pub mod ranges;
pub mod agents;
pub mod app;
#[cfg(test)]
mod view_tests;
