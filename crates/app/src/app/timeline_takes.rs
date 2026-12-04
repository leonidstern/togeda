//! Comping on take lanes (parity M8; web main.tsx `st.laneSel`, laneDrag, selectTakeAt, copyToMain, clearTakeSel): a
//! drag on a take lane selects time on that take (Pro Tools' Selector in Playlists view), a double-click selects the
//! take under it whole, a click clears it. Copy Selection to Main (Shift+Option+↑, the lane's Copy to Main, its menu)
//! makes that range of the take play on the track, the whole take when nothing on it is selected; Delete takes the
//! selected part of the take out, the track keeping what its comp played from there.
use super::{Timeline, HEADER_W};
use crate::rows::Slot;
use gpui::Context;
use project::PPQ;

/// A range on one take lane, in ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneSel { pub track: String, pub lane: String, pub s: f64, pub e: f64 }

/// A take pressed on its name bar (move it, Option: copy it) or an edge (trim it), as a clip is: a name bar moves it to
/// another take lane or onto the track, an edge trims it.
pub struct TakeEdit { pub id: String, pub track: usize, pub left: Option<bool>, pub fade: Option<bool>, x0: f32, y0: f32, cur: (f32, f32), grab_start: f64, grab_len: f64, grab_fades: [f64; 2], pub moved: bool, snap: bool, copy: bool }

/// A press on a take lane that becomes its selection once it moves.
pub struct LaneDrag { track: String, lane: String, tick0: f64, x0: f32, moved: bool, free: bool }


