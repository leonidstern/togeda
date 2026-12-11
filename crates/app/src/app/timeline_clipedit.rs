//! Clip editing the old web app had (main.tsx `toTransient`, `rangeTrack`, `spot`, `insertMidiClip`, importAt's .mid
//! files): Go to and Select to Next or Previous Hit, Move or Extend Selection to the Track Above or Below, Spot Clip…,
//! Insert MIDI Clip and .mid files onto the timeline. The plans are editor_core::clip_edit; each edit here is one
//! named Undo step. Rolling edits and the loop corner are drags (timeline.rs mouse_down and mouse_up).
use super::timeline_verbs::AskKind;
use super::Timeline;
use editor_core::clip_edit as ce;
use gpui::{Context, Window};
use project::PPQ;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

type Found = HashMap<String, Arc<(Vec<f64>, Vec<f32>, f64)>>;

impl Timeline {
    /// The tracks the hits are looked for on: the selected time's, else the selected tracks.
    fn hit_tracks(&self, cx: &gpui::App) -> Vec<String> {
        let Some(d) = self.doc.as_ref().map(|d| d.read(cx)) else { return vec![] };
        d.range.as_ref().map(|r| r.tracks.clone()).unwrap_or_else(|| d.selected_tracks())
    }

    /// Option+→ / Option+← (Pro Tools' Tab to Transients), with `extend` Shift+Option: the playhead, or the selected
    /// time's edge, to the next or previous hit in the tracks' audio (a clip's start and end count too). The app finds
    /// each file's hits once; the move happens when they are back.
    pub(super) fn go_to_hit(&mut self, dir: i32, extend: bool, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let tracks = self.hit_tracks(cx);
        if tracks.is_empty() { return self.tell("Select a track first: the playhead goes to the next hit in its audio."); }
        let mut want: Vec<String> = song.clips.iter()
            .filter(|c| tracks.contains(&c.span.t) && c.lane.as_deref().is_none_or(str::is_empty) && c.notes.is_none())
            .filter_map(|c| c.blob.clone()).collect();
        want.sort();
        want.dedup();
        if want.is_empty() { return self.hit_now(dir, extend, &Found::new(), cx); }
        let Some(live) = self.live() else { return self.tell(crate::panels::audio::needs_engine("Finding hits")) };
        cx.spawn(async move |this, cx| {
            let got = live.analysis(want).await;
            let _ = this.update(cx, |t, cx| match got {
                Ok(found) => t.hit_now(dir, extend, &found, cx),
                Err(e) => t.tell(format!("Can't find the hits: {e}")),
            });
        }).detach();
    }
    fn hit_now(&mut self, dir: i32, extend: bool, found: &Found, cx: &mut Context<Self>) {
        let (Some(song), Some(doc)) = (self.song_now(cx), self.doc.clone()) else { return };
        let tracks = self.hit_tracks(cx);
        let range = self.range(cx);
        let stops = match ce::hit_stops(&song, &tracks, |h| found.get(h).map(|a| a.0.as_slice())) {
            Ok(s) => s,
            Err(name) => return self.tell(format!("Finding the hits in “{name}”. Try again in a moment.")),
        };
        let from = ce::hit_from(range.as_ref(), extend, (self.position() * PPQ).round(), dir);
        let Some(best) = ce::next_stop(&stops, from, dir) else {
            return self.tell(format!("No more hits {} here.", if dir > 0 { "after" } else { "before" }));
        };
        if extend {
            let r = ce::extend_to(range.as_ref(), &tracks, from, best, dir);
            doc.update(cx, |d, cx| { d.set_insert(None, cx); d.set_range(Some(r), cx); });
        } else {
            if range.is_some() { doc.update(cx, |d, cx| d.set_range(None, cx)); }
            self.relocate(best / PPQ);
        }
        self.show(best / PPQ);
        cx.notify();
    }

