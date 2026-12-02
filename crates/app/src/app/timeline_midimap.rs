//! The MIDI menu (Leo 2026-12-02, "midi and audio menu do same style"): MIDI in the info bar opens it over the bar's
//! right end, framed and tabbed as the Audio menu. Controllers: each controller with Use and Feedback. Map: MIDI Map
//! mode (web ui/MidiMap.tsx, main.tsx midiTarget; Leo 2026-10-28, as Live's), also Audio › MIDI Map (Option+M); the
//! menu stays open while you click the controls behind it, and closing it ends the mode. Click a control (a fader, pan, Mute or Solo in Session View, a plug-in's
//! knob, or a button in the panel's own list), then move a knob, fader or button on the controller, and it's mapped.
//! The panel lists the mappings in full words with their MIDI, Min and Max, takeover and knob type, and deletes them.
//! The controllers come in through the app (`midi`); the logic is editor_core's midimap.rs and midimap_targets.rs.
//! Mappings are the person's own, kept in their config folder, never in the project.
use super::timeline_float::small;
use super::Timeline;
use crate::panels::audio::{controllers, pop, tab_row, LiveOf};
use crate::kit::{theme, Push, Select, Tone};
use crate::mixer;
use editor_core::midimap::{self as mm, Handled, Host, KnobMode, Mapping, MidiMap, Store, TKind, Takeover};
use editor_core::midimap_targets::View;
use editor_core::mixer::values::{fmt_pan, fmt_vol, knob_to_send, pos_to_db};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use std::collections::{BTreeSet, HashMap};

/// The MIDI menu's width: a mapping's row needs Min, Max, Takeover and Knob side by side.
pub const MENU_W: f32 = 420.0;

