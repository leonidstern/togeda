//! A plug-in card's body from its look (Leo 2026-12-03, "do recs and look presets" on the lab page "Plug-in card
//! system": CF with CD and CE inside it, AA, AD, AE). The body is a grid of units (a unit is a knob cell, 56 pt), 3
//! units tall, 1 to 6 wide, and holds only the kit's controls. editor_core::look finds the layers (what this person
//! tries, the project's look, Mine, the device's, Auto) and fills what's gone; this draws the slots and owns:
//! - the title bar's search on big plug-ins (find any parameter, pin it) and the page line;
//! - Ask Agent for a Look… (the body turns into a prompt; Claude writes a look file, checked, played at once with Back
//!   and Keep at the foot);
//! - Edit Look (the grid shows, slots drag and resize on a quarter unit, a tray of what isn't on the card and what a
//!   slot can be, a line to ask Claude for a change, Revert and Done);
//! - the Look menu (the foot's "Look: …", and Look › in the card's ··· and right-click menus): Auto, this project's,
//!   Mine (a pick plays as a try until Keep), Edit Look, Save Look….
use crate::kit::ScrollBar;
use super::card::{self, pin_dot, tiny, tiny_said, Fit, COL_W};
use super::*;
use crate::kit::icon::{self, Icon};
use editor_core::look::{self as lk, Kind, Look, ParamData, Placed, Resolved, Source};
use editor_core::picture::{self as pic, Picture};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use editor_core::look::Device;

/// One unit of the card grid: a knob cell.
pub const U: f32 = COL_W;
/// A row's small knob or switch, its height (a row is 14 pt).
const ROW_MARK: f32 = 12.0; // ds-ok: the knob drawn small in a 14 pt row
/// A slot this tall or less is a 14 pt line: a block's head or a button column's line.
const TIGHT: f32 = lk::ROW as f32 * U + 0.5;
/// From a block's edge to the well inside it (the block's 1 pt margin and 2 pt of fill).
const BLOCK_IN: f32 = 3.0; // ds-ok: a block's margin plus its fill around the well
const WAS_GRAB: f32 = 7.0; // ds-ok: the "was" line's grab, the line a hair in its middle
pub(super) const CORNER: f32 = 3.0; // ds-ok: Claude's white corner, each arm
const DASH: f32 = 3.0; // ds-ok: the "was" mark's tick along each edge of the row (1 px tall, clear of the words)
/// A title with no switch before it starts a little in.
fn switch_pad(_title: &str) -> bool { false }
/// The body's height (3 units).
pub fn body_h() -> f32 { lk::BODY_H as f32 * U }
/// A body's height in units for `room` px (Auto's, on the row grid, never under 3).
pub fn body_units(room: f32) -> f64 { ((room / U) as f64).max(lk::BODY_H) }
type Me = (String, String);

/// A look this person tries (AA's Claude look, a pick in the Look menu): None is Auto.
#[derive(Clone, Debug)]
pub struct Trying { pub look: Option<Look>, pub source: Source, pub label: String }

/// The prompt in a card's body (AA), or in Edit Look's line.
pub struct Asking { pub track: String, pub key: String, pub field: Entity<TextField> }

/// Edit Look (AD): the draft, the look it started from, the picked slot and the line that asks Claude.
pub struct Editing { pub track: String, pub key: String, pub draft: Look, pub start: Look, pub picked: Option<usize>, pub field: Entity<TextField> }

/// The title bar's search on a card.
pub struct Searching { pub track: String, pub key: String, pub field: Entity<TextField>, pub query: String }

/// A drop-down of the looks: the Look menu (from the foot's "Look: …"), a menu slot's steps (the knob's index in the card's list), the
/// page line's pages.
#[derive(Clone, Debug)]
pub enum Pop { Look(String, String), Steps(String, String, i64), Pages(String, String) }

/// A drag in a card: a slot moved or sized in Edit Look, or an XY's dot.
pub enum Drag {
    Slot { i: usize, resize: bool, x0: f32, y0: f32, at0: [f64; 4] },
    Xy { track: String, key: String, plugin: String, x: KnobView, y: KnobView, bounds: Rc<Cell<(f32, f32, f32, f32)>>, v: (f32, f32) },
}

#[derive(Default)]
pub struct LookUi {
    pub trying: BTreeMap<Me, Trying>,
    pub ask: Option<Asking>,
    pub running: BTreeMap<Me, Arc<AtomicBool>>,
    pub edit: Option<Editing>,
    pub search: Option<Searching>,
    pub page: BTreeMap<Me, usize>,
    /// Save Look…: the name field in the card's foot.
    pub naming: Option<(Me, Entity<TextField>)>,
    pub said: BTreeMap<Me, String>,
    pub pop: Option<(Pop, (f32, f32))>,
    pub drag: Option<Drag>,
    /// Mine per plug-in key (read once, again after a write).
    mine: BTreeMap<String, Option<Look>>,
    /// A device slot's file (its look, groups, choices), by its settings.
    devs: BTreeMap<u64, Option<Rc<Device>>>,
}

impl LookUi {
    /// Reads every Mine again (a look file written outside this panel).
    pub fn forget_mine(&mut self) { self.mine.clear(); }
}

/// What a card draws: the parameters as a look sees them, the resolved body, the picture and an EQ's band.
pub struct CardLook { pub params: Vec<ParamData>, pub r: Resolved, pub pic: Option<Picture>, pub band: Option<usize> }

fn hash(b: &[u8]) -> u64 { use std::hash::{Hash, Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); b.hash(&mut h); h.finish() }

/// The words a card's foot says while a look is tried, edited or named.
#[derive(Clone)]
pub enum FootLook { Says(String), Trying(String), Edit, Naming(Entity<TextField>) }

impl DevicePanel {
    fn me(t: &str, k: &str) -> Me { (t.to_string(), k.to_string()) }

    /// A device slot's file, read from its settings (cached by them).
    fn device_of(&mut self, s: &FxSlot, cx: &gpui::App) -> Option<Rc<Device>> {
        if s.plugin != lk::DEVICE_ID { return None; }
        let raw: Option<Vec<u8>> = match (&s.state, &s.state_hash) { (None, Some(h)) => self.doc.read(cx).edit.plugin_states().get(h).cloned(), _ => None };
        let h = match (&s.state, &raw) { (Some(st), _) => hash(st.as_bytes()), (None, Some(b)) => hash(b), _ => return None };
        let st = s.state.clone();
        self.looks.devs.entry(h).or_insert_with(|| lk::device_file(st.as_deref(), raw.as_deref()).map(Rc::new)).clone()
    }

    /// A device slot's kind (effect, instrument, midi, modulator); None for a plug-in.
    pub(super) fn device_kind(&mut self, s: &FxSlot, cx: &gpui::App) -> Option<String> { self.device_of(s, cx).map(|d| d.kind.clone()) }
    /// A device slot's file, for its displays (picks 15 to 18).
    pub(super) fn device_file(&mut self, s: &FxSlot, cx: &gpui::App) -> Option<Rc<Device>> { self.device_of(s, cx) }

    fn mine_of(&mut self, key: &str) -> Option<Look> {
        self.looks.mine.entry(key.to_string()).or_insert_with(|| lk::dir().and_then(|d| lk::mine(&d, key))).clone()
    }

