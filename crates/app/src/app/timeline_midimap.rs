//! MIDI Map Mode as Live's (Leo 2026-12-02, MP6 on the component lab, "i like this one"): Cmd+M (or Option+M, Audio ›
//! MIDI Map Mode, the MIDI menu's Map Mode button) turns it on, Cmd+M again or Esc turns it off. While it is on every
//! control that can be mapped is tinted (Play, Stop, Loop; a track's number, S, volume and pan; Main's volume; a
//! running plug-in's knobs), a click picks one (outlined), a knob, fader or button moved on a controller maps it, and the
//! control shows its mapping in small words ("1/CC 21"). The browser's place shows the Mapping Browser: Path, Name,
//! Ch, Control, Min, Max, a row per mapping; Delete removes the selected row, Min and Max are typed, Takeover and Knob
//! sit under the table, and the targets with no control on screen (Stop All Clips, the selected track's) are chips.
//! The MIDI menu (MIDI in the info bar) keeps the controllers, each with Use and Feedback. Map mode maps what the
//! arrangement shows: Tab into Session View leaves it.
//! The controllers come in through the app (`midi`); the logic is editor_core's midimap.rs and midimap_targets.rs.
//! Mappings are the person's own, kept in their config folder, never in the project.
use crate::kit::ScrollBar;
use super::timeline_float::small;
use super::Timeline;
use crate::panels::audio::{controllers, pop, tab_row, LiveOf};
use crate::kit::{theme, FieldEvent, Push, Select, TextField};
use crate::midimap_link::Marks;
use crate::mixer;
use editor_core::midimap::{self as mm, Handled, Host, KnobMode, Mapping, MidiMap, Store, TKind, Takeover};
use editor_core::midimap_targets::View;
use editor_core::mixer::values::{fmt_pan, fmt_vol, knob_to_send, pos_to_db};
use gpui::{AnyElement, Context, Entity, MouseButton, Window, div, prelude::*, px};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// The MIDI menu's width (the Audio menu's frame).
pub const MENU_W: f32 = crate::kit::theme::P_SHEET;

/// The map's state in the window.
#[derive(Default)]
pub struct MapUi {
    pub(super) map: MidiMap,
    store: Store,
    /// The project the map holds the mappings of (its path), `loaded` once the person's file was read.
    project: String,
    loaded: bool,
    /// The app must be told which controls are mapped (they aren't played).
    filter_dirty: bool,
    /// A `sel:` target keeps the track it began on until its move is committed.
    moving: HashMap<String, String>,
    /// Global mappings a control of this project's own shadows (kept in the file as they are).
    shadowed: Vec<Mapping>,
    /// The MIDI menu is open.
    pub(super) menu: bool,
    /// The app's status the menu last drew (it redraws when the status moved).
    menu_stamp: u64,
    /// The ports whose activity dot is lit (sent something just now).
    pub(crate) lit: Vec<String>,
    /// Counts openings: a status poller from an earlier one stops (one poller per open menu).
    menu_gen: u64,
    /// The Mapping Browser's selected row: a mapping's id.
    pub(super) row: Option<String>,
    /// Min or Max being typed: the mapping, Max (true) or Min, and its field.
    typing: Option<(String, bool, Entity<TextField>)>,
    /// What the controls show in Map mode, as last published (midimap_link::Marks).
    pub(super) marks: Rc<Marks>,
    /// Each target a controller moves: when its flash began and its newest message (motion rec 11).
    hits: HashMap<String, (std::time::Instant, std::time::Instant)>,
    /// A status set by shots (pictures have no Togeda app).
    #[cfg(feature = "shots")]
    pub(crate) shown_status: Option<crate::audio::AudioStatus>,
}

/// A mappable control drawn by the GPUI tree in Map mode (Live's): tinted in the accent, outlined while picked, and once
/// mapped its words ("1/N 36") over it on a solid ground, so the control under them never shows through.
pub(crate) fn mark_tint<E: Styled + ParentElement + FluentBuilder>(e: E, picked: bool, lit: bool, text: Option<&str>) -> E {
    e.bg(theme::c(if picked || lit { theme::ACCENT_STRONG } else { theme::ACCENT_PICK }))
        .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
        .when_some(text.map(str::to_string), |d, t| d.child(div().absolute().inset_0().rounded(px(theme::R1)).bg(theme::c(theme::FILL_3_SOLID))
            .child(div().size_full().flex().items_center().justify_center().rounded(px(theme::R1)).bg(theme::c(if picked || lit { theme::ACCENT_STRONG } else { theme::ACCENT_PICK }))
                .text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG)).whitespace_nowrap().child(t))))
}

