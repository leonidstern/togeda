//! What the open project keeps for you while you work: auto versions after 2 quiet minutes and a backup in its
//! Backups folder at most every 5 minutes (`editor_core::autosave`). Checked every 5 seconds; ends with the doc.
use crate::panels::Doc;
use gpui::{App, Entity};
use std::time::Duration;

pub fn attach(doc: &Entity<Doc>, cx: &mut App) {
    let doc = doc.downgrade();
    cx.spawn(async move |cx| {
        let mut auto = editor_core::autosave::Auto::default();
        loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let done = doc.update(cx, |d, cx| {
                if d.preview.is_some() { return None; } // a version is being looked at
                let done = auto.tick(&mut d.edit, crate::panels::now_ms());
                // An auto version is a change to the file (versions.json): save it like an edit.
                if done.version { d.changed(cx); }
                Some(done)
            });
            if done.is_err() { return; }
        }
    })
    .detach();
}