    /// The card's parameters as a look sees them: the host's id, name, unit and steps, a device's groups and choices.
    pub(super) fn params_of(&mut self, s: &FxSlot, all: &[KnobView], cx: &gpui::App) -> Vec<ParamData> {
        let dev = self.device_of(s, cx);
        let info: BTreeMap<String, String> = s.info.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.get("unit")?.as_str()?.to_string()))).collect()).unwrap_or_default();
        let dp = dev.as_ref().map(|d| lk::look_params(&d.params, &d.groups)).unwrap_or_default();
        all.iter().map(|k| {
            let d = dp.iter().find(|p| p.id == k.id);
            ParamData {
                id: k.id.clone(), name: k.name.clone(), unit: info.get(&k.id).cloned().or_else(|| d.map(|p| p.unit.clone())).unwrap_or_default(),
                steps: if k.steps > 0 { k.steps } else { d.map_or(0, |p| p.steps) }, range: d.and_then(|p| p.range),
                choices: d.map(|p| p.choices.clone()).unwrap_or_default(), group: d.and_then(|p| p.group.clone()), button: d.is_some_and(|p| p.button),
            }
        }).collect()
    }

    /// The card's body from its layers (CF): Edit Look's draft, what this person tries, the project's, Mine, the
    /// device's, else Auto; the pins are Configure's knobs.
    pub(super) fn card_look(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], running: bool, cx: &gpui::App) -> CardLook { self.card_look_h(t, s, all, running, lk::BODY_H, cx) }
    /// The card's look with Auto in a body `h` units tall (the card draws Auto into all its room; look files keep 3).
    pub(super) fn card_look_h(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], running: bool, h: f64, cx: &gpui::App) -> CardLook {
        let mut old = self.look_of(t, s, all, running, cx);
        // An instrument draws no effect's picture (a "Reverb" knob doesn't make it a reverb): its displays are its own.
        if s.inst && !s.kit { old.pic = None; old.band = None; }
        let params = self.params_of(s, all, cx);
        let display = old.pic.as_ref().map(|p| display_of(p, old.band));
        let pins: Vec<String> = s.look.knobs.clone().unwrap_or_default();
        let me = Self::me(&t.id, &s.key);
        if let Some(e) = self.looks.edit.as_ref().filter(|e| e.track == t.id && e.key == s.key) {
            let mut r = lk::apply(&params, &e.draft, false);
            r.source = Source::Mine;
            return CardLook { params, r, pic: old.pic, band: old.band };
        }
        let key = lk::key_of(&s.plugin, &s.name);
        let r = match self.looks.trying.get(&me).cloned() {
            Some(Trying { look: None, source, .. }) => { let mut r = lk::auto_h(&params, &pins, display.as_ref(), h); r.source = source; r }
            trying => {
                let layers = lk::Layers {
                    trying: trying.and_then(|x| x.look.map(|l| (l, x.source))),
                    mine: self.mine_of(&key),
                    device: self.device_of(s, cx).and_then(|d| d.look.clone()),
                };
                lk::resolve_h(&params, &layers, &pins, display.as_ref(), true, h)
            }
        };
        // Pick 8: an Auto card's controls in their ranking (pinned, changed, automated, used, the plug-in's order).
        let r = if r.source == Source::Auto && !self.looks.trying.contains_key(&me) {
            let order = self.rank_of(t, s, &params, &pins, cx);
            if order.iter().copied().eq(0..params.len()) { r } else { lk::auto_ranked(&params, &pins, display.as_ref(), h, &order) }
        } else { r };
        // Pick 15: a device made with Claude that plays notes and has a few knobs is its wave, knobs, voices and glide.
        let r = match self.device_of(s, cx).filter(|d| d.kind == "instrument") {
            Some(d) if r.source == Source::Auto && !self.looks.trying.contains_key(&me) => {
                let shape = d.blocks.iter().find(|b| b.kind == "osc").map_or("saw".to_string(), |b| if b.option.is_empty() { "saw".into() } else { b.option.clone() });
                let order = self.ranks.get(&s.key).filter(|o| o.len() == params.len()).cloned();
                lk::small_inst(&params, &pins, order.as_deref(), h, &shape, d.voices).unwrap_or(r)
            }
            _ => r,
        };
        // Pick 16: a MIDI device's display is its notes: a step sequencer's grid, an arpeggiator's order, else the keys.
        let r = match self.device_of(s, cx).filter(|d| d.kind == "midi") {
            Some(d) if r.source == Source::Auto && !self.looks.trying.contains_key(&me) => {
                let order = self.ranks.get(&s.key).filter(|o| o.len() == params.len()).cloned();
                let (word, dw) = if d.seq_steps(&|_| None).is_some() { ("seq", 4.0) } else if d.arp_order().is_some() { ("arp", 4.0) } else { ("keys", 3.0) };
                lk::midi_card(&params, &pins, order.as_deref(), h, word, dw)
            }
            _ => r,
        };
        // Pick 18: a modulator (kind modulator, or a device with mod outputs such as a sidechain ducker) shows its motion.
        let r = match self.device_of(s, cx).filter(|d| d.kind == "modulator" || !d.mods.is_empty()) {
            Some(_) if r.source == Source::Auto && !self.looks.trying.contains_key(&me) => {
                let order = self.ranks.get(&s.key).filter(|o| o.len() == params.len()).cloned();
                lk::midi_card(&params, &pins, order.as_deref(), h, "motion", 3.0)
            }
            _ => r,
        };
        // Graphic, the default view (Leo 2026-12-04): a plug-in's Auto card is its picture over its top five controls.
        // Devices made with Claude keep their own cards (picks 15, 16, 18) and a kit its pads.
        let plain = r.source == Source::Auto && !self.looks.trying.contains_key(&me) && self.device_of(s, cx).is_none() && !s.kit;
        if plain && self.view == lk::View::Graphic {
            let order = self.rank_of(t, s, &params, &pins, cx);
            let word = if s.inst { Some(lk::inst_word(&params).to_string()) } else { display.as_ref().map(|d| d.word.clone()) };
            let r = lk::graphic(&params, &order, word.as_deref(), h);
            return CardLook { params, r, pic: old.pic, band: old.band };
        }
        // Pick 14: a big instrument's pages are its own parameter groups, a tab each, Macros first, each with its display.
        let r = if s.inst && !s.kit && r.source == Source::Auto && params.len() > lk::SYNTH_MIN && !self.looks.trying.contains_key(&me) { lk::synth_tabs(&params, &pins, h).unwrap_or(r) } else { r };
        CardLook { params, r, pic: old.pic, band: old.band }
    }

    /// A card's ranking (pick 8), made the first time the card shows after its chain opened and kept after, so a control
    /// you can see never moves; another chain shown makes them again.
    fn rank_of(&mut self, t: &Track, s: &FxSlot, params: &[ParamData], pins: &[String], cx: &gpui::App) -> Vec<usize> {
        if self.rank_track.as_deref() != Some(t.id.as_str()) { self.ranks.clear(); self.rank_track = Some(t.id.clone()); }
        if let Some(o) = self.ranks.get(&s.key).filter(|o| o.len() == params.len()) { return o.clone(); }
        let mut sig = lk::Signals::default();
        for p in params {
            if self.claude.contains_key(&(s.key.clone(), p.id.clone())) { sig.changed.insert(p.id.clone()); }
        }
        if let Some(sf) = self.surf.surfs.get(&t.id, &s.key) {
            for (id, was) in &sf.start.p { if s.params.get(id).is_some_and(|now| (now - was).abs() > 1e-6) { sig.changed.insert(id.clone()); } }
        }
        let song = self.doc.read(cx).edit.song();
        let lead = format!("fx:{}:", s.key);
        for l in song.auto_lanes.iter().filter(|l| l.node == t.id) { if let Some(id) = l.target.strip_prefix(&lead) { sig.automated.insert(id.to_string()); } }
        if let Some(u) = self.used.get(&lk::key_of(&s.plugin, &s.name)) { sig.used = u.clone(); }
        let order = lk::ranked(params, pins, &sig);
        self.ranks.insert(s.key.clone(), order.clone());
        order
    }

    /// The chain's view on a card's body: Compact one column, Mix its level controls, Review what Claude changed.
    pub(super) fn apply_view(&self, s: &FxSlot, cl: &mut CardLook, h: f64) {
        use lk::View;
        let keep = |f: &dyn Fn(usize, &ParamData) -> bool| -> Vec<usize> { cl.params.iter().enumerate().filter(|(i, p)| f(*i, p)).map(|(i, _)| i).collect() };
        match self.view {
            View::Graphic | View::Detailed => {}
            // A narrow card shows the first five of its ranking (pick 8); a look of your own keeps its first column.
            View::Compact if cl.r.source == Source::Auto => self.narrow(s, cl, h),
            View::Compact => lk::one_column(&mut cl.r),
            View::Mix => {
                let mut k = keep(&|_, p| lk::is_level(p));
                if k.is_empty() { k = (0..cl.params.len().min(2)).collect(); }
                cl.r = lk::auto_only(&cl.params, &k, h);
                lk::one_column(&mut cl.r);
            }
            View::Review => {
                let k = keep(&|_, p| self.claude.contains_key(&(s.key.clone(), p.id.clone())));
                if !k.is_empty() { cl.r = lk::auto_only(&cl.params, &k, h); }
            }
        }
    }

    /// A narrow Auto card (Compact, and fit on open): the first five of its ranking in one column.
    pub(super) fn narrow(&self, s: &FxSlot, cl: &mut CardLook, h: f64) {
        let order = self.ranks.get(&s.key).filter(|o| o.len() == cl.params.len()).cloned().unwrap_or_else(|| (0..cl.params.len()).collect());
        cl.r = lk::auto_only(&cl.params, &lk::top(&order, lk::NARROW_TOP), h);
        lk::one_column(&mut cl.r);
    }

    /// What the card shows now, as a look file (Save Look…, Edit Look's start).
    fn shown_look(&mut self, track: &str, key: &str, cx: &gpui::App) -> Option<(FxSlot, Vec<ParamData>, Look)> {
        let (t, s) = self.slot_of(track, key, cx)?;
        let (all, running, _) = self.knobs_of_all(&t.id, &s, cx);
        let cl = self.card_look(&t, &s, &all, running, cx);
        let page = self.looks.page.get(&Self::me(track, key)).copied().unwrap_or(0);
        let mut l = lk::to_look(&cl.params, &cl.r, page);
        if l.name.is_none() { l.name = Some(format!("{} look", shown_name(&s))); }
        l.plugin = Some(s.plugin.clone());
        Some((s, cl.params, l))
    }

    // ---------- the body ----------

    /// The card's body: the slots on their grid (Edit Look shows the grid), or the search, or the prompt.
    pub(super) fn look_body(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], cl: &CardLook, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let me = Self::me(&t.id, &s.key);
        let w = cl.r.w as f32 * U;
        if self.looks.ask.as_ref().is_some_and(|a| a.track == t.id && a.key == s.key) || self.looks.running.contains_key(&me) && self.looks.edit.is_none() {
            return self.prompt_body(t, s, w, cx);
        }
        if let Some(q) = self.looks.search.as_ref().filter(|q| q.track == t.id && q.key == s.key).map(|q| (q.field.clone(), q.query.clone())) {
            return self.search_body(t, s, all, &cl.params, cl.r.w, q.0, &q.1, running, cx);
        }
        let editing = self.looks.edit.as_ref().filter(|e| e.track == t.id && e.key == s.key).map(|e| e.picked);
        let page = self.looks.page.get(&me).copied().unwrap_or(0).min(cl.r.pages.len().saturating_sub(1));
        let mut body = div().id(SharedString::from(format!("fx-look-{}", s.key))).relative().flex_none().w(px(w)).h(px(cl.r.h as f32 * U));
        if editing.is_some() { body = body.child(unit_grid(cl.r.w)); }
        let n = cl.r.slots.len();
        let paged: Vec<Placed> = cl.r.pages.get(page).map(|p| p.slots.clone()).unwrap_or_default();
        // Blocks are boxes under the slots inside them: drawn first, whatever the look's order.
        let mut order: Vec<(usize, &Placed)> = cl.r.slots.iter().chain(paged.iter()).enumerate().collect();
        order.sort_by_key(|(_, p)| p.kind != Kind::Block);
        for (i, p) in order {
            let el = self.slot_el(t, s, all, cl, p, page, running, cx);
            let (x, y, sw, sh) = (p.at[0] as f32 * U, p.at[1] as f32 * U, p.at[2] as f32 * U, p.at[3] as f32 * U);
            let mut slot = div().absolute().left(px(x)).top(px(y)).w(px(sw)).h(px(sh)).child(el);
            if let Some(picked) = editing.filter(|_| i < n) {
                slot = slot.child(self.edit_overlay(i, p.at, picked == Some(i), cx));
            }
            body = body.child(slot);
        }
        body.into_any_element()
    }

    /// One slot's control.
    #[allow(clippy::too_many_arguments)]
    fn slot_el(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], cl: &CardLook, p: &Placed, page: usize, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (sw, sh) = (p.at[2] as f32 * U, p.at[3] as f32 * U);
        if let Some(gone) = &p.gone {
            return div().size_full().p(theme::sp(0.5)).child(crate::info::tip(div().id(SharedString::from(format!("fx-gone-{}-{gone}", s.key))), format!("{gone} isn't in this version of {}: Edit Look or Ask Agent can fill this place", shown_name(s)))
                .size_full().flex().flex_col().items_center().justify_center().gap(theme::sp(0.5)).px(theme::sp(1.)).rounded(px(theme::R1))
                .border_1().border_dashed().border_color(theme::c(theme::WARNING))
                .child(icon::glyph(Icon::Info, crate::kit::theme::ICON).text_color(theme::c(theme::WARNING)))
                .child(words(&format!("{gone}: gone"), theme::FG_2).text_center())).into_any_element();
        }
        let k = p.param.and_then(|i| all.get(i)).cloned();
        // Beside a picture names go Live-short ("Band 2 Frequency" is "Freq"); elsewhere a knob keeps its whole name.
        let label = p.label.clone().or_else(|| k.as_ref().filter(|_| cl.pic.is_none() && matches!(p.kind, Kind::Knob | Kind::LargeKnob)).map(|k| k.name.clone()));
        match p.kind {
            Kind::Knob | Kind::LargeKnob => match k {
                Some(k) => self.knob_fit(t, s, &k, true, running, if p.kind == Kind::LargeKnob || p.at[2] >= 2.0 { Fit::Large(label, p.pinned) } else { Fit::Unit(label, p.pinned) }, cx),
                None => div().into_any_element(),
            },
            Kind::Toggle => match k { Some(k) => self.toggle_el(t, s, &k, label, sh <= TIGHT, p.pinned, cl.params.get(p.param.unwrap_or(0)).is_some_and(|d| d.button), running, cx), None => div().into_any_element() },
            Kind::TwoStep => match k { Some(k) => self.two_step_el(t, s, &k, &cl.params[p.param.unwrap_or(0)], running, cx), None => div().into_any_element() },
            Kind::Menu => match k { Some(k) if sh <= TIGHT => self.corner_menu_el(t, s, &k, running, cx), Some(k) => self.menu_el(t, s, &k, if sw < 2.0 * U { Some(String::new()) } else { label }, running, cx), None => div().into_any_element() },
            Kind::Field => match k { Some(k) => self.field_el(t, s, &k, label, sw < 1.5 * U, running, cx), None => div().into_any_element() },
            Kind::Meter => match k {
                Some(k) => meter_el(&label.unwrap_or_else(|| pic::short_name(&k.name)), &k.text, k.v, p.squash, sh).into_any_element(),
                None => div().into_any_element(),
            },
            Kind::Xy => match (k, p.param_y.and_then(|i| all.get(i)).cloned()) {
                (Some(x), Some(y)) => self.xy_el(t, s, x, y, running, cx),
                _ => div().into_any_element(),
            },
            Kind::Display if p.picture.as_deref().is_some_and(super::synth::is_synth_word) => self.synth_display(t, s, all, cl, p, page, sh, cx),
            Kind::Display => match &cl.pic {
                Some(pc) => div().size_full().p(theme::sp(0.5)).child(self.picture_box(t, s, pc, cl.band, sh - f32::from(theme::sp(1.)), cx)).into_any_element(),
                None => div().size_full().p(theme::sp(0.5)).child(div().size_full().flex().items_center().justify_center().rounded(px(theme::R1)).bg(theme::c(theme::PAGE))
                    .child(words("No picture", theme::FG_2))).into_any_element(),
            },
            Kind::Heading => div().relative().size_full().flex().items_end().px(theme::sp(0.5))
                .child(div().text_size(px(theme::T_MICRO)).line_height(px(crate::kit::theme::TS_LABEL.lead)).font_weight(FontWeight::NORMAL).text_color(theme::c(theme::FG_2)).whitespace_nowrap().overflow_hidden().child(p.text.clone().unwrap_or_default()))
                .child(crate::kit::line::edge(crate::kit::line::Side::Bottom)).into_any_element(),
            Kind::Page => self.page_line(t, s, &cl.r, page, sw, cx),
            Kind::Search => {
                let (tid, key) = (t.id.clone(), s.key.clone());
                div().size_full().flex().items_center().px(theme::sp(0.5)).child(crate::info::tip(div().id(SharedString::from(format!("fx-look-search-slot-{}", s.key))), "Search every parameter of this plug-in")
                    .w_full().h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
                    .child(icon::glyph(Icon::Search, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2)))
                    .child(words(&format!("Search {} parameters", cl.params.len()), theme::FG_2))
                    .on_click(cx.listener(move |p, _, w, cx| { cx.stop_propagation(); p.open_search(&tid, &key, w, cx) }))).into_any_element()
            }
            Kind::Pads => div().size_full().flex().items_center().justify_center().child(words("Pads: a kit's", theme::FG_2)).into_any_element(),
            Kind::Row => match (k, p.param.and_then(|i| cl.params.get(i)).cloned()) {
                (Some(k), Some(pd)) => self.row_el(t, s, &k, &pd, p.label.clone(), p.pinned, running, cx),
                _ => div().into_any_element(),
            },
            Kind::Block => self.block_el(t, s, k, p.text.clone().unwrap_or_default(), running, cx),
        }
    }

    /// A value moved by something else is in the track's color (inks, pick 5): a lane plays it, a macro or a device turns it.
    pub(super) fn ink_of(&self, t: &Track, s: &FxSlot, k: &KnobView, cx: &Context<Self>) -> Option<gpui::Hsla> {
        if k.id.is_empty() { return None; }
        let song = self.doc.read(cx).edit.song();
        let lane = song.auto_lanes.iter().any(|l| l.node == t.id && l.target.strip_prefix("fx:").and_then(|r| r.strip_prefix(s.key.as_str())).and_then(|r| r.strip_prefix(':')) == Some(k.id.as_str()));
        let moved = t.fx.iter().any(|d| project::edit::mod_maps(d).iter().any(|m| m.slot == s.key && m.param == k.id));
        (lane || moved || self.macro_of(t, &s.key, &k.id).is_some()).then(|| theme::c(project::PALETTE[t.color.rem_euclid(project::PALETTE.len() as i64) as usize]))
    }

    /// Sets a parameter as a finished knob drag does: the plug-in plays it, the project keeps it, one Undo step.
    fn set_param(&mut self, t: &str, s: &FxSlot, k: &KnobView, v: f32, cx: &mut Context<Self>) {
        if crate::midimap_link::on() { if !k.id.is_empty() { crate::midimap_link::arm(editor_core::midimap_targets::param_key(t, &s.key, &k.id)); } return; }
        self.knob = Some(self.drag_of(t, s, k, 0.0));
        self.knob_to(v, cx);
        self.knob_end(cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn toggle_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, label: Option<String>, tight: bool, pinned: bool, button: bool, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
        let name = label.unwrap_or_else(|| pic::short_name(&k.name));
        if button { return self.button_el(t, s, k, name, pinned, running, cx); }
        let on = k.v >= 0.5;
        // In a block's button column (14 pt lines, Reels' buttons) a button fills its line less a hair each side.
        div().relative().size_full().flex().items_center().justify_center().map(|d| if tight { d.px(px(BLOCK_IN)).py(px(theme::LINE_W)) } else { d.px(theme::sp(0.5)) })
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-toggle-{}-{}", s.key, k.i))), format!("{}: {}. Click to switch it.", k.name, if on { "on" } else { "off" }))
                .role(gpui::Role::Switch).aria_label(SharedString::from(k.name.clone())).aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                .flex().items_center().justify_center().w_full().map(|d| if tight { d.h_full() } else { d.h(px(theme::H_CTL_XS)) }).px(theme::sp(1.)).rounded(px(theme::R1))
                .text_size(px(theme::T_MICRO)).whitespace_nowrap().overflow_hidden().text_ellipsis()
                .bg(theme::c(if on { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if on { theme::ON_ACCENT } else { theme::FG }))
                .when(!running, |d| d.opacity(theme::O_DIM))
                .child(name)
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, if k2.v >= 0.5 { 0.0 } else { 1.0 }, cx) }))))
            .when(pinned, |d| d.child(pin_dot()))
            .into_any_element()
    }

    /// A device's momentary button (`button = true`): lit while the mouse holds it, 1 to the plug-in only then.
    #[allow(clippy::too_many_arguments)]
    fn button_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, name: String, pinned: bool, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let held = self.knob.as_ref().is_some_and(|d| d.held && d.track == t.id && d.key == s.key && d.i == k.i) || k.v >= 0.5;
        let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
        div().relative().size_full().flex().items_center().justify_center().px(theme::sp(0.5))
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-button-{}-{}", s.key, k.i))), format!("{}: hold to press (on while held).", k.name))
                .role(gpui::Role::Button).aria_label(SharedString::from(k.name.clone())).aria_toggled(if held { gpui::Toggled::True } else { gpui::Toggled::False })
                .flex().items_center().justify_center().w_full().h(px(theme::H_CTL_XS)).px(theme::sp(1.)).rounded(px(theme::R2))
                .text_size(px(theme::T_MICRO)).whitespace_nowrap().overflow_hidden()
                .bg(theme::c(if held { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if held { theme::ON_ACCENT } else { theme::FG }))
                .when(!running, |d| d.opacity(theme::O_DIM))
                .child(name)
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.button_down(&tid, &s2, &k2, cx) }))))
            .when(pinned, |d| d.child(pin_dot()))
            .into_any_element()
    }

    fn two_step_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, pd: &ParamData, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let n = pd.steps.clamp(2, 3);
        let at = (k.v * (n - 1) as f32).round() as i64;
        let mut row = div().w_full().h(px(theme::H_CTL_SM)).flex().p(px(theme::LINE_W)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2));
        for j in 0..n {
            let lit = j == at;
            let word = pd.choices.get(j as usize).cloned().unwrap_or_else(|| if lit { k.text.clone() } else { format!("{}", j + 1) });
            let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
            row = row.child(crate::info::tip(div().id(SharedString::from(format!("fx-two-{}-{}-{j}", s.key, k.i))), format!("{}: {word}", k.name))
                .role(gpui::Role::Button).aria_label(SharedString::from(format!("{} {word}", k.name)))
                .flex_1().min_w_0().h_full().flex().items_center().justify_center().rounded(px(theme::R1)).whitespace_nowrap().overflow_hidden()
                .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_XS)).text_color(theme::c(if lit { theme::FG } else { theme::FG_2 }))
                .child(word)
                .when(running && !lit, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, j as f32 / (n - 1) as f32, cx) }))));
        }
        div().size_full().flex().items_center().px(theme::sp(0.5)).when(!running, |d| d.opacity(theme::O_DIM)).child(row).into_any_element()
    }

    fn menu_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, label: Option<String>, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (tid, key, i) = (t.id.clone(), s.key.clone(), k.i);
        let name = label.unwrap_or_else(|| pic::short_name(&k.name));
        div().size_full().flex().items_center().px(theme::sp(0.5)).when(!running, |d| d.opacity(theme::O_DIM))
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-menu-{}-{}", s.key, k.i))), format!("{}: {}. Click for its steps.", k.name, k.text))
                .role(gpui::Role::ComboBox).aria_label(SharedString::from(k.name.clone()))
                .w_full().h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
                .when(!name.is_empty(), |d| d.child(words(&name, theme::FG_2).flex_none()))
                .child(words(&k.text, theme::FG).flex_1().min_w_0())
                .child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON).flex_none().text_color(theme::c(theme::FG_2)))
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.looks.pop = Some((Pop::Steps(tid.clone(), key.clone(), i), (f32::from(ev.position.x), f32::from(ev.position.y))));
                    cx.notify();
                }))))
            .into_any_element()
    }

    /// A block's tiny corner menu (Reels, Leo's pin): its group's mode in the right half of the block's head, the
    /// value and a chevron only, white words on the block fill; a click opens the steps.
    fn corner_menu_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (tid, key, i) = (t.id.clone(), s.key.clone(), k.i);
        div().size_full().flex().items_center().justify_end().px(px(BLOCK_IN)).when(!running, |d| d.opacity(theme::O_DIM))
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-corner-{}-{}", s.key, k.i))), format!("{}: {}. Click for its steps.", k.name, k.text))
                .role(gpui::Role::ComboBox).aria_label(SharedString::from(k.name.clone()))
                .min_w_0().flex().items_center().gap(theme::sp(0.5))
                .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_MICRO)).line_height(px(theme::T_MICRO)).text_color(theme::c(theme::WHITE)).child(k.text.clone()))
                .child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON).flex_none().text_color(theme::c(theme::FG_2)))
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.looks.pop = Some((Pop::Steps(tid.clone(), key.clone(), i), (f32::from(ev.position.x), f32::from(ev.position.y))));
                    cx.notify();
                }))))
            .into_any_element()
    }

    /// A number to drag; in a one-unit cell (a small instrument's glide, pick 15) its name stands above it as a knob's does.
    #[allow(clippy::too_many_arguments)]
    fn field_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, label: Option<String>, narrow: bool, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
        let turning = self.knob.as_ref().filter(|d| d.track == t.id && d.key == s.key && d.i == k.i).is_some();
        let text = if turning { self.knob_text(t, &s.key, k.i, cx).unwrap_or(k.text.clone()) } else { k.text.clone() };
        let name = label.unwrap_or_else(|| pic::short_name(&k.name));
        div().size_full().flex().items_center().px(theme::sp(0.5)).when(!running, |d| d.opacity(theme::O_DIM))
            .when(narrow, |d| d.flex_col().justify_center().gap(theme::sp(0.5)).child(words(&name, theme::FG_2)))
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-field-{}-{}", s.key, k.i))), format!("{} {text}: drag up or down (Shift: fine) · double-click: its default", k.name))
                .role(gpui::Role::Slider).aria_label(SharedString::from(format!("{} {text}", k.name)))
                .w_full().h(px(theme::H_CTL_SM)).flex().items_center().justify_between().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
                .when(turning, |d| d.bg(theme::c(theme::FILL_4)))
                .when(narrow, |d| d.justify_center())
                .when(!narrow, |d| d.child(words(&name, theme::FG_2).min_w_0()))
                .child(words(&text, if turning { theme::ACCENT } else { theme::WHITE }).flex_none())
                .when(running, |d| d.cursor(gpui::CursorStyle::ResizeUpDown).on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.knob_down(&tid, &s2, &k2, f32::from(ev.position.y), crate::kit::value_press(ev.click_count, ev.modifiers.alt) == crate::kit::ValuePress::Reset, cx)
                }))))
            .into_any_element()
    }

    /// A row (pick 20, Leo 2026-12-04 "ok build it", the Steps card's way): a 14 pt line in the block's black well, a
    /// small knob or switch at its start, the name on the left and the value on the right edge, 10 pt with tabular
    /// digits. The value is white, blue only while it is held (C3). A knob drags up or down as Live's numbers do (Shift
    /// fine, Option-click its default, arrows step it when focused); two steps switch on a click; more
    /// steps open a menu of them.
    #[allow(clippy::too_many_arguments)]
    fn row_el(&mut self, t: &Track, s: &FxSlot, k: &KnobView, pd: &ParamData, label: Option<String>, pinned: bool, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let act = lk::row_act(pd);
        let held = self.knob.as_ref().is_some_and(|d| d.track == t.id && d.key == s.key && d.i == k.i);
        let v = self.knob.as_ref().filter(|_| held).map(|d| d.v).unwrap_or(k.v);
        let text = if held { self.knob_text(t, &s.key, k.i, cx).unwrap_or(k.text.clone()) } else if k.text.is_empty() && act == Kind::Toggle { if v >= 0.5 { "On".into() } else { "Off".into() } } else { k.text.clone() };
        // A long name goes Live-short ("Band 2 Frequency" is "Freq") so the value keeps its place on the right edge.
        let name = label.unwrap_or_else(|| if k.name.chars().count() > 14 { pic::short_name(&k.name) } else { k.name.clone() });
        let can = running && self.macro_of(t, &s.key, &k.id).is_none();
        let ink = self.ink_of(t, s, k, cx);
        let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
        // Card system pick 5: Claude's mark is a white corner (a shape, never a color); "was" is a dashed line where the
        // value stood before this surf or before Claude's ask. A click on it goes back.
        let claude = self.claude.get(&(s.key.clone(), k.id.clone())).copied();
        let surf_was = self.surf.surfs.get(&t.id, &s.key).and_then(|sf| sf.start.p.get(&k.id).copied());
        let was = surf_was.or(claude.flatten()).map(|w| w as f32).filter(|w| !held && act == Kind::Knob && (w - v).abs() > 0.004);
        let mut words = match act {
            Kind::Toggle => format!("{}: {text}. Click to switch it.", k.name),
            Kind::Menu => format!("{}: {text}. Click for its steps.", k.name),
            _ => format!("{} {text}: drag up or down (Shift: fine) · Option-click: its default", k.name),
        };
        if claude.is_some() { words.push_str(" · Claude set it (white corner)"); }
        if was.is_some() { words.push_str(" · the marks at its edges show where it was: click them to go back"); }
        let z0 = lk::zero_of(pd);
        let mark: gpui::AnyElement = match act {
            Kind::Toggle => div().flex_none().size(px(ROW_MARK)).flex().items_center().justify_center()
                .child(div().size(px(ROW_MARK - 4.0)).map(|d| if v >= 0.5 { d.bg(theme::c(theme::ACCENT)) } else { d.border_1().border_color(theme::c(theme::FG_3)) })).into_any_element(), // ds-ok: an off switch, drawn as a ring
            Kind::Menu => div().flex_none().size(px(ROW_MARK)).flex().items_center().justify_center().text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child("≡").into_any_element(),
            _ => gpui::canvas(|_, _, _| (), move |b, _, window, _| crate::kit::knob::paint_lit(window, b, v, z0, !can && ink.is_none(), if held { theme::c(theme::ACCENT) } else { ink.unwrap_or(theme::c(theme::FG_2)) })).flex_none().size(px(ROW_MARK)).into_any_element(),
        };
        let role = match act { Kind::Toggle => gpui::Role::Switch, Kind::Menu => gpui::Role::ComboBox, _ => gpui::Role::Slider };
        // Segments (3 or 4 short choices) take the value's place: every choice shown, the picked one lit, a click picks.
        let segs = lk::segments_of(pd).map(|cs| {
            let n = cs.len();
            let at = (v * (n - 1) as f32).round() as usize;
            let mut seg = div().flex_none().h(px(ROW_MARK)).flex().gap(px(theme::LINE_W));
            for (j, c) in cs.iter().enumerate() {
                let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
                seg = seg.child(div().id(SharedString::from(format!("fx-seg-{}-{}-{j}", s.key, k.i))).px(theme::sp(1.)).h_full().flex().items_center().rounded(px(theme::R1))
                    .bg(theme::c(if j == at { theme::FILL_4 } else { theme::FILL_2 })).text_color(theme::c(if j == at { theme::WHITE } else { theme::FG_2 })).child(c.clone())
                    .when(can && j != at, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, j as f32 / (n - 1) as f32, cx) }))));
            }
            seg
        });
        // The Level field (Ferro's pin): a knob's row fills to its value, from the middle for a pan or a range across zero.
        let level = (act == Kind::Knob).then(|| {
            let z = lk::zero_of(pd);
            let (a, b) = if v >= z { (z, v) } else { (v, z) };
            div().absolute().top_0().bottom_0().left(gpui::relative(a)).w(gpui::relative((b - a).max(0.0)))
                .bg(if held { theme::c(theme::ACCENT_PICK) } else { ink.map(|c| c.opacity(theme::O_DISABLED)).unwrap_or(theme::c(theme::FILL_2)) })
        });
        let me = cx.entity().downgrade();
        let held_doc = self.doc.downgrade();
        let row = crate::info::tip(div().id(SharedString::from(format!("fx-row-{}-{}", s.key, k.i))), words).role(role)
            .aria_label(SharedString::from(format!("{} {text}", k.name)))
            .relative().size_full().flex().items_center().gap(theme::sp(1.)).pl(px(theme::LINE_W)).pr(theme::sp(1.))
            .bg(theme::c(theme::PAGE))
            .child(div().absolute().bottom_0().left_0().right_0().h(px(theme::LINE_W)).bg(theme::c(theme::LINE_GRID_WELL)))
            .text_size(px(theme::T_MICRO)).line_height(px(theme::T_MICRO))
            .when(!running, |d| d.opacity(theme::O_DIM))
            .children(level)
            .when(claude.is_some(), |d| d
                // In the row's top right corner, clear of the knob's ring and above the value.
                .child(div().absolute().top_0().right_0().w(px(CORNER)).h(px(theme::LINE_W)).bg(theme::c(theme::WHITE)))
                .child(div().absolute().top_0().right_0().w(px(theme::LINE_W)).h(px(CORNER)).bg(theme::c(theme::WHITE))))
            .children(was.map(|w| {
                let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
                div().id(SharedString::from(format!("fx-was-{}-{}", s.key, k.i))).absolute().top_0().bottom_0().left(gpui::relative(w)).ml(px(-(WAS_GRAB / 2.0).floor())).w(px(WAS_GRAB))
                    .child(gpui::canvas(|_, _, _| (), |b, _, window, _| {
                        // Two ticks lying along the row's top and bottom edges, a hair tall: a 14 pt row's words reach
                        // within 2 pt of its edges, so a standing dash ran into their letters ("Inpu¦t").
                        let x = b.origin.x + px((WAS_GRAB / 2.0).floor() - (DASH / 2.0).floor());
                        let ink = theme::c(theme::FG_2);
                        for y in [b.origin.y, b.origin.y + b.size.height - px(theme::LINE_W)] {
                            window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(x, y), gpui::size(px(DASH), px(theme::LINE_W))), ink));
                        }
                    }).size_full())
                    .when(can, |d| d.cursor(gpui::CursorStyle::Arrow).on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, w, cx) })))
            }))
            .child(if segs.is_some() { div().flex_none().size(px(ROW_MARK)).into_any_element() } else { mark })
            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG_2)).child(name))
            .map(|d| match segs { Some(sg) => d.child(sg), None => d.child(div().flex_none().whitespace_nowrap().text_color(if held { theme::c(theme::ACCENT) } else { ink.unwrap_or(theme::c(theme::WHITE)) }).child(text)) });
        // A pin's dot sits at the row's start, clear of the value (Auto's pins are their own block).
        let _ = pinned;
        let row = match act {
            Kind::Toggle => row.when(can, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, if k2.v >= 0.5 { 0.0 } else { 1.0 }, cx) }))),
            Kind::Menu => row.when(can && lk::segments_of(pd).is_none(), |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.looks.pop = Some((Pop::Steps(tid.clone(), s2.key.clone(), k2.i), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            }))),
            _ => row.when(can, |d| crate::panels::state::held_steps(d.focusable(), Some(held_doc.clone()))
                .cursor(gpui::CursorStyle::ResizeUpDown)
                .on_key_down(cx.listener({ let (t, s, k) = (t.id.clone(), s.clone(), k.clone()); move |p, ev: &gpui::KeyDownEvent, _, cx| {
                    if let Some((n, fine)) = crate::kit::access::nudge(ev) { cx.stop_propagation(); p.knob_key(&t, &s, &k, n, fine, cx); }
                } }))
                .on_a11y_action(gpui::AccessibleAction::Increment, { let (me, t, s, k) = (me.clone(), t.id.clone(), s.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Up, false, cx)).ok(); } })
                .on_a11y_action(gpui::AccessibleAction::Decrement, { let (me, t, s, k) = (me.clone(), t.id.clone(), s.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Down, false, cx)).ok(); } })
                .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.knob_down(&tid, &s2, &k2, f32::from(ev.position.y), crate::kit::value_press(ev.click_count, ev.modifiers.alt) == crate::kit::ValuePress::Reset, cx)
                }))),
        };
        div().size_full().px(px(BLOCK_IN)).child(row).into_any_element()
    }

    /// A block (pick 20): a titled box in the block fill, a step darker than the card (C1's three steps: card, block,
    /// black well). Its head is 14 pt: the block's own switch when it has one, then the title.
    fn block_el(&mut self, t: &Track, s: &FxSlot, k: Option<KnobView>, title: String, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let on = k.as_ref().is_none_or(|k| k.v >= 0.5);
        let switch = k.map(|k| {
            let (tid, s2, k2) = (t.id.clone(), s.clone(), k.clone());
            crate::info::tip(div().id(SharedString::from(format!("fx-block-switch-{}-{}", s.key, k.i))), format!("{title}: {}. Click to switch it.", if on { "on" } else { "off" }))
                .role(gpui::Role::Switch).aria_label(SharedString::from(title.clone())).aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                .flex_none().size(px(ROW_MARK)).flex().items_center().justify_center()
                .child(div().size(px(ROW_MARK - 4.0)).map(|d| if on { d.bg(theme::c(theme::ACCENT)) } else { d.border_1().border_color(theme::c(theme::FG_3)) })) // ds-ok: an off switch, drawn as a ring
                .when(running, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.set_param(&tid, &s2, &k2, if k2.v >= 0.5 { 0.0 } else { 1.0 }, cx) })))
        });
        div().size_full().p(px(theme::LINE_W)).child(div().size_full().rounded(px(theme::R1)).bg(theme::c(theme::FILL_2_SOLID))
            .child(div().h(px(lk::ROW as f32 * U)).flex().items_center().gap(theme::sp(1.)).px(px(theme::LINE_W))
                .children(switch)
                .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_MICRO)).line_height(px(theme::T_MICRO))
                    .font_weight(FontWeight::NORMAL).text_color(theme::c(if on { theme::FG } else { theme::FG_2 })).when(switch_pad(&title), |d| d.pl(theme::sp(0.5))).child(title.clone()))))
            .into_any_element()
    }

    fn xy_el(&mut self, t: &Track, s: &FxSlot, x: KnobView, y: KnobView, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let live = match &self.looks.drag { Some(Drag::Xy { key, x: dx, v, .. }) if *key == s.key && dx.i == x.i => *v, _ => (x.v, y.v) };
        let bounds = Rc::new(Cell::new((0.0f32, 0.0f32, 1.0f32, 1.0f32)));
        let b2 = bounds.clone();
        let (tid, plugin, key) = (t.id.clone(), shown_name(s), s.key.clone());
        let (nx, ny) = (pic::short_name(&x.name), pic::short_name(&y.name));
        let words_ = format!("{} {} · {} {}: drag the dot", x.name, x.text, y.name, y.text);
        div().size_full().p(theme::sp(0.5)).child(crate::info::tip(div().id(SharedString::from(format!("fx-xy-{}-{}", s.key, x.i))), words_)
            .relative().size_full().rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).overflow_hidden()
            .child(gpui::canvas(move |b, _, _| { b2.set((f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width).max(1.0), f32::from(b.size.height).max(1.0))); }, move |b, _, window, _| {
                let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
                let (cx_, cy_) = (ox + live.0 * w, oy + (1.0 - live.1) * h);
                let line = theme::c(theme::FILL_2);
                window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(px(cx_), px(oy)), gpui::size(px(theme::LINE_W), px(h))), line));
                window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(px(ox), px(cy_)), gpui::size(px(w), px(theme::LINE_W))), line));
                let d = f32::from(theme::sp(2.5));
                window.paint_quad(gpui::quad(gpui::Bounds::new(gpui::point(px(cx_ - d / 2.0), px(cy_ - d / 2.0)), gpui::size(px(d), px(d))), gpui::Corners::all(theme::round(d)), theme::c(theme::ACCENT), gpui::Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
            }).size_full())
            .child(div().absolute().bottom(theme::sp(0.5)).left(theme::sp(1.)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child(nx))
            .child(div().absolute().top(theme::sp(0.5)).left(theme::sp(1.)).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2)).child(ny))
            .when(running, |d| d.cursor(gpui::CursorStyle::Crosshair).on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.looks.drag = Some(Drag::Xy { track: tid.clone(), key: key.clone(), plugin: plugin.clone(), x: x.clone(), y: y.clone(), bounds: bounds.clone(), v: (x.v, y.v) });
                p.xy_to(f32::from(ev.position.x), f32::from(ev.position.y), cx);
            })))).into_any_element()
    }

    fn xy_to(&mut self, mx: f32, my: f32, cx: &mut Context<Self>) {
        let Some(Drag::Xy { track, key, x, y, bounds, v, .. }) = self.looks.drag.as_mut() else { return };
        let (ox, oy, w, h) = bounds.get();
        let nv = (((mx - ox) / w).clamp(0.0, 1.0), (1.0 - (my - oy) / h).clamp(0.0, 1.0));
        if nv == *v { return; }
        *v = nv;
        let (t, k, ix, iy) = (track.clone(), key.clone(), x.i, y.i);
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            for (i, val) in [(ix, nv.0), (iy, nv.1)] {
                live.plug_params.lock().unwrap().set(&t, &k, i, val as f64);
                let _ = live.client.send(&ClientMsg::Set { track: t.clone(), key: k.clone(), i: Some(i), id: None, v: val as f64 });
            }
        }
        cx.notify();
    }

    /// The pointer moves over the chain: a slot moved or sized in Edit Look, an XY's dot.
    pub(super) fn look_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let (mx, my) = (f32::from(ev.position.x), f32::from(ev.position.y));
        match self.looks.drag {
            Some(Drag::Xy { .. }) => self.xy_to(mx, my, cx),
            Some(Drag::Slot { i, resize, x0, y0, at0 }) => {
                let Some(e) = self.looks.edit.as_mut() else { return };
                let snap = |d: f32| ((d / U) as f64 / lk::SNAP).round() * lk::SNAP;
                let (dx, dy) = (snap(mx - x0), snap(my - y0));
                let Some(slot) = e.draft.slots.get(i) else { return };
                let info = slot.kind.info();
                let mut at = at0;
                if resize {
                    at[2] = (at0[2] + dx).clamp(info.w.0, info.w.1);
                    at[3] = (at0[3] + dy).clamp(info.h.0, info.h.1);
                    if slot.kind == Kind::Knob { let side = at[2].max(at[3]).round().clamp(1.0, 2.0); at[2] = side; at[3] = side; }
                } else {
                    at[0] = (at0[0] + dx).clamp(0.0, (e.draft.w - at0[2]).max(0.0));
                    at[1] = (at0[1] + dy).clamp(0.0, (lk::BODY_H - at0[3]).max(0.0));
                }
                let fits = at[0] + at[2] <= e.draft.w + 1e-9 && at[1] + at[3] <= lk::BODY_H + 1e-9
                    && !e.draft.slots.iter().enumerate().any(|(j, o)| j != i && lk::overlap(o.at, at));
                if fits && e.draft.slots[i].at != at { e.draft.slots[i].at = at; cx.notify(); }
            }
            None => {}
        }
    }
    /// The pointer lets go: an XY's two values go into the project as one Undo step.
    pub(super) fn look_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.looks.drag.take() else { return };
        if let Drag::Xy { track, key, plugin, x, y, v, .. } = d {
            if (v.0 - x.v).abs() < 1e-6 && (v.1 - y.v).abs() < 1e-6 { return cx.notify(); }
            let (t, k) = (track.clone(), key.clone());
            self.doc.update(cx, |doc, cx| doc.write(&format!("{plugin}: {} and {}", x.name, y.name), cx, |e| {
                e.set_fx_param(&t, &k, &x.id, v.0 as f64, false);
                e.set_fx_param(&t, &k, &y.id, v.1 as f64, true);
            }));
        }
        cx.notify();
    }

    /// A picture in a display slot, `h` tall (an EQ's band picks with a click, as the card's picture always did).
    pub(super) fn picture_box(&mut self, t: &Track, s: &FxSlot, p: &Picture, band: Option<usize>, h: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        div().size_full().rounded(px(theme::R1)).overflow_hidden().child(self.picture_el(t, s, p, band, h, cx)).into_any_element()
    }

    fn page_line(&mut self, t: &Track, s: &FxSlot, r: &Resolved, page: usize, w: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let n = r.pages.len().max(1);
        let name = r.pages.get(page).map(|p| p.name.clone()).unwrap_or_default();
        let me = Self::me(&t.id, &s.key);
        let step = |d: i64| { let me = me.clone(); move |p: &mut DevicePanel, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<DevicePanel>| {
            cx.stop_propagation();
            let at = p.looks.page.get(&me).copied().unwrap_or(0) as i64 + d;
            p.looks.page.insert(me.clone(), at.rem_euclid(n as i64) as usize);
            cx.notify();
        } };
        let (tid, key) = (t.id.clone(), s.key.clone());
        // Named page tabs (pick 3 of the components): when every page's name fits on the line, each is a tab.
        // Past five pages the tabs are the first five, then More (pick 14): it lists the rest.
        let more = r.pages.len() > lk::SYNTH_TABS;
        const MORE_W: f32 = 48.0; // ds-ok: "More" and its chevron at T_MICRO
        let shown = &r.pages[..r.pages.len().min(lk::SYNTH_TABS)];
        if let Some(names) = tab_names(shown, w - f32::from(theme::sp(1.)) - if more { MORE_W } else { 0.0 }) {
            let mut row = div().w(px(w - f32::from(theme::sp(1.)))).h(px(theme::H_CTL_SM)).flex().gap(px(theme::LINE_W)).p(px(theme::LINE_W)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2));
            for (j, nm) in names.into_iter().enumerate() {
                let me = me.clone();
                let lit = j == page;
                row = row.child(crate::info::tip(div().id(SharedString::from(format!("fx-tab-{}-{j}", s.key))), format!("Page {}: {}", j + 1, r.pages[j].name))
                    .role(gpui::Role::Tab).aria_label(SharedString::from(r.pages[j].name.clone())).aria_selected(lit)
                    .flex_1().min_w_0().h_full().flex().items_center().justify_center().rounded(px(theme::R1)).whitespace_nowrap().overflow_hidden()
                    .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_MICRO)).text_color(theme::c(if lit { theme::WHITE } else { theme::FG_2 }))
                    .child(nm)
                    .when(!lit, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.looks.page.insert(me.clone(), j); cx.notify(); }))));
            }
            if more {
                let lit = page >= lk::SYNTH_TABS;
                let (tid, key) = (tid.clone(), key.clone());
                let rest = r.pages[lk::SYNTH_TABS..].iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                row = row.child(crate::info::tip(div().id(SharedString::from(format!("fx-tab-more-{}", s.key))), format!("More pages: {rest}"))
                    .role(gpui::Role::Tab).aria_label("More pages").aria_selected(lit)
                    .flex_none().w(px(MORE_W)).h_full().flex().items_center().justify_center().gap(px(2.0)).rounded(px(theme::R1)) // ds-ok: the chevron's gap
                    .when(lit, |d| d.bg(theme::c(theme::FILL_4))).text_size(px(theme::T_MICRO)).text_color(theme::c(if lit { theme::WHITE } else { theme::FG_2 }))
                    .child("More").child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        p.looks.pop = Some((Pop::Pages(tid.clone(), key.clone()), (f32::from(ev.position.x), f32::from(ev.position.y))));
                        cx.notify();
                    })));
            }
            return div().size_full().flex().items_center().px(theme::sp(0.5)).child(row).into_any_element();
        }
        div().size_full().flex().items_center().px(theme::sp(0.5)).child(div().w(px(w - f32::from(theme::sp(1.)))).h(px(theme::H_CTL_SM)).flex().items_center().gap(theme::sp(0.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2))
            .child(card::arrow(format!("fx-page-prev-{}", s.key), Icon::Chevron, 90.0, "Previous page", n < 2).on_click(cx.listener(step(-1))))
            .child(crate::info::tip(div().id(SharedString::from(format!("fx-page-{}", s.key))), "The card's pages: click for the list")
                .flex().flex_1().min_w_0().items_center().gap(theme::sp(0.5))
                .child(words(&name, theme::FG).font_weight(FontWeight::NORMAL).min_w_0())
                .child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON).flex_none().text_color(theme::c(theme::FG_2)))
                .child(div().flex_1())
                .child(words(&format!("{} of {n}", page + 1), theme::FG_2).flex_none())
                .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    p.looks.pop = Some((Pop::Pages(tid.clone(), key.clone()), (f32::from(ev.position.x), f32::from(ev.position.y))));
                    cx.notify();
                })))
            .child(card::arrow(format!("fx-page-next-{}", s.key), Icon::Chevron, -90.0, "Next page", n < 2).on_click(cx.listener(step(1)))))
            .into_any_element()
    }

    // ---------- search (CF) ----------

    pub(crate) fn open_search(&mut self, track: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.looks.search.as_ref().is_some_and(|q| q.track == track && q.key == key) { self.looks.search = None; return cx.notify(); }
        let field = cx.new(|cx| { let mut f = TextField::new("Search parameters", cx).light(); f.lead = Some("⌕".into()); f });
        self._subs.push(cx.subscribe(&field, |p: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(q) => if let Some(s) = p.looks.search.as_mut() { s.query = q.clone() },
                FieldEvent::Cancel | FieldEvent::Submit(_) => p.looks.search = None,
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&h, cx);
        self.looks.search = Some(Searching { track: track.into(), key: key.into(), field, query: String::new() });
        cx.notify();
    }

    /// The matches as knobs in place of the body; the ring on each pins it (CF's search, lab N200S).
    #[allow(clippy::too_many_arguments)]
    fn search_body(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], params: &[ParamData], w: f64, field: Entity<TextField>, q: &str, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let wds: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
        let hits: Vec<usize> = (0..params.len()).filter(|i| { let n = params[*i].name.to_lowercase(); !wds.is_empty() && wds.iter().all(|x| n.contains(x)) }).collect();
        // Matches as value fields, two units wide (a whole name fits), four rows: drag one to change it.
        let per = ((w / 2.0).floor() as usize).max(1);
        let cw = w as f32 * U / per as f32;
        let room = per * 4;
        let pins: Vec<String> = s.look.knobs.clone().unwrap_or_default();
        let note = if wds.is_empty() { format!("Type to find any of {} parameters · the ring pins one to the card", params.len()) }
            else { format!("{} of {} · the ring pins it", hits.len(), params.len()) };
        let mut grid = div().relative().w(px(w as f32 * U)).h(px(U * 2.0)); // ds-ok: two units of matches
        for (n, i) in hits.iter().take(room).enumerate() {
            let k = &all[*i];
            let pinned = pins.contains(&k.id);
            let (tid, key, id, name) = (t.id.clone(), s.key.clone(), k.id.clone(), k.name.clone());
            let ring = crate::info::tip(div().id(SharedString::from(format!("fx-pin-{}-{}", s.key, k.i))), if pinned { format!("Unpin {name}") } else { format!("Pin {name}: it stays on the card, whatever the look") })
                .role(gpui::Role::Button).aria_label(SharedString::from(format!("Pin {name}"))).flex_none().size(theme::sp(2.5)).rounded(theme::round(f32::from(theme::sp(2.5))))
                .map(|d| if pinned { d.bg(theme::c(theme::ACCENT)) } else { d.border_1().border_color(theme::c(theme::FG_3)) }) // ds-ok: an empty pin dot, drawn as a ring
                .on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.toggle_pin(&tid, &key, &id, &name, cx) }));
            let cell = self.field_el(t, s, k, Some(k.name.clone()), false, running, cx);
            let row_h = U * lk::SNAP as f32 * 2.0;
            grid = grid.child(div().absolute().left(px((n % per) as f32 * cw)).top(px((n / per) as f32 * row_h)).w(px(cw)).h(px(row_h))
                .flex().items_center().pl(theme::sp(0.5)).child(ring).child(div().flex_1().min_w_0().h_full().child(cell)));
        }
        div().flex().flex_col().flex_none().w(px(w as f32 * U)).h(px(body_h()))
            .child(div().h(px(U * lk::SNAP as f32 * 2.0)).flex().items_center().child(field))
            .child(div().h(px(U * lk::SNAP as f32)).flex().items_center().child(words(&note, theme::FG_2)))
            .child(grid)
            .into_any_element()
    }

    /// Pins (or unpins) a parameter: Configure's knobs, shared in the project, one Undo step.
    pub(crate) fn toggle_pin(&mut self, track: &str, key: &str, id: &str, name: &str, cx: &mut Context<Self>) {
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        let mut pins = s.look.knobs.clone().unwrap_or_default();
        let on = !pins.iter().any(|x| x == id);
        if on && pins.len() >= super::look::MAX_KNOBS { self.looks.said.insert(Self::me(track, key), format!("{} pins at most: unpin one first.", super::look::MAX_KNOBS)); return cx.notify(); }
        if on { pins.push(id.to_string()) } else { pins.retain(|x| x != id) }
        let (t, k) = (track.to_string(), key.to_string());
        let what = format!("{}: {} {name}", shown_name(&s), if on { "Pin" } else { "Unpin" });
        self.doc.update(cx, |d, cx| d.write(&what, cx, |e| e.set_fx_look(&t, &k, None, Some((!pins.is_empty()).then_some(pins.as_slice())))));
        cx.notify();
    }

    // ---------- Ask Agent for a Look (AA) ----------

    pub(crate) fn open_ask(&mut self, track: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| { let mut f = TextField::new("Describe the look…", cx).light(); f.breaks = crate::kit::Breaks::Keep; f });
        let (t, k) = (track.to_string(), key.to_string());
        self._subs.push(cx.subscribe(&field, move |p: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(w) if !w.trim().is_empty() => { let w = w.clone(); p.looks.ask = None; p.look_ask(&t, &k, w, cx) }
                FieldEvent::Cancel => p.looks.ask = None,
                _ => {}
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&h, cx);
        self.looks.search = None;
        self.looks.ask = Some(Asking { track: track.into(), key: key.into(), field });
        cx.notify();
    }

    fn prompt_body(&mut self, t: &Track, s: &FxSlot, w: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let me = Self::me(&t.id, &s.key);
        if let Some(stop) = self.looks.running.get(&me).cloned() {
            return div().flex().flex_col().flex_none().gap(theme::sp(1.5)).w(px(w)).h(px(body_h())).justify_center().items_center()
                .child(icon::glyph(Icon::Sparkle, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2)))
                .child(words("Claude is making a look…", theme::FG_2))
                .child(tiny(format!("fx-look-stop-{}", s.key), "Stop", false, false).on_click(move |_, _, _| stop.store(true, Ordering::SeqCst)))
                .into_any_element();
        }
        let Some(field) = self.looks.ask.as_ref().map(|a| a.field.clone()) else { return div().into_any_element() };
        let (t1, k1) = (t.id.clone(), s.key.clone());
        let f2 = field.clone();
        div().flex().flex_col().flex_none().gap(theme::sp(1.)).w(px(w)).h(px(body_h()))
            .child(words("Ask Agent for a look", theme::FG_2))
            .child(div().flex_1().min_h_0().min_w_0().w_full().overflow_hidden().debug_selector(|| "look-ask-field".into()).child(field))
            .child(div().text_size(px(theme::T_MICRO)).line_height(px(super::LEAD_XS)).text_color(theme::c(theme::FG_2)).child("Togeda's controls only: knobs, meters, displays, pads"))
            .child(div().flex().gap(theme::sp(1.)).justify_end()
                .child(tiny(format!("fx-look-cancel-{}", s.key), "Cancel", false, false).on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.looks.ask = None; cx.notify() })))
                .child(tiny_said(format!("fx-look-ask-{}", s.key), "Ask", true, false, "Ask: Claude writes a look for this card from your words; it plays at once, Keep keeps it")
                    .on_click(cx.listener(move |p, _, _, cx| {
                        cx.stop_propagation();
                        let w = f2.read(cx).text().to_string();
                        if w.trim().is_empty() { return; }
                        p.looks.ask = None;
                        p.look_ask(&t1, &k1, w, cx);
                    }))))
            .into_any_element()
    }

    /// Runs Ask Agent for a Look: the person's Claude Code, sealed, in a desk with the plug-in's parameters; only a
    /// look file that checks out comes back. In Edit Look it changes the draft, else it plays as Claude's look.
    pub(super) fn look_ask(&mut self, track: &str, key: &str, words_: String, cx: &mut Context<Self>) {
        let me = Self::me(track, key);
        if self.looks.running.contains_key(&me) { return; }
        let Some((t, s)) = self.slot_of(track, key, cx) else { return };
        let (all, running, _) = self.knobs_of_all(&t.id, &s, cx);
        let cl = self.card_look(&t, &s, &all, running, cx);
        let editing = self.looks.edit.as_ref().is_some_and(|e| e.track == track && e.key == key);
        let base = if editing { self.looks.edit.as_ref().map(|e| e.draft.clone()) } else if cl.r.source == Source::Auto { None } else { Some(lk::to_look(&cl.params, &cl.r, 0)) };
        let desk = std::env::temp_dir().join("togeda-looks").join(format!("{}-{}", lk::key_of(key, ""), super::super::now_ms() as u64));
        let name = shown_name(&s);
        if let Err(e) = lk::write_desk(&desk, &s.plugin, &name, s.kit, &cl.params, base.as_ref()) { self.looks.said.insert(me, format!("Couldn't start: {e}")); return cx.notify(); }
        let prompt = lk::prompt(&name, &words_, &cl.params, base.as_ref());
        let cancel = Arc::new(AtomicBool::new(false));
        self.looks.running.insert(me.clone(), cancel.clone());
        self.looks.said.remove(&me);
        let (params, kit) = (cl.params, s.kit);
        editor_core::trace::log("agent", format!("look {name}"));
        cx.spawn(async move |this, cx| {
            let d2 = desk.clone();
            let done = cx.background_executor().spawn(async move { crate::agents::run_look(&d2, &prompt, &cancel) }).await;
            let _ = this.update(cx, |p, cx| {
                p.looks.running.remove(&me);
                match lk::result(&desk, &params, kit) {
                    Ok(l) => {
                        match p.looks.edit.as_mut().filter(|e| (e.track.clone(), e.key.clone()) == me) {
                            Some(e) => { e.draft = l; e.picked = None; }
                            None => { p.looks.trying.insert(me.clone(), Trying { look: Some(l), source: Source::Claude, label: "Claude's look".into() }); }
                        }
                    }
                    Err(e) => { p.looks.said.insert(me.clone(), if done.ok { e } else { done.message.unwrap_or(e) }); }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    // ---------- Keep, Back, Use in Project ----------

    /// Keep: the look tried becomes Mine (Auto: Mine goes).
    pub(super) fn look_keep(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let me = Self::me(track, key);
        let Some(tr) = self.looks.trying.remove(&me) else { return };
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        let k = lk::key_of(&s.plugin, &s.name);
        let Some(dir) = lk::dir() else { return };
        let r = match &tr.look { Some(l) => lk::write_mine(&dir, &k, l), None => lk::remove_mine(&dir, &k) };
        self.looks.mine.remove(&k);
        let line = match r {
            Err(e) => format!("Couldn't keep the look: {e}"),
            Ok(()) => format!("{} kept as your look for {}", tr.label, shown_name(&s)),
        };
        self.doc.update(cx, |d, cx| { d.last_step = Some(line); cx.notify() });
        cx.notify();
    }
    pub(super) fn look_back(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        self.looks.trying.remove(&Self::me(track, key));
        cx.notify();
    }

    // ---------- Edit Look (AD) ----------

    pub(crate) fn open_edit(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let Some((_, _, l)) = self.shown_look(track, key, cx) else { return };
        let field = cx.new(|cx| TextField::new("Ask Claude for a change…", cx).light());
        let (t, k) = (track.to_string(), key.to_string());
        self._subs.push(cx.subscribe(&field, move |p: &mut Self, f, ev: &FieldEvent, cx| {
            if let FieldEvent::Submit(w) = ev && !w.trim().is_empty() {
                let w = w.clone();
                f.update(cx, |f, cx| f.set_text("", cx));
                p.look_ask(&t, &k, w, cx);
            }
        }));
        self.looks.trying.remove(&Self::me(track, key));
        self.looks.search = None;
        self.looks.ask = None;
        self.looks.edit = Some(Editing { track: track.into(), key: key.into(), start: l.clone(), draft: l, picked: None, field });
        cx.notify();
    }
    /// Done: the draft becomes Mine (checked first).
    pub(super) fn edit_done(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.looks.edit.take() else { return };
        let Some((t, s)) = self.slot_of(&e.track, &e.key, cx) else { return };
        let (all, _, _) = self.knobs_of_all(&t.id, &s, cx);
        let params = self.params_of(&s, &all, cx);
        if let Err(why) = lk::check(&e.draft, &params, s.kit) {
            self.looks.said.insert((e.track.clone(), e.key.clone()), why);
            self.looks.edit = Some(e);
            return cx.notify();
        }
        let k = lk::key_of(&s.plugin, &s.name);
        let line = match lk::dir().map(|d| lk::write_mine(&d, &k, &e.draft)) {
            Some(Ok(())) => format!("Edit Look: kept as your look for {}", shown_name(&s)),
            Some(Err(err)) => format!("Couldn't keep the look: {err}"),
            None => "No home folder for looks.".into(),
        };
        self.looks.mine.remove(&k);
        self.doc.update(cx, |d, cx| { d.last_step = Some(line); cx.notify() });
        cx.notify();
    }
    pub(super) fn edit_revert(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = self.looks.edit.as_mut() { e.draft = e.start.clone(); e.picked = None; }
        cx.notify();
    }

    /// The picked slot and its handles in Edit Look; a press picks it and starts a move (the corner: a resize).
    fn edit_overlay(&mut self, i: usize, at: [f64; 4], picked: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let down = move |resize: bool| move |p: &mut DevicePanel, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<DevicePanel>| {
            cx.stop_propagation();
            if let Some(e) = p.looks.edit.as_mut() { e.picked = Some(i); }
            p.looks.drag = Some(Drag::Slot { i, resize, x0: f32::from(ev.position.x), y0: f32::from(ev.position.y), at0: at });
            cx.notify();
        };
        div().absolute().top_0().left_0().size_full().rounded(px(theme::R1)).cursor(gpui::CursorStyle::OpenHand)
            .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)).bg(theme::c(theme::ACCENT_WASH))) // ds-ok: a picked slot's tint, as the lab's
            .on_mouse_down(MouseButton::Left, cx.listener(down(false)))
            .when(picked, |d| d.child(div().absolute().right_0().bottom_0().size(theme::sp(2.)).bg(theme::c(theme::ACCENT)).cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
                .on_mouse_down(MouseButton::Left, cx.listener(down(true)))))
            .into_any_element()
    }

    /// Edit Look's tray beside the card: the parameters not on it (a click puts one in the picked slot or a free
    /// place), what the picked slot can be, the card's width, and the line that asks Claude.
    pub(super) fn look_tray(&mut self, t: &Track, s: &FxSlot, all: &[KnobView], cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let e = self.looks.edit.as_ref().filter(|e| e.track == t.id && e.key == s.key)?;
        let (draft, picked, field) = (e.draft.clone(), e.picked, e.field.clone());
        let params = self.params_of(s, all, cx);
        let on: std::collections::BTreeSet<usize> = lk::apply(&params, &draft, false).shown();
        let off: Vec<usize> = (0..params.len()).filter(|i| !on.contains(i)).collect();
        let row = |id: String, label: String, lit: bool| crate::info::tip(div().id(SharedString::from(id)), format!("{label}: click to put it on the card"))
            .flex().flex_none().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(if lit { theme::FILL_3 } else { theme::FILL_2 }))
            .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label);
        let mut list = div().id("fx-look-tray-list").flex().flex_col().gap(px(theme::LINE_W)).flex_1().min_h_0().overflow_y_scroll();
        for i in off.iter().take(300) {
            let i = *i;
            list = list.child(row(format!("fx-tray-{}-{i}", s.key), params[i].name.clone(), false)
                .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.tray_put(i, cx) })));
        }
        let mut chips = div().flex().flex_wrap().gap(theme::sp(1.));
        let pk = picked.and_then(|i| draft.slots.get(i).cloned());
        if let Some(sl) = &pk {
            let steps = sl.param.as_deref().and_then(|p| lk::find(&params, p)).map(|i| params[i].steps);
            let kinds: Vec<Kind> = match steps { Some(st) => Kind::for_steps(st), None => vec![sl.kind] };
            for k in kinds {
                let lit = k == sl.kind;
                chips = chips.child(tiny(format!("fx-tray-kind-{}-{}", s.key, k.word()), k.label(), lit, false)
                    .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.tray_kind(k, cx) })));
            }
            chips = chips.child(tiny(format!("fx-tray-remove-{}", s.key), "Remove", false, false).on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.tray_remove(cx) })));
        }
        let me = Self::me(&t.id, &s.key);
        let said = self.looks.said.get(&me).cloned();
        let busy = self.looks.running.contains_key(&me);
        let pname = pk.as_ref().map(|sl| sl.param.as_deref().and_then(|p| lk::find(&params, p)).map(|i| params[i].name.clone()).or(sl.param.clone()).or(sl.text.clone()).unwrap_or_else(|| sl.kind.label().to_string())).unwrap_or_default();
        Some(div().id(SharedString::from(format!("fx-look-tray-{}", s.key))).flex().flex_col().flex_none().gap(theme::sp(1.)).w(px(U * 3.5)).h_full().p(theme::sp(2.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().items_center().gap(theme::sp(1.))
                .child(words(&format!("Width {} units", draft.w), theme::FG_2).flex_1())
                .child(tiny(format!("fx-tray-narrow-{}", s.key), "−", false, draft.w <= 1.0).on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.tray_width(-1.0, cx) })))
                .child(tiny(format!("fx-tray-wide-{}", s.key), "+", false, draft.w >= lk::MAX_W).on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.tray_width(1.0, cx) }))))
            .child(words(&format!("Not on the card ({})", off.len()), theme::FG_2))
            .child(list.scroll_bar("fx-look-tray-list"))
            .when(pk.is_some(), |d| d.child(words(&format!("{pname} is a"), theme::FG_2)).child(chips))
            .child(div().flex().items_center().gap(theme::sp(1.)).child(icon::glyph(Icon::Sparkle, crate::kit::theme::ICON).flex_none().text_color(theme::c(theme::FG_2))).child(div().flex_1().min_w_0().child(field)))
            .when(busy, |d| d.child(words("Claude is changing the look…", theme::FG_2)))
            .children(said.map(|w| div().text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(w)))
            .into_any_element())
    }

    fn tray_put(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(e) = self.looks.edit.as_ref() else { return };
        let Some((t, s)) = self.slot_of(&e.track, &e.key, cx) else { return };
        let (all, _, _) = self.knobs_of_all(&t.id, &s, cx);
        let params = self.params_of(&s, &all, cx);
        let Some(e) = self.looks.edit.as_mut() else { return };
        let p = &params[i];
        // Into the picked slot when it holds a parameter and fits this one; else a free place for its own control.
        if let Some(sl) = e.picked.and_then(|j| e.draft.slots.get_mut(j)).filter(|sl| sl.kind.needs_param() && sl.kind != Kind::Xy) {
            if !sl.kind.fits(p.steps) { sl.kind = lk::auto_kind_of(p); sl.at[2] = sl.at[2].clamp(sl.kind.info().w.0, sl.kind.info().w.1); sl.at[3] = sl.kind.info().h.0; }
            sl.param = Some(p.id.clone());
        } else {
            let k = lk::auto_kind_of(p);
            let (w, h) = k.size();
            let placed = lk::apply(&params, &e.draft, false);
            let spot = (0..=((lk::BODY_H - h) / lk::SNAP) as i64).flat_map(|y| (0..=((e.draft.w - w) / lk::SNAP).max(0.0) as i64).map(move |x| [x as f64 * lk::SNAP, y as f64 * lk::SNAP, w, h]))
                .find(|at| !placed.slots.iter().any(|o| lk::overlap(o.at, *at)) && at[0] + w <= e.draft.w + 1e-9);
            match spot {
                Some(at) => { e.draft.slots.push(lk::Slot::new(k, at, Some(&p.id))); e.picked = Some(e.draft.slots.len() - 1); }
                None => { let me = (e.track.clone(), e.key.clone()); self.looks.said.insert(me, "No room: widen the card or remove a slot.".into()); }
            }
        }
        cx.notify();
    }
    fn tray_kind(&mut self, k: Kind, cx: &mut Context<Self>) {
        let Some(e) = self.looks.edit.as_mut() else { return };
        let Some(i) = e.picked else { return };
        let mut sl = e.draft.slots[i].clone();
        let info = k.info();
        sl.kind = k;
        sl.at[2] = sl.at[2].clamp(info.w.0, info.w.1);
        sl.at[3] = sl.at[3].clamp(info.h.0, info.h.1);
        if k == Kind::Knob { let side = sl.at[2].min(sl.at[3]).round().clamp(1.0, 2.0); sl.at[2] = side; sl.at[3] = side; }
        sl.squash = sl.squash && k == Kind::Meter;
        let fits = sl.right() <= e.draft.w + 1e-9 && sl.bottom() <= lk::BODY_H + 1e-9 && !e.draft.slots.iter().enumerate().any(|(j, o)| j != i && o.overlaps(&sl));
        if fits { e.draft.slots[i] = sl; } else { let me = (e.track.clone(), e.key.clone()); self.looks.said.insert(me, format!("A {} doesn't fit there: move it first.", info.label)); }
        cx.notify();
    }
    fn tray_remove(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = self.looks.edit.as_mut() && let Some(i) = e.picked.take() && i < e.draft.slots.len() { e.draft.slots.remove(i); }
        cx.notify();
    }
    fn tray_width(&mut self, d: f64, cx: &mut Context<Self>) {
        let Some(e) = self.looks.edit.as_mut() else { return };
        let w = (e.draft.w + d).clamp(1.0, lk::MAX_W);
        if e.draft.slots.iter().all(|s| s.right() <= w + 1e-9) { e.draft.w = w; } else { let me = (e.track.clone(), e.key.clone()); self.looks.said.insert(me, "Move the slots on the right edge first.".into()); }
        cx.notify();
    }

    // ---------- the Look menu (AE) ----------

    /// What the Look menu offers: Auto, then Mine and the saved ones.
    fn offers(&mut self, s: &FxSlot) -> Vec<(String, &'static str, Option<Look>)> {
        let key = lk::key_of(&s.plugin, &s.name);
        let mut v: Vec<(String, &'static str, Option<Look>)> = vec![("Auto".into(), "", None)];
        let saved = lk::dir().map(|d| lk::saved(&d, &key)).unwrap_or_default();
        if let Some(m) = self.mine_of(&key) && !saved.iter().any(|x| lk::to_toml(x) == lk::to_toml(&m)) { v.push((m.name.clone().unwrap_or_else(|| "Mine".into()), "Mine", Some(m))); }
        for l in saved { v.push((l.name.clone().unwrap_or_else(|| "Look".into()), "Mine", Some(l))); }
        v
    }

    pub(crate) fn look_try(&mut self, track: &str, key: &str, label: String, look: Option<Look>, cx: &mut Context<Self>) {
        self.looks.trying.insert(Self::me(track, key), Trying { source: Source::Trying(label.clone()), label, look });
        cx.notify();
    }

    /// Opens the Look menu at a point (the foot's "Look: …").
    pub(super) fn open_look_menu(&mut self, track: &str, key: &str, at: (f32, f32), cx: &mut Context<Self>) {
        self.looks.pop = Some((Pop::Look(track.to_string(), key.to_string()), at));
        cx.notify();
    }

    pub(super) fn open_naming(&mut self, track: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, s, l)) = self.shown_look(track, key, cx) else { return };
        let _ = s;
        let f = cx.new(|cx| { let mut f = TextField::new("Look name", cx); f.inline(theme::T_XS, 20.0); f.set_text(l.name.clone().unwrap_or_default(), cx); f.select_whole(cx); f });
        let (t, k) = (track.to_string(), key.to_string());
        self._subs.push(cx.subscribe(&f, move |p: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(n) if !n.trim().is_empty() => { let n = n.trim().to_string(); p.looks.naming = None; p.save_look(&t, &k, n, cx) }
                FieldEvent::Cancel => p.looks.naming = None,
                _ => {}
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.looks.naming = Some((Self::me(track, key), f));
        cx.notify();
    }
    /// Save Look…: the look shown, named, in your saved looks, and as Mine.
    fn save_look(&mut self, track: &str, key: &str, name: String, cx: &mut Context<Self>) {
        let Some((s, _, mut l)) = self.shown_look(track, key, cx) else { return };
        l.name = Some(name.clone());
        let k = lk::key_of(&s.plugin, &s.name);
        let r = lk::dir().ok_or_else(|| std::io::Error::other("no home folder")).and_then(|d| { lk::save_named(&d, &k, &l)?; lk::write_mine(&d, &k, &l) });
        self.looks.mine.remove(&k);
        self.looks.trying.remove(&Self::me(track, key));
        let line = match r { Ok(()) => format!("Saved the look “{name}”"), Err(e) => format!("Couldn't save the look: {e}") };
        self.doc.update(cx, |d, cx| { d.last_step = Some(line); cx.notify() });
    }

    /// The items of an open drop-down (the Look menu, a menu slot, the page line).
    fn pop_items(&mut self, pop: &Pop, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let this = cx.entity().downgrade();
        match pop.clone() {
            Pop::Look(track, key) => self.look_menu(&track, &key, cx),
            Pop::Steps(track, key, i) => {
                let Some((t, s)) = self.slot_of(&track, &key, cx) else { return vec![] };
                let (all, _, _) = self.knobs_of_all(&t.id, &s, cx);
                let Some(k) = all.iter().find(|k| k.i == i).cloned() else { return vec![] };
                let params = self.params_of(&s, &all, cx);
                let choices = params.iter().find(|p| p.id == k.id).map(|p| p.choices.clone()).unwrap_or_default();
                let n = k.steps.max(2);
                let at = (k.v * (n - 1) as f32).round() as i64;
                (0..n).map(|j| {
                    let label = choices.get(j as usize).cloned().unwrap_or_else(|| if j == at { k.text.clone() } else { format!("Step {} of {n}", j + 1) });
                    let (this, tid, s2, k2) = (this.clone(), track.clone(), s.clone(), k.clone());
                    MenuItem::new(label, move |_, cx| { let _ = this.update(cx, |p, cx| { p.looks.pop = None; p.set_param(&tid, &s2, &k2, j as f32 / (n - 1) as f32, cx) }); }).checked(j == at)
                }).collect()
            }
            Pop::Pages(track, key) => {
                let Some((t, s)) = self.slot_of(&track, &key, cx) else { return vec![] };
                let (all, running, _) = self.knobs_of_all(&t.id, &s, cx);
                let cl = self.card_look(&t, &s, &all, running, cx);
                let me = Self::me(&track, &key);
                let at = self.looks.page.get(&me).copied().unwrap_or(0);
                cl.r.pages.iter().enumerate().map(|(j, pg)| {
                    let (this, me) = (this.clone(), me.clone());
                    MenuItem::new(pg.name.clone(), move |_, cx| { let _ = this.update(cx, |p, cx| { p.looks.pop = None; p.looks.page.insert(me.clone(), j); cx.notify() }); }).checked(j == at)
                }).collect()
            }
        }
    }

    /// The open drop-down: the Mac's own menu in the Mac app, ours elsewhere.
    pub(super) fn look_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if crate::kit::menu::native(cx) && let Some((pop, at)) = self.looks.pop.take() {
            let items = self.pop_items(&pop, cx);
            crate::kit::menu::pop_after(items, at, 0., window, cx);
            return None;
        }
        let (pop, at) = self.looks.pop.clone()?;
        let items = self.pop_items(&pop, cx);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.looks.pop = None; cx.notify(); }); };
        Some(deferred(anchored().position(point(px(at.0), px(at.1))).snap_to_window_with_margin(theme::sp(2.)).child(div().occlude().child(Menu::new("fx-look-menu", items).min_w(U * 3.).on_close(close)))).with_priority(crate::kit::theme::Z_SHEET).into_any_element())
    }

    /// The Look menu (Leo 2026-12-03, "look can be hidden into context menu", "or in footer look:mine"): Auto, the
    /// offers under their heading with a check on the one shown, then Edit Look, Ask Agent for a Look… and Save Look….
    /// The foot's "Look: …" opens it; the card's ··· and right-click menus hold it as Look ›.
    pub(super) fn look_menu(&mut self, track: &str, key: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some((t, s)) = self.slot_of(track, key, cx) else { return vec![] };
        let this = cx.entity().downgrade();
        let me = Self::me(track, key);
        let pkey = lk::key_of(&s.plugin, &s.name);
        let list = self.offers(&s);
        // The one shown: the look tried, else the card's layer (Auto, Mine) matched by its file.
        let now: Option<usize> = match self.looks.trying.get(&me) {
            Some(tr) => list.iter().position(|x| x.0 == tr.label),
            None => {
                let (all, running, _) = self.knobs_of_all(&t.id, &s, cx);
                let shown = match self.card_look(&t, &s, &all, running, cx).r.source {
                    Source::Auto => None,
                    Source::Mine => self.mine_of(&pkey).map(|l| lk::to_toml(&l)),
                    _ => Some(String::new()),
                };
                match shown {
                    None => Some(0),
                    Some(f) => list.iter().position(|x| x.2.as_ref().is_some_and(|l| !f.is_empty() && lk::to_toml(l) == f)),
                }
            }
        };
        let mut v = vec![];
        let mut group = "";
        for (i, (label, g, look)) in list.into_iter().enumerate() {
            if g != group { group = g; if !g.is_empty() { v.push(MenuItem::Heading(g.into())); } }
            let (this, t, k, l2) = (this.clone(), track.to_string(), key.to_string(), label.clone());
            v.push(MenuItem::new(label, move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.looks.pop = None; p.look_try(&t, &k, l2.clone(), look.clone(), cx) }); }).checked(now == Some(i)));
        }
        v.push(MenuItem::Divider);
        let item = |label: &str, f: fn(&mut DevicePanel, &str, &str, &mut Window, &mut Context<DevicePanel>)| {
            let (this, t, k) = (this.clone(), track.to_string(), key.to_string());
            MenuItem::new(label.to_string(), move |w, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.looks.pop = None; f(p, &t, &k, w, cx) }); })
        };
        v.push(item("Edit Look", |p, t, k, _, cx| p.open_edit(t, k, cx)));
        v.push(item("Ask Agent for a Look…", |p, t, k, w, cx| p.open_ask(t, k, w, cx)));
        v.push(item("Save Look…", |p, t, k, w, cx| p.open_naming(t, k, w, cx)));
        v
    }

    /// The card's ··· and right-click menus: the Look menu as Look ›.
    pub(super) fn look_items(&mut self, s: &FxSlot, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let tid = self.track(cx).map(|t| t.id).unwrap_or_default();
        vec![MenuItem::Divider, MenuItem::sub("Look", self.look_menu(&tid, &s.key, cx))]
    }

    /// The foot's look part: the source, or the tried look's Back and Keep, Edit Look's Revert and Done, or Save Look's
    /// name field.
    pub(super) fn foot_look(&self, t: &Track, s: &FxSlot, cl: &CardLook) -> FootLook {
        let me = Self::me(&t.id, &s.key);
        if let Some(f) = self.looks.naming.as_ref().filter(|n| n.0 == me).map(|n| n.1.clone()) { return FootLook::Naming(f); }
        if self.looks.edit.as_ref().is_some_and(|e| e.track == t.id && e.key == s.key) { return FootLook::Edit; }
        if let Some(tr) = self.looks.trying.get(&me) { return FootLook::Trying(tr.label.clone()); }
        FootLook::Says(cl.r.foot())
    }
    /// The foot's "Look: …" as a button that opens the Look menu (Leo 2026-12-03, "or in footer look:mine"). A tried
    /// look shows its sparkle first; on a narrow card (under 4 units) only the sparkle and the arrow, the name in the tip.
    pub(super) fn look_button(&self, t: &Track, s: &FxSlot, label: &str, tried: bool, narrow: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (tid, key) = (t.id.clone(), s.key.clone());
        let tip = if tried { format!("{label}: a look you're trying (Keep makes it yours, Back goes back); click for the Look menu") }
            else { format!("{label}: click for the Look menu (Auto, yours; Edit Look, Ask Agent for a Look…, Save Look…)") };
        crate::info::tip(div().id(SharedString::from(format!("look-menu-{}", s.key))), tip)
            .role(gpui::Role::Button).aria_label(SharedString::from(format!("Look menu: {label}")))
            .flex().flex_shrink(1.).min_w_0().overflow_hidden().items_center().gap(theme::sp(0.5)).h(px(theme::H_CTL_XS)).px(theme::sp(0.5)).rounded(px(theme::R1))
            .text_size(px(theme::T_XS)).text_color(theme::c(if tried { theme::FG_2 } else { theme::FG_2 })).whitespace_nowrap()
            .hover(|st| st.bg(theme::c(theme::HOVER)).text_color(theme::c(theme::FG)))
            .when(tried, |d| d.child(icon::glyph(Icon::Sparkle, crate::kit::theme::ICON).text_color(theme::c(theme::FG_2))))
            // Cut with "…", never mid-letter (a narrow card's foot).
            .when(!(tried && narrow), |d| d.child(div().min_w_0().overflow_hidden().text_ellipsis().child(label.to_string())))
            .child(icon::glyph(Icon::Chevron, crate::kit::theme::ICON).flex_none().text_color(theme::c(theme::FG_2)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.open_look_menu(&tid, &key, (f32::from(ev.position.x), f32::from(ev.position.y)), cx);
            }))
            .into_any_element()
    }
    pub(super) fn foot_look_el(&self, t: &Track, s: &FxSlot, f: FootLook, narrow: bool, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (t1, k1, t2, k2) = (t.id.clone(), s.key.clone(), t.id.clone(), s.key.clone());
        match f {
            FootLook::Says(_) => None,
            FootLook::Naming(field) => Some(div().flex().flex_1().min_w_0().items_center().gap(theme::sp(1.))
                .child(words("Save Look", theme::FG_2).flex_none()).child(div().flex_1().min_w_0().child(field)).into_any_element()),
            // The tried look's name opens the Look menu too (the next one is a click away); Back and Keep beside it.
            FootLook::Trying(label) => Some(div().flex().flex_1().min_w_0().items_center().gap(theme::sp(1.))
                .child(self.look_button(t, s, &label, true, narrow, cx))
                .child(div().flex_1())
                .child(tiny_said(format!("look-back-{}", s.key), "Back", false, false, "Back: the card's look from before; nothing was kept").on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.look_back(&t1, &k1, cx) })))
                .child(tiny_said(format!("look-keep-{}", s.key), "Keep", true, false, "Keep: this look becomes yours for this plug-in, in every project").on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.look_keep(&t2, &k2, cx) })))
                .into_any_element()),
            FootLook::Edit => Some(div().flex().flex_1().min_w_0().items_center().gap(theme::sp(1.))
                .when(!narrow, |d| d.child(words("Edit Look", theme::FG_2)))
                .child(div().flex_1())
                .child(tiny_said(format!("look-revert-{}", s.key), "Revert", false, false, "Revert: the look as it was when Edit Look opened").on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.edit_revert(cx) })))
                .child(tiny_said(format!("look-done-{}", s.key), "Done", true, false, "Done: this look becomes yours for this plug-in").on_click(cx.listener(|p, _, _, cx| { cx.stop_propagation(); p.edit_done(cx) })))
                .into_any_element()),
        }
    }
}

