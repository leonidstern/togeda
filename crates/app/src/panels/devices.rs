//! The device chain under the tracks (web arrange/ui/TrackView.tsx, Live's Device View): the selected track's
//! plug-ins left to right in play order as cards (title bar with its switch, fold arrow, name, swap and ··· menu; then
//! maker, kind and the preset it has loaded), racks as one card listing their plug-ins, folded ones as 22 px strips
//! with the name written bottom to top. At the end, Add Plug-in opens a picker over the app's plug-ins (a MIDI track's
//! instruments first; instruments only there); a plug-in dragged from the browser's Plug-ins lands where it is dropped.
//!
//! Writes (project::edit::fx): the switch turns a plug-in or rack on and off, the arrow or a double-click on the title
//! bar folds it, the title bar drags it to another place (a 1 px accent mark shows where; between two of a rack's
//! plug-ins it joins the rack), a click selects it (Shift adds), Delete removes the selection, Cmd+G groups it into a
//! rack and Cmd+Shift+G ungroups. The ··· menu has the same and Swap…, Move Left/Right, Rename Rack…. Each is one named
//! Undo step. Knobs, macros, presets and plug-in windows come with the next pieces (M10b).
use super::state::{Doc, Library};
use crate::kit::{knob, theme, FieldEvent, Menu, MenuItem, Push, TextField};
use applink::msg::{ClientMsg, PluginDesc};
use gpui::{
    anchored, deferred, div, point, prelude::*, px, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Subscription, Window,
};
use project::edit::{NewFx, RackFields};
use project::types::{FxSlot, Track};
use editor_core::chains;
use super::presets::PresetUi;
#[path = "devices_hw.rs"]
mod hw;
#[path = "devices_look.rs"]
mod look;
#[path = "devices_pic.rs"]
mod pic;

pub const HEIGHT: f32 = 304.0; // Detail View: a fixed 304 px (Leo 2026-10-28)
const CARD_W: f32 = 196.0; // ds-ok: a device card, as the web's 3 knob columns
const PICKER_W: f32 = 240.0; // ds-ok: the web's picker card
const ADD_W: f32 = 180.0; // ds-ok: the web's Add Plug-in card
const FOLDED_W: f32 = 22.0; // ds-ok: a folded device, Live's strip
const RACK_VIEW_W: f32 = 60.0; // ds-ok: a rack's view column (Macros, Devices, Map)
/// The picker lists at most this many plug-ins that match.
const LIST_MAX: usize = 60;
/// A card shows this many knobs when Configure picked none (two rows of four, TrackView.tsx KNOBS).
const KNOBS: usize = 8;
const KNOB_CELL: f32 = 44.0; // ds-ok: one knob and its words, four across a card
const KNOB_CELL_WIDE: f32 = 58.0; // ds-ok: three across when a name is long, so no word breaks in the middle
const KNOB_SIZE: f32 = 26.0; // ds-ok: the knob face, as the mixer's

/// One knob on a card: a plug-in parameter (or, without the app, the value saved in the project).
#[derive(Clone, Debug, PartialEq)]
pub struct KnobView { pub i: i64, pub id: String, pub name: String, pub v: f32, pub text: String, pub steps: i64, pub def: Option<f32> }

/// Which parameters a card shows (client of TrackView.tsx `knobs`): the ones Configure picked, in its order, else the
/// first eight.
pub fn pick_knobs(all: Vec<KnobView>, picked: Option<&[String]>) -> Vec<KnobView> {
    let mine: Vec<KnobView> = picked.unwrap_or(&[]).iter().filter_map(|id| all.iter().find(|p| &p.id == id).cloned()).collect();
    if mine.is_empty() { all.into_iter().take(KNOBS).collect() } else { mine }
}

/// A plug-in's latency as the card says it: `samples` at the engine's 48 kHz (latency.ts fmtLatency).
pub fn fmt_latency(samples: f64) -> String { editor_core::inserts::fmt_latency(samples) }

/// A card's foot: latency and CPU while it plays, else its parameter count (TrackView.tsx).
pub fn foot_text(asleep: bool, latency: f64, cpu: Option<f64>, count: usize) -> String {
    if asleep { return "Asleep: silent".into(); }
    match cpu {
        Some(c) => format!("{}CPU {:.*}%", if latency > 0.0 { format!("{} · ", fmt_latency(latency)) } else { String::new() }, if c < 0.1 { 1 } else { 0 }, c * 100.0),
        None if latency > 0.0 => format!("Latency {}", fmt_latency(latency)),
        None if count > 0 => format!("{count} param{}", if count == 1 { "" } else { "s" }),
        None => String::new(),
    }
}

/// A knob being turned: where it started, and the value it has now.
#[derive(Clone, Debug)]
struct KnobDrag { track: String, key: String, plugin: String, name: String, id: String, i: i64, steps: i64, v0: f32, y0: f32, v: f32, rec: bool }

/// A card in the chain: one plug-in, or a rack with its plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Slot { key: String, name: String, maker: String, kind: String, preset: Option<String>, on: bool, folded: bool },
    Rack { id: String, name: String, on: bool, folded: bool, inner: Vec<(String, String, bool)> },
}

impl Card {
    /// What a menu, the selection and a drag name it: the slot's key, or `rack:<id>`.
    pub fn unit(&self) -> String {
        match self { Card::Slot { key, .. } => key.clone(), Card::Rack { id, .. } => format!("rack:{id}") }
    }
    pub fn name(&self) -> &str { match self { Card::Slot { name, .. } | Card::Rack { name, .. } => name } }
    pub fn on(&self) -> bool { match self { Card::Slot { on, .. } | Card::Rack { on, .. } => *on } }
    pub fn folded(&self) -> bool { match self { Card::Slot { folded, .. } | Card::Rack { folded, .. } => *folded } }
}

fn preset_name(s: &FxSlot) -> Option<String> {
    s.preset.as_ref().and_then(|p| p.get("name").and_then(|n| n.as_str()).map(str::to_string))
}

fn shown_name(s: &FxSlot) -> String { if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() } }

fn slot_card(s: &FxSlot) -> Card {
    let kind = if s.inst { "Instrument" } else if s.kit { "Kit" } else { "Effect" };
    Card::Slot {
        key: s.key.clone(),
        name: shown_name(s),
        maker: [s.vendor.as_str(), &s.format.to_uppercase()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
        kind: kind.into(),
        preset: preset_name(s),
        on: !s.bypass,
        folded: s.folded,
    }
}

/// The track's chain in play order: loose plug-ins and racks by position, a rack's plug-ins inside it.
pub fn cards(t: &Track) -> Vec<Card> {
    let mut slots: Vec<&FxSlot> = t.fx.iter().collect();
    slots.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![];
    let mut seen_rack = std::collections::BTreeSet::new();
    for s in slots {
        match &s.rack {
            None => out.push(slot_card(s)),
            Some(r) if seen_rack.insert(r.clone()) => {
                let rack = t.racks.iter().find(|x| &x.id == r);
                let mut inner: Vec<&FxSlot> = t.fx.iter().filter(|x| x.rack.as_ref() == Some(r)).collect();
                inner.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
                out.push(Card::Rack {
                    id: r.clone(),
                    name: rack.map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Rack".into()),
                    on: !rack.is_some_and(|x| x.bypass),
                    folded: rack.is_some_and(|x| x.folded),
                    inner: inner.iter().map(|x| (x.key.clone(), shown_name(x), !x.bypass)).collect(),
                });
            }
            Some(_) => {}
        }
    }
    out
}

/// Where a card starts in the chain (index of its first plug-in in the track's play order).
fn first_index(t: &Track, unit: &str) -> Option<usize> {
    match unit.strip_prefix("rack:") {
        Some(r) => t.fx.iter().position(|s| s.rack.as_deref() == Some(r)),
        None => t.fx.iter().position(|s| s.key == unit),
    }
}

/// A unit dropped on the card starting at `target` (or at the end: None) goes to this index of the chain without it.
pub fn drop_index(t: &Track, unit: &str, target: Option<&str>) -> usize {
    let moving = |s: &FxSlot| match unit.strip_prefix("rack:") { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit };
    let at = target.and_then(|u| first_index(t, u)).unwrap_or(t.fx.len());
    t.fx[..at].iter().filter(|s| !moving(s)).count()
}

/// An instrument plays a MIDI track's notes from its first slot (client.ts isInstrument).
pub fn is_instrument(p: &PluginDesc) -> bool {
    p.category == "Instrument" || (p.format.eq_ignore_ascii_case("clap") && p.tags.as_deref().unwrap_or("").split('|').any(|t| t == "instrument"))
}

/// The picker's list: what matches `q` (name, maker, category), a MIDI track's instruments first; instruments only on
/// a MIDI track. Sorted by name.
pub fn offered<'a>(all: &'a [PluginDesc], q: &str, midi: bool) -> Vec<&'a PluginDesc> {
    let q = q.trim().to_lowercase();
    let mut v: Vec<&PluginDesc> = all.iter()
        .filter(|p| midi || !is_instrument(p))
        .filter(|p| q.is_empty() || format!("{} {} {}", p.name, p.vendor, p.category).to_lowercase().contains(&q))
        .collect();
    v.sort_by(|a, b| (midi && is_instrument(b)).cmp(&(midi && is_instrument(a)))
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.format.cmp(&b.format)));
    v.truncate(LIST_MAX);
    v
}

