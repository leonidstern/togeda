//! Tracks in the arrangement (web main.tsx `heightEdge`, `setTrackHeight`, header drags, `groupSelectedTracks`,
//! `restoreSelection`, `selectClipBy`): a press on a header's free part selects the track (Shift or Cmd adds), and a drag
//! from it moves the track to where the line shows; a track's bottom edge drags its height (Option: every track,
//! Option+Shift: the selected ones, double-click: standard; per person); Cmd+G groups the selected tracks; Restore Last
//! Selection steps back through earlier clip and time selections; Select Previous and Next Clip walk a track.
use super::{Timeline, header_w};
use editor_core::selhist::{self, Pick};
use editor_core::track_layout as tl;
use gpui::{Context, IntoElement, Styled, Window};

/// A header pressed, maybe about to move its track.
pub struct ReorderDrag { id: String, from: usize, y0: f32, moved: bool, slot: usize }
/// A track's bottom edge pressed: the tracks it sizes, the height they had and the last one set.
pub struct HeightDrag { ids: Vec<String>, h0: f32, y0: f32, last: f32, moved: bool }

impl Timeline {
    /// The tracks' rows in canvas y (top, height), in order; only the ones near the view are exact, which is all a press can reach.
    fn track_rects(&self) -> Vec<(f32, f32)> { (0..self.data.project.tracks.len()).map(|i| (self.row_top(i), self.data.rows.track_h_of(i))).collect() }

