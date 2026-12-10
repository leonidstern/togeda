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
        cx.spawn(async move |this, cx| {
            let mut n = 0u32;
            loop {
                // Knob moves are looked at often (a held knob lets go 400 ms after its last move); reads twice a second.
                cx.background_executor().timer(Duration::from_millis(100)).await;
                n += 1;
                if this.update(cx, |t, cx| { t.take_window_moves(cx); if n % 5 == 0 { t.take_notes(cx); t.take_rec_full(cx); t.take_account_keys(cx); t.take_window_reads(cx); t.ask_all_params(cx); } }).is_err() { break; }
            }
        })
        .detach();
    }

    /// Asks the app for the parameters of every plug-in that runs and isn't listed yet, whichever track is on show,
    /// so a card's knobs are there when it opens.
    fn ask_all_params(&mut self, cx: &mut Context<Self>) {
        let (Some(live), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let song = doc.read(cx).song.clone();
        let want = { let chains = live.chains.lock().unwrap(); live.plug_params.lock().unwrap().to_ask(&song, |t, k| chains.slot(t, k).is_some_and(|x| x.status == "ok")) };
        for (track, key) in want {
            if live.client.send(&applink::msg::ClientMsg::Params { track: track.clone(), key: key.clone() }).is_err() { live.plug_params.lock().unwrap().unask(&track, &key); }
        }
    }

    /// What the app's errors and missing files made: the info bar says it (the web toasted each).
    fn take_notes(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return };
        let notes = live.take_notes();
        if notes.is_empty() { return; }
        self.status(notes.join(" "));
        cx.notify();
    }

    /// Knobs turned by hand in a plug-in's own window: while playing in Touch or Latch, one with a lane is recorded into
    /// it and the lane lets go of it until the knob has been still for 400 ms (client.ts onAutoParam, main.tsx fxAutoMove).
    fn take_window_moves(&mut self, cx: &mut Context<Self>) {
        let (Some(live), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let now = editor_core::midi::now_ms() as u64;
        let moves = live.plug_params.lock().unwrap().take_moves();
        let song = doc.read(cx).song.clone();
        for m in moves {
            if live.windows.lock().unwrap().is_surfing(&m.track, &m.key) { continue; }
            if !self.mix.update(cx, |mix, _| mix.auto_fx_drag(&song, &m.track, &m.key, &m.id, m.v)) { continue; }
            live.plug_params.lock().unwrap().recorded(&m.track, &m.key, &m.id, now);
            let changed = live.chains.lock().unwrap().hold(&m.track, &m.key, &m.id);
            if changed { let _ = live.resend_chains(&song); }
        }
        let quiet = live.plug_params.lock().unwrap().quiet(now);
        for (track, key, id) in quiet {
            let rec = self.mix.update(cx, |mix, _| mix.auto_fx_drop(&song, &track, &key, &id));
            crate::mixer::flush_auto(&self.mix, &doc, cx);
            // Touch lets the lane play again at once; Latch keeps the hold until its pass ends.
            if rec != Some(crate::lanes::record::AutoMode::Latch) {
                let changed = live.chains.lock().unwrap().release(&track, &key, &id);
                if changed { let _ = live.resend_chains(&doc.read(cx).song); }
            }
        }
    }

    /// Before the project lets go of the engine (a tab sent behind or closed, Quit, a new Engine Rate): a controller
    /// move still settling is written, and every open plug-in window and changed slot is read once more (waiting at
    /// most 1.5 s for the app's answers) and written, so nothing set there since the last poll is lost. The caller
    /// saves.
    pub(in crate::app) fn keep_before_unlink(&mut self, cx: &mut Context<Self>) {
        self.keep_view_now(cx);
        self.midi_settle_now(cx);
        let Some(live) = self.live() else { return };
        live.last_reads(Duration::from_millis(1500));
        self.take_window_reads(cx);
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
            live.chains.lock().unwrap().plugin_holds(&r.track, &r.key, &c.params);
            let hash = c.state.as_ref().map(|(h, _)| h.clone());
            if let Some((h, b)) = c.state.clone() {
                live.keep_state(h.clone(), b.clone());
                doc.update(cx, |d, _| d.edit.add_plugin_states([(h, b)]));
            }
            doc.update(cx, |d, cx| d.write(&c.name, cx, |e| e.set_fx_window_state(&r.track, &r.key, &r.plugin, hash.as_deref(), &c.info, &c.params)));
        }
    }
}