/// The MIDI menu's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MidiTab { #[default] Controllers, Map }
impl MidiTab {
    pub const ALL: [(MidiTab, &'static str); 2] = [(MidiTab::Controllers, "Controllers"), (MidiTab::Map, "Map")];
    pub fn name(self) -> &'static str { if self == MidiTab::Map { "Map" } else { "Controllers" } }
}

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
    /// The track the panel's Volume, Pan, Mute and Solo buttons are for.
    pick: Option<String>,
    /// The MIDI menu while it is open, on this tab; `tab` is the one it opens on next.
    pub(super) menu: Option<MidiTab>,
    tab: MidiTab,
    /// The app's status the menu last drew (it redraws when the status moved).
    menu_stamp: u64,
    /// The ports whose activity dot is lit (sent something just now).
    pub(crate) lit: Vec<String>,
    /// Counts openings: a status poller from an earlier one stops (one poller per open menu).
    menu_gen: u64,
    /// A status set by shots (pictures have no Togeda app).
    #[cfg(feature = "shots")]
    pub(crate) shown_status: Option<crate::audio::AudioStatus>,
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

    /// MIDI in the info bar (no tab: the one last used) and Option+M (the Map tab): the MIDI menu, or closes it when it
    /// is open on that tab.
    pub fn midi_menu_toggle(&mut self, tab: Option<MidiTab>, cx: &mut Context<Self>) {
        let open = self.midimap.menu;
        if open.is_some() && (tab.is_none() || tab == open) { return self.midi_menu_close(cx); }
        self.midi_menu_show(tab.unwrap_or(self.midimap.tab), cx);
    }
    /// The MIDI menu on `tab`: Map mode is on exactly while the Map tab shows.
    pub fn midi_menu_show(&mut self, tab: MidiTab, cx: &mut Context<Self>) {
        let was = self.midimap.menu.is_some();
        self.midimap.menu = Some(tab);
        self.midimap.tab = tab;
        if self.midimap.map.on != (tab == MidiTab::Map) { self.midi_map_set(tab == MidiTab::Map, cx); }
        if !was {
            // The app's answers land in the connection's status: look at it a few times a second while the menu is open.
            self.midimap.menu_gen += 1;
            let opening = self.midimap.menu_gen;
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let open = this.update(cx, |t, cx| {
                    if t.midimap.menu.is_none() || t.midimap.menu_gen != opening { return false; }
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
        if self.midimap.menu.take().is_none() { return; }
        if self.midimap.map.on { self.midi_map_set(false, cx); }
        cx.notify();
    }
    pub fn midi_menu_tab(&self) -> Option<MidiTab> { self.midimap.menu }

    /// Map mode on or off.
    fn midi_map_set(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on { self.midi_map_flush(cx); }
        self.midimap.map.set_on(on);
        self.midimap.filter_dirty = true;
        // The app's filter follows at once: Session View shows no timeline frame to send it.
        if let Some(l) = self.live() { l.midi.lock().unwrap().set_mapped(self.midimap.map.sources(), on); self.midimap.filter_dirty = false; }
        crate::midimap_link::set_on(on);
        crate::info::midi_map(cx, on);
        cx.notify();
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
        }
        crate::midimap_link::set_on(self.midimap.map.on); // only the tab in front draws: its mode is the one the controls see
        if let Some(key) = self.midimap.map.on.then(crate::midimap_link::take).flatten() {
            {
                let (song, live, solo) = (doc.read(cx).song.clone(), HashMap::new(), BTreeSet::new());
                let none = |_: &str, _: &str, _: &str| None;
                let ok = self.midi_view(&song, &live, &solo, None, &none).kind(&key).is_some();
                if ok { self.midimap.map.learning = Some(key); }
                cx.notify();
            }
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
            learned |= got == Handled::Learned;
        }
        let fx = self.midi_run(cx, |map, h| map.tick(now, h));
        changed |= !fx.is_empty();
        for (k, v, c) in fx { self.midi_effect(&k, v, c, cx); }
        if learned { self.midi_map_changed(cx); }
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

    // ---------- the panel ----------

    /// The MIDI menu (Shell floats it over the info bar's right end, where the Audio menu opens).
    pub fn midi_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.midimap.menu?;
        let me = cx.entity().downgrade();
        // Map maps what the arrangement shows (and controllers are read there): from Session View it goes back first.
        let in_session = self.in_session;
        let tabs = tab_row("midi-tab", &MidiTab::ALL, tab, move |t, w, cx| {
            if t == MidiTab::Map && in_session { w.dispatch_action(Box::new(crate::commands::ToggleSessionView), cx); }
            me.update(cx, |tl, cx| tl.midi_menu_show(t, cx)).ok();
        });
        let page = match tab { MidiTab::Controllers => self.midi_controllers(cx).into_any_element(), MidiTab::Map => self.midi_map_page(cx)? };
        Some(pop("midi-menu", "MIDI", MENU_W).occlude().child(tabs).child(div().id("midi-page").flex_1().min_h_0().overflow_y_scroll().child(page)).into_any_element())
    }

    /// Controllers: each with Use (its knobs, keys and buttons come in) and Feedback (its lights and motor faders follow).
    fn midi_controllers(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let of: LiveOf = std::rc::Rc::new(move |cx: &gpui::App| me.upgrade().and_then(|t| t.read(cx).live()));
        let (st, has) = self.midi_status();
        div().flex().flex_col().gap(theme::sp(3.))
            .child(controllers(&st, has, &of, &self.midimap.lit))
            .child(small("Use: notes play the armed MIDI track and mapped controls move. Feedback: lights and motor faders follow.", theme::FG_3))
    }

    /// The app's status (ports) and whether the app is there.
    fn midi_status(&self) -> (crate::audio::AudioStatus, bool) {
        #[cfg(feature = "shots")]
        if let Some(s) = &self.midimap.shown_status { return (s.clone(), true); }
        let live = self.live();
        (live.as_ref().map(|l| l.audio()).unwrap_or_default(), live.is_some())
    }

    /// Map: what a click maps, then the mappings.
    fn midi_map_page(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = self.doc.clone()?;
        let (song, sel) = { let d = doc.read(cx); (d.song.clone(), d.selected_track.clone()) };
        let (live, solo) = (HashMap::new(), BTreeSet::new());
        let none = |_: &str, _: &str, _: &str| None;
        let view = self.midi_view(&song, &live, &solo, sel.as_deref(), &none);
        let (st, has) = self.midi_status();
        let ins: Vec<String> = st.midi_ins.iter().filter(|p| p.open).map(|p| p.name.clone()).collect();
        let learning = self.midimap.map.learning.clone();
        let status = match &learning {
            Some(k) => format!("Now move a knob, fader or button on your controller for {}.", view.label(k).unwrap_or_else(|| k.clone())),
            None if !has => "MIDI controllers come in through the Togeda app. It isn't running.".to_string(),
            None if ins.is_empty() => "No MIDI controller found. Plug one in and it shows up here by itself.".to_string(),
            None => "Click a control, then move a knob, fader or button on your controller. Esc or closing this menu ends Map mode.".to_string(),
        };
        let me = cx.entity().downgrade();
        let learn_btn = |id: String, label: String, key: String| {
            let mapped = self.midimap.map.for_target(&key).map(|m| mm::src_text(&m.src, true));
            let on = learning.as_deref() == Some(key.as_str());
            let me = me.clone();
            let text = match &mapped { Some(m) => format!("{label} · {m}"), None => label };
            Push::new(id, text).small().tone(if on { Tone::Main } else if mapped.is_some() { Tone::Lit } else { Tone::Plain })
                .on_click(move |_, _, cx| { let key = key.clone(); me.update(cx, |t, cx| { t.midimap.map.learning = if t.midimap.map.learning.as_deref() == Some(&key) { None } else { Some(key) }; cx.notify(); }).ok(); })
        };
        let wrap = || div().flex().flex_wrap().gap(theme::sp(1.));
        let transport = wrap()
            .child(learn_btn("mm-play".into(), "Play".into(), "play".into()))
            .child(learn_btn("mm-stop".into(), "Stop".into(), "stop".into()))
            .child(learn_btn("mm-loop".into(), "Loop".into(), "loop".into()))
            .child(learn_btn("mm-main".into(), "Main Volume".into(), "vol:master".into()))
            .child(learn_btn("mm-stopall".into(), "Stop All Clips".into(), "stopall".into()))
            .child(learn_btn("mm-prev".into(), "Previous Track".into(), "sel:prev".into()))
            .child(learn_btn("mm-next".into(), "Next Track".into(), "sel:next".into()));
        let mut selected = wrap();
        for (w, k) in [("Volume", "sel:vol"), ("Pan", "sel:pan"), ("Mute", "sel:mute"), ("Solo", "sel:solo")] { selected = selected.child(learn_btn(format!("mm-{k}"), w.into(), k.into())); }
        for (i, r) in song.returns.iter().enumerate().take(4) { let _ = r; selected = selected.child(learn_btn(format!("mm-sel-send{i}"), format!("Send {}", editor_core::mixer::values::return_letter(i)), format!("sel:send:{i}"))); }
        // One track's own controls.
        let tracks: Vec<(String, String)> = song.tracks.iter().chain(song.returns.iter()).filter(|t| !t.group).map(|t| (t.id.clone(), t.name.clone())).collect();
        let pick = self.midimap.pick.clone().filter(|p| tracks.iter().any(|t| &t.0 == p)).or_else(|| sel.clone().filter(|p| tracks.iter().any(|t| &t.0 == p))).or_else(|| tracks.first().map(|t| t.0.clone()));
        let mut sel_track = Select::new("mm-track", pick.clone().unwrap_or_default()).width(200.);
        for (id, n) in &tracks { sel_track = sel_track.option(id.clone(), n.clone()); }
        let m2 = me.clone();
        let sel_track = sel_track.on_change(move |v, _, cx| { let v = v.to_string(); m2.update(cx, |t, cx| { t.midimap.pick = Some(v); cx.notify(); }).ok(); });
        let mut own = wrap();
        if let Some(p) = &pick {
            for (w, k) in [("Volume", "vol"), ("Pan", "pan"), ("Mute", "mute"), ("Solo", "solo")] { own = own.child(learn_btn(format!("mm-t-{k}"), w.into(), format!("{k}:{p}"))); }
            for (i, r) in song.returns.iter().enumerate().take(4) { if &r.id != p { own = own.child(learn_btn(format!("mm-t-send{i}"), format!("Send {}", editor_core::mixer::values::return_letter(i)), format!("send:{p}:{}", r.id))); } }
        }
        let section = |t: &'static str| div().font_weight(gpui::FontWeight::MEDIUM).child(t);
        let list = self.midimap.map.mappings.clone();
        let mut rows = div().flex().flex_col().gap(theme::sp(0.5));
        let last = self.midimap.map.last_hit.clone();
        for m in &list {
            rows = rows.child(self.midi_row(m, &view, last.as_deref() == Some(m.id.as_str()), cx));
        }
        let body = div().flex().flex_col().gap(theme::sp(3.))
            .child(div().text_color(theme::c(if learning.is_some() { theme::FG } else { theme::FG_2 })).child(status))
            .children((!ins.is_empty()).then(|| small(format!("Controllers: {}", ins.join(", ")), theme::FG_3)))
            .child(div().flex().flex_col().gap(theme::sp(1.)).child(section("Transport and Main")).child(transport))
            .child(div().flex().flex_col().gap(theme::sp(1.)).child(section("Selected Track")).child(selected))
            .child(div().flex().flex_col().gap(theme::sp(1.)).child(section("One Track")).child(sel_track).child(own))
            .child(small("Also: click a fader, pan, Mute or Solo in Session View, or a knob on a plug-in card.", theme::FG_3))
            .child(div().flex().flex_col().gap(theme::sp(1.))
                .child(section("Mappings"))
                .child(if list.is_empty() { small("None yet.", theme::FG_3) } else { small(format!("{} mapped", list.len()), theme::FG_3) })
                .child(rows));
        Some(body.into_any_element())
    }

    /// One mapping of the list: what it moves, from which control, over which part of its travel.
    fn midi_row(&self, m: &mm::Mapping, view: &View, hit: bool, cx: &mut Context<Self>) -> gpui::Div {
        let label = view.label(&m.target);
        let cont = view.kind(&m.target) == Some(TKind::Cont);
        let me = cx.entity().downgrade();
        let id = m.id.clone();
        let pct = |tag: &'static str, cur: f64, set: fn(&mut mm::Mapping, f64)| {
            let me = me.clone();
            let id = id.clone();
            let mut s = Select::new(format!("mm-{tag}-{id}"), format!("{}", (cur * 100.0 / 10.0).round() as i64 * 10)).width(76.);
            for p in (0..=100).step_by(10) { s = s.option(p.to_string(), format!("{p} %")); }
            s.on_change(move |v, _, cx| {
                let (x, id) = (v.parse::<f64>().unwrap_or(0.0) / 100.0, id.clone());
                me.update(cx, |t, cx| { t.midimap.map.update(&id, |m| set(m, x)); t.midi_map_changed(cx); }).ok();
            })
        };
        let mut r1 = div().flex().items_start().gap(theme::sp(2.))
            .child(div().flex_1().min_w_0().flex().flex_col()
                .child(div().font_weight(gpui::FontWeight::MEDIUM).text_color(theme::c(if label.is_some() { theme::FG } else { theme::FG_3 }))
                    .child(label.clone().unwrap_or_else(|| "Gone from this project".into())))
                .child(small(format!("{}{}", if mm::is_global(&m.target) { "All projects · " } else { "" }, m.src.port), theme::FG_3)))
            .child(div().flex_none().text_size(px(theme::T_XS)).child(mm::src_text(&m.src, false)));
        if !cont { r1 = r1.child(div().flex_none().text_color(theme::c(theme::FG_3)).text_size(px(theme::T_XS)).child("Min – Max –")); }
        let mut r2 = div().flex().flex_wrap().items_center().gap(theme::sp(1.5));
        if cont {
            let (me2, id2, me3, id3) = (me.clone(), id.clone(), me.clone(), id.clone());
            let mut tk = Select::new(format!("mm-tk-{id}"), m.takeover.id()).width(92.);
            for t in mm::TAKEOVERS { tk = tk.option(t.id(), t.label()); }
            r2 = r2.child(small("Min", theme::FG_2)).child(pct("min", m.min, |m, x| m.min = x))
                .child(small("Max", theme::FG_2)).child(pct("max", m.max, |m, x| m.max = x))
                .child(small("Takeover", theme::FG_2))
                .child(tk.on_change(move |v, _, cx| { let (t, id) = (Takeover::from(v).unwrap_or(Takeover::Pickup), id2.clone()); me2.update(cx, |s, cx| { s.midimap.map.update(&id, |m| m.takeover = t); s.midi_map_changed(cx); }).ok(); }));
            if m.src.kind == mm::Kind::Cc && !m.src.hi {
                let mut kn = Select::new(format!("mm-kn-{id}"), m.knob.id()).width(220.);
                for k in mm::KNOB_MODES { kn = kn.option(k.id(), k.label()); }
                r2 = r2.child(small("Knob", theme::FG_2))
                    .child(kn.on_change(move |v, _, cx| { let (k, id) = (KnobMode::from(v).unwrap_or(KnobMode::Auto), id3.clone()); me3.update(cx, |s, cx| { s.midimap.map.update(&id, |m| m.knob = k); s.midi_map_changed(cx); }).ok(); }));
            }
        }
        let (me4, id4) = (me, id.clone());
        r2 = r2.child(Push::new(format!("mm-del-{id}"), "Delete").small().on_click(move |_, _, cx| {
            let id = id4.clone();
            me4.update(cx, |t, cx| { t.midimap.map.remove(&id); t.midi_map_changed(cx); }).ok();
        }));
        div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(1.5)).rounded(px(theme::R1))
            .bg(theme::c(if hit { theme::FILL_3 } else { theme::FILL_2 })).child(r1).child(r2)
    }

    /// Esc closes the MIDI menu, ending Map mode (first it stops learning).
    pub(super) fn midi_map_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.midimap.menu.is_none() { return false; }
        if self.midimap.map.learning.take().is_some() { cx.notify(); } else { self.midi_menu_close(cx); }
        true
    }
}