/// The picture Auto places: its kind, the knobs it wants beside it, an EQ's picked band and output.
pub fn display_of(p: &Picture, band: Option<usize>) -> lk::Display {
    let word = pic::KINDS.iter().find(|k| k.0 == p.kind()).map_or("eq", |k| k.1).to_string();
    match (p, band) {
        (Picture::Eq { bands, out, .. }, Some(b)) if b < bands.len() => lk::Display {
            word, knobs: bands[b].knobs.iter().map(|k| k.id.clone()).collect(), band: Some(format!("{} · {}", bands[b].label, bands[b].shape.label())), out: out.as_ref().map(|o| o.id.clone()),
        },
        _ => lk::Display { word, knobs: p.knobs().iter().map(|k| k.id.clone()).collect(), band: None, out: None },
    }
}

/// Words in one line, 11 pt.
fn words(s: &str, c: theme::Col) -> gpui::Div {
    div().text_size(px(theme::T_XS)).line_height(px(crate::kit::theme::TS_LABEL.lead)).text_color(theme::c(c)).whitespace_nowrap().overflow_hidden().child(s.to_string())
}

/// A meter slot: the parameter as a level, green from the bottom, or amber from the top for a squash (GR).
fn meter_el(name: &str, text: &str, v: f32, squash: bool, h: f32) -> gpui::Div {
    let well = (h - 2.0 * super::LEAD_XS - f32::from(theme::sp(2.))).max(f32::from(theme::sp(2.)));
    div().size_full().flex().flex_col().items_center().justify_center().gap(theme::sp(0.5))
        .child(words(name, theme::FG_2))
        .child(div().relative().w(theme::sp(2.)).h(px(well)).bg(theme::c(theme::SUNK)).rounded(px(theme::R1))
            .child(div().absolute().left_0().right_0().h(px(well * v.clamp(0.0, 1.0))).bg(theme::c(if squash { theme::WARNING } else { theme::LEVEL }))
                .map(|d| if squash { d.top_0() } else { d.bottom_0() })))
        .child(words(text, theme::FG_2))
}