/// A controller's message for `key` at `now`: true when it begins a touch (none for a pulse), which flashes. Touches
/// that ended go.
fn touch(hits: &mut HashMap<String, (std::time::Instant, std::time::Instant)>, key: String, now: std::time::Instant) -> bool {
    hits.retain(|_, (_, last)| now.saturating_duration_since(*last) < theme::M_PULSE);
    match hits.get_mut(&key) {
        Some((_, last)) => { *last = now; false }
        None => { hits.insert(key, (now, now)); true }
    }
}

/// What a controller's move did, to be applied to the window.
type Effect = (String, f64, bool);

/// The map's host for one frame: reads through [`View`], and collects what to move (values set this frame are read
/// back at once, so two messages in a frame see each other).
struct Hs<'a> {
    v: View<'a>,
    over: HashMap<String, f64>,
    fx: Vec<Effect>,
    moving: &'a mut HashMap<String, String>,
    can_edit: bool,
}
impl Host for Hs<'_> {
    fn kind(&self, k: &str) -> Option<TKind> { self.v.kind(k) }
    fn get(&self, k: &str) -> f64 {
        let Some(c) = self.moving.get(k).cloned().or_else(|| self.v.resolve(k)) else { return 0.0 };
        self.over.get(&c).copied().unwrap_or_else(|| self.v.get(&c))
    }
    fn set(&mut self, k: &str, val: f64, commit: bool) {
        let c = if commit { self.moving.remove(k).or_else(|| self.v.resolve(k)) } else { Some(self.moving.entry(k.to_string()).or_insert_with(|| self.v.resolve(k).unwrap_or_default()).clone()) };
        let Some(c) = c.filter(|c| !c.is_empty()) else { return };
        self.over.insert(c.clone(), val);
        self.fx.push((c, val, commit));
    }
    fn can_edit(&self) -> bool { self.can_edit }
}