    /// Control+P and Control+; (Pro Tools), with `extend` Control+Shift: the selected time moves to (or takes in) the
    /// track above or below; with no time selected, the insert line moves there.
    pub(super) fn range_track(&mut self, dir: isize, extend: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let rows = self.rows();
        if let Some(r) = self.range(cx) {
            let next = if extend { ce::grow_range(&r, &rows, dir) } else { ce::shift_range(&r, &rows, dir) };
            let Some(next) = next else { return };
            let edge = if dir < 0 { next.tracks.first() } else { next.tracks.last() }.cloned();
            let tracks = next.tracks.clone();
            doc.update(cx, |d, cx| { d.set_range(Some(next), cx); if !extend || dir < 0 { d.select_tracks(tracks, cx); } });
            if let Some(t) = edge { self.show_track(&t); }
        } else if let Some(i) = self.insert(cx) {
            let Some(next) = ce::shift_insert(&i, &rows, dir) else { return };
            let t = next.track.clone();
            doc.update(cx, |d, cx| { d.set_insert(Some(next), cx); d.select_track(Some(t.clone()), cx); });
            self.show_track(&t);
        } else if let Some(next) = extend.then(|| grow_tracks(&doc.read(cx).selected_tracks(), &rows, dir)).flatten() {
            // Tracks picked and no time: the pick takes in the track above or below (Logic's Extend Track Selection).
            let edge = if dir < 0 { next.first() } else { next.last() }.cloned();
            doc.update(cx, |d, cx| d.select_tracks(next, cx));
            if let Some(t) = edge { self.show_track(&t); }
        } else {
            return self.tell("Select time or click a track first: Control+P and Control+; move it to the track above or below.");
        }
        cx.notify();
    }

    /// Spot Clip… (Option+P): asks where the selected clips start.
    pub(super) fn spot_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.verb_clips(cx).iter().any(|c| c.lane.is_none()) { return self.tell("Select a clip first: Spot moves it to a time you type."); }
        self.ask_open(AskKind::Spot, window, cx);
    }
    /// The start the Spot panel shows: the first picked clip's, as a bar position.
    pub(super) fn spot_clip_default(&self, cx: &gpui::App) -> String {
        let Some(song) = self.song_now(cx) else { return String::new() };
        let s0 = self.verb_clips(cx).iter().filter(|c| c.lane.is_none()).map(|c| c.span.s).fold(f64::INFINITY, f64::min);
        match song.tempo.as_ref() { Some(m) if s0.is_finite() => editor_core::timefmt::pos(m, s0), _ => String::new() }
    }
    /// The typed start: the picked clips move so the first one starts there, as one step.
    pub(super) fn spot_go(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let song = self.song_now(cx).ok_or("No project")?;
        let clips: Vec<_> = self.verb_clips(cx).into_iter().filter(|c| c.lane.is_none()).collect();
        let hint = if song.picture.video.is_some() { "a position such as 3.1.1, a time such as 0:04.5 or a timecode such as 01:00:10:00" } else { "a position such as 3.1.1 or a time such as 0:04.5" };
        let to = ce::parse_spot_start(&song, text).ok_or_else(|| format!("Couldn't read “{}”: type {hint}.", text.trim()))?;
        let starts: Vec<f64> = clips.iter().map(|c| c.span.s).collect();
        let shift = ce::spot_shift(&starts, to);
        if shift == 0.0 { return Ok(()); }
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        self.edit("Spot Clip", cx, |e| e.move_clips(&ids, shift / PPQ, 0, false));
        Ok(())
    }

    /// Spot to Original Time Stamp (Pro Tools): the selected clips back at the time they were recorded, counted from
    /// the project's Start Timecode, as one step; the info bar says how many went and why the others didn't.
    pub(super) fn spot_to_stamp(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let clips: Vec<_> = self.verb_clips(cx).into_iter().filter(|c| c.lane.is_none()).collect();
        if clips.is_empty() { return self.tell("Select a clip first: Spot to Original Time Stamp moves it to the time it was recorded."); }
        let (moves, line) = ce::spot_to_stamp(&song, &clips, editor_core::export::start_seconds(&song));
        if !moves.is_empty() {
            let Some(placed) = self.write("Spot to Original Time Stamp", cx, |e| e.place_clips(moves, false)) else { return };
            self.sel.replace(placed);
            self.share_sel(cx);
        }
        self.tell(line);
        cx.notify();
    }

    /// Insert MIDI Clip (Cmd+Shift+M, Live's): an empty MIDI clip over the selected time on each selected MIDI track,
    /// else one bar at the insert line, else at the playhead on the selected track. The new clips are selected.
    pub(super) fn insert_midi_clip(&mut self, cx: &mut Context<Self>) {
        let (Some(song), Some(doc)) = (self.song_now(cx), self.doc.clone()) else { return };
        let (range, insert, selected) = { let d = doc.read(cx); (d.range.clone(), d.insert.clone(), d.selected_track.clone()) };
        let at = (crate::edit::snap(self.position(), self.grid_step()) * PPQ).round();
        let places = ce::midi_clip_places(&song, range.as_ref(), insert.as_ref(), selected.as_deref(), at);
        if places.is_empty() { return self.tell("Insert MIDI Clip works on a MIDI track: Track › New MIDI Track makes one."); }
        let name = if places.len() > 1 { "Insert MIDI Clips" } else { "Insert MIDI Clip" };
        let Some(made) = self.edit(name, cx, |e| e.insert_midi_clips(&places)) else { return };
        if made.is_empty() { return; }
        self.sel.replace(made);
        self.share_sel(cx);
        doc.update(cx, |d, cx| d.set_range(None, cx));
        cx.notify();
    }

    /// A double-click on an empty spot of a MIDI track: a one-bar MIDI clip on that bar (Live). True when it was one.
    pub(super) fn midi_double_click(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(super::Slot::Track(ti)) = self.slot_at(y) else { return false };
        let Some(t) = self.data.project.tracks.get(ti).filter(|t| t.midi) else { return false };
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        if crate::edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows).is_some() { return false; }
        let Some(song) = self.song_now(cx) else { return false };
        let Some(map) = song.tempo.as_ref() else { return false };
        let tick = ((self.view.x_beats + ax as f64 / self.view.ppb).max(0.0) * PPQ).round();
        let s = map.tick_of_bar((map.bar_at(tick) + 1e-9).floor());
        let places = vec![(t.id.clone(), s, s + map.ticks_per_bar_at(s))];
        let Some(made) = self.edit("Insert MIDI Clip", cx, |e| e.insert_midi_clips(&places)) else { return true };
        self.sel.replace(made);
        self.share_sel(cx);
        true
    }

    /// .mid files dropped or imported: onto `onto` when it is a MIDI track, else a new MIDI track per part, from the
    /// bar `tick` is in. One Undo step a file.
    pub(super) fn import_mids(&mut self, files: Vec<PathBuf>, onto: Option<String>, tick: f64, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let onto = onto.filter(|t| song.tracks.iter().any(|x| &x.id == t && x.midi));
        let at = ce::midi_import_tick(&song, tick);
        let mut said = vec![];
        for f in files {
            let file = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let parts = match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| ce::read_smf(&b)) {
                Ok(p) => p,
                Err(e) => { said.push(format!("Couldn't import {file}: {e}")); continue; }
            };
            let Some(made) = self.edit("Import MIDI", cx, |e| e.import_midi(&parts, &name, onto.as_deref(), at)) else { return };
            let song = self.song_now(cx);
            let what: Vec<String> = made.iter().zip(&parts).map(|((_, t), p)| {
                let track = song.as_ref().and_then(|s| s.tracks.iter().find(|x| &x.id == t).map(|x| x.name.clone())).unwrap_or_default();
                format!("{track} ({} notes)", p.notes.len())
            }).collect();
            said.push(format!("Imported {file}: {}", what.join(", ")));
            self.sel.replace(made.into_iter().map(|m| m.0).collect());
            self.share_sel(cx);
        }
        self.tell(said.join(" · "));
        cx.notify();
    }
}