    /// A press on a track header's bottom edge. True when it was one.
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
    /// Only in the headers' column (Leo 2026-12-10, "dont allow to expand track from arrangement, only from track
    /// panel"): a press on the lanes there selects time or picks a clip as anywhere else.
    pub(super) fn track_edge(&self, x: f32, y: f32, cx: &gpui::App) -> Option<(usize, f32)> {
        if y < self.view.top() || self.in_pin(y) || x >= header_w() { return None; }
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
        self.head_picked = true; // Delete and Cmd+D take the track now (Live)
        // The track is what's picked now, as in Live: clips picked before let go, so Delete and Cmd+D don't take them.
        if !self.sel.ids().is_empty() { self.sel.clear(); self.share_sel(cx); }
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

/// A drag held at the timeline's left or right edge, or past it, scrolls the view along, faster the further out the
/// pointer is, as Live's does: a clip move, trim or fade, the loop brace or its ends, selected time being drawn, a
/// section being moved. Each frame steps the view by that frame's own time (smooth at 60 or 120 Hz), and the drag goes
/// on as if the pointer had moved by as much.
impl Timeline {
    /// A drag that scrolls the view at the edge is under way (past its first few px: a press alone never scrolls).
    pub(super) fn edge_drag(&self, cx: &gpui::App) -> bool {
        self.drag.as_ref().is_some_and(|d| (d.cur.0 - d.start.0).abs() >= 6.0 || (d.cur.1 - d.start.1).abs() >= 6.0)
            || self.loop_drag.as_ref().is_some_and(|d| d.moved)
            || self.range_drag.as_ref().is_some_and(|d| d.moved)
            || self.sec_drag.as_ref().is_some_and(|d| d.moved)
            || self.lanes.read(cx).drag_moved()
    }
    /// The scroll speed now, px a second across and down (0: the pointer isn't at an edge). Clips moved between tracks
    /// and selected time drawn over tracks also scroll the tracks at the top and bottom of their area.
    pub(super) fn edge_speed(&self, cx: &gpui::App) -> (f32, f32) {
        let Some((x, y)) = self.edge_ptr.filter(|_| self.edge_drag(cx)) else { return (0.0, 0.0) };
        let (_, _, aw, ah) = self.area.get();
        // The right edge is where the tracks are last seen: the Chat's edge when it floats over them (#852).
        let right = (aw - self.cover_r.get()).max(self.view.lanes_x() + 2.0 * editor_core::edit::EDGE_SCROLL_PX);
        let vx = editor_core::edit::edge_scroll_speed(x, self.view.lanes_x(), right, self.view.x_beats > 0.0);
        let rows = self.drag.as_ref().is_some_and(|d| d.mode == editor_core::edit::Mode::Move && matches!(d.hit.zone, editor_core::edit::Zone::Name | editor_core::edit::Zone::Body))
            || self.range_drag.as_ref().is_some_and(|d| d.keep.is_none());
        let vy = if rows {
            let (top, avail) = (self.view.top(), (ah - self.view.top()).max(0.0));
            let max = self.data.rows.scroll_max(avail);
            let v = editor_core::edit::edge_scroll_speed(y, top, top + self.data.rows.pin_top(avail), self.view.y_px > 0.0);
            if v > 0.0 && self.view.y_px >= max { 0.0 } else { v }
        } else { 0.0 };
        (vx, vy)
    }
    /// The pointer moved with a drag held, anywhere in the window (canvas px, past the timeline's edges too).
    pub(super) fn edge_pointer(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.edge_ptr = Some((x, y));
        self.edge_frames(window, cx);
    }
    /// Starts the frame steps when the pointer reached an edge (one chain at a time; it ends itself).
    pub(super) fn edge_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edge_ticking || self.edge_speed(cx) == (0.0, 0.0) { return; }
        self.edge_ticking = true;
        self.edge_at = None;
        let me = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| { let _ = me.update(cx, |t, cx| t.edge_frame(window, cx)); });
    }
    /// One frame: the view moves on by the speed times the time since the last frame, the drag follows, next frame.
    pub(super) fn edge_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (vx, vy) = self.edge_speed(cx);
        if (vx, vy) == (0.0, 0.0) { self.edge_ticking = false; self.edge_at = None; return; }
        let now = cx.background_executor().now();
        let dt = self.edge_at.map(|t| now.saturating_duration_since(t).as_secs_f64());
        self.edge_at = Some(now);
        let step = |v: f32| editor_core::edit::edge_scroll_step(v, dt);
        self.view.x_beats = (self.view.x_beats + step(vx) / self.view.ppb).max(0.0);
        if vy != 0.0 {
            let (_, _, _, ah) = self.area.get();
            let max = self.data.rows.scroll_max((ah - self.view.top()).max(0.0));
            self.view.y_px = (self.view.y_px + step(vy) as f32).clamp(0.0, max);
        }
        if let Some((x, y)) = self.edge_ptr { self.edge_follow(x, y, cx); }
        cx.notify();
        let me = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| { let _ = me.update(cx, |t, cx| t.edge_frame(window, cx)); });
    }
    /// The held drag as if the pointer had moved to (x, y): it moves on with the view (a clip drag reads the view's
    /// scroll since its press itself).
    pub(super) fn edge_follow(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        if self.loop_drag.is_some() { self.loop_move(x, cx); }
        if self.range_drag.is_some() { self.range_move(x, y, cx); }
        if self.sec_drag.is_some() { self.section_move(x, cx); }
        if let Some(m) = self.lanes.read(cx).drag_mods() { self.lane_call(cx, |l, e, _, _| l.moved(e, x, y, m)); }
    }
    /// While a drag that scrolls at the edge is held, the pointer anywhere in the window (over the browser, a panel, past
    /// the window's edge) keeps it going: the timeline's own move listener sees only moves over it.
    pub(super) fn edge_watch(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.drag.is_none() && self.loop_drag.is_none() && self.range_drag.is_none() && self.sec_drag.is_none() && !self.lanes.read(cx).dragging() { return None; }
        let me = cx.entity().downgrade();
        Some(gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            let m = me.clone();
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture || ev.pressed_button != Some(gpui::MouseButton::Left) { return; }
                let _ = m.update(cx, |t, cx| {
                    let (ox, oy, w, h) = t.area.get();
                    let (x, y) = (f32::from(ev.position.x) - ox, f32::from(ev.position.y) - oy);
                    // Outside the timeline its own listener is deaf: the drag follows from here.
                    if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
                        if let Some(d) = t.drag.as_mut() { d.cur = (x, y); }
                        t.edge_follow(x, y, cx);
                        cx.notify();
                    }
                    t.edge_pointer(x, y, window, cx);
                });
            });
        }).absolute().size_0().into_any_element())
    }

    /// Cmd+G: a group track for the selected tracks, open for me.
    pub(super) fn group_selected(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let ids: Vec<String> = { let d = doc.read(cx); d.selected_tracks().into_iter().filter(|x| d.song.tracks.iter().any(|t| &t.id == x && !t.vca)).collect() };
        if ids.is_empty() { return self.status("Select tracks to group first: click their headers"); }
        let name = project::edit::new_group_name(&doc.read(cx).song);
        let made = doc.update(cx, |d, cx| d.write("Group Tracks", cx, |e| e.group_tracks(&ids, &name, false)));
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
