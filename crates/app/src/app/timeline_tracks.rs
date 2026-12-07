//! Tracks in the arrangement (web main.tsx `heightEdge`, `setTrackHeight`, header drags, `groupSelectedTracks`,
//! `restoreSelection`, `selectClipBy`): a press on a header's free part selects the track (Shift or Cmd adds), and a drag
//! from it moves the track to where the line shows; a track's bottom edge drags its height (Option: every track,
//! Option+Shift: the selected ones, double-click: standard; per person); Cmd+G groups the selected tracks; Restore Last
//! Selection steps back through earlier clip and time selections; Select Previous and Next Clip walk a track.
use super::{Timeline, header_w};
use editor_core::selhist::{self, Pick};
use editor_core::track_layout as tl;
use gpui::Context;

/// A header pressed, maybe about to move its track.
pub struct ReorderDrag { id: String, from: usize, y0: f32, moved: bool, slot: usize }
/// A track's bottom edge pressed: the tracks it sizes, the height they had and the last one set.
pub struct HeightDrag { ids: Vec<String>, h0: f32, y0: f32, last: f32, moved: bool }

impl Timeline {
    /// The tracks' rows in canvas y (top, height), in order; only the ones near the view are exact, which is all a press can reach.
    fn track_rects(&self) -> Vec<(f32, f32)> { (0..self.data.project.tracks.len()).map(|i| (self.row_top(i), self.data.rows.track_h_of(i))).collect() }

    /// A press on a track's bottom edge (headers and lanes alike). True when it was one.
    pub(super) fn height_down(&mut self, x: f32, y: f32, alt: bool, shift: bool, dbl: bool, cx: &mut Context<Self>) -> bool {
        let Some((i, h0)) = self.track_edge(x, y, cx) else { return false };
        let id = self.data.project.tracks[i].id.clone();
        let sel = self.doc.as_ref().map(|d| d.read(cx).selected_tracks()).unwrap_or_default();
        let ids: Vec<String> = if alt && shift { if sel.is_empty() { vec![id] } else { sel } } else if alt { self.data.project.tracks.iter().map(|t| t.id.clone()).collect() } else { vec![id] };
        if dbl {
            tl::set_heights(&ids, None, true);
            self.relayout(cx);
            return true;
        }
        self.height_drag = Some(HeightDrag { ids, h0, y0: y, last: h0, moved: false });
        true
    }
    pub(super) fn height_move(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(d) = self.height_drag.as_mut() else { return };
        d.moved |= (y - d.y0).abs() > 1.0;
        if !d.moved { return; }
        d.last = tl::clamp_h(d.h0 + y - d.y0);
        let (ids, h) = (d.ids.clone(), d.last);
        tl::set_heights(&ids, Some(h), false);
        self.relayout(cx);
    }
    /// Esc while sizing: the tracks go back to the height they had.
    pub(super) fn height_cancel(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.height_drag.take() else { return };
        if d.moved { tl::set_heights(&d.ids, Some(d.h0), false); self.relayout(cx); }
    }
    pub(super) fn height_up(&mut self) {
        if let Some(d) = self.height_drag.take().filter(|d| d.moved) { tl::set_heights(&d.ids, Some(d.last), true); }
    }
    /// The track whose bottom edge is at (x, y), with its height. The edge is a 1 px line: it takes presses `hit::REACH`
    /// either side (Leo 2026-12-04, hit size) where no other part does, and its old 3 px over a header's control or a
    /// clip, so it never takes a neighbor's zone.
    pub(super) fn track_edge(&self, x: f32, y: f32, cx: &gpui::App) -> Option<(usize, f32)> {
        if y < self.view.top() || self.in_pin(y) { return None; }
        let rects = self.track_rects();
        let near = tl::edge_at(&rects, y);
        if near.is_some() { return near; }
        let wide = tl::edge_at_within(&rects, y, tl::EDGE_REACH)?;
        (!self.claimed(x, y, cx)).then_some(wide)
    }
    /// Another part takes a press at (x, y): a header's control or insert, a take lane, or a clip.
    fn claimed(&self, x: f32, y: f32, cx: &gpui::App) -> bool {
        use crate::rows::Slot;
        let Some(slot) = self.slot_at(y) else { return false };
        let Slot::Track(row) = slot else { return true };
        if x < header_w() {
            let t = &self.data.project.tracks[row];
            let head = self.head_of(&t.id, cx);
            return self.insert_words(x, y, row, cx).is_some() || self.head_hit(&head, &t.id, x, y - self.row_top(row), self.data.rows.track_h_of(row)).is_some();
        }
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        crate::edit::hit(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows).is_some()
    }
    /// The info bar's words while pointing at a track's bottom edge or dragging it.
    pub(super) fn height_words(&self, x: f32, y: f32, cx: &gpui::App) -> Option<String> {
        if let Some(d) = &self.height_drag { return Some(format!("Track height: {} px · Option: every track · Option+Shift: the selected tracks", d.last.round())); }
        self.track_edge(x, y, cx).is_some()
            .then(|| "Track edge: drag to resize · double-click: standard height · Option: every track · Option+Shift: the selected tracks".to_string())
    }