/// Edit Look's dashed unit grid under the slots.
fn unit_grid(w: f64) -> gpui::AnyElement {
    let mut g = div().absolute().top_0().left_0().size_full();
    for j in 0..lk::BODY_H as usize {
        for i in 0..w as usize {
            g = g.child(div().absolute().left(px(i as f32 * U)).top(px(j as f32 * U)).size(px(U)).border_1().border_dashed().border_color(crate::kit::line::outline()));
        }
    }
    g.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_unit_is_a_knob_cell_and_the_body_three() {
        assert_eq!(U, 56.0);
        assert_eq!(body_h(), 168.0);
    }
}

/// The pages' names as tabs, when they all fit in `w` (about 5.5 pt a letter and 8 pt of edge each): the whole names, else
/// their first parts ("Osc A" of "Osc A – Filter") when those differ; None keeps the page line.
fn tab_names(pages: &[lk::Page], w: f32) -> Option<Vec<String>> {
    if !(2..=6).contains(&pages.len()) { return None; }
    let fits = |ns: &[String]| ns.iter().map(|n| n.chars().count() as f32 * 5.5 + 8.0 + 1.0).sum::<f32>() <= w;
    let whole: Vec<String> = pages.iter().map(|p| p.name.clone()).collect();
    if fits(&whole) { return Some(whole); }
    let first: Vec<String> = pages.iter().map(|p| p.name.split(" – ").next().unwrap_or(&p.name).to_string()).collect();
    let unique = first.iter().collect::<std::collections::BTreeSet<_>>().len() == first.len();
    (unique && fits(&first)).then_some(first)
}

#[cfg(test)]
mod tab_tests {
    use super::*;
    fn pg(n: &str) -> lk::Page { lk::Page { name: n.into(), slots: vec![] } }

    #[test]
    fn pages_whose_names_fit_become_tabs_and_too_many_keep_the_page_line() {
        assert_eq!(tab_names(&[pg("Osc"), pg("Filter"), pg("Amp")], 200.0), Some(vec!["Osc".into(), "Filter".into(), "Amp".into()]));
        assert_eq!(tab_names(&[pg("Osc A – Filter"), pg("Env – LFO")], 100.0), Some(vec!["Osc A".into(), "Env".into()]));
        assert_eq!(tab_names(&(0..8).map(|i| pg(&format!("P{i}"))).collect::<Vec<_>>(), 500.0), None);
        assert_eq!(tab_names(&[pg("A very long page name"), pg("Another long one")], 60.0), None);
    }
}
