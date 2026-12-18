//! One project's window content: its document, timeline and shell. The first project and every tab make theirs here.
use super::*;

/// The prefs key for showing the clip launcher in Arrangement.
pub(crate) const LAUNCHER_PREF: &str = "clipLauncher";

/// What a project is made from: the made-up or opened data, the document of a real project and the link to the engine.
pub(super) struct ProjectIn {
    pub data: Arc<Data>,
    pub doc: Option<Doc>,
    pub shared: Arc<Shared>,
}

/// The shell of one project (its panels, timeline and document), focused on the timeline.
pub(super) fn make_project(p: ProjectIn, window: &mut Window, cx: &mut App) -> Entity<Shell> {
    let ProjectIn { data, doc, shared } = p;
    let made_closed = super::open::made_closed(&data.project);
    let doc = doc.map(|d| cx.new(|_| d));
    if let Some(d) = &doc {
        crate::housekeeping::attach(d, cx);
    }
    let mix = cx.new(|_| Mix::new());
    let side = doc.clone().map(|d| cx.new(|cx| SidePanel::new(d, SideKind::Comments, cx)));
    let timeline = cx.new(|cx| {
        let lanes = cx.new(|_| Lanes::default());
        let mut subs: Vec<Subscription> = doc
            .iter()
            .map(|d| {
                cx.subscribe(d, |this: &mut Timeline, _, ev: &DocEvent, cx| match ev {
                    DocEvent::Changed => this.refresh(cx),
                    DocEvent::LetGo => this.save_held(cx),
                    DocEvent::Show { tick } => {
                        this.show(tick / project::PPQ);
                        cx.notify();
                    }
                    DocEvent::ShowBars { s, e, track } => this.show_bars(*s, *e, track, cx),
                    DocEvent::Go { tick } => this.go_to(tick / project::PPQ, cx),
                    DocEvent::PlayFrom { tick, insert } => this.play_from_roll(*tick, insert.clone(), cx),
                    DocEvent::RevealTrack(id) => { this.show_track(id); cx.notify(); }
                    DocEvent::Hidden { open } => {
                        for id in open { this.closed_groups.remove(id); }
                        this.relayout(cx);
                        // Clips on a track that hid leave the selection, so Delete never takes what can't be seen.
                        let gone: std::collections::HashSet<String> = this.data.project.tracks.iter()
                            .filter(|t| this.hidden_mine.contains(&t.id) || t.parents.iter().any(|p| this.hidden_mine.contains(p)))
                            .flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
                        if this.sel.keep(|id| !gone.contains(id)) { this.share_sel(cx); }
                        cx.notify();
                    }
                    DocEvent::OpenPin(id) => this.open_pin(id, cx),
                    DocEvent::Selected(_) | DocEvent::ClipsSelected | DocEvent::PluginsPicked => this.sync_menus(cx),
                    DocEvent::Compose | DocEvent::ShowChat { .. } | DocEvent::BringBack(_) | DocEvent::PickPlugin { .. } | DocEvent::AddPlugin { .. } | DocEvent::AddPluginOnNewTrack { .. } | DocEvent::TrackView => {}
                    DocEvent::NewComment(w) => this.new_comment(*w, cx),
                    DocEvent::Listen { s, e } => this.listen_bars(*s, *e, cx),
                    DocEvent::UpdateKit(track) => this.update_kit(track, cx),
                    DocEvent::Warp { clip, auto } => if *auto { this.auto_warp(clip, false, cx) } else { this.warp_turn_on(clip, cx) },
                    DocEvent::WarpBatch(n) => this.warp_batch.set(*n),
                    DocEvent::Version { clip, k, edit } => if *edit { this.process_edit(clip, *k, cx) } else { this.process_delete(clip, *k, cx) },
                })
            })
            .collect();
        subs.push(cx.observe(&lanes, |_, _, cx| cx.notify()));
        subs.push(Timeline::space_hand(cx)); // Space-drag grabs the view (timeline_nav.rs)
        crate::drags::watch(cx, Timeline::dragging, Timeline::cancel_drags); // no command in a drag's middle; Esc cancels it
        Timeline {
            warp_batch: Cell::new(0),
            view: View { x_beats: 0.0, y_px: 0.0, ppb: 12.0, playhead: 0.0, launch_w: 0.0, band_h: 0.0 },
            shared,
            focus: cx.focus_handle(),
            stopped_at: 0.0,
            shot_playing: false,
            fake_engine: false,
            scrub_at: None,
            shot_rec: None,
            shot_drops: vec![],
            shot_at_work: vec![],
            want_playing: false,
            play_pump: None,
            autoplay: false,
            doc: doc.clone(),
            sel: Default::default(),
            behind: Default::default(),
            drag: None,
            data,
            area: Rc::new(Cell::new((0.0, TOOLBAR_H, 0.0, 0.0))),
            chrome_move: Rc::default(),
            in_shell: false,
            buttons_here: false,
            browser_open: true,
            side_open: None,
            cover_r: Cell::new(0.0),
            in_session: false,
            _subs: subs,
            mix: {
                cx.subscribe(&mix, Timeline::on_mix).detach();
                mix.clone()
            },
            patch: Default::default(),
            knob: None,
            // Off unless the person shows it (View › Show Clip Launcher; Leo 2026-11-30, "do not show session view in arrangement
            // view"). Its own key since 2026-12-04: "launcher" came over from the web's togeda.launcher and showed it on Macs that
            // never asked here ("dont show sessions there in arrangement").
            launcher_on: crate::prefs::get_bool(LAUNCHER_PREF).unwrap_or(false),
            tb: Default::default(),
            picture: None,
            picture_on: false,
            fetched_links: Default::default(),
            sharing_picture: false,
            picture_code: 0,
            picture_top: None,
            picture_top_opening: 0,
            picture_path: None,
            picture_sub: None,
            picture_song: (0, 0),
            comparing: false,
            compare_next: None,
            pop_check: 0,
            pop_at: None,
            launch_first: 0,
            launch_drag: None,
            range_drag: None,
            takes_shown: HashSet::new(),
            closed_groups: made_closed.clone(),
            seen_closed: made_closed,
            sounds_tried: HashSet::new(),
            lane_sel: None,
            lane_drag: None,
            curve_click: None,
            reorder: None,
            track_anchor: None,
            head_picked: false,
            ins_drag: None,
            ins_over: None,
            take_edit: None,
            edge_ticking: false,
            edge_at: None,
            edge_ptr: None,
            height_drag: None,
            sel_history: Default::default(),
            rec: None,
            counting: None,
            rec_busy: false,
            midi_rec: None,
            midi_thru: None,
            qwerty_tracks: Default::default(),
            qwerty: None,
            native_focus: vec![],
            midimap: Default::default(),
            surface: Default::default(),
            strip: None,
            quant: None,
            to_midi: None,
            process: None,
            render_cancel: None,
            fades: None,
            ask: None,
            float: Default::default(),
            pins: vec![],
            pin_open: None,
            pointer: None,
            clipboard: Default::default(),
            play_from: None,
            blur_sub: None,
            pulsing: false,
            ctx_menu: None,
            hover_clip: None,
            fx_copies: Default::default(),
            cursor: gpui::CursorStyle::Arrow,
            hidden_mine: Default::default(),
            looped: Default::default(),
            loop_sent: None,
            click: crate::record::ClickPrefs::load(),
            punch: None,
            punch_on: false,
            launch_jump: None,
            loop_drag: None,
            brace_picked: false,
            press_on_time: false,
            sec_drag: None,
            naming: None,
            head_naming: None,
            box_typing: None,
            box_picked: None,
            box_pick_focus: None,
            file_drop: None,
            pills: Default::default(),
            overview_on: crate::prefs::get_bool("overview").unwrap_or(true),
            ov_drag: None,
            ov_held: None,
            ov_strip: Default::default(), ov_pic: Default::default(), tempo_choice: crate::prefs::get_bool("tempoTrack"), tempo_sel: None, tempo_drag: None, tempo_hover: None, notes: Default::default(), film: Default::default(), dpr: 2.0, pic_win: Default::default(),
            lanes,
            open_in_session: false,
        }
    });
    timeline.update(cx, |t, cx| { t.load_loop(cx); t.load_view(cx); t.refresh_pins(cx); t.watch_plugin_windows(cx); });
    // Agents' edits from the project's folder (in at the next bar while playing, named in the info bar), and their asks
    // through its inbox: selection, show, watch --window.
    if let Some(d) = &doc {
        let (a, b, c, g, k) = (timeline.downgrade(), timeline.downgrade(), timeline.downgrade(), timeline.downgrade(), timeline.downgrade());
        crate::agents::attach(d, cx, crate::agents::Hooks {
            playing: Box::new(move |cx| a.upgrade().and_then(|t| t.read(cx).playing_now(cx))),
            said: Box::new(move |cx, m| { let _ = b.update(cx, |t, cx| { t.status(m); cx.notify() }); }),
            ask: Box::new(move |cx, q| c.update(cx, |t, cx| t.agent_ask(q, cx)).unwrap_or_else(|_| Err("the window closed".into()))),
            glance: Box::new(move |cx| g.upgrade().and_then(|t| t.read(cx).agent_glance(cx))),
            before_flush: Box::new(move |cx| { let _ = k.update(cx, |t, cx| t.keep_before_unlink(cx)); }),
            edited: Box::new(super::edited_dot),
        });
    }
    // Opened from another window (a clean copy Put Online made): the same spot (editor_core::spot::Spot).
    let spot = doc.as_ref().and_then(|d| editor_core::spot::Spot::take(&d.read(cx).edit.path));
    if let Some(s) = &spot { timeline.update(cx, |t, cx| t.apply_spot(s, cx)); }
    // Playing or recording keeps the Mac awake; idle Togeda lets it sleep (exports join when the editor has them).
    #[cfg(feature = "native")]
    {
        let was = std::cell::Cell::new(false);
        cx.observe(&timeline, move |t, cx| {
            let t = t.read(cx);
            let busy = t.want_playing || t.rec.is_some();
            if was.replace(busy) != busy {
                macshell::mac::set_busy(busy);
            }
        })
        .detach();
        // Closing the editor mid-play must not keep the Mac awake.
        cx.observe_release(&timeline, |_, _| macshell::mac::set_busy(false)).detach();
    }
    let focus = timeline.read(cx).focus.clone();
    window.focus(&focus, cx);
    let in_session = timeline.read(cx).open_in_session;
    let shell = cx.new(|cx| Shell::new(timeline, doc, side, mix, cx));
    // Left in Session View last time: it opens there.
    if in_session { shell.update(cx, |s, cx| s.toggle_session(window, cx)); }
    shell
}