/// The picker: a new plug-in at the end, or another in a plug-in's place.
#[derive(Clone, Debug, PartialEq)]
enum Pick { Add, Swap(String) }

/// A card's title bar being dragged: which track and unit.
#[derive(Clone, Debug)]
pub struct FxDrag { pub track: String, pub unit: String, pub name: String }

/// A plug-in dragged from the browser's Plug-ins.
#[derive(Clone, Debug)]
pub struct PluginDrag { pub id: String, pub name: String }

pub struct DragGhost(pub String);
impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center().rounded(px(theme::R2)).bg(theme::c(theme::FLOAT))
            .border_1().border_color(theme::c(theme::ACCENT)).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG)).child(self.0.clone())
    }
}

pub struct DevicePanel {
    /// The slot whose Configure list is open (which controls are its knobs, up to 8).
    configuring: Option<String>,
    pub(super) doc: Entity<Doc>,
    pub(super) lib: Option<Entity<Library>>,
    focus: FocusHandle,
    /// Picked cards (units), on the selected track.
    pub(super) sel: Vec<String>,
    sel_track: Option<String>,
    /// The ··· menu: which unit, where (window px).
    pub(super) menu: Option<(String, (f32, f32))>,
    pick: Option<Pick>,
    search: Entity<TextField>,
    query: String,
    /// Rename Rack…: which rack, and its name field.
    naming: Option<(String, Entity<TextField>)>,
    /// The chain's sideways scroll; `reveal` brings the picker into view once it is drawn.
    scroll: gpui::ScrollHandle,
    reveal: bool,
    /// The app's connection: what it says of each plug-in (Loading, Not installed, Stopped working) and Reload.
    pub(super) live: Option<crate::panels::audio::LiveOf>,
    /// Plug-ins whose parameters were asked of the app (track, key), and the knob being turned.
    asked: std::collections::BTreeSet<(String, String)>,
    /// The connection `asked` belongs to (a Weak holds its allocation, so a new connection never shares its address).
    asked_on: Option<std::sync::Weak<std::sync::Mutex<editor_core::plugparams::PlugParams>>>,
    knob: Option<KnobDrag>,
    /// Touch and Latch: a knob move while playing records into the parameter's lane (the Mix owns the recorder).
    pub(super) mix: Option<Entity<crate::mixer::Mix>>,
    /// Presets and rack macros (panels/presets.rs).
    pub(super) presets: PresetUi,
    /// Preset surfing and offered sounds on the cards' sound lines (panels/surf.rs).
    pub(super) surf: super::surf::SurfUi,
    /// A kit's pad grid (panels/kit.rs).
    pub(super) kit: super::kit::KitUi,
    /// The picker was opened from a track header: its search takes the keyboard when the panel next draws.
    focus_search: bool,
    pub(super) _subs: Vec<Subscription>,
}

