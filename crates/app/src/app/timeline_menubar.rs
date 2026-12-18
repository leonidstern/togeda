//! What the menu bar adds to the keys and right-click menus (the old bar's Edit › Time ▸ / Select ▸, Clip's Move to
//! Playhead, aliases and Save as MIDI File…, Track's Mute / Solo / Solo Safe / Find Track… / Move Up and Down, View's
//! Standard Track Height, Transport's sections, Audio's Buffer Size ▸ and Rescan): each is one named Undo step and says
//! what it did in the status line. The plans are in editor_core (menu_verbs, clipverbs, ranges); this file writes them.
//! What the bar greys now is timeline_canrun.rs's `menu_disabled`.
use project::util::plural;
use super::timeline_verbs::AskKind;
use super::Timeline;
use editor_core::{clipverbs as cv, menu_verbs as mv, ranges::Insert};
use gpui::{Context, Window};
use project::PPQ;


impl Timeline {
    // ---------- Edit ----------

    /// Paste and Fill (Cmd+Option+V): the copy again and again across the selected time.
    pub(super) fn paste_and_fill(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx) else { return self.tell("Select the time to fill first: Paste and Fill repeats the copy across it") };
        if self.clipboard.is_empty() { return self.tell("Copy clips or time first: Paste and Fill repeats them across the selected time"); }
        let (cb, rows) = (self.clipboard.clone(), self.rows());
        if let Some(made) = self.write("Paste and Fill", cx, |e| cb.paste_fill(e, &rows, &r)) {
            self.tell(format!("Filled the selected time with {}", plural(made.len(), "clip")));
            self.sel.replace(made);
            self.share_sel(cx);
        }
    }

    /// Delete and Close Gap (Shift+Delete, Pro Tools' Shuffle): the selected time comes out of its tracks only.
    pub(super) fn shuffle_delete(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx).filter(|r| r.e > r.s) else { return self.tell("Select time first: Delete and Close Gap takes it out of its tracks") };
        self.write("Delete and Close Gap", cx, |e| e.delete_time_on(&r.tracks, r.s, r.e));
        self.sel.clear();
        self.share_sel(cx);
        self.set_marks(None, r.tracks.first().map(|t| Insert { tick: r.s, track: t.clone() }), cx);
        self.tell(format!("Deleted the time on {} and closed the gap", plural(r.tracks.len(), "track")));
    }

    /// Insert Silence on These Tracks: as long as the selected time, on its tracks only.
    pub(super) fn insert_silence_here(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.range(cx).filter(|r| r.e > r.s) else { return self.tell("Select time first: its length is the silence, on its tracks only") };
        self.write("Insert Silence on These Tracks", cx, |e| e.insert_time_on(&r.tracks, r.s, r.e - r.s));
        self.tell(format!("Inserted silence on {}", plural(r.tracks.len(), "track")));
    }

    /// Close Gaps: each picked clip reaches the next one on its lane, a short crossfade at each join. One Undo step.
    pub(super) fn close_gaps(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let clips = self.unlocked(self.verb_clips(cx));
        let list = cv::close_gaps(&song, &clips.iter().collect::<Vec<_>>());
        if list.is_empty() { return self.tell("Select two or more clips on a track with gaps between them: Close Gaps makes each meet the next"); }
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        let n = list.len();
        self.write("Close Gaps", cx, |e| {
            for (id, span) in &list { e.set_span(id, span.clone(), true); }
            let fades: Vec<_> = cv::crossfade(&e.song(), None, &ids).into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect();
            e.set_fades(&fades);
        });
        self.tell(format!("Closed {} with {} ms crossfades", plural(n, "gap"), cv::XFADE_MS));
    }

    /// Select All After Insert Line: every clip starting at or after it, on the selected tracks (else every track).
    pub(super) fn select_after_insert(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let at = self.insert(cx).map_or(self.position() * PPQ, |i| i.tick);
        let tracks = doc.read(cx).selected_tracks();
        let ids: Vec<String> = doc.read(cx).song.clips.iter()
            .filter(|c| c.lane.is_none() && c.span.s >= at - 0.5 && (tracks.is_empty() || tracks.contains(&c.span.t)))
            .map(|c| c.id.clone()).collect();
        self.lane_sel = None;
        self.sel.replace(ids.clone());
        self.share_sel(cx);
        self.tell(if ids.is_empty() { "No clips start after the insert line".to_string() } else { format!("Selected {}", plural(ids.len(), "clip")) });
    }

    // ---------- Clip ----------

    /// Move Clip Start / End to Playhead: the selected clips move together so their first start (or last end) sits there.
    pub(super) fn move_clips_to_playhead(&mut self, start: bool, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let clips: Vec<_> = self.verb_clips(cx).into_iter().filter(|c| c.lane.is_none()).collect();
        if clips.is_empty() { return self.tell("Select clips first: they move so their start (or end) sits at the playhead"); }
        let here = self.position() * PPQ;
        let edge = if start { clips.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min) }
            else { clips.iter().map(|c| c.span.s + project::edit::length_ticks(&song, c)).fold(f64::NEG_INFINITY, f64::max) };
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        let d = (here - edge) / PPQ;
        if d == 0.0 { return self.tell("Already there"); }
        let name = if start { "Move Clip Start to Playhead" } else { "Move Clip End to Playhead" };
        self.edit(name, cx, |e| e.move_clips(&ids, d, 0, false));
        self.tell(format!("Moved {} to the playhead", plural(ids.len(), "clip")));
    }

    /// The picked MIDI clips (selected, or the selected time's).
    fn midi_picks(&self, cx: &gpui::App) -> Vec<project::types::Clip> { self.verb_clips(cx).into_iter().filter(|c| c.notes.is_some()).collect() }

    /// Save as MIDI File…: the picked MIDI clips as a .mid in the project's Bounced Files, a part per track.
    pub(super) fn save_as_midi(&mut self, cx: &mut Context<Self>) {
        let (Some(song), Some(doc)) = (self.song_now(cx), self.doc.clone()) else { return };
        let picks = self.midi_picks(cx);
        let ids: Vec<String> = picks.iter().map(|c| c.id.clone()).collect();
        let Some(bytes) = mv::midi_file(&song, &ids) else { return self.tell("Select MIDI clips first: they are saved as a .mid file") };
        let (dir, name) = { let d = doc.read(cx); (d.folder().join("Bounced Files"), picks.first().map_or("MIDI".to_string(), |c| c.name.clone())) };
        let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let path = dir.join(format!("{}.mid", if safe.trim().is_empty() { "MIDI" } else { safe.trim() }));
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, bytes)) {
            Ok(()) => self.tell(format!("Saved {} in Bounced Files", path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()))),
            Err(e) => self.tell(format!("Couldn't save the MIDI file: {e}")),
        }
    }

    /// Duplicate as Alias: each picked MIDI clip copied after itself and linked to the copy (one set of notes).
    pub(super) fn duplicate_as_alias(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.midi_picks(cx).iter().map(|c| c.id.clone()).collect();
        if ids.is_empty() { return self.tell("Select MIDI clips first: each gets a copy that shares its notes"); }
        let made = self.write("Duplicate as Alias", cx, |e| {
            let made = e.duplicate(&ids);
            for (c, m) in ids.iter().zip(&made) { e.link_aliases(&[c.clone(), m.clone()]); }
            made
        }).unwrap_or_default();
        self.sel.replace(made);
        self.share_sel(cx);
    }
    /// Link as Aliases: the picked MIDI clips share the first one's notes.
    pub(super) fn link_as_aliases(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.midi_picks(cx).iter().map(|c| c.id.clone()).collect();
        if ids.len() < 2 { return self.tell("Select two or more MIDI clips: they share the first one's notes"); }
        self.write("Link as Aliases", cx, |e| e.link_aliases(&ids));
        self.tell(format!("Linked {}: an edit to one notes edits them all", plural(ids.len(), "clip")));
    }
    /// Unlink Alias: each picked clip keeps the notes it played and stands alone.
    pub(super) fn unlink_alias(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.midi_picks(cx).iter().filter(|c| c.alias.is_some()).map(|c| c.id.clone()).collect();
        if ids.is_empty() { return self.tell("Select linked MIDI clips first"); }
        self.write("Unlink Alias", cx, |e| e.unlink_aliases(&ids));
        self.tell(format!("Unlinked {}: each keeps its notes", plural(ids.len(), "clip")));
    }

    // ---------- Track ----------

    fn menu_track_id(&self, cx: &gpui::App) -> Option<String> {
        self.doc.as_ref()?.read(cx).selected_track.clone().filter(|id| self.data.project.tracks.iter().any(|t| &t.id == id))
    }
    /// Mute on the selected track (the header's number): the same linked tracks as a click.
    pub(super) fn mute_menu_track(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.menu_track_id(cx) else { return self.tell("Select a track first: click its header") };
        self.mute_track(&id, false, cx);
    }
    /// Solo (for me only) on the selected track.
    pub(super) fn solo_menu_track(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.menu_track_id(cx) else { return self.tell("Select a track first: click its header") };
        self.solo_track(&id, false, false, cx);
    }
    /// Solo Safe on the selected track (for everyone).
    pub(super) fn solo_safe_menu_track(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.menu_track_id(cx) else { return self.tell("Select a track first: click its header") };
        self.toggle_solo_safe(&id, cx);
    }

    /// Find Track… asks for a name (Return finds the next match, Esc leaves).
    pub(super) fn find_track_open(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.ask_open(AskKind::FindTrack, window, cx); }
    /// The track a typed name means: selected and scrolled to. False when none matches.
    pub(super) fn find_track_go(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let list: Vec<(String, String)> = doc.read(cx).song.tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        let after = doc.read(cx).selected_track.clone();
        let Some(id) = mv::find_track(&list, text, after.as_deref()) else { return false };
        doc.update(cx, |d, cx| d.select_track(Some(id.clone()), cx));
        self.show_track(&id);
        cx.notify();
        true
    }

    /// Move Selected Tracks Up / Down: each swaps with its unselected neighbor, inside its group.
    pub(super) fn move_tracks_by(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let sel = doc.read(cx).selected_tracks();
        if sel.is_empty() { return self.tell("Select a track first: Move Selected Tracks Up and Down move it"); }
        let moves = mv::move_tracks(&doc.read(cx).song, &sel, dir);
        if moves.is_empty() { return; }
        self.write(if sel.len() > 1 { "Move Tracks" } else { "Move Track" }, cx, |e| for (m, b) in &moves { e.move_track(m, Some(b)); });
        if let Some(first) = sel.first() { self.show_track(first); }
    }

    /// Timebase › Set All Tracks to Bars / Time.
    pub(super) fn all_tracks_timebase(&mut self, tb: &'static str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.data.project.tracks.iter().map(|t| t.id.clone()).collect();
        self.write(if tb == "bars" { "Set All Tracks to Bars" } else { "Set All Tracks to Time" }, cx, |e| e.set_timebase(&ids, tb));
    }

    // ---------- View, Transport, Audio ----------

    /// Track Height › Standard: the selected tracks (else every track) back to the default height.
    pub(super) fn standard_height(&mut self, cx: &mut Context<Self>) {
        let sel = self.doc.as_ref().map(|d| d.read(cx).selected_tracks()).unwrap_or_default();
        let ids: Vec<String> = if sel.is_empty() { self.data.project.tracks.iter().map(|t| t.id.clone()).collect() } else { sel };
        editor_core::track_layout::set_heights(&ids, None, false);
        editor_core::track_layout::set_heights(&[], None, true);
        self.relayout(cx);
    }

    /// Add Section at Playhead: a section starts at the playhead, named in a field.
    pub(super) fn add_section_at_playhead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.position();
        self.add_section(at, window, cx);
    }
    /// Go to Previous / Next Section: the playhead to the section start before or after it.
    pub(super) fn section_step(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let here = self.position() * PPQ;
        let mut starts: Vec<(usize, f64)> = doc.read(cx).song.markers.iter().enumerate().map(|(i, m)| (i, m.tick)).collect();
        starts.sort_by(|a, b| a.1.total_cmp(&b.1));
        let pick = if next { starts.iter().find(|(_, t)| *t > here + 0.5) } else { starts.iter().rev().find(|(_, t)| *t < here - 0.5) };
        match pick { Some((i, _)) => self.go_to_section(*i, cx), None => self.tell(if next { "No section after the playhead" } else { "No section before the playhead" }) }
    }

    /// Audio › Buffer Size: the app's output buffer (Native), kept per Mac.
    pub(super) fn set_buffer_menu(&mut self, n: u32, cx: &mut Context<Self>) {
        match self.live() {
            Some(l) => { l.set_buffer(n); self.tell(format!("Buffer size {n} samples")); }
            None => self.tell(crate::panels::audio::needs_engine("Buffer Size")),
        }
        cx.notify();
    }
    /// Engine Rate (Audio menu, Audio › Engine Rate; Leo 2026-12-02, Ableton's way): kept per Mac; the engine starts
    /// again at it, and the project's snapshot, sounds and plug-ins follow.
    pub(in crate::app) fn set_engine_rate(&mut self, rate: u32, cx: &mut Context<Self>) {
        if !crate::audio::ENGINE_RATES.contains(&rate) { return; }
        if self.live().is_some_and(|l| l.rate == rate) { return; }
        crate::audio::save_rate(rate);
        // The plug-ins restart with what the project holds: what their windows hold since the last read goes in first.
        self.keep_before_unlink(cx);
        let now = self.doc.as_ref().map(|d| super::opened_now(d.read(cx)));
        let k = crate::audio::khz(rate as f64);
        if self.shared.relink(self.data.clone(), now) { self.tell(format!("Engine rate {k}: starting the engine again")); }
        else { self.tell(format!("Engine rate {k}: the engine starts at it")); }
        cx.notify();
    }
    /// Audio › Rescan Plug-ins.
    pub(super) fn rescan_menu(&mut self, cx: &mut Context<Self>) {
        match self.live() {
            Some(l) => { l.rescan(); self.tell("Scanning for plug-ins"); }
            None => self.tell(crate::panels::audio::needs_engine("Rescan")),
        }
        cx.notify();
    }

    /// A dropout in the Audio menu's list: the playhead goes where it was heard.
    pub(crate) fn jump_to_frame(&mut self, frame: f64, cx: &mut Context<Self>) {
        if let Some(l) = self.live() { let beat = l.beat_of_frame(frame); self.relocate(beat.max(0.0)); self.show(beat); }
        cx.notify();
    }
}

