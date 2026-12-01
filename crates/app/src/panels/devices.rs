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
use crate::kit::{theme, FieldEvent, Menu, MenuItem, TextField};
use applink::msg::PluginDesc;
use gpui::{
    anchored, deferred, div, point, prelude::*, px, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Subscription, Window,
};
use project::edit::{NewFx, RackFields};
use project::types::{FxSlot, Track};
use editor_core::chains;

pub const HEIGHT: f32 = 304.0; // Detail View: a fixed 304 px (Leo 2026-10-28)
const CARD_W: f32 = 196.0; // ds-ok: a device card, as the web's 3 knob columns
const PICKER_W: f32 = 240.0; // ds-ok: the web's picker card
const ADD_W: f32 = 180.0; // ds-ok: the web's Add Plug-in card
const FOLDED_W: f32 = 22.0; // ds-ok: a folded device, Live's strip
/// The picker lists at most this many plug-ins that match.
const LIST_MAX: usize = 60;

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
    doc: Entity<Doc>,
    lib: Option<Entity<Library>>,
    focus: FocusHandle,
    /// Picked cards (units), on the selected track.
    sel: Vec<String>,
    sel_track: Option<String>,
    /// The ··· menu: which unit, where (window px).
    menu: Option<(String, (f32, f32))>,
    pick: Option<Pick>,
    search: Entity<TextField>,
    query: String,
    /// Rename Rack…: which rack, and its name field.
    naming: Option<(String, Entity<TextField>)>,
    /// The chain's sideways scroll; `reveal` brings the picker into view once it is drawn.
    scroll: gpui::ScrollHandle,
    reveal: bool,
    /// The app's connection: what it says of each plug-in (Loading, Not installed, Stopped working) and Reload.
    live: Option<crate::panels::audio::LiveOf>,
    _subs: Vec<Subscription>,
}

