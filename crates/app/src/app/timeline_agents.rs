//! Agents and the window talk (web main.tsx "Agents and the window talk", Leo 2026-11-29 "do recs and 5"): what the
//! person has selected for `togeda selection`, `togeda show` pointing them at bars, the glance `togeda watch --window`
//! reads its events from, and agents' cursors where their last run changed things. The inbox itself is
//! crates/app/src/agents.rs; the logic is editor_core::window_inbox.
use super::Timeline;
use editor_core::window_inbox::{self as wi, Ask, Glance, Picked, PickedClip};
use gpui::Context;
use project::tempo::TempoMap;
use project::{Song, PPQ};
use serde_json::{json, Value};

fn map_of(song: &Song) -> TempoMap {
    song.tempo.clone().unwrap_or_else(|| TempoMap::new(song.bpm, &[], if song.rate > 0.0 { song.rate } else { 48000.0 }, song.sig, &[]))
}
fn track_name(song: &Song, id: &str) -> String {
    if song.main.as_ref().is_some_and(|m| m.id == id) { return "Main".into(); }
    song.tracks.iter().chain(&song.returns).find(|t| t.id == id).map_or_else(|| id.to_string(), |t| t.name.clone())
}

impl Timeline {
    /// What the person has selected now (main.tsx `selectionNow`).
    fn agent_picked(&self, cx: &gpui::App) -> Option<(Picked, TempoMap)> {
        let doc = self.doc.as_ref()?.read(cx);
        let song = doc.song.clone();
        let clips = self.sel.ids().iter().filter_map(|id| song.clips.iter().find(|c| &c.id == id)).take(256)
            .map(|c| PickedClip { id: c.id.clone(), name: c.name.clone(), track: track_name(&song, &c.span.t), from: c.span.s, to: editor_core::clipprops::end_tick(&song, c) })
            .collect();
        let p = Picked {
            tracks: doc.selected_tracks().iter().map(|t| track_name(&song, t)).collect(),
            range: doc.range.as_ref().map(|r| (r.s, r.e, r.tracks.iter().map(|t| track_name(&song, t)).collect())),
            clips,
            notes: None,
            playhead: self.position() * PPQ,
            playing: self.want_playing,
        };
        Some((p, map_of(&song)))
    }

    /// An agent's question from the inbox: its JSON answer, or why not.
    pub(in crate::app) fn agent_ask(&mut self, ask: Ask, cx: &mut Context<Self>) -> Result<Value, String> {
        match ask {
            Ask::Selection => self.agent_picked(cx).map(|(p, m)| p.to_json(&m)).ok_or_else(|| "no project is open".into()),
            Ask::Show { from, to, track, play } => self.agent_show(&from, to.as_deref(), track.as_deref(), play, cx),
            Ask::Other(op) => Err(format!("no ask \"{op}\"")),
        }
    }

    /// `togeda show`: selects the bars (on one track with `track`), scrolls there, moves the playhead, plays with `play`.
    fn agent_show(&mut self, from: &str, to: Option<&str>, track: Option<&str>, play: bool, cx: &mut Context<Self>) -> Result<Value, String> {
        let doc = self.doc.clone().ok_or("no project is open")?;
        let song = doc.read(cx).song.clone();
        let map = map_of(&song);
        let (s, e) = wi::show_span(&map, from, to);
        let want = match track {
            Some(name) => Some(song.tracks.iter().find(|t| t.name.to_lowercase() == name.to_lowercase()).ok_or_else(|| format!("no track {name}"))?),
            None => None,
        };
        let tracks: Vec<String> = match want { Some(t) => vec![t.id.clone()], None => song.tracks.iter().map(|t| t.id.clone()).collect() };
        doc.update(cx, |d, cx| {
            d.set_range(Some(editor_core::ranges::TimeRange { s, e: e.max(s + 1.0), tracks: tracks.clone() }), cx);
            if let Some(t) = want { d.select_track(Some(t.id.clone()), cx); }
        });
        if let Some(t) = tracks.first() { self.show_track(t); }
        self.show(s / PPQ);
        self.relocate(s / PPQ);
        if play && !self.want_playing { self.toggle_play(); }
        cx.notify();
        Ok(json!({ "shown": { "from": wi::bar_text(&map, s), "to": wi::bar_text(&map, e), "track": want.map(|t| t.name.clone()) }, "playing": play }))
    }

    /// What `watch --window` compares four times a second.
    pub(in crate::app) fn agent_glance(&self, cx: &gpui::App) -> Option<Glance> {
        let (p, map) = self.agent_picked(cx)?;
        let doc = self.doc.as_ref()?.read(cx);
        let own = |d: &loro::LoroDoc| d.oplog_vv().get(&d.peer_id()).copied().unwrap_or(0) as u64;
        let ed = &doc.edit.ed;
        let sel_key = format!("{:?}|{:?}|{:?}", self.sel.ids(), doc.range.as_ref().map(|r| (r.s, r.e, &r.tracks)), doc.selected_tracks());
        let bar = wi::bar_text(&map, p.playhead).split('.').next().unwrap_or("1").to_string();
        Some(Glance {
            edits: own(&ed.doc), undo: ed.undo.next(false), comments: ed.comments.as_ref().map_or(0, |c| own(c) as usize),
            playing: p.playing, bar, sel_key,
            tracks: p.tracks.clone(), range: p.range.as_ref().map(|(s, e, _)| (wi::bar_text(&map, *s), wi::bar_text(&map, *e))),
            clips: p.clips.len(), notes: 0,
        })
    }

    /// Agents' cursors for the overlay: where each one's last run changed things, on its track's row.
    pub(super) fn agent_cursors(&self, cx: &gpui::App) -> Vec<(f64, Option<usize>, String)> {
        let Some(doc) = &self.doc else { return vec![] };
        let d = doc.read(cx);
        let Some((by, tick, track)) = d.agent_cursor(crate::panels::now_ms()) else { return vec![] };
        let row = self.data.project.tracks.iter().position(|t| t.id == track);
        vec![(tick / PPQ, row, by.to_string())]
    }

    /// An agent's run that just came in: its clips' and notes' bars washed in its color, fading over pulse (motion
    /// rec 3): beats from and to, the track's row, the name, the strength now.
    pub(super) fn agent_flashes(&self, cx: &mut gpui::App) -> Vec<(f64, f64, usize, String, f32)> {
        let Some(doc) = self.doc.clone() else { return vec![] };
        let still = cx.reduce_motion();
        let fl = doc.update(cx, |d, _| d.agent_flashes(still));
        fl.into_iter().filter_map(|(by, track, s, e, a)| {
            let row = self.data.project.tracks.iter().position(|t| t.id == track)?;
            Some((s / PPQ, e / PPQ, row, by, a))
        }).collect()
    }
}