impl Timeline {
    fn tick_at(&self, x: f32) -> f64 { (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0) * PPQ }
    fn snap_tick(&self, t: f64, free: bool) -> f64 {
        if free { t.round().max(0.0) } else { (crate::edit::snap(t / PPQ, self.grid_step()) * PPQ).round().max(0.0) }
    }
    /// The track and take lane under a canvas y.
    pub(super) fn lane_at(&self, y: f32) -> Option<(String, String)> {
        let Slot::Lane(ti, k) = self.slot_at(y)? else { return None };
        let t = self.data.project.tracks.get(ti)?;
        Some((t.id.clone(), t.lanes.get(k)?.id.clone()))
    }
    /// A press on a take lane's header or lanes (canvas x, y). True when it was one.
    pub(super) fn take_down(&mut self, x: f32, y: f32, clicks: usize, free: bool, cx: &mut Context<Self>) -> bool {
        let Some((track, lane)) = self.lane_at(y) else { return false };
        if let Some(doc) = self.doc.clone() { let t = track.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        if x < HEADER_W {
            let Some(Slot::Lane(ti, k)) = self.slot_at(y) else { return true };
            let top = self.view.top() + self.data.rows.lane_top(ti, k) - self.view.y_px;
            let inside = |b: (f32, f32, f32, f32)| x >= b.0 && x < b.0 + b.2 && y >= top + b.1 && y < top + b.1 + b.3;
            if inside(super::TAKE_COPY_BTN) { self.copy_to_main(Some((track, lane)), cx); }
            else if inside(super::TAKE_PLAY_BTN) { self.mix.update(cx, |m, cx| m.toggle_audition(&track, &lane, cx)); }
            return true;
        }
        if x < self.view.lanes_x() { return false; }
        if clicks < 2 && self.take_edit_down(x, y, free, cx) { return true; }
        self.sel.clear();
        self.share_sel(cx);
        self.play_from = None;
        self.set_marks(None, None, cx);
        let tick = self.tick_at(x);
        if clicks >= 2 {
            // The take under the pointer, whole (selectTakeAt).
            let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
            let c = song.as_ref().and_then(|s| s.clips.iter().find(|c| c.span.t == track && c.lane.as_deref() == Some(lane.as_str()) && tick >= c.span.s && tick < c.end_tick).map(|c| (c.span.s, c.end_tick)));
            self.lane_sel = c.map(|(s, e)| LaneSel { track, lane, s, e });
            return true;
        }
        self.lane_sel = None;
        self.lane_drag = Some(LaneDrag { track, lane, tick0: tick, x0: x, moved: false, free });
        true
    }
    pub(super) fn take_move(&mut self, x: f32) -> bool {
        let tick = self.tick_at(x);
        let Some(d) = self.lane_drag.as_mut() else { return false };
        if !d.moved && (x - d.x0).abs() < 4.0 { return true; }
        d.moved = true;
        let (t0, free) = (d.tick0, d.free);
        let (s, e) = (self.snap_tick(t0.min(tick), free), self.snap_tick(t0.max(tick), free));
        let d = self.lane_drag.as_ref().unwrap();
        self.lane_sel = (e > s).then(|| LaneSel { track: d.track.clone(), lane: d.lane.clone(), s, e });
        true
    }
    pub(super) fn take_up(&mut self) { self.lane_drag = None; }

    /// A press on a take's name bar or edge. True when it was one.
    fn take_edit_down(&mut self, x: f32, y: f32, free: bool, cx: &mut Context<Self>) -> bool {
        use editor_core::edit::{EDGE_PX, NAME_H};
        let Some(Slot::Lane(ti, k)) = self.slot_at(y) else { return false };
        let Some(lane) = self.data.project.tracks.get(ti).and_then(|t| t.lanes.get(k)) else { return false };
        let ppb = self.view.ppb;
        let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / ppb;
        let Some(c) = lane.clips.iter().rev().find(|c| beat >= c.start_beats && beat <= c.start_beats + c.len_beats) else { return false };
        let top = self.view.top() + self.data.rows.lane_top(ti, k) - self.view.y_px;
        let x0 = self.view.lanes_x() + ((c.start_beats - self.view.x_beats) * ppb) as f32;
        let w = (c.len_beats * ppb) as f32;
        // The fade handles on the waveform's top corners (at each fade's length in) win over the edges, as on a clip.
        let [fin, fout] = c.fades.as_ref().map_or([0.0, 0.0], |f| f.0);
        let hy = top + editor_core::edit::fade_handle_y(NAME_H);
        let fade = [(true, x0 + (fin * ppb) as f32), (false, x0 + w - (fout * ppb) as f32)].into_iter()
            .find(|(_, hx)| (x - hx).abs() <= editor_core::edit::FADE_GRAB && (y - hy).abs() <= editor_core::edit::FADE_GRAB).map(|f| f.0);
        let edge = EDGE_PX.min(w / 3.0);
        let left = if fade.is_some() { None } else if x < x0 + edge { Some(true) } else if x > x0 + w - edge { Some(false) } else if y < top + NAME_H { None } else { return false };
        // Locked takes stay put.
        if self.doc_song(cx).is_some_and(|s| editor_core::clipverbs::movable(&s, std::slice::from_ref(&c.id)).1 > 0) { self.status(editor_core::clipverbs::locked_words(1)); return true; }
        if let Some(doc) = self.doc.clone() { let t = self.data.project.tracks[ti].id.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
        self.lane_sel = None;
        // The take is selected, as a clip is: the Clip View opens on it.
        self.sel.replace(vec![c.id.clone()]);
        self.share_sel(cx);
        self.take_edit = Some(TakeEdit { id: c.id.clone(), track: ti, left, fade, x0: x, y0: y, cur: (x, y), grab_start: c.start_beats, grab_len: c.len_beats, grab_fades: [fin, fout], moved: false, snap: !free, copy: false });
        true
    }
    fn doc_song(&self, cx: &gpui::App) -> Option<std::rc::Rc<project::Song>> { self.doc.as_ref().map(|d| d.read(cx).song.clone()) }
    pub(super) fn take_edit_move(&mut self, x: f32, y: f32, free: bool, alt: bool) {
        if let Some(d) = self.take_edit.as_mut() {
            d.cur = (x, y);
            d.snap = !free;
            d.copy = alt;
            d.moved |= (x - d.x0).abs() > 3.0 || (y - d.y0).abs() > 3.0;
        }
    }
    /// Where the take being edited would land: (the new start and length in beats, and for a move the take lane or None for
    /// the track's own row).
    fn take_plan(&self) -> Option<(f64, f64, Option<Option<String>>)> {
        let d = self.take_edit.as_ref().filter(|d| d.moved && d.fade.is_none())?;
        let raw = (d.cur.0 - d.x0) as f64 / self.view.ppb;
        let step = d.snap.then(|| self.grid_step());
        match d.left {
            Some(left) => {
                let zone = if left { crate::edit::Zone::EdgeL } else { crate::edit::Zone::EdgeR };
                let edge = crate::edit::plan_trim(d.grab_start, d.grab_len, zone, raw, step);
                Some(if left { (edge, d.grab_start + d.grab_len - edge, None) } else { (d.grab_start, edge - d.grab_start, None) })
            }
            None => {
                let s = match step { Some(st) => crate::edit::snap(d.grab_start + raw, st), None => d.grab_start + raw }.max(0.0);
                let t = self.data.project.tracks.get(d.track)?;
                let lane = match self.slot_at(d.cur.1) {
                    Some(Slot::Lane(ti, k)) if ti == d.track => Some(t.lanes.get(k).map(|l| l.id.clone())),
                    Some(Slot::Track(ti)) if ti == d.track => Some(None),
                    _ => None,
                };
                Some((s, d.grab_len, lane))
            }
        }
    }
    /// The take's fade being dragged: (its id, fade in, new length in beats), never past the other fade (as a clip's).
    pub(super) fn take_fade(&self) -> Option<(String, bool, f64)> {
        let d = self.take_edit.as_ref().filter(|d| d.moved)?;
        let fade_in = d.fade?;
        let raw = (d.cur.0 - d.x0) as f64 / self.view.ppb;
        let (now, other) = if fade_in { (d.grab_fades[0], d.grab_fades[1]) } else { (d.grab_fades[1], d.grab_fades[0]) };
        let beats = (now + if fade_in { raw } else { -raw }).clamp(0.0, (d.grab_len - other).max(0.0));
        Some((d.id.clone(), fade_in, beats))
    }
    /// The take's ghost while it is dragged: (track, take lane or None for the track's row, start, length).
    pub(super) fn take_ghost(&self) -> Option<(usize, Option<usize>, f64, f64)> {
        let d = self.take_edit.as_ref()?;
        let (s, len, lane) = self.take_plan()?;
        let t = self.data.project.tracks.get(d.track)?;
        let k = match &lane { Some(Some(l)) => t.lanes.iter().position(|x| &x.id == l), Some(None) => None, None => match self.slot_at(d.y0) { Some(Slot::Lane(_, k)) => Some(k), _ => None } };
        Some((d.track, k, s, len))
    }
    pub(super) fn take_edit_up(&mut self, cx: &mut Context<Self>) {
        let plan = self.take_plan();
        let fade = self.take_fade();
        let Some(d) = self.take_edit.take() else { return };
        if let Some((id, fade_in, beats)) = fade { return self.set_fade(&id, fade_in, beats, cx); }
        let Some((s, len, lane)) = plan else { return };
        match d.left {
            Some(left) => { let edge = if left { s } else { s + len }; self.edit("Trim Take", cx, |e| e.trim(&d.id, left, edge)); }
            None => {
                let Some(song) = self.doc_song(cx) else { return };
                let Some(c) = song.clips.iter().find(|c| c.id == d.id) else { return };
                let span = project::types::Span { s: (s * PPQ).round(), ..c.span.clone() };
                let mv = project::edit::Move { id: d.id.clone(), span, lane };
                // Option: a copy goes there and the take stays (as Option-dragging a clip).
                let made = self.write(if d.copy { "Copy Take" } else { "Move Take" }, cx, |e| e.place_clips(vec![mv], d.copy));
                if let Some(id) = made.filter(|_| d.copy).and_then(|m| m.into_iter().next()) { self.sel.replace(vec![id]); self.share_sel(cx); }
            }
        }
    }

    /// Pro Tools' Copy Selection to Target Playlist: the selection on a take lane plays on the track from now on;
    /// `on` names a lane (its button or menu), and with nothing selected on it its whole take goes. One Undo step.
    pub(super) fn copy_to_main(&mut self, on: Option<(String, String)>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let sel = self.lane_sel.clone().filter(|s| on.as_ref().is_none_or(|(t, l)| &s.track == t && &s.lane == l));
        let Some((track, lane)) = sel.as_ref().map(|s| (s.track.clone(), s.lane.clone())).or(on) else {
            *self.shared.status.lock().unwrap() = "Select a range on a take first".into();
            return;
        };
        let song = doc.read(cx).song.clone();
        if !song.tracks.iter().any(|t| t.id == track && t.lanes.iter().any(|l| l.id == lane)) { return; }
        let (s, e) = match &sel {
            Some(r) => (r.s, r.e),
            None => {
                let mine: Vec<_> = song.clips.iter().filter(|c| c.span.t == track && c.lane.as_deref() == Some(lane.as_str())).collect();
                if mine.is_empty() { return; }
                (mine.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), mine.iter().map(|c| c.end_tick).fold(0.0, f64::max))
            }
        };
        // The info bar names the step (refresh): "Copy to Main".
        self.write("Copy to Main", cx, |ed| ed.copy_to_main(&track, s, e, &lane, false));
    }

    /// The header's take chooser: `lane` plays throughout every take's time on the track (Copy to Main over the takes'
    /// whole span, so no other take plays there). One Undo step, the same edit as Copy to Main.
    pub(in crate::app) fn use_take(&mut self, track: &str, lane: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        if !song.tracks.iter().any(|t| t.id == track && t.lanes.iter().any(|l| l.id == lane)) { return; }
        let Some((s, e)) = crate::header::takes_span(&song, track) else { return };
        let (track, lane) = (track.to_string(), lane.to_string());
        self.write("Copy to Main", cx, |ed| ed.copy_to_main(&track, s, e, &lane, false));
    }

    /// Delete on a take's selection: that take's audio in it goes, the track keeping what its comp played from there
    /// (clearTakeSel). False with nothing selected on a take.
    pub(super) fn clear_take(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.lane_sel.take() else { return false };
        self.write("Delete", cx, |ed| ed.clear_take(&r.track, &r.lane, r.s, r.e, false));
        true
    }
}