impl Timeline {
    /// A read-only view of the project for naming and reading targets.
    fn midi_view<'a>(&self, song: &'a project::Song, live: &'a HashMap<String, f64>, solo: &'a BTreeSet<String>, sel: Option<&'a str>, param: &'a dyn Fn(&str, &str, &str) -> Option<f64>) -> View<'a> {
        View { song, live, solo, selected: sel, playing: self.want_playing, looping: self.looped.on, param }
    }

    /// MIDI in the info bar: the MIDI menu (its controllers), or closes it.
    pub fn midi_menu_toggle(&mut self, cx: &mut Context<Self>) {
        if self.midimap.menu { self.midi_menu_close(cx) } else { self.midi_menu_show(cx) }
    }
    pub fn midi_menu_show(&mut self, cx: &mut Context<Self>) {
        if !self.midimap.menu {
            self.midimap.menu = true;
            // The app's answers land in the connection's status: look at it a few times a second while the menu is open.
            self.midimap.menu_gen += 1;
            let opening = self.midimap.menu_gen;
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let open = this.update(cx, |t, cx| {
                    if !t.midimap.menu || t.midimap.menu_gen != opening { return false; }
                    let stamp = t.live().map(|l| l.audio().stamp).unwrap_or(0);
                    if stamp != t.midimap.menu_stamp { t.midimap.menu_stamp = stamp; cx.notify(); }
                    let lit = t.live().map(|l| l.midi.lock().unwrap().lit()).unwrap_or_default();
                    if lit != t.midimap.lit { t.midimap.lit = lit; cx.notify(); }
                    true
                });
                if !matches!(open, Ok(true)) { break; }
            }).detach();
        }
        cx.notify();
    }
    pub fn midi_menu_close(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.midimap.menu) { return; }
        cx.notify();
    }
    pub fn midi_menu_open(&self) -> bool { self.midimap.menu }
    /// MIDI Map Mode is on.
    pub fn midi_map_on(&self) -> bool { self.midimap.map.on }
    /// The control picked in Map mode (a target key), waiting for a controller.
    pub fn midi_map_picked(&self) -> Option<&str> { self.midimap.map.learning.as_deref() }
    pub fn midi_map_count(&self) -> usize { self.midimap.map.mappings.len() }

    /// Cmd+M: Map mode on or off. On closes the MIDI menu (nothing floats over the controls).
    pub fn midi_map_toggle(&mut self, cx: &mut Context<Self>) {
        let on = !self.midimap.map.on;
        if on { self.midi_menu_close(cx); }
        self.midi_map_set(on, cx);
    }

    /// Map mode on or off.
    pub fn midi_map_set(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on { self.midi_map_flush(cx); }
        self.midimap.map.set_on(on);
        self.midimap.typing = None;
        if !on { self.midimap.row = None; }
        self.midimap.filter_dirty = true;
        // The app's filter follows at once: Session View shows no timeline frame to send it.
        if let Some(l) = self.live() { l.midi.lock().unwrap().set_mapped(self.midimap.map.sources(), on); self.midimap.filter_dirty = false; }
        crate::midimap_link::set_on(on);
        crate::info::midi_map(cx, on);
        self.midi_marks(cx);
        self.status(if on { "MIDI Map Mode: click a control, then move a knob, fader or button on your controller" } else { "MIDI Map Mode off" });
        cx.notify();
    }

    /// A click on a mappable control in Map mode picks it (again: lets go of it). False while Map mode is off, so the
    /// control does what it always does.
    pub(crate) fn midi_map_pick(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.midimap.map.on { return false; }
        let Some(doc) = self.doc.clone() else { return true };
        let (song, live, solo) = (doc.read(cx).song.clone(), HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let ok = self.midi_view(&song, &live, &solo, None, &none).kind(key).is_some();
        self.midimap.map.learning = if !ok || self.midimap.map.learning.as_deref() == Some(key) { None } else { Some(key.to_string()) };
        // Its mapping's row is selected in the Mapping Browser (Live).
        if let Some(m) = self.midimap.map.for_target(key) { self.midimap.row = Some(m.id.clone()); }
        self.midi_marks(cx);
        cx.notify();
        true
    }

    /// What the controls show (midimap_link::Marks), published for the views that draw them when it changed or another
    /// tab published last.
    fn midi_marks(&mut self, cx: &mut Context<Self>) {
        let now = Marks {
            on: self.midimap.map.on,
            picked: self.midimap.map.learning.clone(),
            texts: self.midimap.map.mappings.iter().map(|m| (m.target.clone(), mm::on_control(&m.src))).collect(),
            lit: self.midimap.hits.iter().filter(|(_, (t, _))| t.elapsed() < theme::M_FAST).map(|(k, _)| k.clone()).collect(),
            owner: Some(cx.entity_id()),
        };
        if *self.midimap.marks != now || cx.try_global::<Marks>() != Some(&now) {
            self.midimap.marks = Rc::new(now.clone());
            cx.set_global(now);
        }
    }

    /// Motion rec 11: in Map mode, a control flashes the strong accent for M_FAST when a controller starts moving it,
    /// once a touch (Leo 2026-12-05, "11 can be spammy"): messages that keep coming while it turns don't flash it
    /// again; a pause of pulse makes the next move a new touch. Reduce Motion keeps it: it is a light, not a move.
    pub(in crate::app) fn midi_hit(&mut self, keys: impl Iterator<Item = String>, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let mut began = false;
        for k in keys { began |= touch(&mut self.midimap.hits, k, now); }
        if !began { return; }
        self.midi_marks(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::M_FAST + std::time::Duration::from_millis(5)).await;
            let _ = this.update(cx, |t, cx| { t.midi_marks(cx); cx.notify(); });
        }).detach();
    }

    fn midi_map_flush(&mut self, cx: &mut Context<Self>) {
        let fx = self.midi_run(cx, |map, h| map.flush(h));
        for (k, v, c) in fx { self.midi_effect(&k, v, c, cx); }
    }

    /// Runs `f` on the map with a host over the project now; what it moved comes back.
    fn midi_run(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MidiMap, &mut Hs)) -> Vec<Effect> {
        let Some(doc) = self.doc.clone() else { return vec![] };
        let (song, sel) = { let d = doc.read(cx); (d.song.clone(), d.selected_track.clone()) };
        let (live, solo) = { let m = self.mix.read(cx); (m.live.clone(), m.solo.clone()) };
        let plug = self.live().map(|l| l.plug_params.clone());
        let pv = move |t: &str, s: &str, id: &str| plug.as_ref().and_then(|p| p.lock().unwrap().list(t, s).and_then(|l| l.iter().find(|x| x.id == id).map(|x| x.v)));
        let view = self.midi_view(&song, &live, &solo, sel.as_deref(), &pv);
        let mut h = Hs { v: view, over: HashMap::new(), fx: vec![], moving: &mut self.midimap.moving, can_edit: true };
        f(&mut self.midimap.map, &mut h);
        h.fx
    }

    /// Every frame: the person's mappings for this project, what a click armed, what the controllers sent, and moves
    /// waiting for their commit.
    pub(super) fn midi_map_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        if !self.midimap.loaded { self.midimap.loaded = true; self.midimap.store = Store::load(); self.midimap.project.clear(); }
        let path = doc.read(cx).edit.path.display().to_string();
        if self.midimap.project != path {
            let on = self.midimap.map.on;
            self.midimap.project = path;
            let (shown, shadowed) = self.midimap.store.split_for_project(&self.midimap.project);
            self.midimap.map = MidiMap::new(shown);
            self.midimap.shadowed = shadowed;
            self.midimap.map.on = on;
            self.midimap.moving.clear();
            self.midimap.filter_dirty = true;
            self.midi_marks(cx);
        }
        crate::midimap_link::set_on(self.midimap.map.on); // only the tab in front draws: its mode is the one the controls see
        // The marks the controls draw are this tab's (another tab in front published its own).
        if cx.try_global::<Marks>().and_then(|m| m.owner) != Some(cx.entity_id()) { self.midi_marks(cx); }
        if let Some(key) = self.midimap.map.on.then(crate::midimap_link::take).flatten() {
            if self.midimap.map.learning.as_deref() != Some(key.as_str()) { self.midi_map_pick(&key, cx); }
        }
        let Some(l) = self.live() else { return };
        if self.midimap.filter_dirty {
            self.midimap.filter_dirty = false;
            l.midi.lock().unwrap().set_mapped(self.midimap.map.sources(), self.midimap.map.on);
        }
        let msgs = l.midi.lock().unwrap().take_pending();
        // A controller with a file plays its own layout (timeline_surface.rs), unless Map mode is learning from it.
        let (mine, msgs): (Vec<_>, Vec<_>) = if self.midimap.map.on { (vec![], msgs) } else { msgs.into_iter().partition(|(p, _)| self.surface.takes(p)) };
        self.surface_frame(mine, window, cx);
        let now = editor_core::midi::now_ms();
        let mut changed = false;
        let mut learned = false;
        for (port, d) in msgs {
            let mut got = Handled::Played;
            // Each message's moves are applied before the next is read, so three Rel2c steps in a frame add up.
            let eff = self.midi_run(cx, |map, h| { got = map.message(&port, &d, now, h); });
            for (k, v, c) in &eff { self.midi_effect(k, *v, *c, cx); }
            changed |= !eff.is_empty();
            if self.midimap.map.on { self.midi_hit(eff.iter().map(|e| e.0.clone()), cx); }
            learned |= got == Handled::Learned;
        }
        let fx = self.midi_run(cx, |map, h| map.tick(now, h));
        changed |= !fx.is_empty();
        for (k, v, c) in fx { self.midi_effect(&k, v, c, cx); }
        if learned {
            // The new mapping's row is selected in the Mapping Browser.
            self.midimap.row = self.midimap.map.learning.as_deref().and_then(|k| self.midimap.map.for_target(k)).map(|m| m.id.clone());
            self.midi_map_changed(cx);
        }
        if changed { mixer::flush_auto(&self.mix, &doc, cx); }
        if self.midimap.map.settling() { window.request_animation_frame(); }
    }

    /// Every controller move waiting for its commit is written now (the project closes or lets go of the engine).
    pub(super) fn midi_settle_now(&mut self, cx: &mut Context<Self>) {
        if !self.midimap.map.settling() { return; }
        let Some(doc) = self.doc.clone() else { return };
        let fx = self.midi_run(cx, |map, h| map.flush(h));
        let changed = !fx.is_empty();
        for (k, v, c) in fx { self.midi_effect(&k, v, c, cx); }
        if changed { mixer::flush_auto(&self.mix, &doc, cx); }
    }

    /// The mappings changed (learned, deleted, edited): kept for the person, and the app told which controls they use.
    fn midi_map_changed(&mut self, cx: &mut Context<Self>) {
        self.midimap.filter_dirty = true;
        // The app's filter follows at once, not a frame later, so a press right after a change is not played by mistake.
        if let Some(l) = self.live() { l.midi.lock().unwrap().set_mapped(self.midimap.map.sources(), self.midimap.map.on); self.midimap.filter_dirty = false; }
        let key = self.midimap.project.clone();
        let all = self.midimap.map.mappings.clone();
        self.midimap.store.put(&key, &all, &self.midimap.shadowed);
        self.midimap.store.save();
        self.midi_marks(cx);
        cx.notify();
    }

    /// A controller moved a target: the same as the mouse on it (a move is live until it is let go, then one step).
    pub(super) fn midi_effect(&mut self, key: &str, v: f64, commit: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let mut p = key.splitn(4, ':');
        let (k, a, b, c) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
        match k {
            "vol" | "pan" | "send" => {
                let (live_key, shown) = match k {
                    "vol" => (a.to_string(), pos_to_db(v)),
                    "pan" => (format!("pan:{a}"), ((v * 2.0 - 1.0) * 100.0).round() / 100.0),
                    _ => (format!("send:{a}:{b}"), knob_to_send(v)),
                };
                if !commit {
                    self.mix.update(cx, |m, cx| m.set_live(&live_key, Some(shown), cx));
                    if k != "send" { self.mix.update(cx, |m, _| m.auto_drag(&song, &live_key, shown)); } // Touch or Latch records it
                    self.status(match k { "vol" => format!("Volume: {} dB", fmt_vol(shown)), "pan" => format!("Pan: {}", fmt_pan(shown)), _ => "Send".into() });
                    return;
                }
                let rec = self.mix.update(cx, |m, _| m.auto_drop(&song, &live_key));
                let hold = rec == Some(crate::lanes::record::AutoMode::Latch); // Latch holds the value until Stop
                let live_v = self.mix.read(cx).live.get(&live_key).copied().unwrap_or(shown);
                // Written before the live value goes, so the control never shows the old value in between.
                if rec.is_none() {
                    match k {
                        "vol" => mixer::write_volumes(&doc, &[(a.to_string(), live_v)], &mut **cx),
                        "pan" => mixer::write_pan(&doc, a, live_v, &mut **cx),
                        _ => {
                            let pre = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == a).and_then(|t| t.sends.get(b)).is_some_and(|s| s.1);
                            mixer::write_send(&doc, a, b, live_v, pre, &mut **cx);
                        }
                    }
                }
                self.mix.update(cx, |m, cx| if !hold { m.set_live(&live_key, None, cx) });
            }
            "mute" => if let Some(t) = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == a) { mixer::write_mute(&doc, &[a.to_string()], !t.mute, &mut **cx); },
            "solo" => { self.mix.update(cx, |m, cx| m.toggle_solo(a, None, cx)); }
            "param" => {
                let (track, slot, id) = (a.to_string(), b.to_string(), c.to_string());
                if let Some(live) = self.live() {
                    let i = live.plug_params.lock().unwrap().list(&track, &slot).and_then(|l| l.iter().find(|x| x.id == id).map(|x| x.i));
                    if let Some(i) = i { live.plug_params.lock().unwrap().set(&track, &slot, i, v); }
                    let _ = live.client.send(&applink::msg::ClientMsg::Set { track: track.clone(), key: slot.clone(), i: None, id: Some(id.clone()), v });
                }
                if !commit {
                    self.mix.update(cx, |m, _| m.auto_fx_drag(&song, &track, &slot, &id, v));
                    return;
                }
                let rec = self.mix.update(cx, |m, _| m.auto_fx_drop(&song, &track, &slot, &id));
                if rec.is_none() { doc.update(cx, |d, cx| d.write("MIDI controller", cx, |e| e.set_fx_param(&track, &slot, &id, v, true))); }
            }
            "play" => if !self.want_playing { self.toggle_play(); },
            "stop" => if self.midi_rec.is_some() || self.rec.is_some() { self.play_stop(cx); } else if self.want_playing { self.toggle_play(); },
            "loop" => { let l = self.looped.toggle(self.position(), super::BEATS_PER_BAR); self.set_loop(l, true, cx); }
            "stopall" => { self.mix.update(cx, |m, cx| m.stop_all(&song, cx)); }
            "scene" => { self.mix.update(cx, |m, cx| m.launch_scene(&song, a, cx)); }
            "clip" => { self.mix.update(cx, |m, cx| m.launch(&song, a, b, cx)); }
            "sel" => {
                let ids: Vec<String> = song.tracks.iter().chain(song.returns.iter()).map(|t| t.id.clone()).collect();
                let at = doc.read(cx).selected_track.as_ref().and_then(|s| ids.iter().position(|x| x == s));
                let next = match (a, at) { ("next", Some(i)) => i + 1, ("prev", Some(i)) => i.saturating_sub(1), ("next", None) => 0, _ => 0 };
                if let Some(id) = ids.get(next.min(ids.len().saturating_sub(1))).cloned() { doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
            }
            _ => {}
        }
    }

    /// Map mode with these mappings, `row` selected and `pick` picked, for pictures: shown only, never saved (the
    /// person's file is left as it is).
    #[cfg(feature = "shots")]
    pub(crate) fn midi_map_shown(&mut self, mappings: Vec<Mapping>, row: &str, pick: &str, cx: &mut Context<Self>) {
        if let Some(d) = &self.doc { self.midimap.project = d.read(cx).edit.path.display().to_string(); }
        self.midimap.loaded = true;
        self.midi_map_set(true, cx);
        self.midimap.map.mappings = mappings;
        self.midimap.row = Some(row.to_string());
        self.midi_map_pick(pick, cx);
    }

    // ---------- the MIDI menu ----------

    /// The MIDI menu (Shell floats it over the info bar's right end, where the Audio menu opens): the controllers, and
    /// Map Mode, which turns MIDI Map Mode on (the menu's Map tab went, Leo 2026-12-02 MP6).
    pub fn midi_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.midimap.menu { return None; }
        let head = div().flex().items_center().justify_between()
            .child(tab_row("midi-tab", &[(0u8, "Controllers")], 0, |_, _, _| {}))
            .child(Push::new("midi-map-mode", "Map Mode").small()
                .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::commands::MidiMapMode), cx)));
        let page = self.midi_controllers(cx);
        Some(pop("midi-menu", "MIDI", MENU_W).occlude().child(head).child(div().id("midi-page").flex_1().min_h_0().overflow_y_scroll().child(page).scroll_bar("midi-page")).into_any_element())
    }

    /// Controllers: each with Use (its knobs, keys and buttons come in) and Feedback (its lights and motor faders follow).
    fn midi_controllers(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let of: LiveOf = std::rc::Rc::new(move |cx: &gpui::App| me.upgrade().and_then(|t| t.read(cx).live()));
        let (st, has) = self.midi_status();
        div().flex().flex_col().gap(theme::sp(3.))
            .child(controllers(&st, has, &of, &self.midimap.lit))
            .child(small("Use: notes play the armed MIDI track and mapped controls move. Feedback: lights and motor faders follow. Map Mode (Cmd+M): map them.", theme::FG_3))
    }

    /// The app's status (ports) and whether the app is there.
    fn midi_status(&self) -> (crate::audio::AudioStatus, bool) {
        #[cfg(feature = "shots")]
        if let Some(s) = &self.midimap.shown_status { return (s.clone(), true); }
        let live = self.live();
        (live.as_ref().map(|l| l.audio()).unwrap_or_default(), live.is_some())
    }

    // ---------- the Mapping Browser ----------

    /// The Mapping Browser, in the browser's place while Map mode is on (Live's): what to do now, the table, the selected
    /// row's Takeover and Knob, and chips for the targets with no control on screen.
    pub fn mapping_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc.clone() else { return div().into_any_element() };
        let (song, sel) = { let d = doc.read(cx); (d.song.clone(), d.selected_track.clone()) };
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let view = self.midi_view(&song, &live, &solo, sel.as_deref(), &none);
        let (st, has) = self.midi_status();
        let learning = self.midimap.map.learning.clone();
        let status = match &learning {
            Some(k) => format!("Move a knob, fader or button for {}.", view.label(k).unwrap_or_else(|| k.clone())),
            None if !has => crate::panels::audio::needs_engine("Controllers"),
            None if !st.midi_ins.iter().any(|p| p.open) => "No MIDI controller found.".to_string(),
            None => "Click a control, then move one on your controller.".to_string(),
        };
        let list = self.midimap.map.mappings.clone();
        let row_sel = self.midimap.row.clone().filter(|r| list.iter().any(|m| &m.id == r));
        let last = self.midimap.map.last_hit.clone();
        let cols = |cells: [AnyElement; 6], head: bool| {
            let [p, n, ch, ctl, lo, hi] = cells;
            div().flex().items_start().gap(theme::sp(1.)).px(theme::sp(1.)).py(theme::sp(0.5)).min_h(px(theme::H_CTL_SM))
                .text_size(px(theme::T_XS)).text_color(theme::c(if head { theme::FG_3 } else { theme::FG }))
                .child(div().flex_1().min_w_0().child(p)).child(div().flex_1().min_w_0().child(n))
                .child(div().w(theme::sp(4.)).flex_none().child(ch)).child(div().w(theme::sp(12.)).flex_none().child(ctl))
                .child(div().w(theme::sp(8.)).flex_none().child(lo)).child(div().w(theme::sp(8.)).flex_none().child(hi))
        };
        let word = |s: &str| div().child(s.to_string()).into_any_element();
        let mut table = div().id("mapping-browser-rows").flex().flex_col()
            .child(cols([word("Path"), word("Name"), word("Ch"), word("Control"), word("Min"), word("Max")], true).border_b_1().border_color(crate::kit::line::clear()).relative().child(crate::kit::line::edge(crate::kit::line::Side::Bottom)));
        if list.is_empty() { table = table.child(div().px(theme::sp(1.)).py(theme::sp(1.)).child(small("No mappings yet.", theme::FG_3))); }
        for m in &list {
            let picked = row_sel.as_deref() == Some(m.id.as_str());
            let (path, name) = view.path_name(&m.target).unwrap_or_else(|| ("Gone".into(), "Not in this project".into()));
            let cont = view.kind(&m.target) == Some(TKind::Cont);
            let end = |max: bool| -> AnyElement {
                let typing = self.midimap.typing.as_ref().filter(|(id, mx, _)| id == &m.id && *mx == max).map(|t| t.2.clone());
                if let Some(f) = typing { return div().child(f).into_any_element(); }
                let text = if cont { view.end_text(&m.target, if max { m.max } else { m.min }) } else { String::new() };
                let (id, key) = (m.id.clone(), m.target.clone());
                div().id(gpui::SharedString::from(format!("mm-{}-{}", if max { "max" } else { "min" }, m.id))).min_h(px(theme::H_CTL_XS)).cursor_text().child(text)
                    // A click selects the row; a double-click types (kit::types_on).
                    .when(cont, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |t, ev: &gpui::MouseDownEvent, window, cx| { if !crate::kit::types_on(ev.click_count) { return; } cx.stop_propagation(); t.midi_type_end(&id, &key, max, window, cx); })))
                    .into_any_element()
            };
            let (lo, hi) = (end(false), end(true));
            let id = m.id.clone();
            let row = cols([word(&path), word(&name), word(&(m.src.ch + 1).to_string()), word(&mm::control_col(&m.src)), lo, hi], false)
                .id(gpui::SharedString::from(format!("mm-row-{}", m.id))).rounded(px(theme::R1))
                .when(picked, |d| d.bg(theme::c(theme::ACCENT_PICK)))
                .when(!picked && last.as_deref() == Some(m.id.as_str()), |d| d.bg(theme::c(theme::FILL_2)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, window, cx| {
                    t.midimap.row = Some(id.clone());
                    t.midimap.typing = None;
                    window.focus(&t.focus, cx); // Delete removes it
                    cx.notify();
                }));
            table = table.child(row);
        }
        let details = row_sel.as_ref().and_then(|r| list.iter().find(|m| &m.id == r)).map(|m| self.midi_row_details(m, &view, cx));
        // The targets with no control on the screen.
        let mk = self.midimap.marks.clone();
        let chip = |key: String, label: String, cx: &mut Context<Self>| {
            let (picked, text) = mk.of(&key).unwrap_or((false, None));
            let k2 = key.clone();
            mark_tint(div().id(gpui::SharedString::from(format!("mm-chip-{key}"))).relative().flex_none().px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center()
                .rounded(px(theme::R1)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(label), picked, mk.lit(&key), text)
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, _, cx| { t.midi_map_pick(&k2, cx); }))
        };
        let wrap = || div().flex().flex_wrap().gap(theme::sp(1.));
        let mut session = wrap();
        for (k, w) in [("stopall", "Stop All Clips"), ("sel:prev", "Previous Track"), ("sel:next", "Next Track")] { session = session.child(chip(k.into(), w.into(), cx)); }
        let mut selected = wrap();
        for (k, w) in [("sel:vol", "Volume"), ("sel:pan", "Pan"), ("sel:mute", "Mute"), ("sel:solo", "Solo")] { selected = selected.child(chip(k.into(), w.into(), cx)); }
        for i in 0..song.returns.len().min(4) { selected = selected.child(chip(format!("sel:send:{i}"), format!("Send {}", editor_core::mixer::values::return_letter(i)), cx)); }
        let mut sends = None;
        if let Some(t) = sel.as_ref().and_then(|s| song.tracks.iter().chain(song.returns.iter()).find(|t| &t.id == s)).filter(|_| !song.returns.is_empty()) {
            let mut w = wrap();
            for (i, r) in song.returns.iter().enumerate().take(4) { if r.id != t.id { w = w.child(chip(format!("send:{}:{}", t.id, r.id), format!("Send {}", editor_core::mixer::values::return_letter(i)), cx)); } }
            sends = Some((format!("{}'s sends", t.name), w));
        }
        let section = |t: String| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(t);
        div().id("mapping-browser").size_full().flex().flex_col().gap(theme::sp(3.)).p(theme::sp(2.)).overflow_y_scroll().bg(theme::c(theme::PAGE))
            .child(div().flex().flex_col().gap(theme::sp(1.))
                .child(div().font_weight(gpui::FontWeight::NORMAL).child("Mapping Browser"))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if learning.is_some() { theme::FG } else { theme::FG_2 })).child(status)))
            .child(table)
            .children(details)
            .child(div().flex().flex_col().gap(theme::sp(1.)).child(section("Session and tracks".into())).child(session))
            .child(div().flex().flex_col().gap(theme::sp(1.)).child(section("Selected track".into())).child(selected))
            .children(sends.map(|(t, w)| div().flex().flex_col().gap(theme::sp(1.)).child(section(t)).child(w)))
            .child(small("Cmd+M or Esc ends Map mode.", theme::FG_3))
            .scroll_bar("mapping-browser").into_any_element()
    }

    /// The selected row's settings under the table: Takeover and Knob for a knob or fader, and Delete.
    fn midi_row_details(&self, m: &mm::Mapping, view: &View, cx: &mut Context<Self>) -> gpui::Div {
        let cont = view.kind(&m.target) == Some(TKind::Cont);
        let me = cx.entity().downgrade();
        let id = m.id.clone();
        let mut r = div().flex().flex_wrap().items_center().gap(theme::sp(1.5))
            .child(small(format!("{} · {}{}", m.src.port, mm::src_text(&m.src, false), if mm::is_global(&m.target) { " · all projects" } else { "" }), theme::FG_2).w_full());
        if cont {
            let (me2, id2, me3, id3) = (me.clone(), id.clone(), me.clone(), id.clone());
            let mut tk = Select::new(format!("mm-tk-{id}"), m.takeover.id()).width(92.);
            for t in mm::TAKEOVERS { tk = tk.option(t.id(), t.label()); }
            r = r.child(small("Takeover", theme::FG_2))
                .child(tk.on_change(move |v, _, cx| { let (t, id) = (Takeover::from(v).unwrap_or(Takeover::Pickup), id2.clone()); me2.update(cx, |s, cx| { s.midimap.map.update(&id, |m| m.takeover = t); s.midi_map_changed(cx); }).ok(); }));
            if m.src.kind == mm::Kind::Cc && !m.src.hi {
                let mut kn = Select::new(format!("mm-kn-{id}"), m.knob.id()).width(220.);
                for k in mm::KNOB_MODES { kn = kn.option(k.id(), k.label()); }
                r = r.child(small("Knob", theme::FG_2))
                    .child(kn.on_change(move |v, _, cx| { let (k, id) = (KnobMode::from(v).unwrap_or(KnobMode::Auto), id3.clone()); me3.update(cx, |s, cx| { s.midimap.map.update(&id, |m| m.knob = k); s.midi_map_changed(cx); }).ok(); }));
            }
        }
        r.child(Push::new(format!("mm-del-{id}"), "Delete").small().on_click(move |_, _, cx| {
            let id = id.clone();
            me.update(cx, |t, cx| { t.midi_map_delete(&id, cx); }).ok();
        }))
    }

    /// Removes a mapping (the Mapping Browser's Delete).
    pub(super) fn midi_map_delete(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.midimap.map.remove(id) { return false; }
        if self.midimap.row.as_deref() == Some(id) { self.midimap.row = None; }
        self.midimap.typing = None;
        self.midi_map_changed(cx);
        self.status("Mapping deleted");
        true
    }

    /// Delete in Map mode: the Mapping Browser's selected row goes. False when no row is selected.
    pub(super) fn midi_map_delete_row(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.midimap.map.on { return false; }
        let Some(id) = self.midimap.row.clone() else { return false };
        self.midi_map_delete(&id, cx)
    }

    /// A double-click on a row's Min or Max: a field in its place, the value selected, typed in the target's own words.
    fn midi_type_end(&mut self, id: &str, key: &str, max: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(m) = self.midimap.map.mappings.iter().find(|m| m.id == id).cloned() else { return };
        let song = doc.read(cx).song.clone();
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let now = self.midi_view(&song, &live, &solo, None, &none).end_text(key, if max { m.max } else { m.min });
        let f = cx.new(|cx| { let mut f = TextField::new(if max { "Max" } else { "Min" }, cx); f.digits = true; f.inline(theme::T_XS, theme::H_CTL_XS); f.set_text(now, cx); f.select_whole(cx); f });
        let (id2, key2) = (id.to_string(), key.to_string());
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    if let Some(doc) = this.doc.clone() {
                        let song = doc.read(cx).song.clone();
                        let (live, solo) = (HashMap::new(), BTreeSet::new());
                        let none = |_: &str, _: &str, _: &str| None;
                        let v = this.midi_view(&song, &live, &solo, None, &none).parse_end(&key2, s);
                        match v {
                            Some(v) => { this.midimap.map.update(&id2, |m| if max { m.max = v } else { m.min = v }); this.midi_map_changed(cx); }
                            None => this.status(format!("{} wasn't understood", s.trim())),
                        }
                    }
                    this.midimap.typing = None;
                }
                FieldEvent::Cancel => this.midimap.typing = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.midimap.row = Some(id.to_string());
        self.midimap.typing = Some((id.to_string(), max, f));
        cx.notify();
    }

    /// Esc: Map mode ends (Min or Max being typed is let go of first), else the MIDI menu closes.
    pub(super) fn midi_map_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.midimap.typing.take().is_some() { cx.notify(); return true; }
        if self.midimap.map.on { self.midi_map_set(false, cx); return true; }
        if self.midimap.menu { self.midi_menu_close(cx); return true; }
        false
    }
}

#[cfg(test)]
mod touch_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_turning_knob_flashes_once_and_again_after_a_pause() {
        let mut hits = HashMap::new();
        let t0 = std::time::Instant::now();
        assert!(touch(&mut hits, "vol:a".into(), t0), "the first message flashes");
        for i in 1..50 { assert!(!touch(&mut hits, "vol:a".into(), t0 + Duration::from_millis(i * 20)), "still turning: no flash"); }
        assert!(touch(&mut hits, "vol:b".into(), t0 + Duration::from_millis(1000)), "another control flashes on its own");
        let after = t0 + Duration::from_millis(980) + theme::M_PULSE + Duration::from_millis(10);
        assert!(touch(&mut hits, "vol:a".into(), after), "a pause makes a new touch");
    }
}
