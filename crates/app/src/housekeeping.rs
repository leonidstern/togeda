//! What the open project keeps for you while you work: a backup of its saved file in its Backups folder at most every
//! 5 minutes (`editor_core::autosave`; no auto versions since Leo 2026-12-03, "drop"). Checked every 5 seconds; ends
//! with the doc.
use crate::panels::Doc;
use gpui::{App, Entity};
use std::time::Duration;

pub fn attach(doc: &Entity<Doc>, cx: &mut App) {
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        let mut auto = editor_core::autosave::Auto::default();
        loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let done = doc.update(cx, |d, _| {
                if d.preview.is_some() { return None; } // a version is being looked at
                Some(auto.tick(&d.edit, crate::panels::now_ms()))
            });
            if done.is_err() { return; }
        }
    })
    .detach();
}