impl DevicePanel {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| { let mut f = TextField::new("Search plug-ins", cx); f.lead = Some("⌕".into()); f });
        let presets = PresetUi::new(cx);
        let mut subs = vec![
            cx.observe(&doc, |this, doc, cx| {
                // Another track: its own selection, no picker left open.
                let t = doc.read(cx).selected_track.clone();
                if t != this.sel_track { if let Some(old) = this.sel_track.clone() { this.surf_settle(&old, cx); } this.sel_track = t; this.sel.clear(); this.pick = None; this.naming = None; this.presets.map = None; }
                cx.notify()
            }),
            cx.subscribe(&search, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    FieldEvent::Changed(q) => this.query = q.clone(),
                    FieldEvent::Cancel => this.pick = None,
                    FieldEvent::Submit(_) => {
                        let first = this.offered(cx).first().map(|p| (*p).clone());
                        if let Some(p) = first { this.picked(&p, cx); }
                    }
                }
                cx.notify();
            }),
        ];
        subs.push(cx.subscribe(&doc, |this: &mut Self, _, ev: &super::DocEvent, cx| this.doc_event(ev, cx)));
        subs.push(presets.subscribe(cx));
        let surf = super::surf::SurfUi::new(cx);
        subs.push(surf.subscribe(cx));
        let sel_track = doc.read(cx).selected_track.clone();
        DevicePanel { configuring: None, doc, lib: None, focus: cx.focus_handle(), sel: vec![], sel_track, menu: None, pick: None, search, query: String::new(), naming: None, scroll: gpui::ScrollHandle::new(), reveal: false, live: None, asked: Default::default(), asked_on: None, knob: None, mix: None, presets, surf, kit: Default::default(), focus_search: false, _subs: subs }
    }
    /// The app's plug-ins, for the picker (without one, Add Plug-in says none are listed).
    pub fn with_library(mut self, lib: Entity<Library>, cx: &mut Context<Self>) -> Self {
        self._subs.push(cx.observe(&lib, |_, _, cx| cx.notify()));
        self.lib = Some(lib);
        self
    }

    pub fn with_mix(mut self, mix: Entity<crate::mixer::Mix>) -> Self { self.mix = Some(mix); self }

    /// The app's connection, looked at a few times a second for the cards' status lines.
    pub fn with_live(mut self, live: crate::panels::audio::LiveOf, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut seen = (false, 0);
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let alive = this.update(cx, |p, cx| {
                    let now = p.live.as_ref().and_then(|f| f(cx)).map_or((false, 0), |l| (true, l.chains.lock().unwrap().ticks + l.plug_params.lock().unwrap().ticks));
                    if now != seen { seen = now; cx.notify(); }
                });
                if alive.is_err() { break; }
            }
        }).detach();
        self.live = Some(live);
        self
    }
    /// Each plug-in's status line under its title: (line, a problem, stopped so Reload shows). None: no app.
    fn badge(&self, track: &str, key: &str, cx: &gpui::App) -> Option<(String, bool, bool)> {
        let live = self.live.as_ref()?;
        let Some(live) = live(cx) else { let (l, b) = chains::badge(false, false, None); return Some((l, b, false)) };
        let c = live.chains.lock().unwrap();
        if c.safe { return Some((chains::SAFE_BADGE.into(), true, false)); }
        let unlinked = c.unlinked.contains(track);
        let st = c.slot(track, key);
        let (l, b) = chains::badge(true, unlinked, st);
        Some((l, b, !unlinked && st.is_some_and(|s| s.status == "stopped")))
    }
    fn reload(&self, track: &str, key: &str, cx: &gpui::App) {
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            let _ = live.client.send(&applink::msg::ClientMsg::Reload { track: track.into(), key: key.into() });
        }
    }

    /// Asks the app for the parameters of every running plug-in on the card row that it hasn't listed yet.
    fn ask_params(&mut self, t: &Track, cx: &gpui::App) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        // Asked once per connection: a reconnect has an empty list cache and asks again.
        if !self.asked_on.as_ref().is_some_and(|w| std::ptr::eq(w.as_ptr(), std::sync::Arc::as_ptr(&live.plug_params))) {
            self.asked.clear();
            self.asked_on = Some(std::sync::Arc::downgrade(&live.plug_params));
        }
        for s in &t.fx {
            let k = (t.id.clone(), s.key.clone());
            if self.asked.contains(&k) { continue; }
            let ok = live.chains.lock().unwrap().slot(&t.id, &s.key).is_some_and(|x| x.status == "ok");
            if !ok || live.plug_params.lock().unwrap().list(&t.id, &s.key).is_some() { continue; }
            if live.client.send(&ClientMsg::Params { track: t.id.clone(), key: s.key.clone() }).is_ok() { self.asked.insert(k); }
        }
    }
    /// A slot's knobs: from the running plug-in, else (without the app) the names and values saved in the project.
    /// The bool: the plug-in runs, so the knobs turn.
    fn knobs_of(&self, track: &str, s: &FxSlot, cx: &gpui::App) -> (Vec<KnobView>, bool, usize) {
        let live = self.live.as_ref().and_then(|f| f(cx));
        let running = live.as_ref().is_some_and(|l| l.chains.lock().unwrap().slot(track, &s.key).is_some_and(|x| x.status == "ok"));
        let listed = live.as_ref().filter(|_| running).and_then(|l| l.plug_params.lock().unwrap().list(track, &s.key).cloned());
        let all: Vec<KnobView> = match listed {
            Some(list) => list.into_iter().map(|p| KnobView {
                i: p.i, id: p.id, name: p.name, v: p.v as f32, steps: p.steps, def: p.def.map(|d| d as f32),
                text: if p.unit.is_empty() || p.text.contains(&p.unit) { p.text } else { format!("{} {}", p.text, p.unit) },
            }).collect(),
            None if running => vec![],
            None => s.info.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().enumerate().map(|(n, p)| {
                let st = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let (id, unit, text) = (st("id"), st("unit"), st("text"));
                KnobView { i: n as i64, v: s.params.get(&id).copied().unwrap_or(0.0) as f32, name: st("name"), id, steps: 0, def: None,
                    text: if unit.is_empty() || text.contains(&unit) { text } else { format!("{text} {unit}") } }
            }).collect()).unwrap_or_default(),
        };
        // Outboard gear shows its three knobs; its pop-ups and switches are the card's own controls.
        let all = if editor_core::hardware::is_hardware(&s.plugin) { all.into_iter().filter(|k| ["send", "return", "mix"].contains(&k.id.as_str())).collect() } else { all };
        let total = all.len();
        (pick_knobs(all, s.look.knobs.as_deref()), running, total)
    }
    fn knob_down(&mut self, track: &str, s: &FxSlot, k: &KnobView, y: f32, alt: bool, cx: &mut Context<Self>) {
        // A rack's Map mode: a click maps the knob to the chosen macro (or unmaps it) instead of turning it.
        if let Some(t) = self.track(cx).filter(|t| t.id == track) && self.map_click(&t, &s.key, &k.id, k.v as f64, cx) { return; }
        // MIDI Map mode: a click arms the knob for a controller instead of turning it.
        if crate::midimap_link::on() {
            if !k.id.is_empty() { crate::midimap_link::arm(editor_core::midimap_targets::param_key(track, &s.key, &k.id)); }
            return;
        }
        if alt {
            if let Some(d) = k.def { self.knob = Some(self.drag_of(track, s, k, y)); self.knob_to(d, cx); self.knob_end(cx); }
            return;
        }
        self.knob = Some(self.drag_of(track, s, k, y));
        cx.notify();
    }
    /// A key or VoiceOver's up and down on a focused knob: one step of the value, written like a finished drag (one Undo step).
    fn knob_key(&mut self, track: &str, s: &FxSlot, k: &KnobView, n: crate::kit::access::Nudge, fine: bool, cx: &mut Context<Self>) {
        if self.knob.is_some() || crate::midimap_link::on() { return; }
        self.knob = Some(self.drag_of(track, s, k, 0.0));
        self.knob_to(knob::key_step(k.v, n, fine, k.steps), cx);
        self.knob_end(cx);
    }
    fn drag_of(&self, track: &str, s: &FxSlot, k: &KnobView, y: f32) -> KnobDrag {
        KnobDrag { track: track.into(), key: s.key.clone(), plugin: shown_name(s), name: k.name.clone(), id: k.id.clone(), i: k.i, steps: k.steps, v0: k.v, y0: y, v: k.v, rec: false }
    }
    /// The knob goes to `v` (stepped when the parameter has steps): the plug-in plays it now; the project keeps it at the end.
    fn knob_to(&mut self, v: f32, cx: &mut Context<Self>) {
        let Some(d) = self.knob.as_mut() else { return };
        let v = if d.steps > 2 { ((v * (d.steps - 1) as f32).round() / (d.steps - 1) as f32).clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) };
        if v == d.v { return; }
        d.v = v;
        let (t, k, i) = (d.track.clone(), d.key.clone(), d.i);
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            live.plug_params.lock().unwrap().set(&t, &k, i, v as f64);
            let _ = live.client.send(&ClientMsg::Set { track: t, key: k, i: Some(i), id: None, v: v as f64 });
        }
        self.record_move(v, cx);
        cx.notify();
    }
    /// While playing in Touch or Latch the held knob's value goes to the recorder (when the parameter has a lane).
    fn record_move(&mut self, v: f32, cx: &mut Context<Self>) {
        let (Some(d), Some(mix)) = (&self.knob, self.mix.clone()) else { return };
        if d.id.is_empty() { return; }
        let (t, k, id) = (d.track.clone(), d.key.clone(), d.id.clone());
        let song = self.doc.read(cx).song.clone();
        let rec = mix.update(cx, |m, _| m.auto_fx_drag(&song, &t, &k, &id, v as f64));
        // Whether the knob's latest value went to the recorder (a move after Stop doesn't, so its value is written).
        if let Some(d) = self.knob.as_mut() { d.rec = rec; }
        // The pass is recording this knob: the lane lets go of it until the knob is released.
        if rec {
            self.hold_lane(&t, &k, &id, true, cx);
        }
    }
    /// The lane lets go of a held knob (or takes it back): the chain goes to the app again without (or with) it.
    fn hold_lane(&self, track: &str, key: &str, id: &str, hold: bool, cx: &gpui::App) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        let changed = {
            let mut c = live.chains.lock().unwrap();
            if hold { c.hold(track, key, id) } else { c.release(track, key, id) }
        };
        if changed { let _ = live.resend_chains(&self.doc.read(cx).song); }
    }
    fn knob_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = &self.knob else { return };
        let v = knob::drag(d.v0, d.y0 - f32::from(ev.position.y), ev.modifiers.shift);
        self.knob_to(v, cx);
    }
    /// A drag ends: what it ended on is one Undo step ("Gain 6.0 dB" in the plug-in's name).
    fn knob_end(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.knob.take() else { return };
        cx.notify();
        if d.id.is_empty() { return; }
        // On the track the drag started on, even if the selection moved meanwhile.
        let (track, key, id, v) = (d.track.clone(), d.key.clone(), d.id.clone(), d.v as f64);
        // A pass opened by this drag is closed even when the knob came back to its start value.
        // While Touch or Latch records, the move is the lane's and the parameter's kept value stays.
        let mut recorded = d.rec;
        // Touch lets the lane play again at once; a Latch pass keeps the hold until it ends (Stop, a mode change, lane Off:
        // the timeline's `release_ended_holds`), so the knob's last value stays.
        let mut latched = false;
        if let Some(mix) = self.mix.clone() {
            let song = self.doc.read(cx).song.clone();
            let rec = mix.update(cx, |m, _| m.auto_fx_drop(&song, &track, &key, &id));
            crate::mixer::flush_auto(&mix, &self.doc, cx);
            recorded |= rec.is_some();
            latched = rec == Some(crate::lanes::record::AutoMode::Latch);
        }
        if !latched { self.hold_lane(&track, &key, &id, false, cx); }
        if recorded || d.v == d.v0 { return; }
        self.doc.update(cx, |doc, cx| doc.write(&format!("{}: {}", d.plugin, d.name), cx, |e| e.set_fx_param(&track, &key, &id, v, true)));
    }
    fn open_window(&self, track: &str, key: &str, cx: &gpui::App) {
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            let _ = live.client.send(&ClientMsg::Editor { track: track.into(), key: key.into() });
        }
    }
    /// A card's foot text (latency, CPU, or the parameter count).
    fn foot(&self, track: &str, key: &str, count: usize, on: bool, cx: &gpui::App) -> String {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return String::new() };
        let (ok, latency) = { let c = live.chains.lock().unwrap(); let st = c.slot(track, key); (st.is_some_and(|x| x.status == "ok"), st.and_then(|x| x.latency).unwrap_or(0.0)) };
        if !ok { return String::new(); }
        let pp = live.plug_params.lock().unwrap();
        let k = (track.to_string(), key.to_string());
        foot_text(on && pp.asleep.contains(&k), if on { latency } else { 0.0 }, pp.load.get(&k).copied().filter(|_| on), count)
    }

    pub(super) fn track(&self, cx: &gpui::App) -> Option<Track> {
        let d = self.doc.read(cx);
        let id = d.selected_track.as_ref()?;
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| &t.id == id).cloned()
    }
    fn offered(&self, cx: &gpui::App) -> Vec<PluginDesc> {
        let midi = self.track(cx).is_some_and(|t| t.midi);
        let Some(lib) = &self.lib else { return vec![] };
        offered(&lib.read(cx).plugins, &self.query, midi).into_iter().cloned().collect()
    }
    pub(super) fn write(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut project::edit::Editor, &str)) {
        let Some(t) = self.track(cx) else { return };
        self.doc.update(cx, |d, cx| d.write(name, cx, |e| f(e, &t.id)));
    }

    /// Adds a plug-in to the selected track's chain (the picker, or Plug-ins in the browser). False with a reason when
    /// it can't go there.
    pub fn add(&mut self, p: &PluginDesc, cx: &mut Context<Self>) -> Result<(), String> { self.add_at(p, None, cx) }
    /// Adds at `index` of the chain (a drop), else at the end; an instrument always goes first.
    pub fn add_at(&mut self, p: &PluginDesc, index: Option<usize>, cx: &mut Context<Self>) -> Result<(), String> {
        let t = self.track(cx).ok_or("Select a track first.")?;
        let inst = is_instrument(p);
        if inst && !t.midi { return Err(format!("{} is an instrument: put it on a MIDI track.", p.name)); }
        if inst && t.fx.iter().any(|s| s.inst) { return Err(format!("{} has an instrument already: swap it, or add another MIDI track.", t.name)); }
        let key = self.doc.update(cx, |d, _| d.edit.ed.new_id());
        let s = NewFx { key: key.clone(), plugin: p.id.clone(), name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst };
        let k = key.clone();
        self.write(&format!("Add {}", p.name), cx, |e, t| {
            e.add_fx(t, &s, index.is_none() || inst);
            if let Some(i) = index.filter(|_| !inst) { e.place_fx(t, &k, i, true); }
        });
        self.sel = vec![key];
        Ok(())
    }
    fn picked(&mut self, p: &PluginDesc, cx: &mut Context<Self>) {
        match self.pick.take() {
            Some(Pick::Swap(old)) => {
                let key = self.doc.update(cx, |d, _| d.edit.ed.new_id());
                let s = NewFx { key: key.clone(), plugin: p.id.clone(), name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst: is_instrument(p) };
                self.write(&format!("Swap for {}", p.name), cx, |e, t| e.swap_fx(t, &old, &s));
                self.sel = vec![key];
            }
            _ => { if let Err(why) = self.add(p, cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); } }
        }
        cx.notify();
    }
    /// A track header asks (its "+" line, an insert's Swap…, a plug-in dropped on it): the selected track is that one.
    fn doc_event(&mut self, ev: &super::DocEvent, cx: &mut Context<Self>) {
        match ev {
            super::DocEvent::PickPlugin(swap) => {
                self.sel_track = self.doc.read(cx).selected_track.clone();
                self.sel = swap.iter().cloned().collect();
                self.reveal = true;
                self.pick = Some(match swap { Some(k) => Pick::Swap(k.clone()), None => Pick::Add });
                self.query.clear();
                self.search.update(cx, |f, cx| f.set_text("", cx));
                self.focus_search = true;
                cx.notify();
            }
            super::DocEvent::AddPlugin { id, index } => {
                self.sel_track = self.doc.read(cx).selected_track.clone();
                let Some(p) = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| &p.id == id).cloned()) else { return };
                if let Err(why) = self.add_at(&p, Some(*index), cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
                cx.notify();
            }
            _ => {}
        }
    }
    fn open_picker(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal = true;
        self.pick = Some(pick);
        self.query.clear();
        self.search.update(cx, |f, cx| f.set_text("", cx));
        let h = gpui::Focusable::focus_handle(self.search.read(cx), cx);
        window.focus(&h, cx);
        cx.notify();
    }

    fn toggle(&mut self, card: &Card, cx: &mut Context<Self>) {
        let on = card.on();
        let what = format!("Turn {} {}", if on { "Off" } else { "On" }, card.name());
        match card {
            Card::Slot { key, .. } => { let k = key.clone(); self.write(&what, cx, |e, t| e.set_fx_bypass(t, &k, on)); }
            Card::Rack { id, .. } => { let r = id.clone(); self.write(&what, cx, |e, t| e.set_rack(t, &r, RackFields { bypass: Some(on), ..Default::default() })); }
        }
    }
    fn fold(&mut self, card: &Card, cx: &mut Context<Self>) {
        let f = !card.folded();
        let what = format!("{} {}", if f { "Fold" } else { "Unfold" }, card.name());
        match card {
            Card::Slot { key, .. } => { let k = key.clone(); self.write(&what, cx, |e, t| e.set_fx_folded(t, &k, f)); }
            Card::Rack { id, .. } => { let r = id.clone(); self.write(&what, cx, |e, t| e.set_rack(t, &r, RackFields { folded: Some(f), ..Default::default() })); }
        }
    }
    fn select(&mut self, unit: &str, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        if add { if let Some(i) = self.sel.iter().position(|u| u == unit) { self.sel.remove(i); } else { self.sel.push(unit.to_string()); } }
        else { self.sel = vec![unit.to_string()]; }
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn delete(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let cs = cards(&t);
        let what = match units.as_slice() {
            [u] => match cs.iter().find(|c| &c.unit() == u) { Some(c @ Card::Rack { .. }) => format!("Delete {} and Its Plug-ins", c.name()), Some(c) => format!("Delete {}", c.name()), None => return },
            [] => return,
            _ => format!("Delete {} Plug-ins", units.len()),
        };
        self.write(&what, cx, |e, t| e.remove_units(t, &units));
        self.sel.clear();
    }
    /// Cmd+G: the picked plug-ins (or the one a menu was opened on) into a new rack. Racks don't nest.
    fn group(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        let keys: Vec<String> = units.into_iter().filter(|u| !u.starts_with("rack:")).collect();
        if keys.is_empty() { return; }
        let mut made = None;
        self.write("Group Plug-ins", cx, |e, t| made = e.group_fx(t, &keys));
        if let Some(r) = made { self.sel = vec![format!("rack:{r}")]; }
    }
    fn ungroup(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let racks: Vec<String> = units.iter().filter_map(|u| match u.strip_prefix("rack:") {
            Some(r) => Some(r.to_string()),
            None => t.fx.iter().find(|s| &s.key == u).and_then(|s| s.rack.clone()),
        }).collect();
        if racks.is_empty() { return; }
        self.write("Ungroup Plug-ins", cx, |e, t| for r in &racks { e.ungroup_fx(t, r) });
        self.sel.clear();
    }
    fn move_by(&mut self, card: &Card, dir: i32, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let what = format!("Move {} {}", card.name(), if dir < 0 { "Left" } else { "Right" });
        match card {
            Card::Rack { id, .. } => { let r = id.clone(); self.write(&what, cx, |e, t| e.move_rack(t, &r, dir)); }
            Card::Slot { key, .. } => {
                let Some(i) = t.fx.iter().position(|s| &s.key == key) else { return };
                let j = i as i64 + dir as i64;
                if j < 0 || j as usize >= t.fx.len() { return; }
                let k = key.clone();
                self.write(&what, cx, |e, t| e.place_unit(t, &k, j as usize));
            }
        }
    }
    /// A card dropped in the chain: it moves there; Option copies it there, settings and all. A card from another
    /// track's chain moves to this one (Option: a copy), as a drop on a track header's inserts does (timeline_inserts.rs).
    fn dropped(&mut self, d: &FxDrag, target: Option<String>, alt: bool, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        // An instrument keeps the rules of adding one: only onto a MIDI track that has none (a copy in its own chain too).
        if t.id != d.track || alt {
            let song = self.doc.read(cx).song.clone();
            let from = song.tracks.iter().chain(&song.returns).chain(&song.main).find(|x| x.id == d.track);
            if let Some(why) = from.and_then(|f| editor_core::inserts::refused(f, &d.unit, &t)) {
                self.doc.update(cx, |d, _| d.last_step = Some(why));
                return cx.notify();
            }
        }
        if t.id != d.track {
            let at = target.as_deref().and_then(|u| first_index(&t, u)).unwrap_or(t.fx.len());
            let (from, unit, mut made) = (d.track.clone(), d.unit.clone(), None);
            let what = format!("{} {}", if alt { "Copy" } else { "Move" }, d.name);
            self.write(&what, cx, |e, t| made = e.copy_unit_to(&from, &unit, t, at, !alt));
            if let Some(u) = made { self.sel = vec![u]; }
            return;
        }
        if alt {
            let at = target.as_deref().and_then(|u| first_index(&t, u)).unwrap_or(t.fx.len());
            let (unit, mut made) = (d.unit.clone(), None);
            self.write(&format!("Copy {}", d.name), cx, |e, t| made = e.copy_unit_to(t, &unit, t, at, false));
            if let Some(u) = made { self.sel = vec![u]; }
            return;
        }
        if target.as_deref() == Some(d.unit.as_str()) { return; }
        let i = drop_index(&t, &d.unit, target.as_deref());
        let unit = d.unit.clone();
        self.write(&format!("Move {}", d.name), cx, |e, t| e.place_unit(t, &unit, i));
        self.sel = vec![d.unit.clone()];
    }
    fn dropped_plugin(&mut self, d: &PluginDrag, target: Option<String>, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let Some(p) = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| p.id == d.id).cloned()) else { return };
        let i = target.as_deref().and_then(|u| first_index(&t, u));
        if let Err(why) = self.add_at(&p, i, cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
        cx.notify();
    }
    fn rename(&mut self, rack: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let now = t.racks.iter().find(|r| r.id == rack).map(|r| r.name.clone()).unwrap_or_default();
        let f = cx.new(|cx| { let mut f = TextField::new("Rack name", cx); f.set_text(now, cx); f });
        let id = rack.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let (r, s) = (id.clone(), s.clone());
                    if !s.trim().is_empty() { this.write("Rename Rack", cx, |e, t| e.set_rack(t, &r, RackFields { name: Some(s), ..Default::default() })); }
                    this.naming = None;
                }
                FieldEvent::Cancel => this.naming = None,
                FieldEvent::Changed(_) => {}
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.naming = Some((rack.to_string(), f));
        cx.notify();
    }

    fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let cmd = k.modifiers.platform;
        match k.key.as_str() {
            "backspace" | "delete" if !self.sel.is_empty() => { let u = self.sel.clone(); self.delete(u, cx) }
            "g" if cmd && k.modifiers.shift => { let u = self.sel.clone(); self.ungroup(u, cx) }
            "g" if cmd => { let u = self.sel.clone(); self.group(u, cx) }
            "escape" => { self.sel.clear(); self.pick = None; }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn menu_items(&self, unit: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(t) = self.track(cx) else { return vec![] };
        let cs = cards(&t);
        let Some(i) = cs.iter().position(|c| c.unit() == unit) else { return vec![] };
        let card = cs[i].clone();
        let this = cx.entity().downgrade();
        let run = |f: fn(&mut DevicePanel, &Card, &mut Window, &mut Context<DevicePanel>)| {
            let (this, card) = (this.clone(), card.clone());
            move |w: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; f(p, &card, w, cx) }); }
        };
        let several = self.sel.len() > 1 && self.sel.iter().any(|u| u == unit);
        let units = if several { self.sel.clone() } else { vec![unit.to_string()] };
        let in_rack = match &card { Card::Slot { key, .. } => t.fx.iter().any(|s| &s.key == key && s.rack.is_some()), Card::Rack { .. } => true };
        let (first, last) = match &card {
            Card::Rack { .. } => (i == 0, i + 1 == cs.len()),
            Card::Slot { key, .. } => { let j = t.fx.iter().position(|s| &s.key == key).unwrap_or(0); (j == 0, j + 1 == t.fx.len()) }
        };
        let mut v = vec![MenuItem::new(if card.on() { "Turn Off" } else { "Turn On" }, run(|p, c, _, cx| p.toggle(c, cx)))];
        if let Card::Slot { .. } = card { v.push(MenuItem::new("Swap…", run(|p, c, w, cx| p.open_picker(Pick::Swap(c.unit()), w, cx)))); }
        if let Card::Rack { .. } = card { v.push(MenuItem::new("Rename Rack…", run(|p, c, w, cx| { let u = c.unit(); p.rename(&u[5..], w, cx) }))); }
        v.push(MenuItem::Divider);
        v.push(MenuItem::new(if card.folded() { "Unfold" } else { "Fold" }, run(|p, c, _, cx| p.fold(c, cx))));
        v.push(MenuItem::new("Move Left", run(|p, c, _, cx| p.move_by(c, -1, cx))).disabled(first));
        v.push(MenuItem::new("Move Right", run(|p, c, _, cx| p.move_by(c, 1, cx))).disabled(last));
        v.push(MenuItem::Divider);
        if let Card::Slot { .. } = card {
            let (this, u) = (this.clone(), units.clone());
            v.push(MenuItem::new(if several { "Group Selected Plug-ins" } else { "Group Plug-ins" }, move |_, cx| {
                let _ = this.update(cx, |p, cx| { p.menu = None; p.group(u.clone(), cx) });
            }).key("Cmd+G"));
        }
        if in_rack {
            let (this, u) = (this.clone(), vec![unit.to_string()]);
            v.push(MenuItem::new("Ungroup Plug-ins", move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.ungroup(u.clone(), cx) }); }).key("Cmd+Shift+G"));
        }
        if let Card::Slot { key, .. } = &card {
            let (this, k) = (this.clone(), key.clone());
            v.push(MenuItem::new("Configure…", move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.configuring = Some(k.clone()); cx.notify(); }); }));
            v.extend(self.slot_preset_items(&t, key, cx));
        }
        v.push(MenuItem::Divider);
        let label = match &card { Card::Rack { name, .. } => format!("Delete {name} and Its Plug-ins"), _ if several => format!("Delete {} Plug-ins", units.len()), c => format!("Delete {}", c.name()) };
        let (this2, u) = (this.clone(), units);
        v.push(MenuItem::new(label, move |_, cx| { let _ = this2.update(cx, |p, cx| { p.menu = None; p.delete(u.clone(), cx) }); }).key("⌫"));
        // Add Comment… and Ask Agent… on this plug-in (anchor piece `fx`; a rack is a plug-in group, named as is).
        {
            let doc = self.doc.clone();
            let key = match &card { Card::Slot { key, .. } => key.clone(), Card::Rack { .. } => unit.to_string() };
            let name = card.name().to_string();
            let (anchor, place) = editor_core::chat::piece_anchor("fx", &key, "", &format!("{name} · {}", t.name));
            let anchor = { let mut a = anchor; a["piece"]["name"] = serde_json::Value::from(name); a };
            v.push(MenuItem::Divider);
            v.extend(super::side::comment_items(&doc, "Add Comment to Plug-in…", anchor, place));
        }
        v
    }

    /// A card's title bar: the switch (Live's: filled while on, an outline while off), the fold arrow, the name (wraps,
    /// never cut), "Off" while off, and ···. Dragging it moves the card.
    fn title(&self, track: &str, card: &Card, picked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let unit = card.unit();
        let on = card.on();
        let name = card.name().to_string();
        let drag = FxDrag { track: track.to_string(), unit: unit.clone(), name: name.clone() };
        let (c1, c2, c3, c4) = (card.clone(), card.clone(), unit.clone(), card.clone());
        let swap = matches!(card, Card::Slot { .. }).then(|| {
            let u = unit.clone();
            tool(format!("fx-swap-{unit}"), "⇄", &format!("Swap {name} for another plug-in"))
                .on_click(cx.listener(move |p, _, w, cx| { cx.stop_propagation(); p.open_picker(Pick::Swap(u.clone()), w, cx) }))
        });
        div()
            .id(SharedString::from(format!("fx-title-{unit}")))
            .flex()
            .items_center()
            .gap(theme::sp(0.5))
            .min_h(px(theme::H_CTL_SM))
            .pr(theme::sp(0.5))
            .bg(if picked { theme::ca(theme::ACCENT, 0.35) } else { theme::c(theme::FILL_2) })
            .text_size(px(theme::T_SM))
            .font_weight(FontWeight::MEDIUM)
            .on_drag(drag, |d: &FxDrag, _, _, cx| cx.new(|_| DragGhost(d.name.clone())))
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| if ev.click_count() == 2 { p.fold(&c4, cx) }))
            .child(switch(format!("fx-on-{unit}"), on, &name).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.toggle(&c1, cx) })))
            .child(tool(format!("fx-fold-{unit}"), "▾", &format!("Fold {name}")).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.fold(&c2, cx) })))
            .child(div().flex_1().min_w_0().py(theme::sp(0.5)).child(name.clone()))
            .when(!on, |d| d.child(chip("Off")))
            .children(swap)
            .child(tool(format!("fx-more-{unit}"), "···", &format!("More for {name}")).on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.menu = Some((c3.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            })))
    }

    /// The knobs of a plug-in's card in a grid, four across; None when it shows none (the word under it says why).
    fn knob_grid(&self, t: &Track, card: &Card, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let Card::Slot { key, .. } = card else { return None };
        self.slot_knobs(t, key, cx)
    }
    /// One plug-in's knobs, four across (a card's, or a rack's plug-in while its devices show).
    pub(super) fn slot_knobs(&self, t: &Track, key: &String, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let slot = t.fx.iter().find(|x| &x.key == key)?;
        let (knobs, running, _) = self.knobs_of(&t.id, slot, cx);
        if knobs.is_empty() {
            let word = if running { "Loading parameters…" } else { "" };
            return (!word.is_empty()).then(|| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(word).into_any_element());
        }
        let cell = if knobs.iter().any(|k| k.name.chars().count() > 8) { KNOB_CELL_WIDE } else { KNOB_CELL };
        let cells = knobs.into_iter().map(|k| {
            let turning = self.knob.as_ref().filter(|d| d.track == t.id && d.key == *key && d.i == k.i).map(|d| d.v);
            let v = turning.unwrap_or(k.v);
            let (tid, slot2, k2) = (t.id.clone(), slot.clone(), k.clone());
            let face = div().id(SharedString::from(format!("fx-knob-{}-{}", key, k.i))).role(gpui::Role::Slider)
                .aria_label(SharedString::from(format!("{} {}", k.name, k.text)))
                .aria_value(SharedString::from(k.text.clone())).aria_numeric_value(v as f64).aria_min_numeric_value(0.0).aria_max_numeric_value(1.0)
                .size(px(KNOB_SIZE)).flex_none()
                .child(gpui::canvas(|_, _, _| (), move |b, _, window, _| knob::paint(window, b, v, 0.0, !running)).size_full())
                // The keyboard: arrows step, Shift finer (what the old sliders did); VoiceOver's up and down too.
                .when(running, |d| d.focusable()
                    .on_key_down(cx.listener({ let (t, s, k) = (t.id.clone(), slot.clone(), k.clone()); move |p, ev: &gpui::KeyDownEvent, _, cx| {
                        if let Some((n, fine)) = crate::kit::access::nudge(ev) { cx.stop_propagation(); p.knob_key(&t, &s, &k, n, fine, cx); }
                    } }))
                    .on_a11y_action(gpui::AccessibleAction::Increment, { let (me, t, s, k) = (cx.entity().downgrade(), t.id.clone(), slot.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Up, false, cx)).ok(); } })
                    .on_a11y_action(gpui::AccessibleAction::Decrement, { let (me, t, s, k) = (cx.entity().downgrade(), t.id.clone(), slot.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Down, false, cx)).ok(); } }))
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.knob_down(&tid, &slot2, &k2, f32::from(ev.position.y), ev.modifiers.alt, cx)
                })));
            let text = match (turning, k.steps) { (Some(_), _) => self.knob_text(t, key, k.i, cx).unwrap_or(k.text.clone()), _ => k.text.clone() };
            div().flex().flex_col().items_center().gap(px(theme::LINE_W)).w(px(cell)).text_size(px(theme::T_MICRO)).text_center()
                .child(face)
                .child(div().w_full().text_color(theme::c(match self.macro_of(t, key, &k.id) { Some((_, true)) => theme::ACCENT, Some(_) => theme::FG, None => theme::FG_2 }))
                    .child(match self.macro_of(t, key, &k.id) { Some((n, _)) => format!("{} · M{}", k.name, n + 1), None => k.name.clone() }))
                .child(div().w_full().text_color(theme::c(theme::FG_3)).child(text))
        }).collect::<Vec<_>>();
        Some(div().flex().flex_wrap().gap_y(theme::sp(1.5)).children(cells).into_any_element())
    }
    /// The plug-in's own words for the value being turned (its echo), when it has sent them.
    fn knob_text(&self, t: &Track, key: &str, i: i64, cx: &gpui::App) -> Option<String> {
        let live = self.live.as_ref().and_then(|f| f(cx))?;
        let pp = live.plug_params.lock().unwrap();
        let p = pp.list(&t.id, key)?.iter().find(|p| p.i == i)?;
        Some(if p.unit.is_empty() || p.text.contains(&p.unit) { p.text.clone() } else { format!("{} {}", p.text, p.unit) })
    }
    /// A card's foot: Plug-in Window, and its latency and CPU (or parameter count) at the right.
    fn foot_bar(&self, t: &Track, card: &Card, cx: &mut Context<Self>) -> impl IntoElement {
        let Card::Slot { key, on, .. } = card else { return div().into_any_element() };
        let (_, running, total) = t.fx.iter().find(|x| &x.key == key).map_or((vec![], false, 0), |s| self.knobs_of(&t.id, s, cx));
        let text = self.foot(&t.id, key, total, *on, cx);
        let (tid, k2) = (t.id.clone(), key.clone());
        div().flex().items_center().gap(theme::sp(1.)).flex_none().h(px(theme::H_CTL_SM)).px(theme::sp(1.5)).border_t_1().border_color(theme::c(theme::EDGE))
            .child(Push::new(SharedString::from(format!("fx-window-{key}")), "Plug-in Window").small().disabled(!running)
                .on_click(cx.listener(move |p, _, _, cx| p.open_window(&tid, &k2, cx))))
            .child(div().flex_1())
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(text))
            .into_any_element()
    }

    fn picker(&self, midi: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.offered(cx);
        let total = self.lib.as_ref().map_or(0, |l| l.read(cx).plugins.len());
        let title = match &self.pick { Some(Pick::Swap(_)) => "Swap for", _ => if midi { "Add Plug-in or Instrument" } else { "Add Plug-in" } };
        div()
            .id("fx-picker")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(PICKER_W))
            .h_full()
            .gap(theme::sp(1.5))
            .p(theme::sp(2.))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FILL_2))
            .child(div().flex().items_center().text_size(px(theme::T_SM)).font_weight(FontWeight::MEDIUM)
                .child(div().flex_1().child(title))
                .child(tool("fx-picker-close", "✕", "Close").on_click(cx.listener(|p, _, _, cx| { p.pick = None; cx.notify() }))))
            .child(self.search.clone())
            .child(div().id("fx-picker-list").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(theme::LINE_W)).children(
                if list.is_empty() {
                    vec![div().px(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3))
                        .child(if total == 0 { "No plug-ins listed. They come from the Togeda app's scan." } else { "Nothing matches." }).into_any_element()]
                } else {
                    list.into_iter().map(|p| {
                        let q = p.clone();
                        div().id(SharedString::from(format!("fx-insert-{}", p.id))).px(theme::sp(1.5)).py(theme::sp(0.5)).rounded(px(theme::R1))
                            .flex().flex_col().text_size(px(theme::T_BASE))
                            .hover(|s| s.bg(theme::c(theme::ACCENT)).text_color(theme::c(theme::WHITE)))
                            .on_click(cx.listener(move |this, _, _, cx| this.picked(&q, cx)))
                            .child(p.name.clone())
                            .child(div().text_size(px(theme::T_MICRO)).opacity(0.7).child(format!("{} · {} · {}", p.vendor, p.category, p.format.to_uppercase())))
                            .into_any_element()
                    }).collect()
                },
            ))
    }
}