    /// Taller or shorter tracks (View menu, Option+= and -): every track, or only the selected ones.
    pub(super) fn tracks_taller(&mut self, f: f32, selected: bool, cx: &mut Context<Self>) {
        let sel = self.doc.as_ref().map(|d| d.read(cx).selected_tracks()).unwrap_or_default();
        if selected && sel.is_empty() { return self.status("Select tracks first: click their headers"); }
        let ids: Vec<String> = if selected { sel } else { self.data.project.tracks.iter().map(|t| t.id.clone()).collect() };
        for id in &ids {
            let now = self.data.project.tracks.iter().position(|t| &t.id == id).map_or(0.0, |i| self.data.rows.track_h_of(i));
            tl::set_heights(std::slice::from_ref(id), Some(now * f), false);
        }
        tl::set_heights(&[], None, true);
        self.relayout(cx);
    }

    /// Option+wheel with Live's keys: the track under the pointer taller or shorter, or every track of the selected
    /// time when there is one (Live). `dy` is the wheel's pixels, up makes it taller.
    pub(super) fn wheel_height(&mut self, y: f32, dy: f32, cx: &mut Context<Self>) {
        let ranged = self.range(cx).map(|r| r.tracks).unwrap_or_default();
        let ids: Vec<String> = if !ranged.is_empty() { ranged } else {
            match self.track_row(y) { Some(r) => vec![self.data.project.tracks[r].id.clone()], None => return }
        };
        let f = (dy * 0.01).exp();
        for id in &ids {
            let now = self.data.project.tracks.iter().position(|t| &t.id == id).map_or(0.0, |i| self.data.rows.track_h_of(i));
            tl::set_heights(std::slice::from_ref(id), Some(tl::clamp_h(now * f)), false);
        }
        tl::set_heights(&[], None, true);
        self.relayout(cx);
    }