/// The picked tracks and the next one above (dir < 0) or below them in `rows`, in row order; None with no pick or at
/// the edge (Logic's Extend Track Selection Up / Down, Shift+↑ / ↓ with its keys).
fn grow_tracks(picked: &[String], rows: &[String], dir: isize) -> Option<Vec<String>> {
    let at: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| picked.contains(r)).map(|(i, _)| i).collect();
    let next = if dir < 0 { at.first()?.checked_sub(1)? } else { at.last()? + 1 };
    if next >= rows.len() { return None; }
    let mut out = at;
    out.push(next);
    out.sort_unstable();
    Some(out.into_iter().map(|i| rows[i].clone()).collect())
}

#[cfg(test)]
mod grow_tests {
    use super::grow_tracks;
    #[test]
    fn a_track_pick_grows_by_one_row_and_stops_at_the_edges() {
        let rows: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(grow_tracks(&s(&["b"]), &rows, -1), Some(s(&["a", "b"])));
        assert_eq!(grow_tracks(&s(&["b", "c"]), &rows, 1), Some(s(&["b", "c", "d"])));
        assert_eq!(grow_tracks(&s(&["a"]), &rows, -1), None);
        assert_eq!(grow_tracks(&s(&["d"]), &rows, 1), None);
        assert_eq!(grow_tracks(&[], &rows, 1), None);
    }
}
