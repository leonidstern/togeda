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

/// A press on a take lane that becomes its selection once it moves.
pub struct LaneDrag { track: String, lane: String, tick0: f64, x0: f32, moved: bool, free: bool }


impl Timeline {
    fn tick_at(&self, x: f32) -> f64 { (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0) * PPQ }
    fn snap_tick(&self, t: f64, free: bool) -> f64 {
        if free { t.round().max(0.0) } else { (crate::edit::snap(t / PPQ, crate::edit::grid_step(self.view.ppb)) * PPQ).round().max(0.0) }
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

    /// Delete on a take's selection: that take's audio in it goes, the track keeping what its comp played from there
    /// (clearTakeSel). False with nothing selected on a take.
    pub(super) fn clear_take(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.lane_sel.take() else { return false };
        self.write("Delete", cx, |ed| ed.clear_take(&r.track, &r.lane, r.s, r.e, false));
        true
    }
}