    /// A press on a header's free part: the track is selected (Shift or Cmd adds it to the selected tracks, or takes it out)
    /// and a drag moves it. True when it was one.
    /// A press on a header's body: Cmd adds or removes one track, Shift selects every track from the last one picked
    /// to this one (Pro Tools, Logic, Live and the web app), a plain press picks it and may start a reorder drag.
    pub(in crate::app) fn header_body_down(&mut self, y: f32, add: bool, range: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let Some(row) = self.track_row(y) else { return false };
        let id = self.data.project.tracks[row].id.clone();
        self.head_picked = true; // Delete takes the track now (Live)
        if range {
            let sel = doc.read(cx).selected_tracks();
            let ids = self.ids();
            let pos = |a: &String| ids.iter().position(|i| i == a);
            let from = self.track_anchor.as_ref().and_then(pos).or_else(|| sel.last().and_then(pos)).unwrap_or(row);
            let (lo, hi) = (from.min(row), from.max(row));
            // The clicked track first (the Track View shows it); the anchor stays, so the next Shift-click spans from it.
            let mut pick: Vec<String> = vec![id.clone()];
            pick.extend((lo..=hi).filter(|&i| i != from && i != row).map(|i| ids[i].clone()));
            if from != row { pick.push(ids[from].clone()); }
            doc.update(cx, |d, cx| d.select_tracks(pick, cx));
            return true;
        }
        self.track_anchor = Some(id.clone());
        if add {
            let mut sel = doc.read(cx).selected_tracks();
            if let Some(i) = sel.iter().position(|s| *s == id) { sel.remove(i); } else { sel.push(id); }
            doc.update(cx, |d, cx| d.select_tracks(sel, cx));
            return true;
        }
        if !doc.read(cx).selected_tracks().contains(&id) || doc.read(cx).selected_tracks().len() < 2 { doc.update(cx, |d, cx| d.select_track(Some(id.clone()), cx)); }
        self.reorder = Some(ReorderDrag { id, from: row, y0: y, moved: false, slot: row });
        true
    }
    pub(super) fn reorder_move(&mut self, y: f32, cx: &mut Context<Self>) {
        let rects = self.track_rects();
        let Some(d) = self.reorder.as_mut() else { return };
        if !d.moved && (y - d.y0).abs() < 4.0 { return; }
        d.moved = true;
        d.slot = tl::drop_slot(&rects, y);
        cx.notify();
    }
    /// The line that shows where the dragged track lands, in rows' y (None when it isn't moving).
    pub(super) fn reorder_line(&self) -> Option<f32> {
        let d = self.reorder.as_ref().filter(|d| d.moved && tl::move_to(&self.ids(), d.from, d.slot).is_some())?;
        let rects: Vec<(f32, f32)> = (0..self.data.project.tracks.len()).map(|i| (self.data.rows.top(i), self.data.rows.track_h_of(i))).collect();
        Some(tl::slot_y(&rects, d.slot))
    }
    fn ids(&self) -> Vec<String> { self.data.project.tracks.iter().map(|t| t.id.clone()).collect() }
    pub(super) fn reorder_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.reorder.take().filter(|d| d.moved) else { return };
        let Some(before) = tl::move_to(&self.ids(), d.from, d.slot) else { return };
        let id = d.id;
        self.write("Move Track", cx, |e| e.move_track(&id, before.as_deref()));
    }

    }

/// A clip drag held at the timeline's left or right edge scrolls the view, faster the further out the pointer is, the
/// drag going on as if the pointer moved (web edgeScroll): a frame timer runs while the drag does.
pub(super) fn autoscroll_tick(t: &mut Timeline, cx: &mut Context<Timeline>) -> bool {
    let Some(d) = t.drag.as_ref() else { t.scrolling = false; return false };
    let Some((x, _)) = t.pointer else { return true };
    // Not until the pointer has left the press.
    if (d.cur.0 - d.start.0).abs() < 6.0 && (d.cur.1 - d.start.1).abs() < 6.0 { return true; }
    let (_, _, aw, _) = t.area.get();
    let px = editor_core::edit::edge_scroll(x, t.view.lanes_x(), aw, t.view.x_beats > 0.0);
    if px != 0.0 {
        t.view.x_beats = (t.view.x_beats + px as f64 / t.view.ppb).max(0.0);
        cx.notify();
    }
    true
}

