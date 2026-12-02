//! Settings changed inside a plug-in's own window go into the project (web client.ts "editor", panel.ts `saveState`;
//! Leo 2026-11-28, "i made different presets from omni, its not count as changes?"). The app is asked for a window's
//! settings when it closes and every 3 s while it is open (editor_core `window_settings`); what comes back is looked at
//! here a few times a second. A read that matches the slot writes nothing; one that differs is one named edit, the
//! settings kept by hash in the project file and the slot's kept values brought to what the plug-in reports.
use super::Timeline;
use editor_core::window_settings::{self as ws};
use gpui::Context;
use std::collections::BTreeMap;
use std::time::Duration;

impl Timeline {
    /// Looks at the settings read back from plug-in windows, as long as the timeline lives.
    pub(in crate::app) fn watch_plugin_windows(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if this.update(cx, |t, cx| { t.take_notes(cx); t.take_account_keys(cx); t.take_window_reads(cx) }).is_err() { break; }
        })
        .detach();
    }

    /// What the app's errors and missing files made: the info bar says it (the web toasted each).
    fn take_notes(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return };
        let notes = live.take_notes();
        if notes.is_empty() { return; }
        self.status(notes.join(" "));
        cx.notify();
    }

    fn take_window_reads(&mut self, cx: &mut Context<Self>) {
        let (Some(live), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let reads = live.windows.lock().unwrap().drain();
        for r in reads {
            let steps: BTreeMap<String, i64> = live.plug_params.lock().unwrap().list(&r.track, &r.key)
                .map(|l| l.iter().map(|p| (p.id.clone(), p.steps)).collect()).unwrap_or_default();
            let change = {
                let d = doc.read(cx);
                let song = &d.song;
                let Some(t) = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == r.track) else { continue };
                let Some(slot) = t.fx.iter().find(|s| s.key == r.key) else { continue };
                // The project's settings for it changed since the plug-in last got them (an Undo, a collaborator's change), or a
                // `setState` is out: the next push takes them there, and this read is of what it held before.
                if live.chains.lock().unwrap().read_is_stale(&r.track, slot, d.edit.plugin_states()) { continue; }
                let laned = ws::laned_params(song, &r.track, &r.key);
                ws::plan(slot, &t.name, d.edit.plugin_states(), &laned, &steps, &r)
            };
            let Some(c) = change else { continue };
            let hash = c.state.as_ref().map(|(h, _)| h.clone());
            if let Some((h, b)) = c.state.clone() {
                live.keep_state(h.clone(), b.clone());
                doc.update(cx, |d, _| d.edit.add_plugin_states([(h, b)]));
            }
            doc.update(cx, |d, cx| d.write(&c.name, cx, |e| e.set_fx_state(&r.track, &r.key, &r.plugin, hash.as_deref(), &c.info, &c.params)));
        }
    }
}