/// Live's device switch.
fn switch(id: String, on: bool, name: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .role(gpui::Role::Switch)
        .aria_label(SharedString::from(if on { format!("Turn off {name}") } else { format!("Turn on {name}") }))
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(theme::H_CTL_SM))
        .child(div().size(theme::sp(2.5)).map(|d| if on { d.bg(theme::c(theme::ACCENT)) } else { d.border_1().border_color(theme::c(theme::FG_3)) }))
}

fn tool(id: impl Into<SharedString>, glyph: &str, label: &str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .role(gpui::Role::Button)
        .aria_label(SharedString::from(label.to_string()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(theme::H_CTL_SM))
        .min_w(px(theme::H_CTL_XS))
        .rounded(px(theme::R1))
        .text_color(theme::c(theme::FG_2))
        .font_weight(FontWeight::NORMAL)
        .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
        .child(glyph.to_string())
}

fn chip(s: &str) -> impl IntoElement {
    div().flex_none().px(theme::sp(1.)).border_1().border_color(theme::c(theme::FILL_4)).text_size(px(theme::T_MICRO))
        .font_weight(FontWeight::NORMAL).text_color(theme::c(theme::FG_2)).child(s.to_string())
}

fn line(label: &str, value: String) -> impl IntoElement {
    div()
        .flex()
        .gap(theme::sp(1.5))
        .text_size(px(theme::T_XS))
        .child(div().w(theme::sp(12.)).flex_none().text_color(theme::c(theme::FG_3)).child(label.to_string()))
        .child(div().flex_1().text_color(theme::c(theme::FG)).child(value))
}

impl Render for DevicePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_search) && self.pick.is_some() {
            let h = gpui::Focusable::focus_handle(self.search.read(cx), cx);
            window.focus(&h, cx);
        }
        let track = self.track(cx);
        let base = div()
            .id("devices")
            .key_context("Devices")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|p, ev: &gpui::MouseMoveEvent, _, cx| { p.knob_move(ev, cx); p.kit_move(ev, cx); p.macro_drag_move(ev, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|p, _: &gpui::MouseUpEvent, _, cx| { p.knob_end(cx); p.kit_end(cx); p.macro_drag_end(cx) }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|p, _: &gpui::MouseUpEvent, _, cx| { p.knob_end(cx); p.kit_end(cx); p.macro_drag_end(cx) }))
            .flex()
            .gap(theme::sp(1.))
            .h_full()
            .w_full()
            .p(theme::sp(1.5))
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .overflow_x_scroll()
            .track_scroll(&self.scroll);
        let Some(t) = track else {
            return base.child(note("Select a track to see its plug-ins.")).into_any_element();
        };
        self.ask_params(&t, cx);
        self.ask_hw(&t, cx);
        let cards = cards(&t);
        let tid = t.id.clone();
        let mark = |d: gpui::Stateful<gpui::Div>| d.drag_over::<FxDrag>(|s, _, _, _| s.border_l_1().border_color(theme::c(theme::ACCENT)))
            .drag_over::<PluginDrag>(|s, _, _, _| s.border_l_1().border_color(theme::c(theme::ACCENT)));
        let mut row: Vec<gpui::AnyElement> = vec![];
        for c in cards.iter() {
            let unit = c.unit();
            let picked = self.sel.contains(&unit);
            let (u1, u2, u3) = (unit.clone(), unit.clone(), unit.clone());
            let shell = |d: gpui::Stateful<gpui::Div>| mark(d)
                .on_drop(cx.listener(move |p, d: &FxDrag, w, cx| p.dropped(d, Some(u1.clone()), w.modifiers().alt, cx)))
                .on_drop(cx.listener(move |p, d: &PluginDrag, _, cx| p.dropped_plugin(d, Some(u3.clone()), cx)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, w, cx| p.select(&u2, ev.modifiers.shift, w, cx)));
            let el = match c {
                Card::Slot { folded: true, .. } | Card::Rack { folded: true, .. } => {
                    let (c1, c2) = (c.clone(), c.clone());
                    shell(div().id(SharedString::from(format!("fx-{unit}"))))
                        .flex().flex_col().items_center().gap(theme::sp(0.5)).flex_none().w(px(FOLDED_W)).h_full().py(theme::sp(0.5))
                        .rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                        .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
                        .on_click({ let c = c.clone(); cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| if ev.click_count() == 2 { p.fold(&c, cx) }) })
                        .text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2))
                        .child(switch(format!("fx-on-{unit}"), c.on(), c.name()).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.toggle(&c1, cx) })))
                        .child(tool(format!("fx-open-{unit}"), "▸", &format!("Open {}", c.name())).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.fold(&c2, cx) })))
                        // Name bottom to top; GPUI has no rotated text yet, so the letters stack, every one of them.
                        .children(c.name().chars().map(|ch| div().child(ch.to_string())))
                        .into_any_element()
                }
                Card::Slot { maker, kind, preset, on, key: slot_key, .. } => {
                    let kit_slot = t.fx.iter().find(|s| &s.key == slot_key).cloned();
                    let gear = t.fx.iter().find(|x| &x.key == slot_key && editor_core::hardware::is_hardware(&x.plugin)).cloned();
                    let gear_none = gear.is_none();
                    let configuring = self.configuring.as_deref() == Some(slot_key.as_str());
                    shell(div().id(SharedString::from(format!("fx-{unit}"))))
                    .flex().flex_col().flex_none().w(px(kit_slot.as_ref().and_then(super::kit::card_width).unwrap_or(CARD_W))).h_full().rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                    .border_1().border_color(if picked { theme::c(theme::ACCENT) } else { theme::c(theme::EDGE) })
                    .child(self.title(&tid, c, picked, cx))
                    .child(match &kit_slot { Some(s) if !s.kit => self.sound_line(&t, s, cx), _ => div().into_any_element() })
                    .children({
                        let key = match c { Card::Slot { key, .. } => key.clone(), _ => String::new() };
                        let (text, bad, stopped) = self.badge(&tid, &key, cx).unwrap_or_default();
                        let (t2, k2) = (tid.clone(), key.clone());
                        (!text.is_empty()).then(|| div().flex().items_center().gap(theme::sp(1.)).px(theme::sp(2.)).pt(theme::sp(1.))
                            .text_size(px(theme::T_XS)).text_color(if bad { theme::c(theme::WARNING) } else { theme::c(theme::FG_2) })
                            .child(div().flex_1().min_w_0().child(text))
                            .children(stopped.then(|| tool(format!("fx-reload-{key}"), "Reload", "Reload").px(theme::sp(1.5)).bg(theme::c(theme::FILL_3))
                                .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.reload(&t2, &k2, cx) })))))
                    })
                    .child(div().id(SharedString::from(format!("fx-body-{unit}"))).flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).when(!on, |d| d.opacity(0.55))
                        .children(gear.clone().map(|s| self.hardware_body(&t, &s, cx)))
                        .children(if configuring { None } else { t.fx.iter().find(|x| &x.key == slot_key).and_then(|s| self.card_picture(&t, s, cx)) })
                        .children(if configuring { None } else { match &kit_slot { Some(s) if s.kit => Some(self.kit_body(&t, &s.clone(), cx)), _ => self.knob_grid(&t, c, cx) } })
                        .children(configuring.then(|| t.fx.iter().find(|x| &x.key == slot_key)).flatten().map(|s| self.configure_body(&t, s, cx)))
                        .children(gear_none.then(|| line("Maker", maker.clone()).into_any_element()))
                        .children(gear_none.then(|| line("Kind", kind.clone()).into_any_element()))
                        .children(gear_none.then(|| line("Sound", preset.clone().unwrap_or_else(|| "Its own settings".into())).into_any_element())))
                    .child(self.foot_bar(&t, c, cx))
                    .into_any_element() }
                Card::Rack { id, inner, on, .. } => {
                    let naming = self.naming.as_ref().filter(|(r, _)| r == id).map(|(_, f)| f.clone());
                    let devices = t.racks.iter().find(|r| &r.id == id).is_none_or(|r| r.show_devices);
                    let card = shell(div().id(SharedString::from(format!("fx-{unit}"))));
                    let column = self.view_column(&t, id, cx);
                    let list = devices.then(|| div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).when(!on, |d| d.opacity(0.55)).children(
                        inner.iter().map(|(k, n, son)| {
                            let (k2, n2, son) = (k.clone(), n.clone(), *son);
                            div().flex().flex_col().gap(theme::sp(1.))
                                .child(div().flex().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
                                    .child(switch(format!("fx-on-{k}"), son, n).on_click(cx.listener(move |p, _, _, cx| {
                                        cx.stop_propagation();
                                        let (k, what) = (k2.clone(), format!("Turn {} {}", if son { "Off" } else { "On" }, n2));
                                        p.write(&what, cx, |e, t| e.set_fx_bypass(t, &k, son));
                                    })))
                                    .child(div().flex_1().min_w_0().child(n.clone())))
                                .children(self.slot_knobs(&t, k, cx))
                        }).collect::<Vec<_>>(),
                    ));
                    card
                        .flex().flex_col().flex_none().w(px(CARD_W + RACK_VIEW_W)).h_full().rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                        .border_1().border_color(if picked { theme::c(theme::ACCENT) } else { theme::c(theme::EDGE) })
                        .child(self.title(&tid, c, picked, cx))
                        .child(self.preset_line(&t, id, cx))
                        .children(naming.map(|f| div().p(theme::sp(1.)).child(f)))
                        .child(div().flex().flex_1().min_h_0()
                            .child(column)
                            .child(div().id(SharedString::from(format!("fx-rack-body-{id}"))).flex().flex_col().flex_1().min_w_0().overflow_y_scroll()
                                .children(list)
                                .child(self.macros_block(&t, id, cx))))
                        .into_any_element()
                }
            };
            row.push(el);
        }
        let midi = t.midi;
        let picker = self.pick.is_some().then(|| self.picker(midi, cx).into_any_element());
        let add = mark(div().id("fx-add"))
            .on_drop(cx.listener(|p, d: &FxDrag, w, cx| p.dropped(d, None, w.modifiers().alt, cx)))
            .on_drop(cx.listener(|p, d: &PluginDrag, _, cx| p.dropped_plugin(d, None, cx)))
            .role(gpui::Role::Button)
            .aria_label("Add Plug-in")
            .flex().flex_col().flex_none().items_center().justify_center().gap(theme::sp(1.5)).w(px(ADD_W)).h_full()
            .rounded(px(theme::R2)).border_1().border_dashed().border_color(theme::c(theme::FILL_3))
            .text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2))
            .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
            .on_click(cx.listener(|p, _, w, cx| p.open_picker(Pick::Add, w, cx)))
            .child("+")
            .child(if midi { "Add Plug-in or Instrument" } else { "Add Plug-in" });
        let menu = self.menu.clone().map(|(unit, at)| {
            let items = self.menu_items(&unit, cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(at.0), px(at.1))).child(div().occlude().child(Menu::new("fx-menu", items).min_w(180.).on_close(close))))
        });
        let empty = cards.is_empty().then(|| note(&format!("{} has no plug-ins yet.", t.name)));
        if std::mem::take(&mut self.reveal) { self.scroll.scroll_to_item(row.len() + empty.is_some() as usize); }
        base.children(empty)
            .children(row)
            .child(match picker { Some(p) => p, None => add.into_any_element() })
            .children(menu)
            .children(self.preset_overlay(&t, window, cx))
            .children(self.surf_overlay(cx))
            .into_any_element()
    }
}

