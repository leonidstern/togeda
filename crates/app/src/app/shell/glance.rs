//! The window's glance for the feedback trace (web main.tsx `trace.glance`): a few short values a key, press or
//! command can change, read before it and again after, so its line says what it did ("→ clips c1→c2"). Ids and the
//! app's words only, never names: a rename shows as the `names` hash changing.
use super::*;
use editor_core::trace::{self, Glance};
use editor_core::window_inbox::bar_text;

impl Shell {
    pub(in crate::app) fn trace_glance(&self, cx: &App) -> Glance {
        let mut g: Glance = Vec::new();
        let mut put = |k: &str, v: String| g.push((k.to_string(), v));
        let tl = self.timeline.read(cx);
        put("view", if self.in_session { "session" } else { "arrangement" }.into());
        let detail = match &self.detail {
            Some(b) if b.read(cx).hidden() => "hidden",
            Some(b) if b.read(cx).view() == editor_core::detail::View::Clip => "clip",
            Some(_) => "track",
            None => "",
        };
        put("detail", detail.into());
        put("browser", if self.browser_open { "open" } else { "closed" }.into());
        put("panel", self.side_open.unwrap_or("").into());
        put("sheet", self.sheet.as_ref().map_or("", super::super::trace_hooks::sheet_name).into());
        put("audio", if self.audio.is_some() { "open" } else { "" }.into());
        put("launcher", if tl.launcher_on { "shown" } else { "" }.into());
        put("playing", tl.want_playing.to_string());
        let mix = self.mix.read(cx);
        put("armed", mix.armed.clone().unwrap_or_default());
        let soloed: Vec<String> = mix.solo.iter().cloned().collect();
        put("soloed", trace::some_ids(&soloed));
        put("slot", self.session.as_ref().and_then(|s| s.read(cx).here().0.map(|(t, s)| format!("{t}/{s}"))).unwrap_or_default());
        put("zoom", format!("{:.4}", tl.view.ppb));
        let Some(d) = &self.doc else { return g };
        let d = d.read(cx);
        let map = d.song.tempo.clone();
        let bars = |tick: f64| map.as_ref().map_or_else(|| format!("{:.2}", tick / project::PPQ), |m| bar_text(m, tick));
        put("track", d.selected_track.clone().unwrap_or_default());
        put("tracks", if d.track_sel.len() > 1 { trace::some_ids(&d.track_sel) } else { String::new() });
        let clips: Vec<String> = d.selected_clips.ids().iter().map(|s| s.to_string()).collect();
        put("clips", trace::some_ids(&clips));
        // Where the selected clips are, so a drag's line says where a clip went ("t3 13.1.1→t6 13.1.2").
        let at: Vec<String> = clips.iter().take(3).map(|id| d.song.clips.iter().find(|c| &c.id == id)
            .map_or_else(|| "?".to_string(), |c| format!("{} {}", c.span.t, bars(c.span.s)))).collect();
        put("at", trace::some_ids(&at));
        put("range", d.range.as_ref().map(|r| format!("{}-{} on {}", bars(r.s), bars(r.e), r.tracks.len())).unwrap_or_default());
        put("insert", d.insert.as_ref().map(|i| format!("{} on {}", bars(i.tick), i.track)).unwrap_or_default());
        let ph = if tl.want_playing { format!("moving from {}", bars(tl.stopped_at * project::PPQ)) } else { bars(tl.view.playhead * project::PPQ) };
        put("playhead", ph);
        put("loop", if tl.looped.on { format!("{}-{}", bars(tl.looped.s * project::PPQ), bars(tl.looped.e * project::PPQ)) } else { String::new() });
        put("scroll", format!("{} {:.0}px", bars(tl.view.x_beats * project::PPQ), tl.view.y_px));
        // What's in the project, so a write outside a named step still shows.
        put("audioTracks", d.song.tracks.len().to_string());
        put("returnTracks", d.song.returns.len().to_string());
        put("songClips", d.song.clips.len().to_string());
        put("names", trace::names_hash(d.song.tracks.iter().chain(d.song.returns.iter()).map(|t| t.name.as_str())));
        let doc = &d.edit.ed.doc;
        put("edits", doc.oplog_vv().get(&doc.peer_id()).copied().unwrap_or(0).to_string());
        // Each track's fader, pan and mute (the first 48), so a moved one shows which.
        for t in d.song.tracks.iter().chain(d.song.returns.iter()).take(48) {
            put(&format!("mix {}", t.id), trace::mix_word(t.volume_db, t.pan, t.mute));
        }
        g
    }
}
