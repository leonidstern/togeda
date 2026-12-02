//! Presets and rack macros on the device chain (web arrange/ui/Presets.tsx and TrackView.tsx Macros; Leo 2026-10-29
//! design A, compact rack A). A rack's title bar has the preset line ‹ name ▾ › with Save; its menu lists your rack
//! presets, Save, Save as New Preset…, Rename, Delete and Back to. A plug-in card's ··· menu has Load Preset › (your
//! presets for that plug-in) and Save Preset…. Saving asks a name and the collections (toggled colors) in a sheet.
//! Under a rack's plug-ins sit its macros in use as knobs, "+ Macro" for another, and a macro's name opens the list
//! of parameters it turns. Presets are kept per person in the app's data folder (editor_core::presets); a load or a
//! released knob is one Undo step (project::edit::presets).
use super::devices::DevicePanel;
use crate::kit::{knob, sheet, theme, FieldEvent, Menu, MenuItem, Push, TextField, Tone};
use editor_core::presets::{Compare, CompareStep, Entry, Store, COLLECTIONS};
use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, px, AnyElement, Context, Entity, FontWeight, MouseButton, MouseDownEvent,
    SharedString, Subscription, WeakEntity, Window,
};
use project::edit::presets::{preset_of, same_preset, PresetBody};
use project::edit::RackFields;
use editor_core::rack_view::{self, Part};
use project::types::{FxRack, Track};

const KNOB: f32 = 26.0; // ds-ok: the knob's face, as the mixer's
const KNOB_BOX: f32 = 28.0; // ds-ok: the knob's hit box
const MACROS_W: f32 = 136.0; // ds-ok: a rack's macro column (w-[136px])
const MAPS_W: f32 = 210.0; // ds-ok: Map mode's list beside it (w-[210px])
const NAME_MIN: f32 = 96.0; // ds-ok: ‹ name › takes this much before Compare and the arrow wrap to a second row
const PRESET_MIN: f32 = 232.0; // ds-ok: the preset line's share of a rack's title bar before it wraps under the name
const SHEET_W: f32 = 380.0; // ds-ok: the web's Save sheet is 420, this fits the card row

/// What the ··· of a macro or a rack's preset name opened.
#[derive(Clone, Debug, PartialEq)]
enum PMenu { Rack(String), Macro(String, i64) }

/// The sheet over the window: the name (and collections) of a save, a rename, or a delete to confirm.
#[derive(Clone, Debug, PartialEq)]
enum Ask { Save(String), Rename(String), Delete(String) }

/// A macro's knob being dragged; the value is held until release, then written as one step.
#[derive(Clone, Debug)]
struct MacroDrag { track: String, rack: String, n: i64, y0: f32, v0: f32, moved: bool }

pub struct PresetUi {
    pub(super) store: Store,
    menu: Option<(PMenu, (f32, f32))>,
    ask: Option<Ask>,
    name: Entity<TextField>,
    draft: String,
    colors: i64,
    drag: Option<MacroDrag>,
    live: Option<(String, i64, f32)>,
    compare: Compare,
    /// Map mode (the view column's Map): the rack and the macro a knob click maps to.
    pub(super) map: Option<(String, i64)>,
    /// A macro's name being typed (a double-click on it): rack, macro, field.
    naming: Option<(String, i64, Entity<TextField>)>,
}

impl PresetUi {
    pub fn new(cx: &mut Context<DevicePanel>) -> Self {
        let name = cx.new(|cx| TextField::new("Preset name", cx));
        PresetUi { store: Store::load(), menu: None, ask: None, name, draft: String::new(), colors: 0, drag: None, live: None, compare: Compare::default(), map: None, naming: None }
    }
    /// The sheet's name field: Return saves, Esc cancels.
    pub fn subscribe(&self, cx: &mut Context<DevicePanel>) -> Subscription {
        cx.subscribe(&self.name, |this: &mut DevicePanel, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => this.presets.draft = s.clone(),
                FieldEvent::Submit(s) => { this.presets.draft = s.clone(); this.ask_confirm(cx) }
                FieldEvent::Cancel => this.presets.ask = None,
            }
            cx.notify();
        })
    }
    /// Another store (tests, the guide's screenshots): never written when `Store::memory`.
    pub fn with_store(mut self, s: Store) -> Self { self.store = s; self }
}

/// A click handler on the panel.
fn on(this: &WeakEntity<DevicePanel>, f: impl Fn(&mut DevicePanel, &mut Window, &mut Context<DevicePanel>) + 'static) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
    let this = this.clone();
    move |_, w, cx| { let _ = this.update(cx, |p, cx| f(p, w, cx)); }
}

fn pref_name(v: &Option<serde_json::Value>) -> Option<String> { v.as_ref()?.get("name")?.as_str().map(str::to_string) }
fn pref_id(v: &Option<serde_json::Value>) -> Option<String> { v.as_ref()?.get("id")?.as_str().map(str::to_string) }
fn pref_base(v: &Option<serde_json::Value>) -> Option<PresetBody> { serde_json::from_value(v.as_ref()?.get("base")?.clone()).ok() }

/// Where a unit starts in the chain (index of its first plug-in), also where a preset that replaces it goes.
fn index_of(t: &Track, unit: &str) -> usize {
    match unit.strip_prefix("rack:") {
        Some(r) => t.fx.iter().position(|s| s.rack.as_deref() == Some(r)),
        None => t.fx.iter().position(|s| s.key == unit),
    }.unwrap_or(t.fx.len())
}

/// What a macro is called: its name, else what it turns (the first parameter's name as saved), else "Macro n".
fn macro_name(t: &Track, r: &FxRack, n: usize) -> String {
    let m = &r.macros[n];
    m.name.clone().or_else(|| m.maps.first().map(|x| saved_param(t, &x.slot, &x.param).map_or_else(|| x.param.clone(), |p| p.0))).unwrap_or_else(|| format!("Macro {}", n + 1))
}
/// A parameter's name and shown value as saved with the project (the slot's `info`).
fn saved_param(t: &Track, slot: &str, id: &str) -> Option<(String, String)> {
    let p = t.fx.iter().find(|s| s.key == slot)?.info.as_ref()?.as_array()?.iter().find(|p| p["id"].as_str() == Some(id))?.clone();
    let (name, text, unit) = (p["name"].as_str()?.to_string(), p["text"].as_str().unwrap_or("").to_string(), p["unit"].as_str().unwrap_or(""));
    Some((name, if unit.is_empty() || text.contains(unit) { text } else { format!("{text} {unit}") }))
}

