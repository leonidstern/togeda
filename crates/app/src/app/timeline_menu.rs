//! The timeline's right-click menus (M1 of the native parity audit; web main.tsx `canvasMenu`, `rulerMenu`,
//! `trackMenu`): on a clip, inside selected time, on an empty lane, on the ruler and on a track's header. Each lists
//! what can be done there now, in Pro Tools' order, and ends with Add Comment… and Ask Agent… on that place.
//! Comments go to the Chat's box (`Doc::compose`); an ask is sent to the agent with the comment (`Doc::ask_agent`).
use super::{Timeline, header_w, RULER_H};
use gpui::{AnyElement, App, Context, Pixels, Point, WeakEntity, Window, anchored, deferred, div, prelude::*};
use crate::commands::key_label;
use crate::edit;
use crate::lanes::record::AutoMode;
use crate::kit::menu::{Menu, MenuItem, Swatch};
use crate::panels::state::Draft;
use crate::timefmt;
use project::PPQ;
use serde_json::json;

/// Where the menu was asked for. Ticks are snapped to the grid, as the page's `snap(h.tick)`.
#[derive(Clone, Debug)]
pub enum Ctx {
    Clip { id: String, tick: f64 },
    Range { tick: f64 },
    /// `auto`: the automation lane there (node, target, name, its selected range), for Add Comment to … Automation….
    Lane { tick: f64, track: Option<String>, auto: Option<crate::lanes::LaneSpot> },
    /// A take lane (timeline_takes.rs).
    Take { track: String, lane: String, tick: f64 },
    Ruler { tick: f64 },
    /// The loop brace (its strip under the bar numbers): Live's time commands on the loop's time, which the right
    /// press selected on every track (issue #840).
    Loop,
    Header { track: String },
    /// The track headers' column where no header is (under the last one, the drop area's left part): New Audio Track
    /// and New MIDI Track, as the empty lane's menu has them (#896).
    Headers,
    /// The tempo track (timeline_tempo.rs): the tick, and where in the canvas.
    Tempo { tick: f64, x: f32, y: f32 },
    /// The section notes band (timeline_notes.rs): the tick.
    Notes { tick: f64 },
    /// Main's row header: its automation mode (volume lane).
    Main,
    /// An insert line on a header (timeline_inserts.rs): its track and unit.
    Insert { track: String, unit: String },
    /// The picture track's row (timeline_picture_row.rs): its menu, or the cut chip's.
    Picture { cut: bool },
    /// The picture window's own menu (timeline_picture_win.rs).
    PictureWindow,
    /// The picture's rate line: the frame rates (timeline_picture_row.rs).
    Rates,
    /// The toolbar's More: what folded out of a narrow toolbar (Import…, Export…).
    More,
    /// A track header's Output or Input chooser (its drop-down under the name).
    Io { track: String, input: bool },
    /// A track header's take chooser: its takes (the one that plays ticked), then Show Takes.
    Takes { track: String },
}

/// `drop`: a header's drop-down (Output, Input, Takes), drawn as the kit's own menu with the keyboard, at least `min_w`.
pub struct CtxMenu { pub at: Point<Pixels>, pub what: Ctx, pub drop: Option<f32> }

/// What Add Section Here names a new section, in turn (main.tsx SECTION_NAMES).
pub(super) const SECTION_NAMES: [&str; 5] = ["Intro", "Verse", "Chorus", "Bridge", "Outro"];