impl Timeline {
    pub(super) fn autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.scrolling { return; }
        self.scrolling = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                if !this.update(cx, autoscroll_tick).unwrap_or(false) { break; }
            }
        }).detach();
    }

    /// Cmd+G: a group track for the selected tracks, open for me.
    pub(super) fn group_selected(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let ids: Vec<String> = { let d = doc.read(cx); d.selected_tracks().into_iter().filter(|x| d.song.tracks.iter().any(|t| &t.id == x && !t.vca)).collect() };
        if ids.is_empty() { return self.status("Select tracks to group first: click their headers"); }
        let n = doc.read(cx).song.tracks.iter().filter(|t| t.group).count() + 1;
        let made = doc.update(cx, |d, cx| d.write("Group Tracks", cx, |e| e.group_tracks(&ids, &format!("Group {n}"), false)));
        match made {
            Some(id) => {
                doc.update(cx, |d, cx| d.select_track(Some(id), cx));
                self.status(format!("Grouped {} track{}. Cmd+Shift+G ungroups them.", ids.len(), if ids.len() == 1 { "" } else { "s" }));
            }
            None => self.status("These tracks can't be grouped (groups nest only a few levels deep)"),
        }
    }
    /// Cmd+Shift+G: the selected group's tracks go back where it was.
    pub(super) fn ungroup_selected(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let g = { let d = doc.read(cx); d.selected_track.clone().filter(|id| d.song.tracks.iter().any(|t| &t.id == id && t.group)) };
        let Some(g) = g else { return self.status("Select a group track to ungroup") };
        let first = doc.read(cx).song.tracks.iter().find(|t| t.parent.as_deref() == Some(g.as_str())).map(|t| t.id.clone());
        doc.update(cx, |d, cx| { d.write("Ungroup Tracks", cx, |e| e.ungroup(&g)); d.select_track(first, cx); });
    }

    /// What is selected now: the clips and the selected time.
    fn pick_now(&self, cx: &gpui::App) -> Pick { Pick { clips: self.sel.ids().to_vec(), range: self.range(cx) } }
    /// Keeps each selection the person makes, for Restore Last Selection (not while a drag still builds one).
    pub(super) fn watch_selection(&mut self, cx: &gpui::App) {
        if self.drag.is_some() || self.range_drag.is_some() || self.lane_drag.is_some() { return; }
        let now = self.pick_now(cx);
        self.sel_history.observe(now);
    }
    /// Cmd+Option+Z (Shift: forward again).
    pub(super) fn restore_selection(&mut self, earlier: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(p) = self.sel_history.step(earlier, |id| song.clips.iter().any(|c| c.id == id)) else {
            return self.status(if earlier { "There is no earlier selection to go back to." } else { "There is no later selection to go forward to." });
        };
        self.sel.replace(p.clips);
        self.share_sel(cx);
        self.lane_sel = None;
        let tracks = p.range.as_ref().map(|r| r.tracks.clone()).unwrap_or_default();
        self.set_marks(p.range, None, cx);
        if tracks.len() > 1 { doc.update(cx, |d, cx| d.select_tracks(tracks, cx)); }
        self.status(format!("{} selection ({} more {}).", if earlier { "Earlier" } else { "Later" }, self.sel_history.left(earlier), if earlier { "back" } else { "ahead" }));
    }
    /// Select Previous / Next Clip: the neighbor on the selected clip's track, shown in the view.
    pub(super) fn select_clip_by(&mut self, dir: i32, cx: &mut Context<Self>) {
        let track = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone());
        let ph = if self.want_playing { self.view.playhead } else { self.stopped_at };
        let Some((ti, id, start)) = selhist::clip_by(&self.data.project, self.sel.ids(), track.as_deref(), ph, dir) else { return };
        self.sel.replace(vec![id]);
        self.share_sel(cx);
        let tid = self.data.project.tracks[ti].id.clone();
        if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(tid), cx)); }
        // In view: scroll sideways to it when it starts off screen.
        let (_, _, aw, _) = self.area.get();
        let span = ((aw - self.view.lanes_x()).max(1.0) as f64) / self.view.ppb;
        if start < self.view.x_beats || start > self.view.x_beats + span * 0.9 { self.view.x_beats = (start - (span * 0.1).min(2.0)).max(0.0); }
    }
}
