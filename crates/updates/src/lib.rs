//! Togeda's own updates where Sparkle doesn't run: the Linux AppImage now, and the shape the parked Windows app's
//! updater has (park/windows bridge/src/win/Updater.cpp), so a Windows window can take this crate as it is.
//!
//! The same as the Mac's Sparkle flow, in the app's own words (CLAUDE.md "Update bar"): checked a moment after start
//! and then hourly, downloaded quietly next to the running program, its Ed25519 signature checked with the key Sparkle
//! uses (SUPublicEDKey), then the editor's bar says "New version is ready" with Restart. Nothing installs or restarts by
//! itself: Restart calls [`install`], which puts the new file in the old one's place and starts it with `--updated`;
//! the caller quits.
//!
//! The feed is one small JSON beside Sparkle's appcast, the parked Windows app's `windows.json` shape:
//! `{"build": 77, "version": "0.1.77", "url": "https://…", "size": 123, "sig": "<base64>"}` at
//! https://bridge.togeda.app/linux.json (the Bridge workflow's publish job signs and writes it).
//!
//! A build updates only when it was built with the key (`TOGEDA_UPDATE_KEY`, the base64 public half) and a build
//! number (`TOGEDA_BUILD`), and runs from a file it can replace ($APPIMAGE on Linux). Development builds have none of
//! that and simply have no updater, like a Mac build without Sparkle.
mod feed;
mod swap;
mod updater;

pub use feed::{parse_feed, verify, Feed};
pub use swap::{clean_old, install, install_after_exit, stage, Staged};
pub use updater::{check_now, enabled, install_update, on_update_ready, start, status, Status};

/// Where the Linux feed lives. `TOGEDA_UPDATE_FEED` (at run time) points a test at another one.
pub const LINUX_FEED: &str = "https://bridge.togeda.app/linux.json";

/// The largest update this downloads (the feed's size must match the bytes, too).
pub const MAX_SIZE: u64 = 1 << 30;
