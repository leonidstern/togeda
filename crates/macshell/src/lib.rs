//! The Togeda app's thin Mac shell (Leo 2026-12-01): GPUI draws the editor and owns NSApplication; Swift/AppKit
//! (swift/Shell.swift, built by build.rs only on macOS) does what GPUI doesn't: the Quit question, login launch,
//! recent projects, File › Open…, Show in Finder, About, the window's place per screen setup and the hang watchdog.
//! Menus, the Dock menu and links/file opens go through GPUI's own native APIs (`cx.set_menus`,
//! `cx.set_dock_menu`, `cx.on_open_urls`); `links` sorts what arrives.
//!
//! Off a Mac the same calls do the Linux shell's work (desktop.rs, Leo 2026-12-11 Linux app): GPUI answers the
//! questions and the open dialog (`host`), Open Recent is a file (`recent`), Open at Login an XDG autostart entry
//! (`autostart`), and files and togeda-bridge:// links from the desktop reach the running app (`single`). Without an
//! app (tests, tools) they do nothing, so the editor calls them without cfg and cloud builds stay Swift-free.
pub mod autostart;
#[cfg(not(target_os = "macos"))]
mod desktop;
pub mod host;
pub mod links;
pub mod mac;
pub mod quit;
pub mod recent;
pub mod single;

pub use links::{parse as parse_link, Link};
