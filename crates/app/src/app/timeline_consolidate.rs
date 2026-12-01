//! Consolidate (Pro Tools' Option+Shift+3, Live's Cmd+J; web main.tsx consolidateSel, clipTools.ts consolidate): what
//! plays on each track in the selected time, else across the selected clips, becomes one new clip there. The app
//! renders it pre-fader without plug-ins into Audio Files (`exportRun` `to: "audio"`), then one Undo step puts the
//! new clips in (export_job::place_consolidated).
use super::*;

impl Timeline {
    pub(crate) fn consolidate(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let shared = self.shared.clone();
        let say = |m: String| *shared.status.lock().unwrap() = m;
        let (song, plan) = {
            let d = doc.read(cx);
            let range = d.range.as_ref().map(|r| (r.s, r.e, r.tracks.as_slice()));
            (d.song.clone(), crate::export_job::consolidate_plan(&d.song, range, d.selected_clips.ids()))
        };
        let plan = match plan { Ok(p) => p, Err(e) => return say(e) };
        let Some(live) = self.live() else { return say("Consolidate needs the Togeda app, which isn't connected.".into()) };
        let tl = song.timeline();
        let built = crate::session::build_snapshot(&song, &tl, live.rate, &live.frames.lock().unwrap());
        let ids = crate::session::snapshot_track_ids(&song, &tl);
        let files: Vec<(String, String)> = plan.tracks.iter().map(|t| (t.id.clone(), t.file.clone())).collect();
        let body = crate::export_job::audio_body(&song, &live.project, &built.bytes, &built.sources, &|id| ids.iter().position(|t| t == id), &files, plan.s, plan.e);
        let body = match body { Ok(b) => b, Err(e) => return say(e) };
        say("Consolidating…".into());
        cx.notify();
        let (peaks, song_rate) = (self.data.peaks.clone(), if song.rate > 0.0 { song.rate } else { 48000.0 });
        let stamp = crate::export_job::start_seconds(&song) + crate::export_job::frames_at(&song, plan.s).round() / 48000.0;
        cx.spawn(async move |this, cx| {
            let l2 = live.clone();
            let done = live.handle.spawn(async move { l2.export(body, |_| {}, Default::default()).await }).await
                .unwrap_or_else(|e| Err(format!("Consolidate stopped: {e}")));
            let done = match done { Ok(d) => d, Err(e) => { *shared.status.lock().unwrap() = e; return; } };
            // The new files play and draw at once: their lengths to the snapshot, their waveforms to the lanes.
            let mut made = vec![];
            for f in &done.files {
                let Some(hash) = f.hash.clone() else { continue };
                live.frames.lock().unwrap().insert(hash.clone(), done.frames * live.rate as f64 / 48000.0);
                if let Some(pk) = f.peaks.as_deref().and_then(project::peaks_from) { peaks.lock().unwrap().insert(hash.clone(), pk); }
                made.push((f.key.clone(), hash, (done.frames * song_rate / 48000.0).round()));
            }
            let _ = this.update(cx, |this, cx| {
                if made.is_empty() { *shared.status.lock().unwrap() = "There's no audio in the selection to consolidate.".into(); return; }
                let ids = doc.update(cx, |d, cx| d.write("Consolidate", cx, |e| crate::export_job::place_consolidated(e, &plan, &made, stamp)));
                this.sel.replace(ids.clone());
                this.share_sel(cx);
                let n = ids.len();
                let left = match plan.left_out { 0 => String::new(), 1 => " (left out 1 track with takes)".into(), k => format!(" (left out {k} tracks with takes)") };
                *shared.status.lock().unwrap() = format!("Consolidated into {n} clip{}{left}. Cmd+Z brings the clips back.", if n == 1 { "" } else { "s" });
                cx.notify();
            });
        }).detach();
    }
}