impl DevicePanel {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| { let mut f = TextField::new("Search plug-ins", cx); f.lead = Some("⌕".into()); f });
        let subs = vec![
            cx.observe(&doc, |this, doc, cx| {
                // Another track: its own selection, no picker left open.
                let t = doc.read(cx).selected_track.clone();
                if t != this.sel_track { this.sel_track = t; this.sel.clear(); this.pick = None; this.naming = None; }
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
        let sel_track = doc.read(cx).selected_track.clone();
        DevicePanel { doc, lib: None, focus: cx.focus_handle(), sel: vec![], sel_track, menu: None, pick: None, search, query: String::new(), naming: None, scroll: gpui::ScrollHandle::new(), reveal: false, live: None, _subs: subs }
    }
    /// The app's plug-ins, for the picker (without one, Add Plug-in says none are listed).
    pub fn with_library(mut self, lib: Entity<Library>, cx: &mut Context<Self>) -> Self {
        self._subs.push(cx.observe(&lib, |_, _, cx| cx.notify()));
        self.lib = Some(lib);
        self
    }

    /// The app's connection, looked at a few times a second for the cards' status lines.
    pub fn with_live(mut self, live: crate::panels::audio::LiveOf, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut seen = (false, 0);
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let alive = this.update(cx, |p, cx| {
                    let now = p.live.as_ref().and_then(|f| f(cx)).map_or((false, 0), |l| (true, l.chains.lock().unwrap().ticks));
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

    fn track(&self, cx: &gpui::App) -> Option<Track> {
        let d = self.doc.read(cx);
        let id = d.selected_track.as_ref()?;
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| &t.id == id).cloned()
    }
    fn offered(&self, cx: &gpui::App) -> Vec<PluginDesc> {
        let midi = self.track(cx).is_some_and(|t| t.midi);
        let Some(lib) = &self.lib else { return vec![] };
        offered(&lib.read(cx).plugins, &self.query, midi).into_iter().cloned().collect()
    }
    fn write(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut project::edit::Editor, &str)) {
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
    fn dropped(&mut self, d: &FxDrag, target: Option<String>, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        if t.id != d.track || target.as_deref() == Some(d.unit.as_str()) { return; }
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
        v.push(MenuItem::Divider);
        let label = match &card { Card::Rack { name, .. } => format!("Delete {name} and Its Plug-ins"), _ if several => format!("Delete {} Plug-ins", units.len()), c => format!("Delete {}", c.name()) };
        let (this2, u) = (this.clone(), units);
        v.push(MenuItem::new(label, move |_, cx| { let _ = this2.update(cx, |p, cx| { p.menu = None; p.delete(u.clone(), cx) }); }).key("⌫"));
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.track(cx);
        let base = div()
            .id("devices")
            .key_context("Devices")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .gap(theme::sp(1.))
            .h(px(HEIGHT))
            .w_full()
            .p(theme::sp(1.5))
            .bg(theme::c(theme::PAGE))
            .border_t_1()
            .border_color(theme::c(theme::EDGE))
            .text_color(theme::c(theme::FG))
            .overflow_x_scroll()
            .track_scroll(&self.scroll);
        let Some(t) = track else {
            return base.child(note("Select a track to see its plug-ins.")).into_any_element();
        };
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
                .on_drop(cx.listener(move |p, d: &FxDrag, _, cx| p.dropped(d, Some(u1.clone()), cx)))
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
                Card::Slot { maker, kind, preset, on, .. } => shell(div().id(SharedString::from(format!("fx-{unit}"))))
                    .flex().flex_col().flex_none().w(px(CARD_W)).h_full().rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                    .border_1().border_color(if picked { theme::c(theme::ACCENT) } else { theme::c(theme::EDGE) })
                    .child(self.title(&tid, c, picked, cx))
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
                    .child(div().flex().flex_col().gap(theme::sp(1.)).p(theme::sp(2.)).when(!on, |d| d.opacity(0.55))
                        .child(line("Maker", maker.clone()))
                        .child(line("Kind", kind.clone()))
                        .child(line("Sound", preset.clone().unwrap_or_else(|| "Its own settings".into()))))
                    .into_any_element(),
                Card::Rack { id, inner, on, .. } => {
                    let naming = self.naming.as_ref().filter(|(r, _)| r == id).map(|(_, f)| f.clone());
                    shell(div().id(SharedString::from(format!("fx-{unit}"))))
                        .flex().flex_col().flex_none().w(px(CARD_W)).h_full().rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
                        .border_1().border_color(if picked { theme::c(theme::ACCENT) } else { theme::c(theme::EDGE) })
                        .child(self.title(&tid, c, picked, cx))
                        .children(naming.map(|f| div().p(theme::sp(1.)).child(f)))
                        .child(div().flex().flex_col().gap(theme::sp(0.5)).p(theme::sp(2.)).when(!on, |d| d.opacity(0.55)).children(
                            inner.iter().map(|(k, n, son)| {
                                let (k2, n2, son) = (k.clone(), n.clone(), *son);
                                div().flex().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
                                    .child(switch(format!("fx-on-{k}"), son, n).on_click(cx.listener(move |p, _, _, cx| {
                                        cx.stop_propagation();
                                        let (k, what) = (k2.clone(), format!("Turn {} {}", if son { "Off" } else { "On" }, n2));
                                        p.write(&what, cx, |e, t| e.set_fx_bypass(t, &k, son));
                                    })))
                                    .child(div().flex_1().min_w_0().child(n.clone()))
                            }),
                        ))
                        .into_any_element()
                }
            };
            row.push(el);
        }
        let midi = t.midi;
        let picker = self.pick.is_some().then(|| self.picker(midi, cx).into_any_element());
        let add = mark(div().id("fx-add"))
            .on_drop(cx.listener(|p, d: &FxDrag, _, cx| p.dropped(d, None, cx)))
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
}