impl Timeline {
    /// The five heaviest plug-ins (Audio menu).
    pub(in crate::app) fn heaviest(&self, cx: &gpui::App) -> Vec<editor_core::plugparams::Heavy> {
        let (Some(l), Some(doc)) = (self.live(), self.doc.as_ref()) else { return vec![] };
        let v = l.plug_params.lock().unwrap().heaviest(&doc.read(cx).song, 5);
        v
    }

    /// Input Monitoring (main.tsx `syncMonitor`): the armed audio track's interface pair plays into Main at its fader.
    pub(in crate::app) fn sync_monitor(&self, cx: &mut Context<Self>) {
        let Some(l) = self.live() else { return };
        let (mut track, mut pair) = (-1i64, -1i64);
        if let (true, Some(doc), Some(armed)) = (editor_core::record::monitoring(), self.doc.as_ref(), self.mix.read(cx).armed.clone()) {
            let d = doc.read(cx);
            if let Some(p) = d.song.tracks.iter().find(|t| t.id == armed).and_then(|t| editor_core::record::input_pair(t.input.as_deref())) {
                if let Some(i) = editor_core::session::snapshot_track_ids(&d.song, &self.data.project).iter().position(|t| *t == armed) { track = i as i64; pair = p as i64; }
            }
        }
        let _ = l.set_monitor(track, pair);
    }