fn note(s: &str) -> gpui::Div {
    div().p(theme::sp(2.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pd(id: &str, name: &str, cat: &str) -> PluginDesc {
        PluginDesc { id: id.into(), format: "au".into(), name: name.into(), vendor: "Apple".into(), version: "1".into(), category: cat.into(), tags: None }
    }

    #[test]
    fn the_picker_offers_instruments_only_on_midi_tracks_and_first() {
        let all = vec![pd("1", "AUDelay", "Effect"), pd("2", "DLSMusicDevice", "Instrument"), pd("3", "AUBandpass", "Effect")];
        let names = |v: Vec<&PluginDesc>| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(offered(&all, "", false)), ["AUBandpass", "AUDelay"]);
        assert_eq!(names(offered(&all, "", true)), ["DLSMusicDevice", "AUBandpass", "AUDelay"]);
        assert_eq!(names(offered(&all, "apple delay", false)), Vec::<String>::new());
        assert_eq!(names(offered(&all, "delay", false)), ["AUDelay"]);
        let clap = PluginDesc { format: "CLAP".into(), tags: Some("instrument|synth".into()), category: "".into(), ..pd("4", "Surge", "") };
        assert!(is_instrument(&clap));
    }

    #[test]
    fn a_drop_lands_before_the_card_it_is_on() {
        let s = |k: &str, rack: Option<&str>| FxSlot { key: k.into(), rack: rack.map(str::to_string), ..Default::default() };
        let t = Track { fx: vec![s("a", None), s("b", Some("r")), s("c", Some("r")), s("d", None)], ..Default::default() };
        assert_eq!(drop_index(&t, "d", Some("rack:r")), 1);
        assert_eq!(drop_index(&t, "a", Some("d")), 2);
        assert_eq!(drop_index(&t, "a", None), 3);
        assert_eq!(drop_index(&t, "rack:r", Some("a")), 0);
        assert_eq!(drop_index(&t, "rack:r", None), 2);
    }

    fn kv(i: i64, id: &str) -> KnobView { KnobView { i, id: id.into(), name: id.into(), v: 0.5, text: String::new(), steps: 0, def: None } }

    #[test]
    fn a_card_shows_what_configure_picked_else_the_first_eight() {
        let all: Vec<KnobView> = (0..12).map(|i| kv(i, &format!("p{i}"))).collect();
        assert_eq!(pick_knobs(all.clone(), None).len(), 8);
        let picked = ["p9".to_string(), "gone".to_string(), "p2".to_string()];
        let ids: Vec<String> = pick_knobs(all.clone(), Some(&picked)).into_iter().map(|k| k.id).collect();
        assert_eq!(ids, ["p9", "p2"]);
        assert_eq!(pick_knobs(all, Some(&["gone".to_string()])).len(), 8, "nothing found: the first eight");
    }

    #[test]
    fn the_foot_says_latency_and_cpu() {
        assert_eq!(fmt_latency(96.0), "2.0 ms");
        assert_eq!(foot_text(false, 96.0, Some(0.032), 5), "2.0 ms · CPU 3.2%");
        assert_eq!(foot_text(false, 0.0, Some(0.25), 5), "CPU 25%");
        assert_eq!(foot_text(false, 480.0, None, 5), "Latency 10.0 ms");
        assert_eq!(foot_text(false, 0.0, None, 1), "1 param");
        assert_eq!(foot_text(true, 96.0, Some(0.1), 5), "Asleep: silent");
    }
}