impl DevicePanel {
    fn now_ms() -> f64 { super::now_ms() }

    // ---------- loading and saving ----------

    /// Loads a preset into the chain as one Undo step: it replaces `replace` (a slot key or `rack:<id>`), else lands
    /// at the end.
    pub(crate) fn load_preset(&mut self, id: &str, replace: Option<String>, cx: &mut Context<Self>) {
        let (Some(t), Some(e)) = (self.track(cx), self.presets.store.get(id).cloned()) else { return };
        self.load_body(&t, &e.body, replace, Some(e.pref(&self.user(cx))), &format!("Load Preset {}", e.name), false, cx);
    }
    fn load_body(&mut self, t: &Track, body: &PresetBody, replace: Option<String>, pref: Option<serde_json::Value>, what: &str, own: bool, cx: &mut Context<Self>) -> bool {
        // The same instrument rules as adding a plug-in (`add_at`): only on MIDI tracks, one a track.
        let plugins = self.lib.as_ref().map(|l| l.read(cx).plugins.clone()).unwrap_or_default();
        let inst = body.slots.iter().find(|s| plugins.iter().any(|p| p.id == s.plugin && super::devices::is_instrument(p)));
        if let Some(s) = inst {
            let leaving = |k: &str| match replace.as_deref() { Some(r) => r == k || r.strip_prefix("rack:").is_some_and(|rid| t.fx.iter().any(|x| x.key == k && x.rack.as_deref() == Some(rid))), None => false };
            let why = if !t.midi { Some(format!("{} is an instrument: put it on a MIDI track.", s.name)) }
                else if t.fx.iter().any(|x| x.inst && !leaving(&x.key)) { Some(format!("{} has an instrument already: swap it, or add another MIDI track.", t.name)) }
                else { None };
            if let Some(why) = why { self.doc.update(cx, |d, _| d.last_step = Some(why)); return false; }
        }
        let index = replace.as_deref().map_or(t.fx.len(), |u| index_of(t, u));
        // The preset's plug-in settings come along from where the store keeps them when this project lacks them (a
        // preset saved in another project); a project that has them gives the store a copy (presets saved earlier).
        let have = self.doc.read(cx).edit.plugin_states();
        self.presets.store.keep_states(body, have);
        let more = self.presets.store.states_for(body, have);
        if !more.is_empty() { self.doc.update(cx, |d, _| d.edit.add_plugin_states(more)); }
        let mut made = None;
        self.write(what, cx, |e, tid| made = e.place_preset(tid, body, index, replace.as_deref(), pref.as_ref()));
        let Some(u) = made else { return false };
        // Compare's own replacement keeps the held edits (they follow the new key); any other load that replaces the
        // compared rack ends the compare, and a load elsewhere leaves it alone.
        if own { self.presets.compare.rekey(&u); }
        else if let Some(r) = replace.as_deref() { self.presets.compare.forget(&t.id, r); }
        self.sel = vec![u];
        true
    }

    /// Compare: the preset as saved, and back to the edits (web `backToPreset`).
    fn compare_press(&mut self, unit: &str, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let Some(rack) = unit.strip_prefix("rack:").and_then(|r| t.racks.iter().find(|x| x.id == r)) else { return };
        let (base, now) = (pref_base(&rack.preset), preset_of(&t, unit));
        let changed = matches!((&base, &now), (Some(b), Some(n)) if !same_preset(n, b));
        let before = self.presets.compare.clone();
        let Some(step) = self.presets.compare.press(&t.id, unit, changed, now, base.as_ref()) else { return };
        let (body, what) = match step { CompareStep::Show(b) => (b, "Compare: Preset"), CompareStep::Restore(e) => (e, "Compare: Edits") };
        let pref = rack.preset.clone();
        // The step took the held edits; they stay if the load is refused, so Compare can be retried.
        if !self.load_body(&t, &body, Some(unit.to_string()), pref, what, true, cx) { self.presets.compare = before; }
        cx.notify();
    }
    fn user(&self, cx: &gpui::App) -> String { self.doc.read(cx).edit.ed.user.clone() }

