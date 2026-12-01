//! The Togeda app's thin Mac shell (Leo 2026-12-01): GPUI draws the editor and owns NSApplication; Swift/AppKit
//! (swift/Shell.swift, built by build.rs only on macOS) does what GPUI doesn't: the Quit question, login launch,
//! recent projects, File › Open…, Show in Finder, About, the window's place per screen setup and the hang watchdog.
//! Menus, the Dock menu and links/file opens go through GPUI's own native APIs (`cx.set_menus`,
//! `cx.set_dock_menu`, `cx.on_open_urls`); `links` sorts what arrives.
//!
//! Everything in `mac` is a no-op without a Mac, so the editor calls it without cfg and cloud builds stay Swift-free.
pub mod links;
pub mod mac;
pub mod quit;

pub use links::{parse as parse_link, Link};