    /// Safe mode on or off (Audio panel, the safe bar): the plug-in chains and the snapshot go to the app again.
    pub(in crate::app) fn set_safe(&mut self, on: bool, cx: &mut Context<Self>) {
        let (Some(l), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let (song, tl) = doc.read(cx).heard();
        // With this person's solo, launches and cue, as every send (the Mix's patch).
        let patch = self.patch.clone();
        if let Err(e) = l.set_safe(on, &song, &tl, |i| patch.apply(i)) { *self.shared.status.lock().unwrap() = format!("Safe mode not sent: {e}"); }
        cx.notify();
    }

    /// Safe mode, one at a time (the safe bar's Load Next, a track's Load Plug-ins): that track's plug-ins load, the
    /// rest stay off. `track` None: the next one still off.
    pub(in crate::app) fn safe_load(&mut self, track: Option<String>, cx: &mut Context<Self>) {
        let (Some(l), Some(doc)) = (self.live(), self.doc.clone()) else { return };
        let (song, tl) = doc.read(cx).heard();
        let patch = self.patch.clone();
        let r = match track {
            Some(id) => l.safe_load_track(&id, &song, &tl, |i| patch.apply(i)),
            None => l.safe_load_next(&song, &tl, |i| patch.apply(i)).map(|_| ()),
        };
        if let Err(e) = r { *self.shared.status.lock().unwrap() = format!("Plug-ins not sent: {e}"); }
        cx.notify();
    }
}