    /// Opens the sheet to name a save of `unit`.
    fn ask_save(&mut self, unit: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let (name, own) = match unit.strip_prefix("rack:") {
            Some(r) => { let k = t.racks.iter().find(|x| x.id == r); (pref_name(&k.and_then(|k| k.preset.clone())).or_else(|| k.map(|k| k.name.clone())).unwrap_or_default(), k.and_then(|k| k.preset.clone())) }
            None => { let s = t.fx.iter().find(|s| s.key == unit); (pref_name(&s.and_then(|s| s.preset.clone())).or_else(|| s.map(|s| s.name.clone())).unwrap_or_default(), s.and_then(|s| s.preset.clone())) }
        };
        let colors = pref_id(&own).and_then(|i| self.presets.store.get(&i).map(|e| e.colors)).unwrap_or(0);
        self.open_sheet(Ask::Save(unit.to_string()), name, colors, window, cx);
    }
    fn open_sheet(&mut self, ask: Ask, name: String, colors: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.presets.draft = name.clone();
        self.presets.colors = colors;
        self.presets.ask = Some(ask.clone());
        if !matches!(ask, Ask::Delete(_)) {
            self.presets.name.update(cx, |f, cx| { f.set_text(name, cx); f.select_whole(cx); });
            let h = gpui::Focusable::focus_handle(self.presets.name.read(cx), cx);
            window.focus(&h, cx);
        }
        cx.notify();
    }
    /// Save, Rename or Delete in the sheet.
    fn ask_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.presets.ask.take() else { return };
        let name = self.presets.draft.trim().to_string();
        match ask {
            Ask::Save(unit) => if !name.is_empty() { self.save_unit(&unit, &name, self.presets.colors, cx) },
            Ask::Rename(id) => {
                if self.presets.store.rename(&id, &name) {
                    // The rack or slot that came from it says the new name.
                    let Some(t) = self.track(cx) else { return };
                    // Only the name changes: the reference keeps the settings it was loaded with (`base`).
                    let mut units: Vec<(String, serde_json::Value)> = vec![];
                    for r in &t.racks { if let (true, Some(p)) = (pref_id(&r.preset).as_deref() == Some(id.as_str()), r.preset.clone()) { units.push((format!("rack:{}", r.id), p)); } }
                    for s in &t.fx { if let (true, Some(p)) = (pref_id(&s.preset).as_deref() == Some(id.as_str()), s.preset.clone()) { units.push((s.key.clone(), p)); } }
                    if !units.is_empty() {
                        for u in &mut units { u.1["name"] = serde_json::Value::String(name.clone()); }
                        self.write(&format!("Rename Preset {name}"), cx, |ed, tid| for (u, pref) in &units { ed.set_preset_ref(tid, u, Some(pref)); });
                    }
                }
            }
            Ask::Delete(id) => self.presets.store.delete(&id),
        }
        cx.notify();
    }
    /// Saves the rack or plug-in as a preset (a same-named one is replaced) and says which preset it is now.
    fn save_unit(&mut self, unit: &str, name: &str, colors: i64, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let id = self.doc.update(cx, |d, _| d.edit.ed.new_id());
        let states = self.doc.read(cx).edit.plugin_states();
        let Some(e) = self.presets.store.save_unit(&t, unit, name, colors, id, Self::now_ms(), states) else { return };
        let by = self.user(cx);
        let u = unit.to_string();
        self.write(&format!("Save Preset {}", e.name), cx, |ed, tid| ed.set_preset_ref(tid, &u, Some(&e.pref(&by))));
        // A saved rack is the preset now: Compare ends (a failed save returned above and keeps the held edits).
        self.presets.compare.forget(&t.id, &u);
        self.doc.update(cx, |d, _| d.last_step = Some(format!("Saved \"{name}\" to your presets.")));
    }

    // ---------- a plug-in card's ··· menu ----------

    /// Load Preset › (your presets for this plug-in, the one loaded checked) and Save Preset….
    pub(super) fn slot_preset_items(&self, t: &Track, key: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(s) = t.fx.iter().find(|s| s.key == key) else { return vec![] };
        let this = cx.entity().downgrade();
        let cur = pref_id(&s.preset);
        let mut load: Vec<MenuItem> = self.presets.store.for_plugin(s).into_iter().map(|e| {
            let (this, id, k) = (this.clone(), e.id.clone(), key.to_string());
            MenuItem::new(e.name.clone(), move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.load_preset(&id, Some(k.clone()), cx) }); })
                .checked(cur.as_deref() == Some(e.id.as_str()))
        }).collect();
        if load.is_empty() { load.push(MenuItem::new("No Presets", |_, _| {}).disabled(true)); }
        let (this2, k) = (this.clone(), key.to_string());
        vec![
            MenuItem::Divider,
            MenuItem::sub("Load Preset", load),
            MenuItem::new("Save Preset…", move |w, cx| { let _ = this2.update(cx, |p, cx| { p.menu = None; p.ask_save(&k, w, cx) }); }),
        ]
    }

    // ---------- a rack's preset line ----------

    /// After a rack's name in its title bar (Presets.tsx PresetLine): ‹ name ⌄ › and then Compare, the save arrow and
    /// `more` (the rack's ···), one row when there is room, else Compare and the rest wrap to the right of a second row.
    pub(super) fn preset_line(&mut self, t: &Track, rack_id: &str, more: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        use crate::kit::glyph::{self, Glyph};
        use super::devices::{arrow, tiny};
        let Some(rack) = t.racks.iter().find(|r| r.id == rack_id) else { return more };
        let this = cx.entity().downgrade();
        let unit = format!("rack:{rack_id}");
        let name = pref_name(&rack.preset);
        let changed = match (pref_base(&rack.preset), preset_of(t, &unit)) { (Some(base), Some(now)) => !same_preset(&now, &base), _ => false };
        self.presets.compare.settle(&t.id, &unit, changed);
        let comparing = self.presets.compare.showing(&t.id, &unit, changed);
        let no_compare = self.presets.compare.disabled(&t.id, &unit, changed);
        let racks: Vec<String> = self.presets.store.racks().iter().map(|e| e.id.clone()).collect();
        let at = pref_id(&rack.preset).and_then(|i| racks.iter().position(|r| *r == i));
        let none = racks.is_empty();
        let step = |dir: i64| {
            let (racks, unit) = (racks.clone(), unit.clone());
            on(&this, move |p, _, cx| {
                if racks.is_empty() { return; }
                let n = racks.len() as i64;
                let i = match at { Some(i) => (i as i64 + dir).rem_euclid(n), None => if dir > 0 { 0 } else { n - 1 } } as usize;
                p.load_preset(&racks[i], Some(unit.clone()), cx);
            })
        };
        let (u2, id2) = (unit.clone(), rack_id.to_string());
        let (this2, this3, this4) = (this.clone(), this.clone(), this.clone());
        let u3 = unit.clone();
        div()
            .flex().flex_1().flex_wrap().items_center().gap_x(theme::sp(0.5)).flex_basis(px(PRESET_MIN)).min_w_0().min_h(theme::sp(5.)).pr(theme::sp(0.5))
            .child(div().flex().flex_1().flex_basis(px(NAME_MIN)).min_w_0().min_h(theme::sp(5.)).items_center().gap(theme::sp(0.5))
                .child(arrow(format!("fx-prev-{rack_id}"), Glyph::Chevron, 90.0, "Previous rack preset", none).on_click(step(-1)))
                .child(div().id(SharedString::from(format!("fx-preset-{rack_id}")))
                    .role(gpui::Role::Button).aria_label(SharedString::from(format!("Presets for rack: {}", name.clone().unwrap_or_else(|| "no preset".into()))))
                    .flex().flex_1().min_w_0().min_h(theme::sp(5.)).items_center().gap(theme::sp(1.)).px(theme::sp(1.)).py(px(theme::LINE_W))
                    .text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS))
                    .hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
                    .on_hover(crate::info::hover("Rack presets: ‹ and › step through them, the name lists them, Compare plays the preset as loaded, the arrow saves."))
                    .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                        let _ = this2.update(cx, |p, cx| { p.presets.menu = Some((PMenu::Rack(id2.clone()), at)); cx.notify(); });
                    })
                    .child(div().min_w_0().text_color(theme::c(if name.is_some() { theme::FG } else { theme::FG_3 })).child(name.clone().unwrap_or_else(|| "No preset".into())))
                    .child(glyph::icon(Glyph::Chevron, 0.0, theme::c(theme::FG_2))))
                .child(arrow(format!("fx-next-{rack_id}"), Glyph::Chevron, -90.0, "Next rack preset", none).on_click(step(1))))
            .child(div().ml_auto().flex().flex_none().min_h(theme::sp(5.)).items_center().gap(theme::sp(0.5))
                .child(tiny(format!("fx-compare-preset-{rack_id}"), "Compare", comparing, no_compare)
                    .when(!no_compare, |d| d.on_click(on(&this4, move |p, _, cx| p.compare_press(&u3, cx)))))
                .child(arrow(format!("fx-save-preset-{rack_id}"), Glyph::Save, 0.0, "Save rack preset", false).on_click(on(&this3, move |p, w, cx| p.ask_save(&u2, w, cx))))
                .child(more))
            .into_any_element()
    }

    /// The rack preset menu: your rack presets to load, then Save, Save as New, Rename, Delete and Back to.
    fn rack_preset_menu(&self, t: &Track, rack_id: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(rack) = t.racks.iter().find(|r| r.id == rack_id) else { return vec![] };
        let this = cx.entity().downgrade();
        let unit = format!("rack:{rack_id}");
        let cur = pref_id(&rack.preset);
        let own = cur.as_ref().and_then(|i| self.presets.store.get(i)).cloned();
        let name = pref_name(&rack.preset);
        let changed = match (pref_base(&rack.preset), preset_of(t, &unit)) { (Some(base), Some(now)) => !same_preset(&now, &base), _ => false };
        let mut v = vec![MenuItem::Heading("Your Rack Presets".into())];
        let list = self.presets.store.racks();
        if list.is_empty() { v.push(MenuItem::new("No Presets", |_, _| {}).disabled(true)); }
        for e in &list {
            let (this, id, u) = (this.clone(), e.id.clone(), unit.clone());
            v.push(MenuItem::new(e.name.clone(), move |_, cx| { let _ = this.update(cx, |p, cx| { p.presets.menu = None; p.load_preset(&id, Some(u.clone()), cx) }); })
                .checked(cur.as_deref() == Some(e.id.as_str())));
        }
        v.push(MenuItem::Divider);
        let item = |label: String, off: bool, f: fn(&mut DevicePanel, &str, &Option<Entry>, &mut Window, &mut Context<DevicePanel>)| {
            let (this, u, own) = (this.clone(), unit.clone(), own.clone());
            MenuItem::new(label, move |w, cx| { let _ = this.update(cx, |p, cx| { p.presets.menu = None; f(p, &u, &own, w, cx) }); }).disabled(off)
        };
        v.push(item(match &own { Some(e) => format!("Save \"{}\"", e.name), None => "Save".into() }, own.is_none() || !changed,
            |p, u, own, _, cx| if let Some(e) = own { let e = e.clone(); p.save_unit(u, &e.name, e.colors, cx) }));
        v.push(item("Save as New Preset…".into(), false, |p, u, _, w, cx| p.ask_save(u, w, cx)));
        v.push(item("Rename Preset…".into(), own.is_none(), |p, _, own, w, cx| if let Some(e) = own { p.open_sheet(Ask::Rename(e.id.clone()), e.name.clone(), 0, w, cx) }));
        v.push(item("Delete Preset…".into(), own.is_none(), |p, _, own, w, cx| if let Some(e) = own { p.open_sheet(Ask::Delete(e.id.clone()), e.name.clone(), 0, w, cx) }));
        let base = pref_base(&rack.preset);
        let (this2, u2, pref) = (this.clone(), unit.clone(), rack.preset.clone());
        v.push(MenuItem::new(match &name { Some(n) => format!("Back to \"{n}\""), None => "Back to the Preset".into() }, move |_, cx| {
            let (Some(base), Some(pref)) = (base.clone(), pref.clone()) else { return };
            let _ = this2.update(cx, |p, cx| {
                p.presets.menu = None;
                let Some(t) = p.track(cx) else { return };
                p.load_body(&t, &base, Some(u2.clone()), Some(pref), "Back to Preset", false, cx);
            });
        }).disabled(!changed));
        v
    }

    // ---------- macros ----------

    /// A rack's macros (TrackView.tsx Macros, Live's Macro Controls): one 136 px column of the ones in use, each its name
    /// over a knob with its value beside it, "+ Macro" for the next, and in Map mode what the chosen one turns beside it.
    pub(super) fn macros_block(&mut self, t: &Track, rack_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(rack) = t.racks.iter().find(|r| r.id == rack_id) else { return div().into_any_element() };
        let this = cx.entity().downgrade();
        let mapping = self.presets.map.as_ref().filter(|(r, _)| r == rack_id).map(|(_, n)| *n);
        let shown: Vec<usize> = (0..rack.macros.len()).filter(|n| rack_view::shown(rack, *n, mapping)).collect();
        let next = (0..rack.macros.len()).find(|n| !rack_view::shown(rack, *n, mapping));
        let naming = self.presets.naming.clone().filter(|(r, _, _)| r == rack_id);
        let rid = rack_id.to_string();
        let live = self.presets.live.clone();
        let lp = self.live.as_ref().and_then(|f| f(cx));
        let cells = shown.into_iter().map(|n| {
            let m = &rack.macros[n];
            let v = live.as_ref().filter(|l| l.0 == rid && l.1 == n as i64).map_or(m.v as f32, |l| l.2);
            let name = macro_name(t, rack, n);
            // One parameter mapped and its plug-in running: its words; else 0 to 127 (the saved words may be older
            // than the macro's value).
            let one = (m.maps.len() == 1).then(|| &m.maps[0]).and_then(|mp| lp.as_ref().and_then(|l| l.plug_params.lock().unwrap().list(&t.id, &mp.slot)
                .and_then(|ps| ps.iter().find(|p| p.id == mp.param).map(|p| if p.unit.is_empty() || p.text.contains(&p.unit) { p.text.clone() } else { format!("{} {}", p.text, p.unit) }))));
            let text = one.filter(|s| !s.is_empty() && live.is_none()).unwrap_or_else(|| format!("{}", (v * 127.0).round() as i64));
            let (this1, this2, r1, r2, tid2) = (this.clone(), this.clone(), rid.clone(), rid.clone(), t.id.clone());
            let picked = mapping == Some(n as i64);
            let field = naming.as_ref().filter(|(_, k, _)| *k == n as i64).map(|(_, _, f)| f.clone());
            let label = div().id(SharedString::from(format!("fx-macro-name-{rid}-{n}"))).role(gpui::Role::Button)
                    .aria_label(SharedString::from(if mapping.is_some() { format!("Macro {}: {name}, map knobs to it", n + 1) } else { format!("Macro {}: {name}, what it turns; double-click renames", n + 1) }))
                    .w_full().min_h(theme::sp(5.)).px(theme::sp(1.)).py(theme::sp(0.5)).rounded(px(theme::R1)).text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS)).text_center()
                    .bg(theme::c(if picked { theme::ACCENT } else if m.maps.is_empty() { theme::FILL_2 } else { theme::FILL_3 }))
                    .text_color(theme::c(if picked { theme::WHITE } else if m.maps.is_empty() { theme::FG_3 } else { theme::FG }))
                    .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                        let (count, r) = (ev.click_count, r1.clone());
                        let _ = this1.update(cx, |p, cx| {
                            if count >= 2 { p.presets.menu = None; p.macro_rename(&r, n as i64, window, cx); }
                            else if p.presets.map.as_ref().is_some_and(|(x, _)| *x == r) { p.presets.map = Some((r, n as i64)); }
                            else { p.presets.menu = Some((PMenu::Macro(r, n as i64), at)); }
                            cx.notify();
                        });
                    })
                    .child(name.clone());
            div().flex().flex_col().flex_none().gap(theme::sp(0.5)).w_full()
                .child(match field { Some(f) => div().w_full().child(f).into_any_element(), None => label.into_any_element() })
                .child(div().flex().items_center().gap(theme::sp(1.5)).w_full()
                    .child(macro_keys(div().id(SharedString::from(format!("fx-macro-knob-{rid}-{n}"))).role(gpui::Role::Slider)
                        .aria_label(SharedString::from(format!("Macro {}: {name}", n + 1))).aria_value(SharedString::from(text.clone()))
                        .aria_numeric_value(v as f64).aria_min_numeric_value(0.0).aria_max_numeric_value(1.0), this.clone(), self.doc.downgrade(), &tid2, &r2, n as i64)
                        .size(px(KNOB_BOX)).flex().flex_none().items_center().justify_center()
                        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let y = f32::from(ev.position.y);
                            if ev.modifiers.alt {
                                // Option-click puts the macro back at 0 (web TrackView's macro knob, def 0), one step.
                                let _ = this2.update(cx, |p, cx| p.macro_reset(&tid2, &r2, n as i64, cx));
                                return;
                            }
                            let _ = this2.update(cx, |p, cx| {
                                let v0 = p.track(cx).and_then(|t| t.racks.iter().find(|x| x.id == r2).map(|x| x.macros[n].v as f32)).unwrap_or(0.0);
                                p.presets.drag = Some(MacroDrag { track: tid2.clone(), rack: r2.clone(), n: n as i64, y0: y, v0, moved: false });
                            });
                        })
                        .cursor(gpui::CursorStyle::ResizeUpDown) // drag up or down
                        .child(canvas(|_, _, _| (), move |b, _, window, _| knob::paint(window, b, v, 0.0, false)).size(px(KNOB))))
                    .child(div().flex_1().min_w_0().text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS)).text_color(theme::c(theme::FG)).line_clamp(2).child(text)))
        }).collect::<Vec<_>>();
        let (this3, r3) = (this.clone(), rid.clone());
        div().id(SharedString::from(format!("fx-macros-{rid}"))).flex().flex_none().h_full().gap(theme::sp(2.)).p(theme::sp(1.5)).bg(theme::c(theme::FILL_2))
            .child(div().id(SharedString::from(format!("fx-macros-list-{rid}"))).flex().flex_col().flex_none().w(px(MACROS_W)).gap(theme::sp(1.5)).overflow_y_scroll()
                .children(cells)
                .children(next.map(|n| div().id(SharedString::from(format!("fx-macro-add-{rid}"))).role(gpui::Role::Button).aria_label("Add a macro")
                    .flex().flex_none().items_center().justify_center().min_h(theme::sp(6.)).rounded(px(theme::R1)).border_1().border_dashed().border_color(theme::c(theme::FILL_4))
                    .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).hover(|s| s.bg(theme::ca(theme::WHITE, 0.06)))
                    .child("+ Macro")
                    .on_click(on(&this3, move |p, _, cx| {
                        let r = r3.clone();
                        p.write("Add Macro", cx, |e, tid| e.set_rack(tid, &r, RackFields { macro_count: Some(n as i64 + 1), ..Default::default() }));
                        if p.presets.map.as_ref().is_some_and(|(x, _)| *x == r) { p.presets.map = Some((r, n as i64)); }
                    })))))
            .children(mapping.map(|n| self.map_list(t, rack, n as usize, cx)))
            .into_any_element()
    }

    /// Map mode under the macros: what to do, and what the chosen macro turns, each with Unmap (TrackView.tsx MacroMaps).
    fn map_list(&self, t: &Track, rack: &FxRack, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let name = macro_name(t, rack, n);
        let live = self.live.as_ref().and_then(|f| f(cx));
        let maps = rack.macros.get(n).map(|m| m.maps.clone()).unwrap_or_default();
        let rows = maps.into_iter().filter_map(|m| {
            let s = t.fx.iter().find(|s| s.key == m.slot && s.rack.as_deref() == Some(rack.id.as_str()))?;
            let param = live.as_ref().and_then(|l| l.plug_params.lock().unwrap().list(&t.id, &s.key).and_then(|v| v.iter().find(|p| p.id == m.param).map(|p| p.name.clone())))
                .or_else(|| s.info.as_ref().and_then(|v| v.as_array()).and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(m.param.as_str()))).and_then(|p| p["name"].as_str()).map(String::from))
                .unwrap_or_else(|| m.param.clone());
            let slot = if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() };
            let (this, r, k, p) = (this.clone(), rack.id.clone(), s.key.clone(), m.param.clone());
            Some(div().flex().items_center().gap(theme::sp(1.)).text_size(px(theme::T_XS))
                .child(div().flex_1().min_w_0().text_color(theme::c(theme::FG)).child(format!("{slot}: {param}")))
                .child(super::devices::tiny(SharedString::from(format!("fx-macro-unmap-{}-{}", s.key, m.param)), "Unmap", false, false).text_color(theme::c(theme::FG_2)).on_click(on(&this, move |pn, _, cx| {
                    let (r, k, p) = (r.clone(), k.clone(), p.clone());
                    pn.write(&format!("Unmap Macro {}", n + 1), cx, |e, tid| e.unmap_macro(tid, &r, n as i64, &k, &p));
                }))))
        }).collect::<Vec<_>>();
        div().flex().flex_col().flex_none().w(px(MAPS_W)).gap(theme::sp(1.5)).pl(theme::sp(2.)).border_l_1().border_color(theme::c(theme::EDGE))
            .child(div().text_size(px(theme::T_XS)).line_height(px(16.8)).text_color(theme::c(theme::FG_2)) // ds-ok: the web's own leading and offsets here
                .child(format!("Click a knob in this rack's plug-ins to map it to {name}. Click a mapped knob again to unmap it.")))
            .children(rows)
            .into_any_element()
    }

    /// Double-click on a macro's name: its name in a field; Return keeps it (empty: named after what it turns), Esc leaves it.
    fn macro_rename(&mut self, rack: &str, n: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let now = t.racks.iter().find(|r| r.id == rack).and_then(|r| r.macros.get(n as usize)).and_then(|m| m.name.clone()).unwrap_or_default();
        let f = cx.new(|cx| { let mut f = TextField::new("Macro name", cx); f.inline(theme::T_XS, 20.0, false); f.set_text(now, cx); f.select_whole(cx); f });
        let r = rack.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let (r, name) = (r.clone(), rack_view::rename(s));
                    this.write(&format!("Rename Macro {}", n + 1), cx, |e, tid| e.set_macro_name(tid, &r, n, name.as_deref()));
                    this.presets.naming = None;
                }
                FieldEvent::Cancel => this.presets.naming = None,
                FieldEvent::Changed(_) => {}
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.presets.naming = Some((rack.to_string(), n, f));
    }

    /// The rack's view column (Live's): Macros and Devices show or hide those parts, Map while the macros show; each
    /// written bottom to top in a 22 px column.
    pub(super) fn view_column(&mut self, t: &Track, rack_id: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(rack) = t.racks.iter().find(|r| r.id == rack_id) else { return div().into_any_element() };
        let this = cx.entity().downgrade();
        let mapping = self.presets.map.as_ref().is_some_and(|(r, _)| r == rack_id);
        let button = |p: &Self, part: Part, word: &'static str, lit: bool, window: &mut Window| {
            let (this, r) = (this.clone(), rack_id.to_string());
            p.view_button(format!("fx-view-{word}-{rack_id}"), word, lit, false, window).on_click(on(&this, move |p, _, cx| p.rack_view(&r, part, cx)))
        };
        let (r, start) = (rack_id.to_string(), rack_view::map_start(rack));
        let macros = button(self, Part::Macros, "Macros", !rack.folded && rack.show_macros, window);
        let devices = button(self, Part::Devices, "Devices", !rack.folded && rack.show_devices, window);
        let map = (!rack.folded && rack.show_macros).then(|| self.view_button(format!("fx-view-Map-{rack_id}"), "Map", mapping, true, window).on_click(on(&this, move |p, _, cx| {
            p.presets.map = if mapping { None } else { Some((r.clone(), start)) };
            cx.notify();
        })));
        div().flex().flex_col().flex_none().items_center().w(px(super::devices::VIEW_W)).gap(px(theme::LINE_W)).py(px(theme::LINE_W)).bg(theme::c(theme::FILL_2))
            .child(macros)
            .child(devices)
            .children(map.map(|m| div().flex().flex_col().items_center().child(div().h(theme::sp(1.5))).child(m)))
            .into_any_element()
    }
    fn rack_view(&mut self, rack: &str, part: Part, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let Some(r) = t.racks.iter().find(|x| x.id == rack) else { return };
        if rack_view::ends_map(r, part) && self.presets.map.as_ref().is_some_and(|(x, _)| x == rack) { self.presets.map = None; }
        let (folded, m, d) = rack_view::toggle(r, part);
        let what = match (part, if part == Part::Macros { m } else { d }) {
            (Part::Macros, true) => "Show Macros", (Part::Macros, false) => "Hide Macros",
            (Part::Devices, true) => "Show Devices", (Part::Devices, false) => "Hide Devices",
        };
        let id = rack.to_string();
        self.write(what, cx, |e, tid| e.set_rack(tid, &id, RackFields { folded: Some(folded), show_macros: Some(m), show_devices: Some(d), ..Default::default() }));
    }

    /// A click on a knob of a rack's plug-in in Map mode: maps it to the chosen macro, or unmaps it. True when mapped.
    pub(super) fn map_click(&mut self, t: &Track, key: &str, param: &str, now: f64, cx: &mut Context<Self>) -> bool {
        let Some(rack) = t.fx.iter().find(|s| s.key == key).and_then(|s| s.rack.clone()) else { return false };
        let Some((_, n)) = self.presets.map.clone().filter(|(r, _)| *r == rack) else { return false };
        if param.is_empty() { return true; }
        let on = t.racks.iter().find(|r| r.id == rack).and_then(|r| r.macros.get(n as usize)).is_some_and(|m| m.maps.iter().any(|x| x.slot == key && x.param == param));
        let (k, p) = (key.to_string(), param.to_string());
        self.write(&format!("{} Macro {}", if on { "Unmap" } else { "Map" }, n + 1), cx, |e, tid| e.map_macro(tid, &rack, n, &k, &p, now, true));
        true
    }
    /// Which macro turns a parameter of a rack's plug-in, and whether it is the one Map mode maps to.
    pub(super) fn macro_of(&self, t: &Track, key: &str, param: &str) -> Option<(i64, bool)> {
        let rack = t.fx.iter().find(|s| s.key == key)?.rack.clone()?;
        let r = t.racks.iter().find(|r| r.id == rack)?;
        let n = r.macros.iter().position(|m| m.maps.iter().any(|x| x.slot == key && x.param == param))? as i64;
        Some((n, self.presets.map.as_ref().is_some_and(|(x, k)| *x == rack && *k == n)))
    }

    /// What macro `n` turns: each plug-in of the rack and its parameters (those with a value, those it turns), a tick
    /// on the ones turned by this macro; picking one maps it, picking it again takes it off.
    fn macro_menu(&self, t: &Track, rack_id: &str, n: i64, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(rack) = t.racks.iter().find(|r| r.id == rack_id) else { return vec![] };
        let this = cx.entity().downgrade();
        let mine = &rack.macros[n as usize].maps;
        let mut slots: Vec<&project::types::FxSlot> = t.fx.iter().filter(|s| s.rack.as_deref() == Some(rack_id)).collect();
        slots.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
        let mut v: Vec<MenuItem> = vec![MenuItem::Heading(format!("Macro {} turns", n + 1).into())];
        let live = self.live.as_ref().and_then(|f| f(cx));
        for s in slots {
            // Every parameter the running plug-in reports (name and value now), then saved values and mappings.
            let listed = live.as_ref().and_then(|l| l.plug_params.lock().unwrap().list(&t.id, &s.key).cloned()).unwrap_or_default();
            let mut params: Vec<(String, String, f64)> = listed.into_iter().filter(|p| !p.id.is_empty()).map(|p| (p.id, p.name, p.v)).collect();
            let mut more: Vec<String> = s.params.keys().cloned().collect();
            for m in rack.macros.iter().flat_map(|m| m.maps.iter()).filter(|m| m.slot == s.key) { more.push(m.param.clone()); }
            more.sort();
            for id in more {
                if !params.iter().any(|p| p.0 == id) { let v = s.params.get(&id).copied().unwrap_or(0.0); params.push((id.clone(), id, v)); }
            }
            let items: Vec<MenuItem> = if params.is_empty() { vec![MenuItem::new("No parameters set yet", |_, _| {}).disabled(true)] } else {
                params.into_iter().map(|(param, label, now)| {
                    let on = mine.iter().any(|m| m.slot == s.key && m.param == param);
                    let (this, r, k, p) = (this.clone(), rack_id.to_string(), s.key.clone(), param.clone());
                    MenuItem::new(label, move |_, cx| {
                        let _ = this.update(cx, |pn, cx| {
                            pn.presets.menu = None;
                            let (r, k, p) = (r.clone(), k.clone(), p.clone());
                            pn.write(&format!("{} Macro {}", if on { "Unmap" } else { "Map" }, n + 1), cx, |e, tid| e.map_macro(tid, &r, n, &k, &p, now, true));
                        });
                    }).checked(on)
                }).collect()
            };
            v.push(MenuItem::sub(if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() }, items));
        }
        v.push(MenuItem::Divider);
        let maps = mine.clone();
        let (this2, r2) = (this.clone(), rack_id.to_string());
        v.push(MenuItem::new("Unmap All", move |_, cx| {
            let _ = this2.update(cx, |pn, cx| {
                pn.presets.menu = None;
                let (r, maps) = (r2.clone(), maps.clone());
                pn.write(&format!("Unmap Macro {}", n + 1), cx, |e, tid| for m in &maps { e.unmap_macro(tid, &r, n, &m.slot, &m.param) });
            });
        }).disabled(mine.is_empty()));
        v
    }

    /// A drag on a macro's knob: 150 px up for the whole travel, 600 with Shift.
    pub(super) fn macro_drag_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = self.presets.drag.as_mut() else { return };
        if ev.pressed_button != Some(MouseButton::Left) { return; }
        let v = knob::drag(d.v0, d.y0 - f32::from(ev.position.y), ev.modifiers.shift);
        d.moved = true;
        self.presets.live = Some((d.rack.clone(), d.n, v));
        cx.notify();
    }
    /// Option-click on a macro's knob: back to 0, written with what it turns, one Undo step.
    pub(super) fn macro_reset(&mut self, track: &str, rack: &str, n: i64, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx).filter(|t| t.id == track) else { return };
        let Some(r) = t.racks.iter().find(|r| r.id == rack) else { return };
        if r.macros.get(n as usize).is_none_or(|m| m.v == 0.0) { return; }
        let name = macro_name(&t, r, n as usize);
        let (tr, rk) = (track.to_string(), rack.to_string());
        self.doc.update(cx, |doc, cx| doc.write(&format!("Reset {name}"), cx, |e| e.set_macro_value(&tr, &rk, n, 0.0)));
        cx.notify();
    }
    /// A key on a focused macro knob, or VoiceOver's up and down: a step, written with what it turns, one Undo step.
    pub(super) fn macro_key(&mut self, track: &str, rack: &str, n: i64, step: crate::kit::access::Nudge, fine: bool, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx).filter(|t| t.id == track) else { return };
        let Some(r) = t.racks.iter().find(|r| r.id == rack) else { return };
        let Some(m) = r.macros.get(n as usize) else { return };
        let v = knob::key_step(m.v as f32, step, fine, 0) as f64;
        if v == m.v { return; }
        let name = macro_name(&t, r, n as usize);
        let (tr, rk) = (track.to_string(), rack.to_string());
        self.doc.update(cx, |doc, cx| doc.write(&format!("Turn {name}"), cx, |e| e.set_macro_value(&tr, &rk, n, v)));
        cx.notify();
    }
    /// Release: the value is written with what it turns, one Undo step.
    pub(super) fn macro_drag_end(&mut self, cx: &mut Context<Self>) {
        let (d, live) = (self.presets.drag.take(), self.presets.live.take());
        let (Some(d), Some((_, _, v))) = (d, live) else { return };
        if !d.moved { return; }
        // On the track the drag started on, even if the selection moved meanwhile.
        let name = self.track(cx).filter(|t| t.id == d.track).and_then(|t| t.racks.iter().find(|r| r.id == d.rack).map(|r| macro_name(&t, r, d.n as usize))).unwrap_or_else(|| format!("Macro {}", d.n + 1));
        self.doc.update(cx, |doc, cx| doc.write(&format!("Turn {name}"), cx, |e| e.set_macro_value(&d.track, &d.rack, d.n, v as f64)));
    }

    // ---------- the menus and the sheet ----------

    /// What floats over the chain: the rack preset menu or a macro's, and the sheet over the whole window.
    pub(super) fn preset_overlay(&mut self, t: &Track, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        // The Mac's own menu in the Mac app (shown after this frame); ours elsewhere.
        if crate::kit::menu::native(cx) && let Some((m, at)) = self.presets.menu.take() {
            let items = match &m { PMenu::Rack(r) => self.rack_preset_menu(t, r, cx), PMenu::Macro(r, n) => self.macro_menu(t, r, *n, cx) };
            crate::kit::menu::pop_after(items, at, 0., window, cx);
        }
        if let Some((m, at)) = self.presets.menu.clone() {
            let items = match &m { PMenu::Rack(r) => self.rack_preset_menu(t, r, cx), PMenu::Macro(r, n) => self.macro_menu(t, r, *n, cx) };
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.presets.menu = None; cx.notify(); }); };
            out.push(deferred(anchored().position(point(px(at.0), px(at.1))).child(div().occlude().child(Menu::new("fx-preset-menu", items).min_w(180.).on_close(close)))).into_any_element());
        }
        if let Some(ask) = self.presets.ask.clone() {
            let vp = window.viewport_size();
            let this = cx.entity().downgrade();
            let (title, ok, tone) = match &ask {
                Ask::Save(u) => (if u.starts_with("rack:") { "Save Rack Preset" } else { "Save Plug-in Preset" },
                    if self.presets.store.entries.iter().any(|e| e.name.to_lowercase() == self.presets.draft.trim().to_lowercase() && e.is_rack() == u.starts_with("rack:")) { "Replace Preset" } else { "Save Preset" }, Tone::Main),
                Ask::Rename(_) => ("Rename Preset", "Rename", Tone::Main),
                Ask::Delete(_) => ("Delete Preset", "Delete", Tone::Danger),
            };
            let delete_name = if let Ask::Delete(id) = &ask { self.presets.store.get(id).map(|e| e.name.clone()) } else { None };
            let body = div().flex().flex_col().gap(theme::sp(2.5))
                .children(delete_name.map(|n| div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2))
                    .child(format!("\"{n}\" goes from your presets. Racks and plug-ins already loaded with it keep their settings."))))
                .when(!matches!(ask, Ask::Delete(_)), |d| d.child(sheet::field_row_to("Name", 90., &self.presets.name, div().w(theme::sp(60.)).child(self.presets.name.clone()), None, cx)))
                .when(matches!(ask, Ask::Save(_)), |d| d.child(sheet::field_row("Collections", 90., self.collections(cx), Some("Kept on this Mac, for every project.".into()))))
                .child(div().flex().justify_end().gap(theme::sp(2.))
                    .child(Push::new("preset-cancel", "Cancel").on_click(on(&this, |p, _, cx| { p.presets.ask = None; cx.notify() })))
                    .child(Push::new("preset-ok", ok).tone(tone).disabled(!matches!(ask, Ask::Delete(_)) && self.presets.draft.trim().is_empty())
                        .on_click(on(&this, |p, _, cx| p.ask_confirm(cx)))));
            out.push(deferred(anchored().position(gpui::Point::default()).child(
                div().occlude().relative().w(vp.width).h(vp.height).font_weight(FontWeight::NORMAL).child(sheet::sheet(title, SHEET_W, body)))).into_any_element());
        }
        out
    }

    /// The five collections as toggled colors: a square of the color and its name, lit grey while on.
    fn collections(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let colors = [theme::DANGER.rgb, theme::TRACK[0], theme::WARNING.rgb, theme::LEVEL.rgb, theme::ACCENT.rgb];
        div().flex().flex_wrap().gap(theme::sp(1.)).children(COLLECTIONS.iter().enumerate().map(|(i, name)| {
            let on = self.presets.colors & (1 << i) != 0;
            div().flex().items_center().gap(theme::sp(0.5))
                .child(div().size(theme::sp(2.)).rounded(px(theme::R1)).bg(theme::c(colors[i])))
                .child(Push::new(format!("preset-color-{i}"), *name).small().tone(if on { Tone::Lit } else { Tone::Plain })
                    .on_click(on_toggle(&this, i)))
        })).into_any_element()
    }
}

