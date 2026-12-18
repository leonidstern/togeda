//! What the commands' checks read from the timeline (editor_core::canrun, web main.tsx `canRun`): the selection, the
//! selected time, the copy, the selected track, the picture, the undo steps. And the timeline's drags for
//! crate::drags: whether one runs, and Esc putting things back as they were before it (web main.tsx `cancelDrag`).
use super::Timeline;
use editor_core::canrun::{Now, PictureNow, TrackNow};
use gpui::{App, Context};

impl Timeline {
    /// A drag runs on the timeline: a clip, an edge or fade, selected time, the loop, a section, the overview, a tempo
    /// or Plan point, a take, a track's height or place, an insert, a volume or pan box, automation, the hand.
    pub(crate) fn dragging(&self, cx: &App) -> bool {
        self.drag.is_some() || self.range_drag.is_some() || self.loop_drag.is_some() || self.sec_drag.is_some()
            || self.ov_drag.is_some() || self.tempo_drag.is_some() || self.lane_drag.is_some() || self.take_edit.is_some()
            || self.reorder.is_some() || self.ins_drag.is_some() || self.height_drag.is_some() || self.launch_drag.is_some()
            || self.knob.as_ref().is_some_and(|k| k.moved) || self.tb.nav.grab.is_some() || self.tb.vdrag.is_some()
            || self.lanes.read(cx).dragging()
    }

    /// Esc in the middle of a drag: nothing it would have done happens, and what it showed while moving goes back.
    pub(crate) fn cancel_drags(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() || self.take_edit.take().is_some() { crate::info::drag(cx, ""); }
        if self.range_drag.take().is_some() { self.set_marks(None, None, cx); } // selected time being drawn goes (web select([]))
        if self.lane_drag.take().is_some() { self.lane_sel = None; }
        if let Some(d) = self.loop_drag.take() { self.set_loop(d.loop0, false, cx); }
        if let Some(d) = self.ov_drag.take() { self.set_view(d.view0.0, d.view0.1); }
        if let Some(k) = self.knob.take().filter(|k| k.moved) {
            crate::kit::value::scrub_pointer(false);
            let key = Self::knob_key(&k);
            if let Some(doc) = self.doc.clone() {
                let song = doc.read(cx).song.clone();
                self.mix.update(cx, |m, cx| { m.auto_drop(&song, &key); m.set_live(&key, None, cx); });
            }
        }
        self.tb_drag_cancel(true, cx);
        self.height_cancel(cx);
        (self.sec_drag, self.tempo_drag, self.reorder, self.ins_drag, self.launch_drag, self.tb.nav.grab) = (None, None, None, None, None, None);
        self.lanes.update(cx, |l, _| l.cancel());
        self.tell("Drag canceled: nothing changed");
        cx.notify();
    }

    /// The state the commands' checks read now (dragging is crate::drags', added by whoever asks).
    pub(crate) fn can_now(&self, cx: &App) -> Now {
        let Some(doc) = self.doc.as_ref() else { return Now { session_view: self.in_session, ..Default::default() } };
        let d = doc.read(cx);
        let song = &d.song;
        let (undos, redos) = d.editor().undo_steps();
        let range = self.range(cx).filter(|r| r.e > r.s);
        let picked = self.verb_clips_shared(cx);
        let midi: Vec<_> = picked.iter().filter(|c| c.notes.is_some()).collect();
        let track = d.selected_track.as_ref().and_then(|id| song.tracks.iter().find(|t| &t.id == id)).map(|t| TrackNow {
            group: t.group, vca: t.vca, ret: false, holds_clips: !t.group && !t.vca,
        }).or_else(|| d.selected_track.as_ref().filter(|id| song.returns.iter().any(|r| &r.id == *id)).map(|_| TrackNow { ret: true, ..Default::default() }));
        let selected = d.selected_tracks();
        let pic = &song.picture;
        let finder = || cx.read_from_clipboard().is_some_and(|c| c.entries().iter().any(|e| matches!(e, gpui::ClipboardEntry::ExternalPaths(_))));
        Now {
            dragging: false,
            session_view: self.in_session,
            undo: !undos.is_empty(),
            redo: !redos.is_empty(),
            clips: self.sel.ids().len(),
            picked: picked.len(),
            picked_main: picked.iter().filter(|c| c.lane.is_none()).count(),
            picked_midi: midi.len(),
            picked_audio: picked.iter().filter(|c| c.blob.is_some() && c.notes.is_none()).count(),
            aliased: midi.iter().any(|c| c.alias.is_some()),
            stamped: editor_core::clip_edit::any_stamped(song, &picked.iter().map(|c| &**c).collect::<Vec<_>>()),
            range: range.is_some(),
            insert: d.insert.is_some(),
            take_sel: self.lane_sel.is_some(),
            other_sel: (self.tempo_sel.is_some() && self.tempo_area(cx).is_some()) || self.lanes.read(cx).any_sel(),
            clipboard: !self.clipboard.is_empty() || finder(),
            fx_picked: d.fx_picked,
            fx_copied: d.fx_copy_newest(cx),
            track_picked: self.head_picked && track.is_some(),
            last_track: !selected.is_empty() && !song.leaves_a_track(&selected.iter().map(String::as_str).collect::<Vec<_>>()),
            track,
            tracks_selected: selected.len(),
            groupable: selected.iter().filter(|x| song.tracks.iter().any(|t| &t.id == *x && !t.vca)).count(),
            returns: song.returns.len(),
            picture: pic.video.is_some().then(|| PictureNow {
                locked: pic.locked, cuts: pic.versions.len(), marks: pic.cuts.len(), pops: pic.pops.is_some(),
                guide: pic.guide.is_some(), shared: pic.copy.is_some(),
            }),
            // Before agent features are in use the history isn't read: Revert Last Agent Edit stays on, and turns them on.
            agent_edits: !d.agent.on || !d.open_agent_edits().is_empty(),
            wave_zoomed: (editor_core::navgrab::wave_zoom() - 1.0).abs() > 1e-3,
            kits: super::timeline_kit::kits_here(),
        }
    }

    /// The names of the table's commands that can't run now: the menu bar greys them.
    pub(crate) fn menu_disabled(&self, cx: &App) -> Vec<&'static str> {
        let now = self.can_now(cx);
        let mut off: Vec<&'static str> = crate::commands::COMMANDS.iter().map(|c| c.name).filter(|n| !editor_core::canrun::can_run(n, &now)).collect();
        // A project opened read-only greys every edit.
        if self.doc.as_ref().is_some_and(|d| d.read(cx).read_only) { for n in crate::commands::edit_commands() { if !off.contains(&n) { off.push(n); } } }
        off
    }
}