/// A new section's name: the first of SECTION_NAMES no section has yet, else "Section N" with the first free N
/// (EDT-SECT-4: it never clashes; the Demo Song's sixth section was named "Intro" again).
pub(super) fn new_section_name<'a>(taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<&str> = taken.into_iter().collect();
    if let Some(n) = SECTION_NAMES.iter().find(|n| !taken.contains(**n)) { return n.to_string(); }
    (1..).map(|i| format!("Section {i}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

/// A menu item's action on the timeline; the menu closes after it.
fn act(me: &WeakEntity<Timeline>, f: impl Fn(&mut Timeline, &mut Context<Timeline>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.clone();
    move |_, cx| { me.update(cx, |t, cx| { t.ctx_menu = None; f(t, cx); cx.notify(); }).ok(); }
}
/// Measure Loudness…: the shell measures (the selection's mix, else the whole project) in a sheet of its own.
fn measure(me: &WeakEntity<Timeline>) -> MenuItem {
    let me = me.clone();
    MenuItem::new("Measure Loudness…", move |window: &mut Window, cx: &mut App| {
        me.update(cx, |t, cx| { t.ctx_menu = None; cx.notify(); }).ok();
        window.dispatch_action(Box::new(crate::commands::MeasureLoudness), cx);
    })
}
/// Pro Tools' Separate Clip ▸ At Transients / On Grid (the clip and range menus).
fn separate_menu(me: &WeakEntity<Timeline>) -> MenuItem {
    use super::timeline_cut::At;
    MenuItem::sub("Separate Clip", vec![
        MenuItem::new("At Transients", act(me, |t, cx| t.separate(At::Transients, cx))),
        MenuItem::new("On Grid", act(me, |t, cx| t.separate(At::Grid, cx))),
    ])
}
/// The grid's section at the foot of the timeline's right-click menus, as Live's (Leo 2026-12-03, "we need grid
/// settings"): Snap to Grid, the adaptive levels and the fixed grids (submenus: the Mac's menus have no columns),
/// Narrow and Widen Grid, Triplet Grid.
fn grid_menu(me: &WeakEntity<Timeline>, g: editor_core::grid::Grid) -> Vec<MenuItem> {
    use editor_core::grid::{Div, BARS, DIVS};
    let pick = |id: String| act(me, move |t, cx| { if let Some(n) = t.tb.grid.with_id(&id) { t.set_grid(editor_core::grid::Grid { on: true, ..n }, cx); } });
    let adaptive = (-2..=2i8).rev().map(|l| {
        let id = if l == 0 { "auto".to_string() } else { format!("auto{l}") };
        let name = ["Narrowest", "Narrow", "Medium", "Wide", "Widest"][(l + 2) as usize];
        MenuItem::new(name, pick(id)).checked(g.div == Div::Auto(l))
    }).collect();
    let mut fixed: Vec<MenuItem> = BARS.iter().map(|n| MenuItem::new(format!("{n} Bars"), pick(format!("bar{n}"))).checked(g.div == Div::Bars(*n))).collect();
    fixed.push(MenuItem::new("1 Bar", pick("bar".into())).checked(g.div == Div::Bar));
    fixed.extend(DIVS.iter().map(|n| MenuItem::new(format!("1/{n}"), pick(n.to_string())).checked(g.div == Div::N(*n))));
    vec![
        MenuItem::Divider,
        keyed(MenuItem::new("Snap to Grid", act(me, |t, cx| t.snap_toggle(cx))).checked(g.on), "Snap On or Off"),
        MenuItem::sub("Adaptive Grid", adaptive),
        MenuItem::sub("Fixed Grid", fixed),
        MenuItem::Divider,
        keyed(MenuItem::new("Narrow Grid", act(me, |t, cx| t.grid_narrower(cx))), "Narrow Grid"),
        keyed(MenuItem::new("Widen Grid", act(me, |t, cx| t.grid_wider(cx))), "Widen Grid"),
        keyed(MenuItem::new("Triplet Grid", act(me, |t, cx| t.grid_triplet(cx))).checked(g.triplet), "Triplet Grid On or Off"),
    ]
}
/// Slice to MIDI Track ▸ (the clip and range menus; a Mac's, as AUSampler is).
fn kit_menu(me: &WeakEntity<Timeline>) -> Vec<MenuItem> {
    use super::timeline_kit::KitFrom;
    if !super::timeline_kit::kits_here() { return vec![]; }
    vec![MenuItem::sub("Slice to MIDI Track", vec![
        MenuItem::new("At Transients", act(me, |t, cx| t.make_kit(KitFrom::Transients, cx))),
        MenuItem::new("On Grid", act(me, |t, cx| t.make_kit(KitFrom::Grid, cx))),
        MenuItem::new("New Drum Kit from Clips", act(me, |t, cx| t.make_kit(KitFrom::Clips, cx))),
    ])]
}
/// Convert to MIDI ▸ (the clip and range menus on audio): Melody, Drums, Beatbox to Drums, Chords, each opening the panel.
fn to_midi_menu(me: &WeakEntity<Timeline>) -> MenuItem {
    use project::edit::tomidi::Kind;
    MenuItem::sub("Convert to MIDI", Kind::ALL.into_iter().map(|k| MenuItem::new(k.label(), act(me, move |t, cx| t.to_midi(k, cx)))).collect())
}
/// Quantize Audio… (the clip and range menus, as the web's).
fn quantize_item(me: &WeakEntity<Timeline>) -> MenuItem { MenuItem::new("Quantize Audio…", act(me, |t, cx| t.quantize_audio(cx))) }
/// Render with Plug-in… (the clip and range menus; audio clips only).
fn process_item(me: &WeakEntity<Timeline>) -> MenuItem { keyed(MenuItem::new("Render with Plug-in…", act(me, |t, cx| t.process_clips(cx))), "Render with Plug-in…") }
/// Live's time commands on the selected time, every track (issue #840): Pro Tools' Delete Time and Insert Silence with
/// Live's Cut Time, Paste Time and Duplicate Time, in Live's order.
fn time_items(me: &WeakEntity<Timeline>, has_clip: bool) -> Vec<MenuItem> {
    vec![
        keyed(MenuItem::new("Cut Time", act(me, |t, cx| t.cut_time(cx))), "Cut Time"),
        keyed(MenuItem::new("Paste Time", act(me, |t, cx| t.paste_time(cx))).disabled(!has_clip), "Paste Time"),
        keyed(MenuItem::new("Duplicate Time", act(me, |t, cx| t.duplicate_time(cx))), "Duplicate Time"),
        keyed(MenuItem::new("Delete Time", act(me, |t, cx| t.delete_time(cx))), "Delete Time"),
        keyed(MenuItem::new("Insert Silence", act(me, |t, cx| t.insert_silence(cx))), "Insert Silence"),
    ]
}
fn keyed(item: MenuItem, command: &str) -> MenuItem { match key_label(command) { Some(k) => item.key(k), None => item } }
/// New Audio Track and New MIDI Track with their keys (the empty lane's menu and the headers' empty space, #896).
fn new_tracks(me: &WeakEntity<Timeline>) -> Vec<MenuItem> {
    vec![
        keyed(MenuItem::new("New Audio Track", act(me, |t, cx| t.new_track(false, cx))), "New Audio Track"),
        keyed(MenuItem::new("New MIDI Track", act(me, |t, cx| t.new_track(true, cx))), "New MIDI Track"),
    ]
}

impl Timeline {
    /// A right press in the canvas (x, y) at `at` in the window: opens the menu for what is there. False where there
    /// is no menu (the launcher; under the last track's header the headers' own menu: New Audio Track, New MIDI Track).
    /// Show Menu (Shift+F10): the right-click menu of the selected clip, else of the selected track's header, opened
    /// where a click on it would open it.
    pub(crate) fn menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        // The clip's place as drawn (beats), its track's id from the song.
        let clip = self.picked_clips(cx).first().and_then(|id| {
            let t = song.clips.iter().find(|c| &c.id == id)?.span.t.clone();
            let c = self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| &c.id == id)?;
            Some((t, Some((c.start_beats, c.start_beats + c.len_beats))))
        });
        let Some((track, span)) = clip.or_else(|| doc.read(cx).selected_track.clone().map(|t| (t, None))) else { return };
        let Some(row) = self.data.project.tracks.iter().position(|t| t.id == track) else { return };
        self.reveal_row(row);
        let lanes_x = self.view.lanes_x();
        let y = self.row_top(row) + 8.0;
        let x = match span {
            Some((s, n)) => {
                // Inside the selected clip's part in view (brought into view when it is off to a side), never past
                // its end, so the press lands on that clip and not on a neighbor.
                let (_, _, aw, _) = self.area.get();
                let (b0, b1) = (s, n);
                let span_px = ((b1 - b0) * self.view.ppb) as f32;
                let room = (aw - lanes_x) as f64 / self.view.ppb;
                if b1 <= self.view.x_beats || b0 >= self.view.x_beats + room { self.view.x_beats = (b0 - room * 0.1).max(0.0); }
                let ex = |b: f64| lanes_x + ((b - self.view.x_beats) * self.view.ppb) as f32;
                let (v0, v1) = (ex(b0).max(lanes_x + 1.0), ex(b1).min(aw - 1.0));
                if span_px <= 0.0 || v1 <= v0 { return; }
                v0 + 6.0f32.min((v1 - v0) / 2.0)
            }
            None => crate::header::BODY_X + 2.0,
        };
        let (ox, oy, _, _) = self.area.get();
        self.context_down(x, y, gpui::point(gpui::px(ox + x), gpui::px(oy + y)), window, cx);
    }
    pub(crate) fn context_down(&mut self, x: f32, y: f32, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Song Tempo drawn over Main's row has its menu; the rest of the returns' and Main's lanes have none yet.
        // Logic's Control-click on S (a right press on a Mac) is its Solo Safe, not a menu (#919).
        if self.solo_safe_right(x, y, cx) { return true; }
        let on_tempo = self.in_tempo(x, y, cx);
        if !on_tempo && self.in_pin(y) && x >= header_w() { return false; }
        let lanes_x = self.view.lanes_x();
        let beat = |t: &Timeline| edit::snap((t.view.x_beats + (x - lanes_x) as f64 / t.view.ppb).max(0.0), t.grid_step());
        // A take lane's menu is its track's (Show Takes, Copy to Main).
        let track = if let Some(k) = self.ret_at(y) { Some(self.data.project.returns[k].id.clone()) } else { (y >= self.view.top()).then(|| self.data.rows.track_at(y - self.view.top() + self.view.y_px)).flatten().and_then(|r| self.data.project.tracks.get(r)).map(|t| t.id.clone()) };
        let take = (x >= lanes_x).then(|| self.lane_at(y)).flatten();
        if !on_tempo { self.tempo_sel = None; }
        if self.in_picture(y) { self.picture_context(at, window, cx); return true; }
        let what = if let Some((track, unit)) = self.insert_for_menu(x, y, cx) {
            if let Some(doc) = self.doc.clone() { let t = track.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
            Ctx::Insert { track, unit }
        } else if on_tempo {
            // A right press on a change picks it, so Delete then removes it.
            self.tempo_sel = (x >= lanes_x).then(|| self.tempo_map(cx).and_then(|m| self.tempo_point_at(&m, x, y, cx))).flatten().map(|p| p.id);
            Ctx::Tempo { tick: (self.view.x_beats + (x - lanes_x) as f64 / self.view.ppb).max(0.0) * PPQ, x, y }
        } else if self.in_main(y) {
            Ctx::Main
        } else if let Some((track, lane)) = take {
            if let Some(doc) = self.doc.clone() { let t = track.clone(); doc.update(cx, |d, cx| d.select_track(Some(t), cx)); }
            Ctx::Take { track, lane, tick: (self.view.x_beats + (x - lanes_x) as f64 / self.view.ppb).max(0.0) * PPQ }
        } else if self.in_notes(y) {
            Ctx::Notes { tick: (self.view.x_beats + (x.max(lanes_x) - lanes_x) as f64 / self.view.ppb).max(0.0) * PPQ }
        } else if self.on_brace(x, y) {
            // As in Live, the brace's menu works on its time: the press selects it on every track.
            self.select_loop_contents(cx);
            Ctx::Loop
        } else if y < RULER_H && x >= lanes_x {
            Ctx::Ruler { tick: beat(self) * PPQ }
        } else if x < header_w() && y >= self.view.top() {
            let Some(t) = track else { self.ctx_menu = Some(CtxMenu { at, what: Ctx::Headers, drop: None }); cx.notify(); return true };
            if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(t.clone()), cx)); }
            Ctx::Header { track: t }
        } else if x >= lanes_x {
            let tick = beat(self) * PPQ;
            let raw = (self.view.x_beats + (x - lanes_x) as f64 / self.view.ppb) * PPQ;
            let in_range = self.range(cx).is_some_and(|r| raw >= r.s && raw < r.e && track.as_ref().is_some_and(|t| r.tracks.contains(t)));
            let hit = edit::hit(&self.data.project, x - lanes_x, y - self.view.top(), self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows);
            if let Some(t) = &track { if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(t.clone()), cx)); } }
            match hit {
                // Inside selected time the range's menu, and the range stays.
                Some(h) if !in_range => {
                    if !self.sel.contains(&h.id) { self.sel.replace(vec![h.id.clone()]); self.share_sel(cx); }
                    self.play_from = None; self.set_marks(None, None, cx); // the clip's Cut, Copy and Duplicate act on clips, not time left elsewhere
                    // Split Here splits the clicked clip: where snapping lands on or past its edge, at the pointer.
                    let inside = |t: f64| self.doc.as_ref().and_then(|d| d.read(cx).song.clips.iter().find(|c| c.id == h.id).map(|c| t > c.span.s && t < c.end_tick)).unwrap_or(false);
                    let tick = if inside(tick) { tick } else { raw.round() };
                    Ctx::Clip { id: h.id, tick }
                }
                _ if in_range => Ctx::Range { tick },
                _ => Ctx::Lane { tick, track, auto: self.lane_call(cx, |l, e, _, _| l.comment_on(e, x, y)).flatten() },
            }
        } else {
            return false;
        };
        self.ctx_menu = Some(CtxMenu { at, what, drop: None });
        cx.notify();
        true
    }

    /// Opens a header drop-down's menu (`what`) at `at` (window points), at least `min_w` wide: the kit's own menu in
    /// every build, taking the keyboard (Leo 2026-12-04, option 1 on drop-downs; was the Mac's NSMenu).
    pub(super) fn open_ctx(&mut self, what: Ctx, at: Point<Pixels>, min_w: f32, _window: &mut Window, cx: &mut Context<Self>) {
        self.ctx_menu = Some(CtxMenu { at, what, drop: Some(min_w) });
        cx.notify();
    }

    /// The open menu as an element for the timeline to add (None when closed).
    pub(crate) fn context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.ctx_menu.as_ref()?;
        let items = self.menu_items(&m.what, cx);
        let me = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.ctx_menu = None; cx.notify(); }).ok(); };
        let menu = match m.drop {
            Some(w) => Menu::new("timeline-drop", items).min_w(w).text_size(crate::kit::theme::T_XS),
            None => Menu::new("timeline-menu", items).right_click().min_w(200.),
        };
        Some(deferred(anchored().position(m.at).snap_to_window_with_margin(gpui::px(8.)).child(div().occlude().child(menu.on_close(close)))).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }

    /// The open menu's rows, as the menu draws them or the Mac's shows them (shots' `pick:` and `state`).
    pub(crate) fn open_menu_items(&self, cx: &mut Context<Self>) -> Option<Vec<MenuItem>> {
        let what = self.ctx_menu.as_ref()?.what.clone();
        Some(self.menu_items(&what, cx))
    }

    /// The menu's rows, each named like a command greyed when that command can't run now (editor_core::canrun).
    fn menu_items(&self, what: &Ctx, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let now = self.can_now(cx);
        crate::kit::menu::grey(self.menu_rows(what, cx), &|label| !editor_core::canrun::can_run(label, &now))
    }

    fn menu_rows(&self, what: &Ctx, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let me = cx.entity().downgrade();
        let Some(doc) = self.doc.clone() else { return vec![] };
        let song = doc.read(cx).song.clone();
        let comment = |label: &str, anchor: serde_json::Value, place: String| -> Vec<MenuItem> {
            let ask = |a: bool| { let (doc, anchor, place) = (doc.clone(), anchor.clone(), place.clone()); move |_: &mut Window, cx: &mut App| doc.update(cx, |d, cx| d.compose(Draft { anchor: anchor.clone(), place: place.clone(), ask: a }, cx)) };
            vec![MenuItem::new(label.to_string(), ask(false)), MenuItem::new("Ask Agent…", ask(true)).command_key("Ask Agent")]
        };
        let at = |t: f64| song.tempo.as_ref().map_or_else(|| format!("{:.0}", t / PPQ), |m| timefmt::pos(m, t));
        let bars = |s: f64, e: Option<f64>| match e {
            Some(e) => format!("{} to {}", at(s), at(e)),
            None => at(s),
        };
        // Paste takes clips copied here, or audio files copied in the Finder.
        let finder = cx.read_from_clipboard().is_some_and(|c| c.entries().iter().any(|e| matches!(e, gpui::ClipboardEntry::ExternalPaths(_))));
        let has_clip = !self.clipboard.is_empty() || finder;
        let here = |tick: f64| -> Vec<MenuItem> {
            vec![
                MenuItem::new("Move Playhead Here", act(&me, move |t, _| t.relocate(tick / PPQ))),
                MenuItem::new("Add Section Here", act(&me, move |t, cx| { t.write("Add Section", cx, |e| {
                    // Named from the sections there are when it is added, not when the menu opened (CodeRabbit on #738).
                    let name = new_section_name(e.song().markers.iter().map(|m| m.name.as_str()));
                    e.add_marker(tick, &name)
                }); })),
            ]
        };
        match what {
            Ctx::Clip { id, tick } => {
                let Some(c) = song.clips.iter().find(|c| &c.id == id).cloned() else { return vec![] };
                let ids = self.sel.ids().to_vec();
                let (id1, at) = (id.clone(), *tick);
                let mut items = vec![
                    MenuItem::new("Split Here", act(&me, move |t, cx| { t.write("Split", cx, |e| e.split(&[id1.clone()], at)); })),
                    MenuItem::Divider,
                    keyed(MenuItem::new("Cut", act(&me, |t, cx| t.cut(cx))), "Cut"),
                    keyed(MenuItem::new("Copy", act(&me, |t, cx| t.copy(cx))), "Copy"),
                    keyed(MenuItem::new("Paste", act(&me, |t, cx| t.paste(cx))).disabled(!has_clip), "Paste"),
                    keyed(MenuItem::new("Duplicate", act(&me, |t, cx| t.duplicate(cx))), "Duplicate"),
                    keyed(MenuItem::new("Delete", act(&me, |t, cx| t.delete_selected(cx))), "Delete"),
                    MenuItem::Divider,
                    keyed(MenuItem::new("Consolidate", act(&me, |t, cx| t.consolidate(cx))), "Consolidate"),
                    process_item(&me),
                    MenuItem::new("Spot to Original Time Stamp", act(&me, |t, cx| t.spot_to_stamp(cx))).disabled(!editor_core::clip_edit::any_stamped(&song, &song.clips.iter().filter(|x| x.id == c.id || ids.contains(&x.id)).map(|x| &**x).collect::<Vec<_>>())),
                    MenuItem::Divider,
                ];
                // Pro Tools' Fades and Clip Gain (the page's clip menu): fades at the press, the gain nudges and reset.
                let midi = c.notes.is_some();
                if !midi { items.splice(1..1, [separate_menu(&me), quantize_item(&me)].into_iter().chain(kit_menu(&me)).chain([to_midi_menu(&me)])); }
                if !midi {
                    let (f1, f2) = (id.clone(), id.clone());
                    items.push(MenuItem::sub("Fades", vec![
                        keyed(MenuItem::new("Fade In to Here", act(&me, move |t, cx| t.fade_at(&f1, at, true, cx))), "Fade In to Insert Line"),
                        keyed(MenuItem::new("Fade Out from Here", act(&me, move |t, cx| t.fade_at(&f2, at, false, cx))), "Fade Out from Insert Line"),
                        MenuItem::Divider,
                        keyed(MenuItem::new("Delete Fades", act(&me, |t, cx| t.delete_fades(cx))), "Delete Fades"),
                    ]));
                }
                let g = ids.clone();
                items.push(MenuItem::sub("Clip Gain", vec![
                    keyed(MenuItem::new("Clip Gain Up 1 dB", act(&me, |t, cx| t.gain_step(1.0, cx))), "Clip Gain Up 1 dB"),
                    keyed(MenuItem::new("Clip Gain Down 1 dB", act(&me, |t, cx| t.gain_step(-1.0, cx))), "Clip Gain Down 1 dB"),
                    MenuItem::Divider,
                    { let i2 = id.clone(); MenuItem::new("Add Gain Point Here", act(&me, move |t, cx| t.add_gain_point(&i2, at, cx))).disabled(midi) },
                    { let g2 = ids.clone(); MenuItem::new("Clear Gain Points", act(&me, move |t, cx| t.clear_gain_points(&g2, cx))).disabled(song.clips.iter().filter(|c| ids.contains(&c.id)).all(|c| c.gp.is_empty())) },
                    MenuItem::Divider,
                    MenuItem::new("Reset Clip Gain", act(&me, move |t, cx| {
                        t.write("Reset Clip Gain", cx, |e| for id in &g { e.set_clip(id, project::edit::ClipFields { gain_db: Some(0.0), ..Default::default() }); });
                    })).disabled(song.clips.iter().filter(|c| ids.contains(&c.id)).all(|c| c.gain_db == 0.0)),
                ]));
                items.push(MenuItem::Divider);
                // Clip Color: the track's (hollow), then the palette, as squares in the menu itself.
                let g = ids.clone();
                let mut colors = vec![Swatch::new(None, c.color.is_none(), act(&me, move |t, cx| { t.write("Clip Color", cx, |e| e.set_clip_look(&g, None, Some(None), None)); }))];
                for (i, rgb) in project::KEPT.iter().map(|&i| (i as usize, &project::PALETTE[i as usize])) {
                    let g = ids.clone();
                    colors.push(Swatch::new(Some(*rgb), c.color == Some(i as i64), act(&me, move |t, cx| { t.write("Clip Color", cx, |e| e.set_clip_look(&g, None, Some(Some(i as i64)), None)); })));
                }
                items.push(MenuItem::colors("Clip Color", colors));
                let (g, on) = (ids.clone(), !c.mute);
                items.push(MenuItem::new("Mute Clip", act(&me, move |t, cx| { t.write(if on { "Mute Clip" } else { "Unmute Clip" }, cx, |e| e.set_clip_look(&g, Some(on), None, None)); })).checked(c.mute));
                let (g, on) = (ids.clone(), !c.lock);
                items.push(MenuItem::new("Lock Clip", act(&me, move |t, cx| { t.write(if on { "Lock Clip" } else { "Unlock Clip" }, cx, |e| e.set_clip_look(&g, None, None, Some(on))); })).checked(c.lock));
                items.push(MenuItem::Divider);
                let len = c.end_tick - c.span.s;
                items.extend(comment("Add Comment to Clip…", json!({ "k": "clip", "clip": c.id, "dt": 0, "dl": len }), format!("On {}", c.name)));
                items.extend(grid_menu(&me, self.tb.grid));
                items
            }
            Ctx::Range { tick } => {
                let Some(r) = self.range(cx) else { return vec![] };
                let mut items = comment("Add Comment to Selection…",
                    json!({ "k": "time", "s": r.s, "e": r.e, "track": if r.tracks.len() == 1 { json!(r.tracks[0]) } else { json!(null) } }),
                    format!("On {}", bars(r.s, Some(r.e))));
                items.push(MenuItem::new("Move Playhead Here", { let t0 = *tick; act(&me, move |t, _| t.relocate(t0 / PPQ)) }));
                items.extend([
                    MenuItem::Divider,
                    keyed(MenuItem::new("Split", act(&me, |t, cx| { t.split(cx); })), "Split"),
                    separate_menu(&me),
                    quantize_item(&me),
                ]);
                items.extend(kit_menu(&me));
                items.push(to_midi_menu(&me));
                items.extend([
                    MenuItem::Divider,
                    keyed(MenuItem::new("Cut", act(&me, |t, cx| t.cut(cx))), "Cut"),
                    keyed(MenuItem::new("Copy", act(&me, |t, cx| t.copy(cx))), "Copy"),
                    keyed(MenuItem::new("Paste", act(&me, |t, cx| t.paste(cx))).disabled(!has_clip), "Paste"),
                    keyed(MenuItem::new("Duplicate", act(&me, |t, cx| t.duplicate(cx))), "Duplicate"),
                    keyed(MenuItem::new("Delete", act(&me, |t, cx| { t.clear_range(cx); })), "Delete"),
                    MenuItem::Divider,
                ]);
                // Clip Color: the track's (hollow), then the palette, as squares in the menu itself.
                let mut colors = vec![Swatch::new(None, false, act(&me, |t, cx| t.clip_color(None, cx)))];
                for (i, rgb) in project::KEPT.iter().map(|&i| (i as i64, &project::PALETTE[i as usize])) {
                    colors.push(Swatch::new(Some(*rgb), false, act(&me, move |t, cx| t.clip_color(Some(i), cx))));
                }
                items.push(MenuItem::colors("Clip Color", colors));
                items.push(MenuItem::Divider);
                items.extend(time_items(&me, has_clip));
                items.extend([
                    MenuItem::Divider,
                    keyed(MenuItem::new("Consolidate", act(&me, |t, cx| t.consolidate(cx))), "Consolidate"),
                    process_item(&me),
                    measure(&me),
                ]);
                items.extend(grid_menu(&me, self.tb.grid));
                items
            }
            Ctx::Lane { tick, track, auto } => {
                let (t0, tr) = (*tick, track.clone());
                let mut items = vec![
                    // Here, not at the insert line: no Cmd+V beside it (that key pastes at the insert line).
                    MenuItem::new("Paste Here", act(&me, move |t, cx| t.paste_here(t0, tr.clone(), cx))).disabled(!has_clip),
                    MenuItem::Divider,
                    keyed(MenuItem::new("Select All", act(&me, |t, cx| t.select_all(cx))), "Select All"),
                    MenuItem::Divider,
                ];
                items.extend(here(*tick));
                match auto {
                    // On the automation lane under the pointer (web laneMenu): its selected range, else here.
                    Some((node, target, name, range)) => {
                        let (s, e) = range.map_or((tick.round(), None), |(s, e)| (s.round(), Some(e.round())));
                        let anchor = json!({ "k": "time", "s": s, "e": e, "track": node, "piece": { "k": "lane", "target": target, "name": name } });
                        items.extend(comment(&format!("Add Comment to {name} Automation…"), anchor, format!("On {name} automation, {}", bars(s, e))));
                    }
                    None => items.extend(comment("Add Comment Here…", json!({ "k": "time", "s": tick.round(), "e": null, "track": track }), format!("At {}", bars(*tick, None)))),
                }
                // Another automation lane in a row of its own under the track (web: Show Pan in Own Lane).
                if let Some(t) = track.as_deref().filter(|_| self.lanes.read(cx).show) {
                    items.extend([MenuItem::Divider, self.lanes.read(cx).own_sub(&self.lanes, &song, t)]);
                    items.extend(self.lanes.read(cx).plugin_sub(&self.lanes, &song, t, &self.fx_lanes(&song, t)));
                }
                items.push(MenuItem::Divider);
                items.extend(new_tracks(&me));
                items.extend([MenuItem::Divider, measure(&me)]);
                items.extend(grid_menu(&me, self.tb.grid));
                items
            }
            Ctx::Headers => new_tracks(&me),
            Ctx::Ruler { tick } => {
                let mut items = here(*tick);
                items.extend(comment("Add Comment Here…", json!({ "k": "time", "s": tick.round(), "e": null, "track": null }), format!("At {}", bars(*tick, None))));
                items.extend(self.section_items(*tick, cx));
                items.push(MenuItem::Divider);
                items.push(self.tempo_add_item(*tick, cx));
                items.push(self.sig_add_item(*tick, cx));
                items
            }
            Ctx::Loop => {
                let (s, e) = (self.looped.s * PPQ, self.looped.e * PPQ);
                let mut items = vec![keyed(MenuItem::new("Copy", act(&me, |t, cx| t.copy(cx))), "Copy")];
                items.extend(time_items(&me, has_clip));
                items.extend([
                    MenuItem::Divider,
                    keyed(MenuItem::new("Select Loop Contents", act(&me, |t, cx| t.select_loop_contents(cx))), "Select Loop Contents"),
                    keyed(MenuItem::new("Loop Playback", act(&me, |t, cx| t.loop_selection(cx))).checked(self.looped.on), "Loop Playback"),
                    MenuItem::Divider,
                ]);
                items.extend(comment("Add Comment to Loop…", json!({ "k": "time", "s": s, "e": e, "track": null }), format!("On {}", bars(s, Some(e)))));
                items
            }
            Ctx::Tempo { tick, x, y } => self.tempo_items(*tick, *x, *y, cx),
            Ctx::Notes { tick } => self.section_items(*tick, cx).into_iter().skip_while(|i| matches!(i, MenuItem::Divider)).collect(),
            Ctx::Picture { cut } => if *cut { self.cut_items(cx) } else { self.picture_menu(cx) },
            Ctx::Rates => self.rate_items(cx),
            Ctx::More => vec![
                MenuItem::new("Import…", |w, cx| w.dispatch_action(Box::new(crate::commands::ImportAudio), cx)),
                MenuItem::new("Export…", |w, cx| w.dispatch_action(Box::new(crate::commands::Export), cx)),
            ],
            Ctx::PictureWindow => self.picture_window_menu(cx),
            Ctx::Insert { track, unit } => self.insert_menu(track, unit, cx),
            Ctx::Io { track, input } => {
                let pairs = self.mix.read(cx).interface_pairs;
                crate::mixer::io_menu(&song, track, *input, pairs, &doc)
            }
            Ctx::Main => {
                // Main's volume lane: Off and Read are shared, Touch and Latch are mine (Pro Tools' modes).
                let Some(node) = song.main.as_ref().map(|m| m.id.clone()) else { return vec![] };
                let read = crate::lanes::ops::reads(&song, &node, "vol");
                let mode = self.mix.read(cx).auto_mode(&node);
                let mut items = vec![MenuItem::Heading("Automation".into())];
                for (label, m) in [("Off", None), ("Read", Some(AutoMode::Read)), ("Touch", Some(AutoMode::Touch)), ("Latch", Some(AutoMode::Latch))] {
                    let (doc, mix, node) = (doc.clone(), self.mix.clone(), node.clone());
                    let checked = match m { None => !read, Some(m) => read && m == mode };
                    items.push(MenuItem::new(label, act(&me, move |_, cx| {
                        mix.update(cx, |x, cx| x.set_auto_mode(&node, m.unwrap_or_default(), cx));
                        crate::mixer::flush_auto(&mix, &doc, cx);
                        let on = m.is_some();
                        if on != crate::lanes::ops::reads(&doc.read(cx).song, &node, "vol") { crate::lanes::ops::commit_read(&doc, &node, "vol", on, cx); }
                    })).checked(checked));
                }
                items
            }
            Ctx::Takes { track } => {
                let Some(t) = song.tracks.iter().find(|t| &t.id == track) else { return vec![] };
                let playing = crate::header::playing_takes(&song, t);
                let one = (playing.len() == 1).then(|| playing[0].clone());
                let mut items = vec![];
                // Parts of several takes play: the comp, ticked, until a take is picked.
                if playing.len() > 1 { items.push(MenuItem::new("Comp", |_: &mut Window, _: &mut App| {}).checked(true).disabled(true)); }
                for l in &t.lanes {
                    let (id, lane) = (track.clone(), l.id.clone());
                    items.push(MenuItem::new(l.name.clone(), act(&me, move |tl, cx| tl.use_take(&id, &lane, cx))).checked(one.as_deref() == Some(l.id.as_str())));
                }
                items.push(MenuItem::Divider);
                // What a lane selection's Copy to Main offers, when one is on this track.
                if self.lane_sel.as_ref().is_some_and(|r| &r.track == track) {
                    items.push(keyed(MenuItem::new("Copy Selection to Main", act(&me, |t, cx| t.copy_to_main(None, cx))), "Copy Selection to Main"));
                }
                let id = track.clone();
                let word = if self.takes_shown.contains(track) { "Hide Takes" } else { "Show Takes" };
                items.push(keyed(MenuItem::new(word, act(&me, move |tl, cx| tl.toggle_takes(&id, cx))), "Show or Hide Takes"));
                items
            }
            Ctx::Take { track, lane, tick } => {
                let Some(l) = song.tracks.iter().find(|t| &t.id == track).and_then(|t| t.lanes.iter().find(|l| &l.id == lane)) else { return vec![] };
                let sel = self.lane_sel.as_ref().filter(|r| &r.track == track && &r.lane == lane);
                let word = if sel.is_some() { "Copy Selection to Main".to_string() } else { format!("Copy {} to Main", l.name) };
                let on = (track.clone(), lane.clone());
                let mut items = vec![keyed(MenuItem::new(word, act(&me, move |t, cx| t.copy_to_main(Some(on.clone()), cx))), "Copy Selection to Main")];
                // Inside the take's selection, Delete takes that part of the take out.
                if sel.is_some_and(|r| *tick >= r.s && *tick < r.e) {
                    items.push(keyed(MenuItem::new("Delete", act(&me, |t, cx| { t.clear_take(cx); })), "Delete"));
                }
                items
            }
            Ctx::Header { track } => {
                let Some(t) = song.tracks.iter().find(|t| &t.id == track).cloned() else { return vec![] };
                let colors = project::KEPT.iter().map(|&i| (i as usize, &project::PALETTE[i as usize])).map(|(i, rgb)| {
                    let id = t.id.clone();
                    Swatch::new(Some(*rgb), t.color == i as i64, act(&me, move |tl, cx| {
                        tl.write("Track Color", cx, |e| e.set_track(&id, project::edit::TrackFields { color: Some(i as i64), ..Default::default() }));
                    }))
                }).collect();
                let id = t.id.clone();
                let (rename, switches) = self.head_menu(&t.id, &me, cx);
                let mut items = rename;
                items.push(MenuItem::colors("Track Color", colors));
                items.extend(switches);
                items.extend([
                    MenuItem::Divider,
                    MenuItem::new("Select Clips on Track", act(&me, move |tl, cx| tl.select_track_clips(&id, cx))),
                ]);
                // Record Enable (main.tsx track menu): this person's, one track at a time; not while a take records.
                if crate::header::can_arm(&t) {
                    let (id, on) = (t.id.clone(), self.mix.read(cx).armed.as_deref() == Some(t.id.as_str()));
                    items.push(MenuItem::new("Record Enable", act(&me, move |tl, cx| {
                        let to = (!on).then(|| id.clone());
                        tl.mix.update(cx, |m, cx| m.set_armed(to, cx));
                    })).checked(on).disabled(self.rec.is_some()));
                }
                // A group's fold (main.tsx track menu "fold-group"), for this person.
                if t.group {
                    let id = t.id.clone();
                    let word = if self.closed_groups.contains(&t.id) { "Open Group" } else { "Close Group" };
                    items.push(MenuItem::new(word, act(&me, move |tl, cx| tl.fold_group(&id, cx))));
                }
                if !t.lanes.is_empty() {
                    let id = t.id.clone();
                    let word = if self.takes_shown.contains(&t.id) { "Hide Takes" } else { "Show Takes" };
                    items.push(MenuItem::new(word, act(&me, move |tl, cx| tl.toggle_takes(&id, cx))));
                }
                // The selected tracks when this is one of them (Pro Tools commits the selection).
                let sel = doc.read(cx).selected_tracks();
                let ids: Vec<String> = if sel.len() > 1 && sel.contains(&t.id) { sel } else { vec![t.id.clone()] };
                let label = if ids.len() > 1 { format!("Commit {} Tracks", ids.len()) } else { "Commit Track".into() };
                // Paste Plug-in at the end of this track's chain (#930), greyed while no plug-in is copied.
                {
                    let (d2, id) = (doc.downgrade(), t.id.clone());
                    items.push(MenuItem::new("Paste Plug-in", act(&me, move |tl, cx| {
                        if let Some(Err(why)) = d2.update(cx, |d, cx| d.paste_fx(&id, None, cx)).ok() { tl.status(why); }
                    })).disabled(doc.read(cx).fx_copy.is_none()));
                }
                items.push(MenuItem::Divider);
                // Enabled even when it can't run: the click says why (no hover-only reasons).
                items.push(MenuItem::new(label, act(&me, move |tl, cx| tl.commit_tracks(ids.clone(), cx))));
                // The selected tracks (this one is) become a project of their own: the shell asks for a name.
                if project::edit::holds_clips(Some(&t)) {
                    let me2 = me.clone();
                    items.push(MenuItem::new("Save as New Project…", move |window: &mut Window, cx: &mut App| {
                        me2.update(cx, |t, cx| { t.ctx_menu = None; cx.notify(); }).ok();
                        window.dispatch_action(Box::new(crate::commands::SaveAsNewProject), cx);
                    }));
                }
                // Duplicate and Delete (the web's track menu, the guide's "right-click a header"): the selected tracks
                // when this is one of them, named with their count (Leo 2026-12-03, "why there is no delete track").
                let n = self.picked(&t.id, cx).len();
                let (d1, d2) = (t.id.clone(), t.id.clone());
                items.push(MenuItem::Divider);
                // Group Tracks for the selected tracks this one is among (#858), Ungroup Tracks on a group.
                if n > 1 && !t.vca {
                    items.push(keyed(MenuItem::new(format!("Group {n} Tracks"), act(&me, |tl, cx| tl.group_selected(cx))), "Group Tracks"));
                }
                if t.group {
                    let g = t.id.clone();
                    items.push(keyed(MenuItem::new("Ungroup Tracks", act(&me, move |tl, cx| {
                        if let Some(d) = tl.doc.clone() { d.update(cx, |d, cx| d.select_track(Some(g.clone()), cx)); }
                        tl.ungroup_selected(cx);
                    })), "Ungroup Tracks"));
                }
                if !t.group && !t.vca {
                    let word = if n > 1 { format!("Duplicate {n} Tracks") } else { "Duplicate Track".into() };
                    items.push(keyed(MenuItem::new(word, act(&me, move |tl, cx| tl.duplicate_tracks(&d1, cx))), "Duplicate Track"));
                }
                let word = if n > 1 { format!("Delete {n} Tracks") } else if t.group { "Delete Group and Its Tracks".into() } else { "Delete Track".into() };
                items.push(keyed(MenuItem::new(word, act(&me, move |tl, cx| tl.delete_tracks(&d2, cx))), "Delete Track"));
                items.push(MenuItem::Divider);
                // The Chat narrowed to this track, over the comment items (rec 4).
                let (me3, tid) = (me.clone(), t.id.clone());
                items.push(MenuItem::new(format!("Show Chat for {}", t.name), act(&me3, move |tl, cx| tl.chat_for(&tid, cx))));
                items.extend(comment("Add Comment to Track…", json!({ "k": "time", "s": 0, "e": null, "track": t.id, "piece": { "k": "track" } }), format!("On {}", t.name)));
                items
            }
        }
    }

    /// Paste Here: at the menu's place on its track (else the selected one).
    fn paste_here(&mut self, tick: f64, track: Option<String>, cx: &mut Context<Self>) {
        let rows = self.rows();
        let row = match track {
            // The menu's own track, gone since it opened (another person's or an agent's edit): nothing is pasted.
            Some(t) => match rows.iter().position(|x| *x == t) { Some(r) => r, None => { self.status("Paste: that track was removed"); return; } },
            None => self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()).and_then(|t| rows.iter().position(|x| *x == t)).unwrap_or(0),
        };
        let cb = self.clipboard.clone();
        if let Some(made) = self.write("Paste", cx, |e| cb.paste(e, &rows, tick, row)) {
            self.sel.replace(made);
            self.share_sel(cx);
        }
    }
    /// New Audio Track / New MIDI Track: after the selected track (else at the end), named as the page names them.
    pub(super) fn new_track(&mut self, midi: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (after, name) = { let d = doc.read(cx); (d.selected_track.clone(), project::edit::new_track_name(&d.song, midi)) };
        let id = self.write(if midi { "New MIDI Track" } else { "New Track" }, cx, |e| {
            if midi { e.add_midi_track(&name, None, after.as_deref()) } else { e.add_track(&name, None, after.as_deref()) }
        });
        if let Some(id) = id { doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
    }
    /// New Return Track (Cmd+Option+R, Session View's + Return): at most four returns.
    pub(crate) fn new_return(&mut self, cx: &mut Context<Self>) {
        if self.doc.as_ref().is_some_and(|d| d.read(cx).song.returns.len() >= project::edit::MAX_RETURNS) {
            return self.status(format!("A project has at most {} return tracks.", project::edit::MAX_RETURNS));
        }
        self.write("New Return Track", cx, |e| e.add_return(&project::edit::free_return_name(&e.song())));
    }
    fn select_track_clips(&mut self, id: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.data.project.tracks.iter().filter(|t| t.id == id).flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        self.sel.replace(ids);
        self.share_sel(cx);
        self.play_from = None;
        self.set_marks(None, None, cx);
    }
}

#[cfg(test)]
mod section_name_tests {
    use super::new_section_name;

    // EDT-SECT-4
    #[test]
    fn a_new_section_name_never_clashes() {
        assert_eq!(new_section_name([]), "Intro");
        assert_eq!(new_section_name(["Intro", "Verse"]), "Chorus");
        assert_eq!(new_section_name(["Intro", "Verse", "Chorus", "Verse 2", "Outro"]), "Bridge");
        assert_eq!(new_section_name(["Intro", "Verse", "Chorus", "Bridge", "Outro"]), "Section 1");
        assert_eq!(new_section_name(["Intro", "Verse", "Chorus", "Bridge", "Outro", "Section 1"]), "Section 2");
    }
}