fn on_toggle(this: &WeakEntity<DevicePanel>, i: usize) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
    on(this, move |p, _, cx| { p.presets.colors ^= 1 << i; cx.notify() })
}

/// A macro knob takes the arrow keys (Shift finer, Home and End) and VoiceOver's Increment and Decrement, as the old
/// React Aria slider did.
fn macro_keys(el: gpui::Stateful<gpui::Div>, me: gpui::WeakEntity<DevicePanel>, doc: gpui::WeakEntity<crate::panels::state::Doc>, track: &str, rack: &str, n: i64) -> gpui::Stateful<gpui::Div> {
    use crate::kit::access::{self, Nudge};
    let (m1, t1, r1) = (me.clone(), track.to_string(), rack.to_string());
    let (t2, r2) = (track.to_string(), rack.to_string());
    let el = crate::panels::state::held_steps(el.focusable(), Some(doc)).on_key_down(move |ev: &gpui::KeyDownEvent, _, cx| {
        if let Some((step, fine)) = access::nudge(ev) { cx.stop_propagation(); m1.update(cx, |p, cx| p.macro_key(&t1, &r1, n, step, fine, cx)).ok(); }
    });
    access::on_step(el, move |step: Nudge, _, cx| { me.update(cx, |p, cx| p.macro_key(&t2, &r2, n, step, false, cx)).ok(); })
}
