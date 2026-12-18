//! The timeline's selection of time and insert line (M4 of the native parity audit; web main.tsx `st.range`, `mark`):
//! a drag on an empty lane or below a clip's name bar selects time on the tracks it crosses (the clips it touches are
//! selected with it), a click there leaves the insert line, Shift extends either. Cut, Copy, Paste, Duplicate, Nudge,
//! Delete Time and Insert Silence act on them (crate::ranges does the edits). Play starts at the selected
//! time, else the insert line, else the playhead, until the playhead is moved by hand (Leo 2026-11-03, picks 1 and 2).
use super::Timeline;
use gpui::{Context, Entity};
use crate::edit;
use crate::panels::Doc;
use crate::ranges::{self, Clipboard, Insert, TimeRange};
use project::PPQ;

/// A press that may become selected time: where it began (beats, track row, pointer) and whether it moved yet.
#[derive(Clone)]
pub struct RangeDrag { pub beat0: f64, pub row0: usize, pub x0: f32, pub y0: f32, pub moved: bool, pub free: bool,
    /// A flag on the ruler moves one end only: the tracks stay (first row, last row).
    pub keep: Option<(usize, usize)> }

impl Timeline {
    pub(crate) fn rows(&self) -> Vec<String> { self.data.project.tracks.iter().map(|t| t.id.clone()).collect() }
    pub(crate) fn beat_at(&self, x: f32) -> f64 { self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb }
    fn row_at(&self, y: f32) -> usize {
        let r = self.data.rows.track_at((y - self.view.top() + self.view.y_px).max(0.0)).unwrap_or(0);
        r.min(self.data.project.tracks.len().saturating_sub(1))
    }
    /// Where a click or a time selection lands: `free` is Cmd held (skips the grid with Snap on, brings it back with
    /// Snap off, as in Live).
    pub(crate) fn snap_beat(&self, b: f64, free: bool) -> f64 { match self.drag_step(free) { Some(st) => edit::snap(b.max(0.0), st), None => b.max(0.0) } }
    /// As `snap_beat`, and with snapping on an edge of selected time also lands on a clip's edge, a section, the loop
    /// or the playhead within a few pixels, as a clip's edges do (Live's cursor snaps to them too).
    fn snap_range_beat(&self, b: f64, free: bool, cx: &gpui::App) -> f64 {
        if self.drag_step(free).is_some() {
            if let Some(m) = edit::near_mark(b, &self.snap_marks(&[], cx), edit::MARK_PX as f64 / self.view.ppb) { return m.max(0.0); }
        }
        self.snap_beat(b, free)
    }
    pub(crate) fn range(&self, cx: &gpui::App) -> Option<TimeRange> { self.doc.as_ref()?.read(cx).range.clone() }
    pub(crate) fn insert(&self, cx: &gpui::App) -> Option<Insert> { self.doc.as_ref()?.read(cx).insert.clone() }
    pub(crate) fn set_marks(&mut self, r: Option<TimeRange>, i: Option<Insert>, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| { d.set_range(r, cx); d.set_insert(i, cx); }); }
        self.sync_menus(cx); // Paste and Fill, Time ▸ grey or light with the selected time
    }

    /// A press on an empty lane or a clip's body (canvas x, y): selected time starts here. Shift grows the selected
    /// time (or the insert line) to the press instead, keeping its far edge.
    pub(crate) fn range_down(&mut self, x: f32, y: f32, shift: bool, free: bool, cx: &mut Context<Self>) {
        if self.data.project.tracks.is_empty() { return; }
        let row = self.row_at(y);
        let beat = self.snap_range_beat(self.beat_at(x), free, cx);
        if shift {
            let rows = self.rows();
            let anchor = match (self.range(cx), self.insert(cx)) {
                (Some(r), _) => {
                    let (s, e) = (r.s / PPQ, r.e / PPQ);
                    let far = if (beat - s).abs() > (beat - e).abs() { s } else { e };
                    let r0 = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).min().unwrap_or(row);
                    let r1 = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).max().unwrap_or(row);
                    Some((far, if row < r0 { r1 } else { r0 }))
                }
                (None, Some(i)) => rows.iter().position(|t| *t == i.track).map(|r| (i.tick / PPQ, r)),
                _ => None,
            };
            if let Some((b, r)) = anchor {
                self.range_drag = Some(RangeDrag { beat0: b, row0: r, x0: x, y0: y, moved: true, free, keep: None });
                self.range_move(x, y, cx);
                return;
            }
        }
        self.range_drag = Some(RangeDrag { beat0: beat, row0: row, x0: x, y0: y, moved: false, free, keep: None });
    }

    /// The pointer moved with a press held: the selected time follows it, and selects the clips it touches.
    pub(crate) fn range_move(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(d) = self.range_drag.as_mut() else { return };
        if !d.moved && (x - d.x0).abs() < 4.0 && (y - d.y0).abs() < 4.0 { return; }
        d.moved = true;
        let d = d.clone();
        let rows = self.rows();
        let b = self.snap_range_beat(self.beat_at(x), d.free, cx);
        let r = TimeRange { s: d.beat0.min(b) * PPQ, e: d.beat0.max(b) * PPQ, tracks: match d.keep { Some((a, b)) => ranges::tracks_between(&rows, a, b), None => ranges::tracks_between(&rows, d.row0, self.row_at(y)) } };
        let Some(doc) = self.doc.clone() else { return };
        // Straight down without a grid step: no time yet, so no clips either (Delete would take them whole).
        let picked = if r.e > r.s { ranges::clips_in(&doc.read(cx).song, &r) } else { vec![] };
        self.sel.replace(picked);
        self.share_sel(cx);
        self.play_from = Some(r.s / PPQ);
        self.set_marks(Some(r), None, cx);
    }

    /// Release: a press that didn't move leaves the insert line there (and Play starts there).
    pub(crate) fn range_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.range_drag.take() else { return };
        if d.moved { return; }
        // A click under the last track clears the selected time and leaves no insert line (Live).
        if self.in_drop_zone(d.y0) { self.play_from = None; self.set_marks(None, None, cx); return; }
        let Some(track) = self.data.project.tracks.get(d.row0).map(|t| t.id.clone()) else { return };
        self.play_from = Some(d.beat0);
        self.set_marks(None, Some(Insert { tick: d.beat0 * PPQ, track: track.clone() }), cx);
        if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(track), cx)); }
    }

    /// A click on the piano roll's empty grid (or a box drawn there, `insert` None: its time is the selection
    /// already): Play while stopped starts at `tick`, with the insert line there on the clip's track, as a click on the
    /// tracks leaves it (#893).
    pub(crate) fn play_from_roll(&mut self, tick: f64, insert: Option<String>, cx: &mut Context<Self>) {
        self.play_from = Some(tick.max(0.0) / PPQ);
        if let Some(track) = insert { self.set_marks(None, Some(Insert { tick: tick.max(0.0), track }), cx); }
        cx.notify();
    }

    /// A place under an agent's message clicked (issue #900): its bars selected on its track, as a drag over them
    /// selects (the clips it touches with them, Play starts there), the track selected, and the view brought there.
    pub(crate) fn show_bars(&mut self, s: f64, e: f64, track: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if !self.data.project.tracks.iter().any(|t| t.id == track) { return; }
        let r = TimeRange { s, e, tracks: vec![track.to_string()] };
        let picked = if r.e > r.s { ranges::clips_in(&doc.read(cx).song, &r) } else { vec![] };
        self.sel.replace(picked);
        self.share_sel(cx);
        self.play_from = Some(s / PPQ);
        self.set_marks(Some(r), None, cx);
        doc.update(cx, |d, cx| d.select_track(Some(track.to_string()), cx));
        self.show(e / PPQ); // past the right edge: its end in view first, then its start, so the start ends up at the left
        self.show(s / PPQ);
        self.show_track(track);
        cx.notify();
    }

    /// Esc: no clips, no selected time, no insert line.
    pub(crate) fn deselect(&mut self, cx: &mut Context<Self>) {
        if self.ctx_menu.take().is_some() { cx.notify(); return; } // Esc closes an open menu first
        self.tempo_sel = None;
        self.range_drag = None; // a drag held through Esc doesn't bring the range back
        self.lane_sel = None;
        self.lane_drag = None;
        self.sel.clear();
        self.share_sel(cx);
        self.play_from = None;
        self.set_marks(None, None, cx);
    }
    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        let all: Vec<String> = self.data.project.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        self.lane_sel = None; // Delete then removes these clips, not an older take range
        self.lane_drag = None;
        self.sel.replace(all);
        self.tempo_sel = None;
        self.share_sel(cx);
        self.set_marks(None, None, cx);
    }

    pub(crate) fn status(&self, s: impl Into<String>) { *self.shared.status.lock().unwrap() = s.into(); }
    pub(crate) fn write<R>(&self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut project::edit::Editor) -> R) -> Option<R> {
        let doc: Entity<Doc> = self.doc.clone()?;
        if doc.read(cx).read_only { self.status(crate::panels::state::VIEW_ONLY); return None; }
        Some(doc.update(cx, |d, cx| d.write(name, cx, f)))
    }

    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let rows = self.rows();
        let d = doc.read(cx);
        self.clipboard = match &d.range {
            Some(r) => Clipboard::of_range(d.editor(), &rows, r),
            None => Clipboard::of_clips(&d.song, &rows, self.sel.ids()),
        };
        let n = self.clipboard.items.len();
        if n > 0 { cx.write_to_clipboard(gpui::ClipboardItem::new_string("togeda-clips".into())); } // the last copy wins over Finder files
        self.status(if n == 0 { "Copy: select clips or time first".to_string() } else { format!("Copied {n} clip{}", if n == 1 { "" } else { "s" }) });
        self.sync_menus(cx);
    }
    pub(crate) fn cut(&mut self, cx: &mut Context<Self>) {
        let range = self.range(cx);
        let ids = self.sel.ids().to_vec();
        if range.is_none() && ids.is_empty() { return self.status("Cut: select clips or time first"); }
        let rows = self.rows();
        if let Some(cb) = self.write("Cut", cx, |e| ranges::cut(e, &rows, range.as_ref(), &ids)) {
            if !cb.is_empty() { cx.write_to_clipboard(gpui::ClipboardItem::new_string("togeda-clips".into())); }
            self.clipboard = cb;
        }
        if range.is_none() { self.sel.clear(); self.share_sel(cx); }
    }
    /// Where Paste goes (CLAUDE.md's Cmd+V rule): a range's start on its first track; else the insert line's time,
    /// else the playhead's, on the track under the mouse, else the insert line's track, else the selected one.
    /// None when the selected time's track is gone (deleted since): nothing is pasted, never onto another row.
    fn paste_at(&self, cx: &gpui::App) -> Option<(f64, usize)> {
        let rows = self.rows();
        if let Some(r) = self.range(cx) {
            return r.tracks.first().and_then(|t| rows.iter().position(|x| x == t)).map(|row| (r.s, row));
        }
        if let Some(row) = self.track_under_pointer().and_then(|t| rows.iter().position(|x| *x == t)) {
            return Some((self.default_tick(cx), row));
        }
        if let Some(i) = self.insert(cx) {
            if let Some(r) = rows.iter().position(|t| *t == i.track) { return Some((i.tick, r)); }
        }
        let sel = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone());
        let row = sel.and_then(|s| rows.iter().position(|t| *t == s)).unwrap_or(0);
        Some((self.position() * PPQ, row))
    }
    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        // Plug-ins copied last (#930) go at the end of the selected track's chain; clips or Finder files copied since win.
        if let Some(doc) = self.doc.clone().filter(|d| d.read(cx).fx_copy_newest(cx)) {
            let Some(to) = doc.read(cx).selected_track.clone() else { return self.status("Paste Plug-in: select a track first") };
            let r = doc.update(cx, |d, cx| d.paste_fx(&to, None, cx));
            return self.status(match r { Ok(m) => format!("Pasted {}", if m.len() == 1 { "1 plug-in".into() } else { format!("{} plug-ins", m.len()) }), Err(why) => why });
        }
        // Files copied in the Finder win while they are the last copy (a copy here puts its own marker on the clipboard).
        if let Some(files) = cx.read_from_clipboard().and_then(|c| c.entries().iter().find_map(|e| match e { gpui::ClipboardEntry::ExternalPaths(p) => Some(p.paths().to_vec()), _ => None })) {
            return self.paste_files(files, cx);
        }
        if self.clipboard.is_empty() { return self.status("Paste: copy clips or time first"); }
        let Some((tick, row)) = self.paste_at(cx) else { return self.status("Paste: the selected time's track was removed") };
        let (cb, rows) = (self.clipboard.clone(), self.rows());
        if let Some(made) = self.write("Paste", cx, |e| cb.paste(e, &rows, tick, row)) {
            self.sel.replace(made);
            self.share_sel(cx);
        }
    }
    pub(crate) fn duplicate(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(r) = self.range(cx) {
            if let Some((next, made)) = self.write("Duplicate", cx, |e| ranges::duplicate_range(e, &rows, &r)).flatten() {
                // The copy is selected now, so the arrows move it, not the original (nor clips already there).
                self.sel.replace(made);
                self.share_sel(cx);
                self.play_from = Some(next.s / PPQ);
                self.set_marks(Some(next), None, cx);
            }
            return;
        }
        let ids = self.sel.ids().to_vec();
        // A track picked by its header: Cmd+D copies the track (Leo 2026-12-07, "duplicate track cmdd?", as Live). The
        // copy is picked, so Cmd+D again copies it again and Delete takes it.
        if ids.is_empty() && self.head_picked {
            if let Some(id) = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()) { return self.duplicate_tracks(&id, cx); }
        }
        if ids.is_empty() { return self.status("Duplicate: select clips or time first"); }
        if let Some(made) = self.write("Duplicate", cx, |e| e.duplicate(&ids)) {
            self.sel.replace(made);
            self.share_sel(cx);
        }
    }
    /// The arrows: the selected clips one Nudge (the toolbar's amount: the grid, a note value or a time), or the
    /// playhead when none are selected (by the grid, it lands on grid lines).
    pub(crate) fn nudge(&mut self, dir: f64, cx: &mut Context<Self>) {
        let step = self.nudge_beats();
        let ids = self.sel.ids().to_vec();
        if ids.is_empty() {
            let at = if self.tb.nudge.on_grid() { edit::snap(self.position(), step) + dir * step } else { self.position() + dir * step };
            self.relocate(at.max(0.0));
            return;
        }
        // Lock Clip: locked clips don't nudge.
        let (ids, locked) = match self.doc.as_ref() { Some(d) => editor_core::clipverbs::movable(&d.read(cx).song, &ids), None => (ids, 0) };
        if locked > 0 { self.status(editor_core::clipverbs::locked_words(locked)); }
        if ids.is_empty() { return; }
        self.edit(if dir < 0.0 { "Nudge Left" } else { "Nudge Right" }, cx, |e| e.move_clips(&ids, dir * step, 0, false));
    }
    pub(crate) fn delete_time(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.status("Delete Time: select time first") };
        self.write("Delete Time", cx, |e| e.delete_time(r.s, r.e));
        self.set_marks(None, Some(Insert { tick: r.s, track: r.tracks[0].clone() }), cx);
    }
    /// Live's Cut Time: the selected time's audio on every track to the clipboard, and the time out of the project.
    pub(crate) fn cut_time(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.status("Cut Time: select time first") };
        let rows = self.rows();
        if let Some(cb) = self.write("Cut Time", cx, |e| ranges::cut_time(e, &rows, r.s, r.e)) {
            if !cb.is_empty() { cx.write_to_clipboard(gpui::ClipboardItem::new_string("togeda-clips".into())); }
            self.clipboard = cb;
        }
        self.sel.clear();
        self.share_sel(cx);
        self.set_marks(None, Some(Insert { tick: r.s, track: r.tracks[0].clone() }), cx);
    }
    /// Live's Paste Time: the copy's length of time put in at the selected time's start (else the insert line, else the
    /// playhead), the copy in it on the tracks it came from; what follows moves later. The pasted time is selected.
    pub(crate) fn paste_time(&mut self, cx: &mut Context<Self>) {
        if self.clipboard.is_empty() { return self.status("Paste Time: copy time first"); }
        let tick = match (self.range(cx), self.insert(cx)) { (Some(r), _) => r.s, (None, Some(i)) => i.tick, _ => self.position() * PPQ };
        let (cb, rows) = (self.clipboard.clone(), self.rows());
        if let Some(made) = self.write("Paste Time", cx, |e| ranges::paste_time(e, &rows, &cb, tick)) {
            self.sel.replace(made);
            self.share_sel(cx);
            let r = TimeRange { s: tick, e: tick + cb.len, tracks: rows };
            self.play_from = Some(tick / PPQ);
            self.set_marks(Some(r), None, cx);
        }
    }
    /// Live's Duplicate Time: the selected time again right after itself on every track (clips, automation, sections);
    /// what follows moves later. The copy's time is selected, so the key again repeats it again.
    pub(crate) fn duplicate_time(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.status("Duplicate Time: select time first") };
        if self.write("Duplicate Time", cx, |e| ranges::duplicate_time(e, r.s, r.e)).is_none() { return; }
        let next = TimeRange { s: r.e, e: r.e + (r.e - r.s), tracks: r.tracks.clone() };
        if let Some(doc) = self.doc.clone() { self.sel.replace(ranges::clips_in(&doc.read(cx).song, &next)); self.share_sel(cx); }
        self.play_from = Some(next.s / PPQ);
        self.set_marks(Some(next), None, cx);
    }
    pub(crate) fn insert_silence(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.status("Insert Silence: select time first, as long as the silence") };
        self.write("Insert Silence", cx, |e| e.insert_time(r.s, r.e - r.s));
    }
    /// Delete inside selected time takes the time's audio out of its tracks (the gap stays).
    pub(crate) fn clear_range(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.range(cx) else { return false };
        self.write("Delete", cx, |e| e.clear_range(&r.tracks, r.s, r.e));
        self.sel.clear();
        self.share_sel(cx);
        true
    }
    /// Split: at the selected time's edges, else at the insert line (its track's clips), else the playhead.
    pub(crate) fn split(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(r) = self.range(cx) {
            let ids = self.doc.as_ref().map(|d| ranges::clips_in(&d.read(cx).song, &r)).unwrap_or_default();
            self.write("Split", cx, |e| { let mut out = e.split(&ids, r.s); let all: Vec<String> = ids.iter().cloned().chain(out.iter().cloned()).collect(); out.extend(e.split(&all, r.e)); out });
            return true;
        }
        let Some(i) = self.insert(cx) else { return false };
        let ids: Vec<String> = if self.sel.is_empty() {
            self.data.project.tracks.iter().filter(|t| t.id == i.track).flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect()
        } else { self.sel.ids().to_vec() };
        let made = self.write("Split", cx, |e| e.split(&ids, i.tick)).unwrap_or_default();
        if made.is_empty() { self.status("Split: no clip under the insert line"); }
        true
    }
    /// Where the playhead is now (heard while playing).
    /// Where playback is, for an agent's edit that waits for its bar (None when stopped or without the app).
    pub(in crate::app) fn playing_now(&self, cx: &gpui::App) -> Option<editor_core::folder_edits::Playing> {
        if !self.want_playing { return None; }
        let l = self.live()?;
        let song = self.song_now(cx)?;
        let map = song.tempo.clone()?;
        let t = l.transport();
        if !t.playing { return None; }
        let lp = *self.shared.looped.lock().unwrap();
        Some(editor_core::folder_edits::Playing {
            now: l.beat_of_frame(t.pos) * PPQ, map,
            sections: song.markers.iter().map(|m| m.tick).collect(),
            looped: (lp.on && lp.has()).then_some((lp.s * PPQ, lp.e * PPQ)),
        })
    }
    pub(crate) fn position(&self) -> f64 { if self.want_playing { self.view.playhead } else { self.stopped_at } }

    /// The overlay's selected time (start and end in beats, rows) and insert line (beat, row).
    pub(crate) fn marks_ov(&self, cx: &gpui::App) -> (Option<(f64, f64, Vec<usize>)>, Option<(f64, usize)>) {
        let rows = self.rows();
        let r = self.range(cx).map(|r| (r.s / PPQ, r.e / PPQ, r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).collect()));
        let i = self.insert(cx).and_then(|i| rows.iter().position(|t| *t == i.track).map(|row| (i.tick / PPQ, row)));
        (r, i)
    }

    /// The insert line's opacity now: a soft pulse while stopped, 1 to 0.55 and back every 1.2 s (the old page's
    /// micro-pulse on #insert-mark), steady while playing, for scripts' shots and with Reduce Motion.
    pub(crate) fn insert_alpha(&self, still: bool) -> f32 {
        if self.want_playing || cfg!(feature = "shots") { return 1.0; }
        if still { return 1.0; } // Reduce Motion: a steady line (motion rec 2)
        let t = crate::kit::theme::motion_clock().elapsed().as_secs_f32() % PULSE_S / PULSE_S;
        1.0 - 0.45 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos())
    }
    /// Whether the insert line pulses now: there is one, nothing plays and it is inside the lanes' width (scrolled
    /// away, it doesn't keep the timeline redrawing; the next render after scrolling back starts it again).
    pub(crate) fn insert_pulses(&self, cx: &gpui::App) -> bool {
        if self.want_playing || cx.reduce_motion() { return false; }
        let Some(i) = self.insert(cx) else { return false };
        let (_, _, aw, _) = self.area.get();
        if aw <= 0.0 { return true; }
        let x = self.view.lanes_x() + ((i.tick / PPQ - self.view.x_beats) * self.view.ppb) as f32;
        x >= self.view.lanes_x() - 1.0 && x <= aw + 1.0
    }
    /// While an insert line shows and nothing plays, the timeline redraws about 20 times a second for its pulse
    /// (playing redraws every frame anyway).
    pub(crate) fn insert_keep_pulsing(&mut self, cx: &mut Context<Self>) {
        if self.pulsing || cfg!(feature = "shots") || !self.insert_pulses(cx) { return; }
        self.pulsing = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            let _ = this.update(cx, |t, cx| { t.pulsing = false; cx.notify(); });
        }).detach();
    }

    /// The clips an edit on "the selection" takes: the selected time's clips, else the selected clips.
    pub(crate) fn picked_clips(&self, cx: &gpui::App) -> Vec<String> {
        let Some(doc) = self.doc.as_ref() else { return vec![] };
        match self.range(cx) { Some(r) => ranges::clips_in(&doc.read(cx).song, &r), None => self.sel.ids().to_vec() }
    }
    /// D and G: fades the clips under the insert line (or a range's end and start) in from their start to there,
    /// or out from there to their end (Pro Tools' Fade In to / Fade Out from the insert line, web `fadeTo`).
    pub(crate) fn fade_to(&mut self, fade_in: bool, cx: &mut Context<Self>) {
        use crate::clipprops as cp;
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let (r, ins) = (self.range(cx), self.insert(cx));
        let at = match (&r, &ins) { (Some(r), _) => if fade_in { r.e } else { r.s }, (None, Some(i)) => i.tick, _ => self.position() * PPQ };
        let ids = self.sel.ids().to_vec();
        let tracks: Vec<String> = match (&r, &ins) { (Some(r), _) => r.tracks.clone(), (None, Some(i)) => vec![i.track.clone()], _ => vec![] };
        let asked: Vec<&project::types::Clip> = song.clips.iter().map(|c| &**c)
            .filter(|c| c.lane.is_none() && if !ids.is_empty() && r.is_none() { ids.contains(&c.id) } else { tracks.contains(&c.span.t) })
            .collect();
        let edits = cp::fade_to(&song, &asked, at, fade_in);
        if edits.is_empty() {
            return self.status(format!("Click inside a clip first: {}", if fade_in { "D fades in from the clip's start to there" } else { "G fades out from there to the clip's end" }));
        }
        let xf: std::collections::HashMap<&str, Option<f64>> = asked.iter().map(|c| (c.id.as_str(), c.xf)).collect();
        let edits: Vec<_> = edits.into_iter().map(|(id, v)| { let x = xf.get(id.as_str()).copied().flatten(); (id, v, x, None) }).collect();
        self.write(if fade_in { "Fade In" } else { "Fade Out" }, cx, |e| e.set_fades(&edits));
    }
    /// The clip menu's Fade In to Here / Fade Out from Here: that clip only, at the press.
    pub(crate) fn fade_at(&mut self, id: &str, tick: f64, fade_in: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(c) = song.clips.iter().find(|c| c.id == id) else { return };
        let edits: Vec<_> = crate::clipprops::fade_to(&song, &[&**c], tick, fade_in).into_iter().map(|(id, v)| (id, v, c.xf, None)).collect();
        if edits.is_empty() { return; }
        self.write(if fade_in { "Fade In" } else { "Fade Out" }, cx, |e| e.set_fades(&edits));
    }
    /// Delete Fades: the picked clips' fades and crossfades off.
    pub(crate) fn delete_fades(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids = self.picked_clips(cx);
        let edits: Vec<_> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.notes.is_none())
            .map(|c| (c.id.clone(), crate::clipprops::no_fades(c), None, Some(None))).collect();
        if edits.is_empty() { return self.status("Delete Fades: select clips first"); }
        self.write("Delete Fades", cx, |e| e.set_fades(&edits));
    }
    /// Pro Tools' clip gain nudge (Control+Shift+↑ ↓): the picked clips `db` up or down, inside the gain's range.
    pub(crate) fn gain_step(&mut self, db: f64, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids = self.picked_clips(cx);
        let edits: Vec<(String, f64)> = song.clips.iter().filter(|c| ids.contains(&c.id))
            .map(|c| (c.id.clone(), ((c.gain_db + db).clamp(crate::clipprops::GAIN_MIN, crate::clipprops::GAIN_MAX) * 10.0).round() / 10.0)).collect();
        if edits.is_empty() { return self.status("Clip Gain: select clips first"); }
        self.write("Clip Gain", cx, |e| for (id, g) in &edits { e.set_clip(id, project::edit::ClipFields { gain_db: Some(*g), ..Default::default() }); });
    }
    /// Add Gain Point (the clip menu): a point on the clip's gain line at timeline tick `at`, where the line already is.
    pub(crate) fn add_gain_point(&mut self, id: &str, at: f64, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(c) = song.clips.iter().find(|c| c.id == id) else { return };
        let f = editor_core::gain_env::frame_at_tick(&song, c, at);
        match editor_core::gain_env::added(c.gain_db, &c.gp, f) {
            Some(gp) => { let id = id.to_string(); self.write("Add Gain Point", cx, |e| e.set_clip(&id, project::edit::ClipFields { gp: Some(gp), ..Default::default() })); }
            None => self.status("A clip keeps at most 1,000 gain points"),
        }
    }
    /// Clear Gain Points: the picked clips' gain lines go flat again (their Clip Gain stays).
    pub(crate) fn clear_gain_points(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let ids = ids.to_vec();
        self.write("Clear Gain Points", cx, |e| for id in &ids { e.set_clip(id, project::edit::ClipFields { gp: Some(vec![]), ..Default::default() }); });
    }
}

/// The pulse's period in seconds (its clock is theme::motion_clock, one for every window, so tabs pulse together).
const PULSE_S: f32 = crate::kit::theme::M_PULSE.as_secs_f32();
