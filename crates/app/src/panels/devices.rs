//! The device chain under the tracks (web arrange/ui/TrackView.tsx, Live's Device View): the selected track's
//! plug-ins left to right in play order, edge to edge with 1 px between them (devices_card.rs draws each card: title
//! bar, sound line, status, picture, knobs, meters, foot). A rack is its title bar with the preset line, a view column
//! (Macros, Devices, Map written bottom to top), its macros and its plug-ins' own cards; folded ones are 22 px strips
//! with the name written bottom to top. At the end, Add Plug-in (like every "+" and Swap…) shows the browser's
//! plug-ins with a strip saying where a pick goes, as Bitwig's browser does (Leo 2026-12-07); a plug-in dragged from
//! the browser lands where it is dropped.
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

/// The menu's unit for a device card's Sidechain button: this, then the slot's key.
pub(crate) const SIDE_MENU: &str = "side:";
use editor_core::chains;
use super::presets::PresetUi;
#[path = "devices_hw.rs"]
mod hw;
#[path = "devices_look.rs"]
mod look;
#[path = "devices_chain.rs"]
mod chain;
#[path = "devices_card.rs"]
mod card;
#[path = "devices_looks.rs"]
pub(crate) mod looks;
#[path = "devices_blank.rs"]
mod blank;
#[path = "devices_synth.rs"]
mod synth;
#[path = "devices_inside.rs"]
pub(crate) mod inside;
#[path = "devices_copy.rs"]
pub(crate) mod copy;
#[cfg(test)]
#[path = "devices_copy_tests.rs"]
mod copy_tests;
pub(crate) use card::{ab_switch, arrow, tiny, tiny_said, LEAD_XS};

pub const HEIGHT: f32 = 304.0; // Detail View: a fixed 304 px (Leo 2026-10-28)
/// A plug-in search lists at most this many plug-ins that match.
const LIST_MAX: usize = 60;
const ADD_W: f32 = 180.0; // ds-ok: the web's Add Plug-in card
/// Room left over in pick 9's guess (the views column, borders): a chain this close to the edge is measured unseen.
const FIT_SLACK: f32 = 160.0; // ds-ok: a margin in a width guess, not drawn
/// A card shows this many knobs when Configure picked none (two rows of four, TrackView.tsx KNOBS).
const KNOBS: usize = 8;
const KNOB_SIZE: f32 = crate::kit::theme::P_KNOB;

/// One knob on a card: a plug-in parameter (or, without the app, the value saved in the project).
#[derive(Clone, Debug, PartialEq)]
pub struct KnobView { pub i: i64, pub id: String, pub name: String, pub v: f32, pub text: String, pub steps: i64, pub def: Option<f32> }

/// Which parameters a card shows (client of TrackView.tsx `knobs`): the ones Configure picked, in its order, else the
/// first eight.
pub fn pick_knobs(all: Vec<KnobView>, picked: Option<&[String]>) -> Vec<KnobView> {
    let mine: Vec<KnobView> = picked.unwrap_or(&[]).iter().filter_map(|id| all.iter().find(|p| &p.id == id).cloned()).collect();
    if mine.is_empty() { all.into_iter().take(KNOBS).collect() } else { mine }
}

/// A value as a card says it, with a true minus sign (pick 14): "-6.0 dB" reads "−6.0 dB"; a hyphen in words stays.
pub fn true_minus(s: String) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 2);
    for (i, ch) in s.char_indices() {
        let starts = i == 0 || matches!(b[i - 1], b' ' | b'(' | b'/');
        if ch == '-' && starts && b.get(i + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'.' || *c == b'i') { out.push('\u{2212}'); } else { out.push(ch); }
    }
    out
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
/// `held`: a device's momentary button, 1 while the mouse holds it and back to where it was on release (no Undo step).
#[derive(Clone, Debug)]
struct KnobDrag { track: String, key: String, plugin: String, name: String, id: String, i: i64, steps: i64, v0: f32, y0: f32, v: f32, rec: bool, held: bool }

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

/// Pick 17: the card the "notes → sound" mark stands before: the first after the MIDI devices (`notes` says which
/// cards are), none when no MIDI device leads or nothing follows them.
pub fn notes_mark_at(notes: &[bool]) -> Option<usize> {
    let n = notes.iter().take_while(|x| **x).count();
    (n > 0 && n < notes.len()).then_some(n)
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
pub fn is_instrument(p: &PluginDesc) -> bool { editor_core::plugin_filters::is_instrument(p) }

/// A plug-in search's list (Render with Plug-in's): what matches `q` (name, maker, category), a MIDI track's
/// instruments first; instruments only on a MIDI track. Sorted by name.
pub fn offered<'a>(all: &'a [PluginDesc], q: &str, midi: bool) -> Vec<&'a PluginDesc> {
    let mut v = matching(all, q, midi);
    v.truncate(LIST_MAX);
    v
}

/// Everything `offered` would list, before the cap.
fn matching<'a>(all: &'a [PluginDesc], q: &str, midi: bool) -> Vec<&'a PluginDesc> {
    let q = q.trim().to_lowercase();
    let mut v: Vec<&PluginDesc> = all.iter()
        .filter(|p| midi || !is_instrument(p))
        .filter(|p| q.is_empty() || format!("{} {} {}", p.name, p.vendor, p.category).to_lowercase().contains(&q))
        .collect();
    v.sort_by(|a, b| (midi && is_instrument(b)).cmp(&(midi && is_instrument(a)))
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.format.cmp(&b.format)));
    v
}

/// Where a plug-in picked in the browser goes (Leo 2026-12-07, "like in bitwig, from browser panel not dropdown"): a
/// new plug-in at the end, one at a place in the chain (a gap's "+", Track View pick 15), or another in a plug-in's
/// place. Every "+", Add Plug-in and Swap… set it and show the browser's plug-ins; nothing else draws a picker.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick { Add, Insert(usize, Option<String>), Swap(String) }

/// A "+" or Swap… was pressed: the window shows the browser's plug-ins, saying where the pick goes.
#[derive(Clone, Debug, PartialEq)]
pub struct PickInBrowser;

/// The place a pick goes, for the browser's strip and the track header's mark: the words, the track, and the place
/// among the header's inserts (a line before it) or the insert being replaced.
#[derive(Clone, Debug, PartialEq)]
pub struct Placing { pub words: String, pub track: String, pub at: PlaceMark }
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceMark { Before(usize), Replace(String) }

/// A card's title bar being dragged: which track and unit.
#[derive(Clone, Debug)]
pub struct FxDrag { pub track: String, pub unit: String, pub name: String }

/// A plug-in dragged from the browser's Plug-ins, or one of its sounds from inside its row (`sound`).
#[derive(Clone, Debug)]
pub struct PluginDrag { pub id: String, pub name: String, pub sound: Option<editor_core::surf::Item> }

pub struct DragGhost(pub String);
impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex().items_center().rounded(px(theme::R2)).bg(theme::c(theme::FLOAT))
            .border_1().border_color(theme::c(theme::ACCENT)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(self.0.clone())
    }
}

pub struct DevicePanel {
    /// The slot whose Configure list is open (which controls are its knobs, up to 8).
    configuring: Option<String>,
    pub(crate) doc: Entity<Doc>,
    pub(super) lib: Option<Entity<Library>>,
    focus: FocusHandle,
    /// Picked cards (units), on the selected track.
    pub(super) sel: Vec<String>,
    sel_track: Option<String>,
    /// The ··· menu: which unit, where (window px).
    pub(super) menu: Option<(String, (f32, f32))>,
    /// Where a plug-in picked in the browser goes, while a "+" or Swap… waits for one.
    pick: Option<Pick>,
    /// Rename Rack…: which rack, and its name field.
    naming: Option<(String, Entity<TextField>)>,
    /// The chain's sideways scroll; `reveal` brings the place a pick goes into view once it is drawn.
    scroll: gpui::ScrollHandle,
    reveal: bool,
    /// The app's connection: what it says of each plug-in (Loading, Not installed, Stopped working) and Reload.
    pub(super) live: Option<crate::panels::audio::LiveOf>,
    /// Hardware plug-ins whose gear was asked of the app (track, "hw:" key), and the knob being turned.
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
    /// An EQ card's picked band (track, slot), else its loudest.
    bands: std::collections::BTreeMap<(String, String), String>,
    /// Card looks: what this person tries, Ask Agent for a Look, Edit Look, search, pages (devices_looks.rs).
    pub(crate) looks: looks::LookUi,
    /// A device card's info line (name, by, version, file), read from its program once per settings (slot key → the
    /// settings' fingerprint and what they said).
    pub(super) dev_info: std::collections::HashMap<String, (u64, Option<std::rc::Rc<editor_core::devices::SlotInfo>>)>,
    /// Devices' Inside windows open now (devices_inside.rs), by (track, slot key).
    pub(super) inside_windows: std::collections::HashMap<(String, String), gpui::WindowHandle<inside::InsideView>>,
    /// Inside windows GPUI is opening now: the wrench again cancels one.
    pub(super) inside_opening: std::collections::HashSet<(String, String)>,
    /// A device output's Map mode (DEV-13: track, the device's slot key, output): a click on another plug-in's knob
    /// maps it (or unmaps it) instead of turning it.
    pub(super) mod_map: Option<(String, String, String)>,
    /// New Device…'s blank card (devices_blank.rs): on screen only, until Claude's device is on the track.
    blank: Option<blank::Blank>,
    /// The Chat thread of the last device asked for from a blank card: no second one while Claude works on it, card or not.
    building: Option<String>,
    /// What the app would say of the plug-ins, set for pictures and the lab (`show_for_picture`): with it the cards
    /// draw as if the app answered, and the app's own answers don't replace it.
    pub(crate) shown: Option<Shown>,
    /// The height each card's body has (by slot), as last drawn: Auto fills it (pick 20, no free space under the controls).
    pub(super) room: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, f32>>>,
    /// Cards drawn narrow (two units or less): their preset is in the ··· and right-click menus.
    pub(super) thin: std::collections::HashSet<String>,
    /// Narrow cards whose parameter search is in their ··· menu, not their head.
    pub(super) thin_search: std::collections::HashSet<String>,
    /// Cards whose A|B didn't fit beside the whole name: Compare is in their ··· menu.
    pub(super) ab_menu: std::collections::HashSet<String>,
    /// Pictures: the notes an instrument's card shows held (pick 13), instead of what plays.
    pub(super) held_shown: Option<std::collections::BTreeSet<i64>>,
    /// A step sequencer card's lane (pick 16): Notes, Velocity, Chance, Length, by slot key.
    pub(super) seq_lane: std::collections::HashMap<String, usize>,
    /// The playing step a lab picture shows (pick 16); while the song plays it is the transport's.
    pub(super) step_shown: Option<usize>,
    /// The values the newest ask set (Claude's corner mark and "was"), read before each frame.
    pub(super) claude: std::rc::Rc<super::agent_state::ClaudeParams>,
    /// The chain's view (this person's, prefs `cardView`).
    pub(super) view: editor_core::look::View,
    /// A/B per card (pick 10): per slot key, whether B shows and the other side's values (parameter id, index, value).
    pub(super) ab: std::collections::HashMap<String, (bool, Vec<(String, i64, f32)>)>,
    /// Pick 8: each shown card's ranking (by slot key), made when the chain opens and kept while it stays open, so a
    /// control you can see never moves; `rank_track` is the chain they belong to.
    pub(super) ranks: std::collections::HashMap<String, Vec<usize>>,
    pub(super) rank_track: Option<String>,
    /// Pick 9, fit on open: the chain `fit_track` opened with; cards narrowed then (`fit`, kept while it stays open);
    /// each card's width and what narrowing would save, as last drawn, in chain order (`widths`).
    pub(super) fit_track: Option<String>,
    pub(super) fit: std::collections::HashSet<String>,
    pub(super) fit_pending: bool,
    pub(super) fit_drawn: bool,
    pub(super) widths: Vec<(String, f32, bool)>,
    /// The cards' widths summed as they are built this frame (pick 9's guess at whether the chain fits).
    pub(super) row_w: f32,
    /// Cards showing the Auto look (by slot key): only turns there teach what you use.
    pub(super) auto_cards: std::collections::HashSet<String>,
    /// What this person turns on Auto cards (prefs `cardUse`): plug-in key → parameter id → turns.
    pub(super) used: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u32>>,
    /// What a frame of Track View counted (scripts).
    pub(super) chain: chain::ChainUi,
    /// The keyboard's coming and going is watched (Edit › Copy counts the picked cards only while it is here).
    focus_watched: bool,
    pub(super) _subs: Vec<Subscription>,
}

/// The app's answers for pictures (guide and lab shots have no Togeda app): each slot's status by (track, key), its
/// CPU share, its levels in and out (dB), a plug-in asleep, and safe mode.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub status: std::collections::HashMap<(String, String), applink::msg::SlotStatus>,
    pub load: std::collections::HashMap<(String, String), f64>,
    pub levels: std::collections::HashMap<(String, String), (f32, f32)>,
    pub asleep: std::collections::HashSet<(String, String)>,
    pub safe: bool,
}
impl Shown {
    fn slot(&self, track: &str, key: &str) -> Option<&applink::msg::SlotStatus> { self.status.get(&(track.to_string(), key.to_string())) }
    fn ok(&self, track: &str, key: &str) -> bool { self.slot(track, key).is_some_and(|s| s.status == "ok") }
}

impl DevicePanel {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let presets = PresetUi::new(cx);
        let mut subs = vec![
            // MIDI Map Mode's tints and mappings on the knobs.
            cx.observe_global::<crate::midimap_link::Marks>(|_, cx| cx.notify()),
            cx.observe(&doc, |this, doc, cx| {
                // Another track: its own selection, no pick left waiting.
                let t = doc.read(cx).selected_track.clone();
                if t != this.sel_track { if let Some(old) = this.sel_track.clone() { this.surf_settle(&old, cx); } this.sel_track = t; this.sel.clear(); this.pick = None; this.naming = None; this.presets.map = None; this.mod_map = None; }
                cx.notify()
            }),
        ];
        subs.push(cx.subscribe(&doc, |this: &mut Self, _, ev: &super::DocEvent, cx| this.doc_event(ev, cx)));
        // A knob turned: no command in its middle; Esc turns it back (web Knob.tsx cancel).
        crate::drags::watch(cx, |d: &Self, _| d.knob.as_ref().is_some_and(|k| k.v != k.v0), |d, cx| {
            if let Some(v0) = d.knob.as_ref().map(|k| k.v0) { d.knob_to(v0, cx); d.knob_end(cx); }
        });
        subs.push(presets.subscribe(cx));
        let surf = super::surf::SurfUi::new(cx);
        subs.push(surf.subscribe(cx));
        let sel_track = doc.read(cx).selected_track.clone();
        DevicePanel { configuring: None, doc, lib: None, focus: cx.focus_handle(), sel: vec![], sel_track, menu: None, pick: None, naming: None, scroll: gpui::ScrollHandle::new(), reveal: false, live: None, asked: Default::default(), asked_on: None, knob: None, mix: None, presets, surf, kit: Default::default(), bands: Default::default(), looks: Default::default(), dev_info: Default::default(), inside_windows: Default::default(), inside_opening: Default::default(), mod_map: None, blank: None,
            shown: None, room: Default::default(), thin: Default::default(), thin_search: Default::default(), ab_menu: Default::default(), held_shown: None, seq_lane: Default::default(), step_shown: None, claude: Default::default(), view: crate::prefs::get("cardView").and_then(|v| v.as_str().map(editor_core::look::View::from_code)).unwrap_or_default(), ab: Default::default(), ranks: Default::default(), rank_track: None, fit_track: None, fit: Default::default(), fit_pending: false, fit_drawn: false, widths: vec![], row_w: 0.0, auto_cards: Default::default(),
            used: crate::prefs::get("cardUse").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default(), building: None, chain: chain::ChainUi::new(), focus_watched: false, _subs: subs }
    }
    /// The app's plug-ins (Plug-ins in the browser, a My Devices file's check).
    pub fn with_library(mut self, lib: Entity<Library>, cx: &mut Context<Self>) -> Self {
        self._subs.push(cx.observe(&lib, |_, _, cx| cx.notify()));
        self.lib = Some(lib);
        self
    }

    pub fn with_mix(mut self, mix: Entity<crate::mixer::Mix>) -> Self { self.mix = Some(mix); self }

    /// The app's connection, looked at a few times a second for the cards' status lines.
    pub fn with_live(mut self, live: crate::panels::audio::LiveOf, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut seen = (false, 0, 0);
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let alive = this.update(cx, |p, cx| {
                    let now = p.live.as_ref().and_then(|f| f(cx)).map_or((false, 0, 0), |l| (true, l.chains.lock().unwrap().ticks + l.plug_params.lock().unwrap().ticks, l.windows.lock().unwrap().open_len()));
                    if now != seen { seen = now; cx.notify(); }
                });
                if alive.is_err() { break; }
            }
        }).detach();
        self.live = Some(live);
        self
    }
    /// Each plug-in's status line under its title: (line, a problem, stopped or didn't load, so Reload shows). None: no app.
    fn badge(&self, track: &str, key: &str, cx: &gpui::App) -> Option<(String, bool, bool)> {
        if let Some(sh) = &self.shown {
            if sh.safe { return Some((chains::SAFE_BADGE.into(), true, false)); }
            let st = sh.slot(track, key);
            let (l, b) = chains::badge(true, false, st);
            return Some((l, b, st.is_some_and(|s| s.status == "stopped" || s.status == "failed")));
        }
        let live = self.live.as_ref()?;
        let Some(live) = live(cx) else { let (l, b) = chains::badge(false, false, None); return Some((l, b, false)) };
        let c = live.chains.lock().unwrap();
        if c.safe { return Some((chains::SAFE_BADGE.into(), true, false)); }
        let unlinked = c.unlinked.contains(track);
        let st = c.slot(track, key);
        let (l, b) = chains::badge(true, unlinked, st);
        // A plug-in that didn't load gets Reload too (Leo 2026-12-03: Pro-Q 3's "process ended" card had no way back).
        Some((l, b, !unlinked && st.is_some_and(|s| s.status == "stopped" || s.status == "failed")))
    }
    /// What holds every card at once (pick 1, the critics' second panel): the engine didn't start, or safe mode. One
    /// banner says it at the chain's start instead of a line and a yellow edge on every card.
    pub(super) fn chain_note(&self, cx: &gpui::App) -> Option<String> {
        if let Some(sh) = &self.shown { return sh.safe.then(|| chains::SAFE_BADGE.to_string()); }
        let live = self.live.as_ref()?;
        let Some(live) = live(cx) else { return Some(chains::badge(false, false, None).0) };
        let c = live.chains.lock().unwrap();
        c.safe.then(|| chains::SAFE_BADGE.to_string())
    }
    fn reload(&self, track: &str, key: &str, cx: &gpui::App) {
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            let _ = live.client.send(&applink::msg::ClientMsg::Reload { track: track.into(), key: key.into() });
        }
    }

    /// Asks the app for the parameters of every running plug-in that isn't listed yet (the timeline asks too, every
    /// half second, for every track: this one is for the frame a card first shows).
    fn ask_params(&mut self, cx: &gpui::App) {
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return };
        let song = self.doc.read(cx).song.clone();
        let want = { let chains = live.chains.lock().unwrap(); live.plug_params.lock().unwrap().to_ask(&song, |t, k| chains.slot(t, k).is_some_and(|x| x.status == "ok")) };
        for (track, key) in want {
            if live.client.send(&ClientMsg::Params { track: track.clone(), key: key.clone() }).is_err() { live.plug_params.lock().unwrap().unask(&track, &key); }
        }
    }
    /// A slot's parameters: from the running plug-in, else (without the app) the names and values saved in the project.
    /// Every parameter a card can show, whether the plug-in runs here, and how many there are.
    /// Whether the slot's plug-in runs in the engine (its levels and parameters come).
    pub(super) fn slot_running(&self, track: &str, key: &str, cx: &gpui::App) -> bool {
        match &self.shown {
            Some(sh) => sh.ok(track, key),
            None => self.live.as_ref().and_then(|f| f(cx)).is_some_and(|l| l.chains.lock().unwrap().slot(track, key).is_some_and(|x| x.status == "ok")),
        }
    }
    fn knobs_of_all(&self, track: &str, s: &FxSlot, cx: &gpui::App) -> (Vec<KnobView>, bool, usize) {
        let live = self.live.as_ref().and_then(|f| f(cx));
        let running = self.slot_running(track, &s.key, cx);
        let listed = live.as_ref().filter(|_| running).and_then(|l| l.plug_params.lock().unwrap().list(track, &s.key).cloned());
        let all: Vec<KnobView> = match listed {
            Some(list) => list.into_iter().map(|p| KnobView {
                i: p.i, id: p.id, name: p.name, v: p.v as f32, steps: p.steps, def: p.def.map(|d| d as f32),
                text: true_minus(if p.unit.is_empty() || p.text.contains(&p.unit) { p.text } else { format!("{} {}", p.text, p.unit) }),
            }).collect(),
            // Running, its list still on the way: the names and values saved in the project stand in, so the card
            // doesn't blink from words to knobs (the list replaces them in place).
            None => s.info.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().enumerate().map(|(n, p)| {
                let st = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let (id, unit, text) = (st("id"), st("unit"), st("text"));
                KnobView { i: n as i64, v: s.params.get(&id).copied().unwrap_or(0.0) as f32, name: st("name"), id, steps: p.get("steps").and_then(|x| x.as_i64()).unwrap_or(0), def: None,
                    text: true_minus(if unit.is_empty() || text.contains(&unit) { text } else { format!("{text} {unit}") }) }
            }).collect()).unwrap_or_default(),
        };
        // Outboard gear shows its three knobs; its pop-ups and switches are the card's own controls.
        let all = if editor_core::hardware::is_hardware(&s.plugin) { all.into_iter().filter(|k| ["send", "return", "mix"].contains(&k.id.as_str())).collect() } else { all };
        let total = all.len();
        (all, running, total)
    }
    /// A running plug-in's level in or out, in dB (None: nothing measured yet; the app sends no levels to the editor yet).
    fn level_of(&self, track: &str, key: &str, input: bool, _cx: &gpui::App) -> Option<f32> {
        self.shown.as_ref()?.levels.get(&(track.to_string(), key.to_string())).map(|(i, o)| if input { *i } else { *o })
    }
    /// A press on a card's value: `alt` (an Option-click, `kit::ValuePress::Reset`) sets its default, else it is held to
    /// drag. A double-click doesn't reset (values are typed on double-click: plug-in values wait for the host's
    /// text-to-value, so for now it is held like a click).
    fn knob_down(&mut self, track: &str, s: &FxSlot, k: &KnobView, y: f32, alt: bool, cx: &mut Context<Self>) {
        // A rack's Map mode: a click maps the knob to the chosen macro (or unmaps it) instead of turning it.
        if let Some(t) = self.track(cx).filter(|t| t.id == track) && self.map_click(&t, &s.key, &k.id, k.v as f64, cx) { return; }
        if let Some((mt, from, out)) = self.mod_map.clone().filter(|(mt, from, _)| mt == track && *from != s.key) {
            let _ = mt;
            if k.id.is_empty() { return; }
            let on = self.track(cx).and_then(|t| t.fx.iter().find(|x| x.key == from).cloned())
                .is_some_and(|d| project::edit::mod_maps(&d).iter().any(|m| m.output == out && m.slot == s.key && m.param == k.id));
            let (key, param, now) = (s.key.clone(), k.id.clone(), k.v as f64);
            // The knob's own value is kept, so the modulation turns it around where it is now.
            self.write(&format!("{} {}", if on { "Unmap" } else { "Map" }, out), cx, |e, tid| {
                if !on { e.set_fx_param(tid, &key, &param, now, false); }
                e.set_fx_mod(tid, &from, &out, &key, &param, if on { None } else { Some(0.5) }, true);
            });
            return;
        }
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
    pub(super) fn knob_key(&mut self, track: &str, s: &FxSlot, k: &KnobView, n: crate::kit::access::Nudge, fine: bool, cx: &mut Context<Self>) {
        if self.knob.is_some() || crate::midimap_link::on() { return; }
        self.knob = Some(self.drag_of(track, s, k, 0.0));
        self.knob_to(knob::key_step(k.v, n, fine, k.steps), cx);
        self.knob_end(cx);
    }
    fn drag_of(&self, track: &str, s: &FxSlot, k: &KnobView, y: f32) -> KnobDrag {
        KnobDrag { track: track.into(), key: s.key.clone(), plugin: shown_name(s), name: k.name.clone(), id: k.id.clone(), i: k.i, steps: k.steps, v0: k.v, y0: y, v: k.v, rec: false, held: false }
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
        // The drag's readout in the info bar (web info.drag): the plug-in, the knob and its value as the plug-in says it.
        if let Some(d) = self.knob.as_ref() {
            let (pl, name, t, key, i) = (d.plugin.clone(), d.name.clone(), d.track.clone(), d.key.clone(), d.i);
            let val = self.track(cx).and_then(|tr| (tr.id == t).then(|| self.knob_text(&tr, &key, i, cx)).flatten()).unwrap_or_else(|| format!("{:.0} %", v * 100.0));
            crate::info::drag(cx, &format!("{pl} · {name}: {val} · Shift: fine"));
        }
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
    /// A device's momentary button pressed: 1 now (the plug-in plays it; Touch and Latch record it), until the mouse lets go.
    pub(super) fn button_down(&mut self, track: &str, s: &FxSlot, k: &KnobView, cx: &mut Context<Self>) {
        if crate::midimap_link::on() {
            if !k.id.is_empty() { crate::midimap_link::arm(editor_core::midimap_targets::param_key(track, &s.key, &k.id)); }
            return;
        }
        self.knob = Some(KnobDrag { held: true, ..self.drag_of(track, s, k, 0.0) });
        self.knob_to(1.0, cx);
    }
    fn knob_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = &self.knob else { return };
        if d.held { return; }
        let v = knob::drag(d.v0, d.y0 - f32::from(ev.position.y), ev.modifiers.shift);
        self.knob_to(v, cx);
    }
    /// A drag ends: what it ended on is one Undo step ("Gain 6.0 dB" in the plug-in's name).
    fn knob_end(&mut self, cx: &mut Context<Self>) {
        // A button lets go where it was (0): the plug-in hears the release, the project keeps 0, no Undo step.
        if let Some(v0) = self.knob.as_ref().filter(|d| d.held).map(|d| d.v0) { self.knob_to(v0, cx); }
        crate::info::drag(cx, "");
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
        self.learn_use(&track, &key, &id, cx);
    }

    /// Pick 8: a turn on an Auto card counts toward what this person uses (applied when a chain next opens).
    fn learn_use(&mut self, track: &str, key: &str, id: &str, cx: &mut Context<Self>) {
        if !self.auto_cards.contains(key) { return; }
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        *self.used.entry(editor_core::look::key_of(&s.plugin, &s.name)).or_default().entry(id.to_string()).or_default() += 1;
        crate::prefs::set("cardUse", serde_json::to_value(&self.used).unwrap_or_default());
    }

    /// Forget What I Use (pick 8): this plug-in's turns are dropped and its card goes back to the plug-in's order now.
    pub(super) fn forget_use(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        let Some((_, s)) = self.slot_of(track, key, cx) else { return };
        self.used.remove(&editor_core::look::key_of(&s.plugin, &s.name));
        crate::prefs::set("cardUse", serde_json::to_value(&self.used).unwrap_or_default());
        self.ranks.remove(key);
        cx.notify();
    }
    /// A/B (pick 10): the card's parameters swap with the other side's (the first press keeps both alike and shows B),
    /// the plug-in hears them at once and the project keeps them as one Undo step.
    pub(super) fn ab_press(&mut self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) {
        let (all, _, _) = self.knobs_of_all(&t.id, s, cx);
        let now: Vec<(String, i64, f32)> = all.iter().filter(|k| !k.id.is_empty()).map(|k| (k.id.clone(), k.i, k.v)).collect();
        let (b, other) = self.ab.get(&s.key).cloned().unwrap_or((false, now.clone()));
        let moves = ab_moves(&now, &other);
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            for (_, i, v) in &moves {
                live.plug_params.lock().unwrap().set(&t.id, &s.key, *i, *v as f64);
                let _ = live.client.send(&ClientMsg::Set { track: t.id.clone(), key: s.key.clone(), i: Some(*i), id: None, v: *v as f64 });
            }
        }
        self.ab.insert(s.key.clone(), (!b, now));
        if !moves.is_empty() {
            let (tid, key) = (t.id.clone(), s.key.clone());
            let name = format!("{}: {}", s.name, if b { "A" } else { "B" });
            self.doc.update(cx, |doc, cx| doc.write(&name, cx, |e| for (id, _, v) in &moves { e.set_fx_param(&tid, &key, id, *v as f64, true); }));
        }
        cx.notify();
    }

    /// The slot's own window is open (as the app last said): its card's window button is lit, as Live's.
    pub(super) fn window_open(&self, track: &str, key: &str, cx: &gpui::App) -> bool {
        if self.shown.is_some() { return false; }
        if self.inside_windows.contains_key(&(track.to_string(), key.to_string())) { return true; }
        self.live.as_ref().and_then(|f| f(cx)).is_some_and(|l| l.windows.lock().unwrap().is_open(track, key))
    }
    /// A device made with Claude has no window of its own: its Inside window opens instead (Leo 2026-12-08).
    fn open_window(&mut self, track: &str, key: &str, cx: &mut Context<Self>) {
        if self.is_device_slot(track, key, cx) { return self.toggle_inside(track, key, cx); }
        if let Some(live) = self.live.as_ref().and_then(|f| f(cx)) {
            live.toggle_editor(track, key);
        }
    }
    /// A card's foot text (latency, CPU, or the parameter count).
    fn foot(&self, track: &str, key: &str, count: usize, on: bool, cx: &gpui::App) -> String {
        if let Some(sh) = &self.shown {
            if !sh.ok(track, key) { return String::new(); }
            let k = (track.to_string(), key.to_string());
            let latency = sh.slot(track, key).and_then(|x| x.latency).unwrap_or(0.0);
            return foot_text(on && sh.asleep.contains(&k), if on { latency } else { 0.0 }, sh.load.get(&k).copied().filter(|_| on), count);
        }
        let Some(live) = self.live.as_ref().and_then(|f| f(cx)) else { return String::new() };
        let (ok, latency) = { let c = live.chains.lock().unwrap(); let st = c.slot(track, key); (st.is_some_and(|x| x.status == "ok"), st.and_then(|x| x.latency).unwrap_or(0.0)) };
        if !ok { return String::new(); }
        let pp = live.plug_params.lock().unwrap();
        let k = (track.to_string(), key.to_string());
        foot_text(on && pp.asleep.contains(&k), if on { latency } else { 0.0 }, pp.load.get(&k).copied().filter(|_| on), count)
    }

    pub(crate) fn track(&self, cx: &gpui::App) -> Option<Track> {
        let d = self.doc.read(cx);
        let id = d.selected_track.as_ref()?;
        d.song.tracks.iter().chain(d.song.returns.iter()).chain(d.song.main.iter()).find(|t| &t.id == id).cloned()
    }
    pub(super) fn write(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut project::edit::Editor, &str)) {
        let Some(t) = self.track(cx) else { return };
        self.doc.update(cx, |d, cx| d.write(name, cx, |e| f(e, &t.id)));
    }

    /// Adds a plug-in to the selected track's chain (Plug-ins in the browser). False with a reason when
    /// it can't go there.
    pub fn add(&mut self, p: &PluginDesc, cx: &mut Context<Self>) -> Result<(), String> { self.add_at(p, None, cx) }
    pub fn add_at(&mut self, p: &PluginDesc, index: Option<usize>, cx: &mut Context<Self>) -> Result<(), String> { self.add_in(p, index, None, cx) }
    /// Adds at `index` of the chain (a drop), else at the end; an instrument always goes first, and replaces the
    /// track's instrument when it has one.
    /// Adds `p` at `index` of the chain, inside `rack` when a rack's own "+" asked.
    pub fn add_in(&mut self, p: &PluginDesc, index: Option<usize>, rack: Option<String>, cx: &mut Context<Self>) -> Result<(), String> {
        let t = self.track(cx).ok_or("Select a track first.")?;
        let inst = is_instrument(p);
        if inst && !t.midi { return Err(format!("{} is an instrument: put it on a MIDI track.", p.name)); }
        // An instrument on a track that has one takes its place, in its slot, one Undo step (issue #897), as a Swap….
        if inst && let Some(old) = t.fx.iter().find(|s| s.inst).map(|s| s.key.clone()) { return self.swap_for(&old, p, cx); }
        let key = self.doc.update(cx, |d, _| d.edit.ed.new_id());
        let dev = my_device(p)?;
        self.keep_device(&dev, cx);
        if dev.as_ref().is_some_and(|d| d.2) && !t.midi { return Err(format!("{} is a MIDI device: put it on a MIDI track.", p.name)); }
        let s = NewFx { key: key.clone(), plugin: if dev.is_some() { editor_core::devices::PLUGIN_ID.into() } else { p.id.clone() }, name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst };
        let k = key.clone();
        self.write(&format!("Add {}", p.name), cx, |e, t| {
            e.add_fx(t, &s, index.is_none() || inst);
            if let Some(i) = index.filter(|_| !inst) { e.place_fx(t, &k, i, rack.is_none()); }
            if let Some(r) = rack.as_deref().filter(|_| !inst) { e.set_fx_rack(t, &k, Some(r), true); }
            // A device from My Devices goes in with its file: the project keeps it (issue #631, DEV-7).
            if let Some((state, params, midi)) = &dev {
                set_device(e, t, &k, state, params);
                if *midi { e.set_fx_note_fx(t, &k, false); }
            }
        });
        self.sel = vec![key];
        Ok(())
    }
    /// A device with samples is too large to keep inline: its settings go into the project's plug-in parts first.
    fn keep_device(&mut self, dev: &Option<(String, Vec<project::edit::FxParam>, bool)>, cx: &mut Context<Self>) {
        if let Some(part) = dev.as_ref().and_then(|d| editor_core::devices::part_of(&d.0)) { self.doc.update(cx, |d, _| d.edit.add_plugin_states([part])); }
    }
    /// A plug-in picked in the browser (double-click or Return), with one of its sounds when it came from inside its
    /// row: where the waiting "+" or Swap… says, else at the end of the selected track's chain.
    pub fn place(&mut self, p: &PluginDesc, sound: Option<editor_core::surf::Item>, cx: &mut Context<Self>) -> Result<(), String> {
        let r = match self.pick.take() {
            Some(Pick::Insert(i, None)) => self.add_with_sound(p, Some(i), sound, cx),
            Some(Pick::Swap(old)) => {
                let track = self.track(cx).map(|t| t.id);
                self.swap_for(&old, p, cx)?;
                if let (Some(item), Some(t), Some(k)) = (sound, track, self.sel.first().cloned()) { self.sound_when_ready(t, k, item, cx); }
                Ok(())
            }
            Some(Pick::Insert(i, Some(r))) => self.add_in(p, Some(i), Some(r), cx).map_err(|why| { self.doc.update(cx, |d, _| d.last_step = Some(why.clone())); why }),
            _ => self.add_with_sound(p, None, sound, cx),
        };
        cx.notify();
        r
    }
    /// A saved rack or plug-in preset picked in the browser: in a Swap…'s place, else at the end of the chain.
    pub fn place_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        let replace = match self.pick.take() { Some(Pick::Swap(old)) => Some(old), _ => None };
        self.load_preset(id, replace, cx);
        cx.notify();
    }
    /// The browser's Cancel or Esc: the "+" or Swap… stops waiting.
    pub fn cancel_pick(&mut self, cx: &mut Context<Self>) {
        if self.pick.take().is_some() { cx.notify(); }
    }
    pub fn picking(&self) -> bool { self.pick.is_some() }
    /// Whether the waiting pick goes to the end of the chain.
    fn picks_end(&self, cx: &gpui::App) -> bool {
        match &self.pick {
            Some(Pick::Add) => true,
            Some(Pick::Insert(i, _)) => self.track(cx).is_some_and(|t| t.fx.get(*i).is_none()),
            _ => false,
        }
    }
    /// Where the waiting pick goes, in words and as a mark on the track header.
    pub fn placing(&self, cx: &gpui::App) -> Option<Placing> {
        let pick = self.pick.as_ref()?;
        let t = self.track(cx)?;
        let lines = editor_core::inserts::lines(&t);
        let ins: Vec<&editor_core::inserts::Line> = lines.iter().filter(|l| l.kind == editor_core::inserts::Kind::Insert).collect();
        let line_of = |unit: &str| ins.iter().position(|l| l.unit == unit);
        // A plug-in in a rack is placed by its rack's line.
        let unit_of = |s: &FxSlot| s.rack.as_ref().map_or(s.key.clone(), |r| format!("rack:{r}"));
        let (words, at) = match pick {
            Pick::Add => (format!("Add to the end of {}", t.name), PlaceMark::Before(ins.len())),
            Pick::Insert(i, _) => match t.fx.get(*i) {
                Some(s) => {
                    let u = unit_of(s);
                    let name = cards(&t).iter().find(|c| c.unit() == u).map_or_else(|| shown_name(s), |c| c.name().to_string());
                    (format!("Insert on {} before {name}", t.name), PlaceMark::Before(line_of(&u).unwrap_or(ins.len())))
                }
                None => (format!("Add to the end of {}", t.name), PlaceMark::Before(ins.len())),
            },
            Pick::Swap(u) => {
                let name = cards(&t).iter().find(|c| &c.unit() == u).map(|c| c.name().to_string())
                    .or_else(|| t.fx.iter().find(|s| &s.key == u).map(shown_name)).unwrap_or_default();
                (format!("Replace {name} on {}", t.name), PlaceMark::Replace(u.clone()))
            }
        };
        let track = if self.doc.read(cx).song.main.as_ref().is_some_and(|m| m.id == t.id) { crate::mixer::MAIN_ID.to_string() } else { t.id.clone() };
        Some(Placing { words, track, at })
    }
    /// Another plug-in in `old`'s place (Swap…), with the same chain place and one Undo step.
    fn swap_for(&mut self, old: &str, p: &PluginDesc, cx: &mut Context<Self>) -> Result<(), String> {
        let key = self.doc.update(cx, |d, _| d.edit.ed.new_id());
        let dev = my_device(p)?;
        self.keep_device(&dev, cx);
        let s = NewFx { key: key.clone(), plugin: if dev.is_some() { editor_core::devices::PLUGIN_ID.into() } else { p.id.clone() }, name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst: is_instrument(p) };
        let k = key.clone();
        let old = old.to_string();
        self.write(&format!("Swap for {}", p.name), cx, |e, t| {
            e.swap_fx(t, &old, &s);
            if let Some((state, params, midi)) = &dev {
                set_device(e, t, &k, state, params);
                if *midi { e.set_fx_note_fx(t, &k, false); }
            }
        });
        self.sel = vec![key];
        Ok(())
    }
    /// A track header asks (its "+" line, an insert's Swap…, a plug-in dropped on it): the selected track is that one.
    fn doc_event(&mut self, ev: &super::DocEvent, cx: &mut Context<Self>) {
        match ev {
            super::DocEvent::PickPlugin { swap, .. } => {
                let track = self.doc.read(cx).selected_track.clone();
                // The header's "+" while a pick already waits for that chain's end (Add, or Track View's last gap): it stops.
                if swap.is_none() && track == self.sel_track && self.picks_end(cx) { return self.cancel_pick(cx); }
                self.sel_track = track;
                self.sel = swap.iter().cloned().collect();
                self.start_pick(match swap { Some(k) => Pick::Swap(k.clone()), None => Pick::Add }, cx);
            }
            super::DocEvent::AddPlugin { id, index, sound } => {
                self.sel_track = self.doc.read(cx).selected_track.clone();
                if id == editor_core::devices::NEW {
                    if let Err(why) = self.new_device(cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
                    return cx.notify();
                }
                let Some(p) = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| &p.id == id).cloned()) else { return };
                if let Err(why) = self.add_with_sound(&p, Some(*index), sound.clone(), cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
                cx.notify();
            }
            super::DocEvent::AddPluginOnNewTrack { id } if id == editor_core::devices::NEW => {
                // New Device… below the tracks: a new audio track with the blank card on it (no track while one builds).
                if let Err(why) = self.blank_free(cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); return cx.notify(); }
                let t = self.doc.update(cx, |d, cx| {
                    let n = d.song.tracks.iter().filter(|t| !t.midi && t.kind == "audio").count() + 1;
                    let last = d.song.tracks.iter().filter(|t| t.kind == "audio").last().map(|t| t.id.clone());
                    let t = d.write("Add Track for New Device", cx, |e| e.add_track(&format!("Audio {n}"), None, last.as_deref()));
                    d.select_track(Some(t.clone()), cx);
                    t
                });
                self.sel_track = Some(t);
                self.sel.clear();
                if let Err(why) = self.new_device(cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
                cx.notify();
            }
            super::DocEvent::AddPluginOnNewTrack { id } => {
                let Some(p) = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| &p.id == id).cloned()) else { return };
                let inst = is_instrument(&p);
                let key = self.doc.update(cx, |d, _| d.edit.ed.new_id());
                let dev = match my_device(&p) { Ok(d) => d, Err(why) => { self.doc.update(cx, |d, _| d.last_step = Some(why)); return cx.notify(); } };
                self.keep_device(&dev, cx);
                let s = NewFx { key: key.clone(), plugin: if dev.is_some() { editor_core::devices::PLUGIN_ID.into() } else { p.id.clone() }, name: p.name.clone(), vendor: p.vendor.clone(), format: p.format.clone(), inst };
                // A MIDI device's new track is a MIDI track, named after it as an instrument's is.
                let inst = inst || dev.as_ref().is_some_and(|d| d.2);
                let t = self.doc.update(cx, |d, cx| {
                    // Live names a new instrument's track after it.
                    let name = if inst { project::edit::free_track_name(&d.song, &p.name) } else { project::edit::new_track_name(&d.song, false) };
                    let last = d.song.tracks.iter().filter(|t| t.kind == "audio").last().map(|t| t.id.clone());
                    let t = d.write(&format!("Add {} on New Track", p.name), cx, |e| {
                        let t = if inst { e.add_midi_track(&name, None, last.as_deref()) } else { e.add_track(&name, None, last.as_deref()) };
                        e.add_fx(&t, &s, true);
                        if let Some((state, params, midi)) = &dev {
                            set_device(e, &t, &s.key, state, params);
                            if *midi { e.set_fx_note_fx(&t, &s.key, false); }
                        }
                        t
                    });
                    d.select_track(Some(t.clone()), cx);
                    t
                });
                self.sel_track = Some(t);
                self.sel = vec![key];
                cx.notify();
            }
            _ => {}
        }
    }
    fn open_picker(&mut self, pick: Pick, _window: &mut Window, cx: &mut Context<Self>) { self.start_pick(pick, cx); }
    /// A "+" or Swap… waits for a plug-in: the browser shows its plug-ins and says where it goes.
    /// The same "+" or Swap… pressed again stops waiting (a button that opens something closes it on the next press).
    fn start_pick(&mut self, pick: Pick, cx: &mut Context<Self>) {
        if self.pick.as_ref() == Some(&pick) { self.pick = None; return cx.notify(); }
        self.reveal = true;
        self.pick = Some(pick);
        cx.emit(PickInBrowser);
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
        // A controller's knobs show the plug-in picked last (timeline_surface.rs).
        if let Some(t) = self.track(cx) && t.fx.iter().any(|s| s.key == unit) {
            let pick = Some((t.id.clone(), unit.to_string()));
            self.doc.update(cx, |d, _| d.device_pick = pick);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn delete(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let cs = cards(&t);
        let what = match units.as_slice() {
            [u] => match cs.iter().find(|c| &c.unit() == u) {
                Some(c @ Card::Rack { .. }) => format!("Delete {} and Its Plug-ins", c.name()),
                Some(c) => format!("Delete {}", c.name()),
                // A plug-in inside a rack.
                None => match t.fx.iter().find(|s| &s.key == u) { Some(s) => format!("Delete {}", slot_card(s).name()), None => return },
            },
            [] => return,
            _ => format!("Delete {} Plug-ins", units.len()),
        };
        // The last plug-in in a rack takes its rack with it (a rack with nothing in it can't be seen or opened).
        let units: Vec<String> = units.into_iter().map(|u| match t.fx.iter().find(|s| s.key == u).and_then(|s| s.rack.clone()) {
            Some(r) if t.fx.iter().filter(|s| s.rack.as_deref() == Some(r.as_str())).count() == 1 => format!("rack:{r}"),
            _ => u,
        }).collect();
        self.write(&what, cx, |e, t| e.remove_units(t, &units));
        self.sel.clear();
    }
    /// Cmd+G: the picked plug-ins (or the one a menu was opened on) into a new rack. Racks don't nest.
    fn group(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        let Some(tr) = self.track(cx) else { return };
        // Racks don't nest, and a plug-in already in a rack stays there (its rack would be left empty).
        let keys: Vec<String> = units.into_iter().filter(|u| tr.fx.iter().any(|s| &s.key == u && s.rack.is_none())).collect();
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
        let what = format!("Move {} {}", card.name(), if dir < 0 { "Left" } else { "Right" });
        let unit = match card { Card::Rack { id, .. } => format!("rack:{id}"), Card::Slot { key, .. } => key.clone() };
        self.write(&what, cx, |e, t| e.move_unit(t, &unit, dir));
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
        if d.id == editor_core::devices::NEW {
            if let Err(why) = self.new_device(cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
            return cx.notify();
        }
        let Some(p) = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| p.id == d.id).cloned()) else { return };
        let i = target.as_deref().and_then(|u| first_index(&t, u));
        if let Err(why) = self.add_with_sound(&p, i, d.sound.clone(), cx) { self.doc.update(cx, |d, _| d.last_step = Some(why)); }
        cx.notify();
    }
    fn rename(&mut self, rack: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.track(cx) else { return };
        let now = t.racks.iter().find(|r| r.id == rack).map(|r| r.name.clone()).unwrap_or_default();
        let f = cx.new(|cx| { let mut f = TextField::new("Rack name", cx); f.inline(theme::T_XS, 20.0); f.set_text(now, cx); f.select_whole(cx); f });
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
            // Copy and Paste of plug-ins with their settings (#930); with no card picked or nothing copied the key goes on.
            "c" if cmd && !k.modifiers.shift && !k.modifiers.alt => { if !self.copy_picked(cx) { return; } }
            "v" if cmd && !k.modifiers.shift && !k.modifiers.alt => { if !self.paste_picked(cx) { return; } }
            "escape" if self.looks.search.is_some() || self.looks.ask.is_some() => { self.looks.search = None; self.looks.ask = None; }
            // Esc closes a device chat first (its × too), whether its field or a device has the keyboard.
            "escape" if self.blank.is_some() => { self.blank = None; }
            "escape" => { self.sel.clear(); self.pick = None; }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn menu_items(&mut self, unit: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(t) = self.track(cx) else { return vec![] };
        // The card's Sidechain button: only the list of tracks.
        if let Some(key) = unit.strip_prefix(SIDE_MENU) {
            let now = t.fx.iter().find(|s| s.key == key).and_then(project::edit::fx_side).map(str::to_string);
            return self.side_items(&t, key, now.as_deref(), cx);
        }
        let cs = cards(&t);
        // A plug-in inside a rack isn't one of the track's top cards: its card comes from its slot.
        let (i, card) = match cs.iter().position(|c| c.unit() == unit) {
            Some(i) => (i, cs[i].clone()),
            None => match t.fx.iter().find(|s| s.key == unit) { Some(s) => (0, slot_card(s)), None => return vec![] },
        };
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
        // The plug-in's own window from the menu too, where a narrow card's head has no room for its button (pick 1).
        if let Card::Slot { key, .. } = &card {
            if t.fx.iter().find(|s| &s.key == key).is_some_and(|s| !editor_core::hardware::is_hardware(&s.plugin)) {
                let (this, tid, k) = (this.clone(), t.id.clone(), key.clone());
                v.push(MenuItem::new("Plug-in Window", move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; p.open_window(&tid, &k, cx); cx.notify() }); }));
            }
        }
        // A narrow card's preset is here (Leo 2026-12-04, "on small sizes can put it in context"): its title keeps one line.
        if let Card::Slot { key, .. } = &card {
            let thin = self.thin.contains(key);
            if thin {
                let at = self.menu.as_ref().map(|m| m.1).unwrap_or((0.0, 0.0));
                let sounds = { let (this, tid, k) = (this.clone(), t.id.clone(), key.clone()); move |w: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; p.open_list(&tid, &k, at, w, cx) }); } };
                let step = |dir: i32| { let (this, tid, k) = (this.clone(), t.id.clone(), key.clone()); move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; p.surf_step(&tid, &k, dir, cx) }); } };
                let name = t.fx.iter().find(|s| &s.key == key).and_then(|s| editor_core::surf::shown_name(&self.surf.surfs, &t.id, s)).unwrap_or_else(|| "No preset".into());
                v.push(MenuItem::Divider);
                v.push(MenuItem::new(format!("Sound: {name}"), sounds));
                v.push(MenuItem::new("Previous Sound", step(-1)));
                v.push(MenuItem::new("Next Sound", step(1)));
                let ab = { let (this, tid, k) = (this.clone(), t.id.clone(), key.clone()); move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; if let Some(t) = p.track(cx).filter(|t| t.id == tid) { if let Some(s) = t.fx.iter().find(|s| s.key == k).cloned() { p.ab_press(&t, &s, cx) } } }); } };
                let on_b = self.ab.get(key).is_some_and(|x| x.0);
                v.push(MenuItem::new(if on_b { "Compare: Back to A" } else { "Compare: Try B" }, ab));
            } else if self.ab_menu.contains(key) {
                let ab = { let (this, tid, k) = (this.clone(), t.id.clone(), key.clone()); move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; if let Some(t) = p.track(cx).filter(|t| t.id == tid) { if let Some(s) = t.fx.iter().find(|s| s.key == k).cloned() { p.ab_press(&t, &s, cx) } } }); } };
                let on_b = self.ab.get(key).is_some_and(|x| x.0);
                v.push(MenuItem::Divider);
                v.push(MenuItem::new(if on_b { "Compare: Back to A" } else { "Compare: Try B" }, ab));
            }
        }
        // Forget What I Use (pick 8): only while this plug-in has turns kept.
        if let Card::Slot { key, .. } = &card && let Some(s) = t.fx.iter().find(|s| &s.key == key)
            && self.used.get(&editor_core::look::key_of(&s.plugin, &s.name)).is_some_and(|m| !m.is_empty()) {
            let (this, tid, k) = (this.clone(), t.id.clone(), key.clone());
            v.push(MenuItem::new("Forget What I Use", move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; p.forget_use(&tid, &k, cx) }); }));
        }
        // A narrow card's parameter search is here too, so its head keeps the name.
        if let Card::Slot { key, .. } = &card {
            if self.thin_search.contains(key) {
                let (this, tid, k) = (this.clone(), t.id.clone(), key.clone());
                v.push(MenuItem::new("Search Parameters…", move |w: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; p.open_search(&tid, &k, w, cx) }); }));
            }
        }
        if let Card::Rack { .. } = card { v.push(MenuItem::new("Rename Rack…", run(|p, c, w, cx| { let u = c.unit(); p.rename(&u[5..], w, cx) }))); }
        v.push(MenuItem::Divider);
        v.push(MenuItem::new(if card.folded() { "Unfold" } else { "Fold" }, run(|p, c, _, cx| p.fold(c, cx))));
        v.push(MenuItem::new("Move Left", run(|p, c, _, cx| p.move_by(c, -1, cx))).disabled(first));
        v.push(MenuItem::new("Move Right", run(|p, c, _, cx| p.move_by(c, 1, cx))).disabled(last));
        v.push(MenuItem::Divider);
        if matches!(card, Card::Slot { .. }) && !in_rack {
            let (this, u) = (this.clone(), units.clone());
            v.push(MenuItem::new(if several { "Group Selected Plug-ins" } else { "Group Plug-ins" }, move |_, cx| {
                let _ = this.update(cx, |p, cx| { p.menu = None; p.group(u.clone(), cx) });
            }).command_key("Group Tracks"));
        }
        if in_rack {
            let (this, u) = (this.clone(), vec![unit.to_string()]);
            v.push(MenuItem::new("Ungroup Plug-ins", move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.ungroup(u.clone(), cx) }); }).command_key("Ungroup Tracks"));
        }
        if let Card::Slot { key, .. } = &card {
            let (this, k) = (this.clone(), key.clone());
            v.push(MenuItem::new("Configure…", move |_, cx| { let _ = this.update(cx, |p, cx| { p.menu = None; p.configuring = Some(k.clone()); cx.notify(); }); }));
            v.extend(self.slot_preset_items(&t, key, cx));
            // A device that came in with a project, into My Devices (DEV-7); never over a newer version there.
            let states = self.doc.read(cx).edit.plugin_states();
            let slot = t.fx.iter().find(|s| &s.key == key && s.plugin == editor_core::devices::PLUGIN_ID);
            if let Some(src) = slot.and_then(|s| editor_core::chains::Chains::slot_state(s, states)) {
                if let Some(info) = editor_core::devices::info_of_state(&src) {
                    let this = cx.entity().downgrade();
                    v.push(MenuItem::new("Save to My Devices", move |_, cx| {
                        let said = editor_core::devices::save_to_library(&src).unwrap_or_else(|e| e);
                        let _ = this.update(cx, |p, cx| { p.menu = None; p.doc.update(cx, |d, _| d.last_step = Some(said)); cx.notify(); });
                    }));
                    // A device that reads `sidechain` hears the track picked here, before its plug-ins.
                    if info.side { v.push(MenuItem::sub("Sidechain", self.side_items(&t, key, slot.and_then(project::edit::fx_side), cx))); }
                }
            }
            if let Some(s) = t.fx.iter().find(|s| &s.key == key).filter(|s| !s.kit && !editor_core::hardware::is_hardware(&s.plugin)) { v.extend(self.look_items(s, cx)); }
        }
        v.push(MenuItem::Divider);
        // Copy Plug-in (the picked cards when this is one of them) and Paste Plug-in after this card (#930).
        {
            let this = this.clone();
            v.extend(copy::menu_rows(&self.doc.clone(), &t.id, unit, units.clone(), move |cx, made| {
                let _ = this.update(cx, |p, cx| { p.menu = None; if let Some(m) = made { p.sel = m; } cx.notify() });
            }, cx));
        }
        let label = match &card { Card::Rack { name, .. } => format!("Delete {name} and Its Plug-ins"), _ if several => format!("Delete {} Plug-ins", units.len()), c => format!("Delete {}", c.name()) };
        let (this2, u) = (this.clone(), units);
        v.push(MenuItem::new(label, move |_, cx| { let _ = this2.update(cx, |p, cx| { p.menu = None; p.delete(u.clone(), cx) }); }).command_key("Delete"));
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

    /// Sidechain ▸ (its menu and the card's Sidechain button): None, then every other track and return; the device
    /// hears the one picked before its plug-ins.
    pub(super) fn side_items(&self, t: &Track, key: &str, now: Option<&str>, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let song = self.doc.read(cx).edit.song();
        let this = cx.entity().downgrade();
        let pick = |label: String, from: Option<String>, on: bool| {
            let (this, k) = (this.clone(), key.to_string());
            MenuItem::new(label, move |_, cx| {
                let (k, f) = (k.clone(), from.clone());
                let _ = this.update(cx, |p, cx| { p.menu = None; p.write("Sidechain", cx, |e, tid| { e.set_fx_side(tid, &k, f.as_deref(), true); }); });
            }).checked(on)
        };
        let mut items = vec![pick("None".into(), None, now.is_none()), MenuItem::Divider];
        for o in song.tracks.iter().chain(song.returns.iter()).filter(|o| o.id != t.id && !o.vca) {
            items.push(pick(o.name.clone(), Some(o.id.clone()), now == Some(o.id.as_str())));
        }
        items
    }

    /// The plug-in's own words for the value being turned (its echo), when it has sent them.
    fn knob_text(&self, t: &Track, key: &str, i: i64, cx: &gpui::App) -> Option<String> {
        let live = self.live.as_ref().and_then(|f| f(cx))?;
        let pp = live.plug_params.lock().unwrap();
        let p = pp.list(&t.id, key)?.iter().find(|p| p.i == i)?;
        Some(if p.unit.is_empty() || p.text.contains(&p.unit) { p.text.clone() } else { format!("{} {}", p.text, p.unit) })
    }
    /// Wraps a unit (a card, a strip, a rack, a rack's card) with what every unit does: a drop lands before it, a press
    /// selects it (Shift adds).
    fn unit_shell(&self, unit: &str, el: gpui::AnyElement, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (u1, u2, u3, u4) = (unit.to_string(), unit.to_string(), unit.to_string(), unit.to_string());
        div().id(SharedString::from(format!("fx-{unit}"))).relative().flex().flex_none().h_full()
            .drag_over::<FxDrag>(|s, _, _, _| s.border_l_1().border_color(theme::c(theme::ACCENT)))
            .drag_over::<PluginDrag>(|s, _, _, _| s.border_l_1().border_color(theme::c(theme::ACCENT)))
            .on_drop(cx.listener(move |p, d: &FxDrag, w, cx| p.dropped(d, Some(u1.clone()), w.modifiers().alt, cx)))
            .on_drop(cx.listener(move |p, d: &PluginDrag, _, cx| p.dropped_plugin(d, Some(u3.clone()), cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, w, cx| {
                // A plug-in inside a rack selects itself, not its rack too.
                cx.stop_propagation();
                p.select(&u2, ev.modifiers.shift || ev.modifiers.platform, w, cx)
            }))
            // Right-click: the same menu as ···, Look › in it (Leo 2026-12-03).
            .on_mouse_down(MouseButton::Right, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.menu = Some((u4.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            }))
            .child(el)
            // Swap… waiting for the browser: the plug-in a pick replaces is washed in the accent, as the header's insert
            // is (no outline: Leo 2026-12-10, "dont do blue line pls").
            .when(self.pick.as_ref().is_some_and(|p| matches!(p, Pick::Swap(u) if u == unit)), |d| {
                d.child(div().absolute().inset_0().bg(theme::c(theme::ACCENT_WASH)))
            })
            .into_any_element()
    }

    /// One plug-in: its card, or its strip when folded.
    fn slot_unit(&mut self, t: &Track, s: &FxSlot, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let picked = self.sel.contains(&s.key);
        let el = if s.folded {
            let c = slot_card(s);
            self.strip(&c, preset_name(s), picked, window, cx).into_any_element()
        } else { self.slot_card(t, s, picked, window, cx) };
        // Edit Look's tray beside its card.
        let el = match (!s.folded).then(|| { let (all, _, _) = self.knobs_of_all(&t.id, s, cx); self.look_tray(t, s, &all, cx) }).flatten() {
            Some(tray) => div().flex().flex_none().h_full().gap(theme::sp(1.)).child(el).child(tray).into_any_element(),
            None => el,
        };
        self.unit_shell(&s.key.clone(), el, cx)
    }

    /// A rack (TrackView.tsx Rack): its title bar with the preset line, then its view column, macros and its plug-ins'
    /// cards; folded, a strip beside its view column.
    fn rack_unit(&mut self, t: &Track, c: &Card, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Card::Rack { id, name, on, folded, .. } = c else { return div().into_any_element() };
        let unit = c.unit();
        let picked = self.sel.contains(&unit);
        let rack = t.racks.iter().find(|r| &r.id == id).cloned();
        let preset = rack.as_ref().and_then(|r| r.preset.as_ref()).and_then(|p| p.get("name")).and_then(|n| n.as_str()).map(str::to_string);
        let ring = |d: gpui::Div| d.bg(theme::c(theme::FILL_2)).border_1().border_color(crate::kit::line::outline());
        if *folded {
            let strip = self.strip(c, preset, picked, window, cx);
            let el = ring(div()).flex().flex_none().h_full().child(strip).into_any_element();
            return self.unit_shell(&unit, el, cx);
        }
        let naming = self.naming.as_ref().filter(|(r, _)| r == id).map(|(_, f)| f.clone());
        let (c1, c2, c3, c4, c5) = (c.clone(), c.clone(), c.clone(), unit.clone(), c.clone());
        let drag = FxDrag { track: t.id.clone(), unit: unit.clone(), name: name.clone() };
        let more = card::arrow(format!("fx-more-{unit}"), crate::kit::icon::Icon::Dots, 0.0, &format!("More for {name}"), false)
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.menu = Some((c4.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            })).into_any_element();
        let rid = id.clone();
        let name_el = match naming {
            Some(f) => div().flex_1().min_w_0().child(f).into_any_element(),
            None => div().id(SharedString::from(format!("fx-rack-name-{id}"))).min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_XS)).font_weight(FontWeight::NORMAL).child(name.clone())
                .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, w, cx| if ev.click_count() == 2 { cx.stop_propagation(); p.rename(&rid, w, cx) })).into_any_element(),
        };
        let title = div().id(SharedString::from(format!("fx-title-{unit}"))).flex().flex_none().items_center().gap_x(theme::sp(1.)).pr(theme::sp(0.5))
            .bg(if picked { theme::c(theme::ACCENT_PICK) } else { theme::c(theme::FILL_3) })
            .on_drag(drag, |d: &FxDrag, _, _, cx| cx.new(|_| DragGhost(d.name.clone())))
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| if ev.click_count() == 2 { p.fold(&c3, cx) }))
            // One row (Leo 2026-12-05, "can be one line"): switch, fold, name, toggles, preset, A|B; the names give way first.
            .child(div().flex().flex_shrink_0().max_w(theme::sp(40.)).h(theme::sp(5.)).items_center().gap(theme::sp(1.))
                .child(card::dev_switch(format!("fx-on-{unit}"), *on, name, false).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.toggle(&c1, cx) })))
                .child(card::arrow(format!("fx-fold-{unit}"), crate::kit::icon::Icon::Chevron, 0.0, &format!("Fold {name}"), false).w(theme::sp(4.))
                    .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.fold(&c2, cx) })))
                .child(name_el)
                .when(!*on, |d| d.child(card::chip("Off"))))
            // Bitwig's way (Leo 2026-12-05): the rack's view toggles in its head, no column down its edge.
            .child(self.view_toggles(t, id, cx))
            .child(self.preset_line(t, id, more, cx));
        let _ = c5;
        let mut body = div().flex().flex_1().min_h_0().when(!*on, |d| d.opacity(theme::O_DIM));
        if rack.as_ref().is_some_and(|r| r.show_macros) { body = body.child(self.macros_block(t, id, cx)); }
        if rack.as_ref().is_none_or(|r| r.show_devices) {
            let mut inner: Vec<&FxSlot> = t.fx.iter().filter(|x| x.rack.as_deref() == Some(id.as_str())).collect();
            inner.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
            let inner: Vec<FxSlot> = inner.into_iter().cloned().collect();
            // The rack's devices have their own chain inside (Bitwig's nested chains, Leo 2026-12-07): a "+" in each
            // gap that adds into the rack, the meters on the gaps' feet.
            let mut out_after: Option<String> = None;
            let mut end = first_index(t, &unit).unwrap_or(t.fx.len());
            for s in &inner {
                let m = self.meter_before(t, Some(s), &mut out_after, cx);
                let at = first_index(t, &s.key).unwrap_or(end);
                let n = shown_name(s);
                body = body.child(self.gap_in(at, Some(id), Some(&n), m, cx));
                body = body.child(self.slot_unit(t, s, window, cx));
                end = at + 1;
            }
            let m = self.meter_flush(t, &mut out_after, cx);
            body = body.child(self.gap_in(end, Some(id), None, m, cx));
        }
        let el = ring(div()).flex().flex_col().flex_none().h_full()
            .child(title)
            .child(div().flex().flex_1().min_h_0().child(body))
            .into_any_element();
        self.unit_shell(&unit, el, cx)
    }
}

impl DevicePanel {
    /// The meter before a device in a row of devices (`slot` None: a rack, which has its own inside): its input when it
    /// is metered and takes sound, else the output still owed by the device before. `out_after` then holds this
    /// device's output, owed to whatever comes next.
    fn meter_before(&mut self, t: &Track, slot: Option<&FxSlot>, out_after: &mut Option<String>, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let metered = slot.filter(|s| self.metered(t, s, cx));
        let el = match metered {
            Some(s) if !(s.inst && !s.kit) => { *out_after = None; Some(self.chain_meter(&t.id, &s.key, true, cx)) }
            _ => self.meter_flush(t, out_after, cx),
        };
        *out_after = metered.map(|s| s.key.clone());
        el
    }
    /// The output meter still owed by the last device, if any (a row's end, or a card skipped between).
    fn meter_flush(&mut self, t: &Track, out_after: &mut Option<String>, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        out_after.take().map(|k| self.chain_meter(&t.id, &k, false, cx))
    }
}

/// Why Review can't be picked on this track.
pub const REVIEW_OFF: &str = "Review: Claude's newest ask changed nothing on this track";

impl DevicePanel {
    /// Pictures: these cards picked, as clicks on their title bars pick them.
    pub fn select_for_picture(&mut self, units: Vec<String>, cx: &mut Context<Self>) {
        self.sel_track = self.track(cx).map(|t| t.id);
        self.sel = units;
        cx.notify();
    }
    /// Pictures: a card's ··· menu open at `at` (window points).
    /// Claude's newest ask changed a plug-in on `t` (one in a rack counts): Review has something to show.
    pub fn has_review(&self, t: &project::types::Track) -> bool {
        t.fx.iter().any(|s| self.claude.keys().any(|(k, _)| k == &s.key))
    }
    /// The chain's view as drawn on the shown track: Review falls back to Regular where there's nothing to review.
    pub fn shown_view(&self, cx: &gpui::App) -> editor_core::look::View {
        if self.view == editor_core::look::View::Review && !self.track(cx).is_some_and(|t| self.has_review(&t)) { editor_core::look::View::Graphic } else { self.view }
    }
    pub fn set_view(&mut self, v: editor_core::look::View, cx: &mut Context<Self>) {
        self.view = v;
        crate::prefs::set("cardView", v.code().into());
        cx.notify();
    }
    /// Pictures: the chain in a view (not kept in the prefs).
    pub fn view_for_picture(&mut self, v: editor_core::look::View, cx: &mut Context<Self>) { self.view = v; cx.notify(); }
    /// Pictures: turns kept for a plug-in (pick 8), as if this person had used those controls; the chain opens again.
    pub fn use_for_picture(&mut self, plugin: &str, name: &str, turns: &[(&str, u32)], cx: &mut Context<Self>) {
        self.used.insert(editor_core::look::key_of(plugin, name), turns.iter().map(|(id, n)| (id.to_string(), *n)).collect());
        self.ranks.clear();
        cx.notify();
    }
    /// Pictures: an instrument's card as if these notes were held now (pick 13).
    pub fn held_for_picture(&mut self, notes: &[i64], cx: &mut Context<Self>) {
        self.held_shown = Some(notes.iter().copied().collect());
        cx.notify();
    }
    /// A card's page for a lab picture (pick 14): the slot `key` on whichever track holds it.
    pub fn page_for_picture(&mut self, key: &str, page: usize, cx: &mut Context<Self>) {
        let tracks: Vec<String> = self.doc.read(cx).edit.song().tracks.iter().filter(|t| t.fx.iter().any(|s| s.key == key)).map(|t| t.id.clone()).collect();
        for t in tracks { self.looks.page.insert((t, key.to_string()), page); }
        cx.notify();
    }
    /// A step sequencer's playing step and lane for a lab picture (pick 16).
    /// `key` "*" sets the lane of every card on the shown chain (a device's key is made when it's added).
    pub fn seq_for_picture(&mut self, key: &str, step: usize, lane: usize, cx: &mut Context<Self>) {
        self.step_shown = Some(step);
        let keys: Vec<String> = if key == "*" { self.doc.read(cx).edit.song().tracks.iter().flat_map(|t| t.fx.iter().map(|s| s.key.clone())).collect() } else { vec![key.to_string()] };
        for k in keys { self.seq_lane.insert(k, lane); }
        cx.notify();
    }
    /// Maps the plug-in named `from`'s output to `param` of the one named `to`, on whichever track holds both (pick 18).
    pub fn map_for_picture(&mut self, from: &str, output: &str, to: &str, param: &str, depth: f64, cx: &mut Context<Self>) {
        let found = self.doc.read(cx).edit.song().tracks.iter().find_map(|t| {
            let a = t.fx.iter().find(|s| s.name == from)?;
            let b = t.fx.iter().find(|s| s.name == to)?;
            Some((t.id.clone(), a.key.clone(), b.key.clone()))
        });
        let Some((tid, a, b)) = found else { return };
        let (output, param) = (output.to_string(), param.to_string());
        self.doc.update(cx, |d, cx| { d.write("Map", cx, |e| { e.set_fx_mod(&tid, &a, &output, &b, &param, Some(depth), true); }); });
        cx.notify();
    }
    pub fn menu_for_picture(&mut self, unit: &str, at: (f32, f32), cx: &mut Context<Self>) {
        self.menu = Some((unit.to_string(), at));
        cx.notify();
    }
    /// Pictures: the blank card's chat as while Claude works on what was asked.
    pub fn blank_working_for_picture(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = self.blank.as_mut() { b.running = true; }
        cx.notify();
    }

}

impl gpui::EventEmitter<PickInBrowser> for DevicePanel {}

impl Render for DevicePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.view == editor_core::look::View::Review;
        self.claude = self.doc.update(cx, |d, cx| { if review { d.agents_on(cx); } d.claude_params_soon(cx) });
        let track = self.track(cx);
        if !self.focus_watched {
            self.focus_watched = true;
            let h = self.focus.clone();
            self._subs.push(cx.on_focus_in(&h, window, |p, w, cx| p.sync_picked(w, cx)));
            self._subs.push(cx.on_focus_out(&h, window, |p, _, w, cx| p.sync_picked(w, cx)));
        }
        self.sync_picked(window, cx);
        // The chain (TrackView.tsx Chain): 8 px round it and between the devices' group and Add Plug-in.
        let base = div()
            .id("devices")
            .key_context("Devices")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // Edit › Copy and Paste while Track View has the keyboard: the picked plug-ins (#930), else the timeline's.
            .on_action(cx.listener(|p, _: &crate::commands::Copy, _, cx| if !p.copy_picked(cx) { cx.propagate() }))
            .on_action(cx.listener(|p, _: &crate::commands::Paste, _, cx| if !p.paste_picked(cx) { cx.propagate() }))
            .on_mouse_move(cx.listener(|p, ev: &gpui::MouseMoveEvent, _, cx| { p.knob_move(ev, cx); p.kit_move(ev, cx); p.macro_drag_move(ev, cx); p.look_move(ev, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|p, _: &gpui::MouseUpEvent, _, cx| { p.knob_end(cx); p.kit_end(cx); p.macro_drag_end(cx); p.look_up(cx) }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|p, _: &gpui::MouseUpEvent, _, cx| { p.knob_end(cx); p.kit_end(cx); p.macro_drag_end(cx); p.look_up(cx) }))
            .flex()
            .items_stretch()
            .h_full()
            .w_full()
            // One panel edge to edge, as Session View (Leo 2026-12-07, "no empty space bottom and top", then "without
            // white holes"): the chain runs from the Detail bar to the info bar and from edge to edge; the panel's grey
            // shows between the cards, never the page.
            .bg(theme::c(theme::FILL_2))
            .text_color(theme::c(theme::FG));
        let Some(t) = track else {
            return base.child(note("Select a track to see its plug-ins.")).into_any_element();
        };
        // A VCA has no plug-ins (Pro Tools' VCA Master): it lists the tracks it moves.
        if t.vca {
            let song = self.doc.read(cx).song.clone();
            let names: Vec<String> = song.tracks.iter().filter(|x| x.vca_of.as_deref() == Some(t.id.as_str())).map(|x| x.name.clone()).collect();
            let s = if names.is_empty() { format!("{} moves no tracks yet: right-click a track and pick it under VCA.", t.name) } else { format!("{} moves the volume, mute and solo of {}.", t.name, names.join(", ")) };
            return base.child(div().p(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s)).into_any_element();
        }
        self.ask_params(cx);
        self.ask_hw(&t, cx);
        // Pick 9: a chain that opens (another track) is drawn once unseen, measured, and narrowed from the far end
        // before anyone sees it; later it scrolls as before.
        if self.fit_track.as_deref() != Some(t.id.as_str()) {
            self.fit_track = Some(t.id.clone());
            self.fit.clear();
            self.fit_pending = true;
            self.fit_drawn = false;
        } else if self.fit_pending && self.fit_drawn {
            // Drawn unseen last frame: measured, so narrow now and draw it seen.
            self.fit_now();
        }
        self.widths.clear();
        self.row_w = 0.0;
        self.chain.feet = 0;
        let cards = cards(&t);
        let mut row: Vec<gpui::AnyElement> = vec![];
        // Settle a finished run before anything draws, so the chat beside its device shows it ended.
        self.settle_blank(cx);
        // A Change with Claude chat stands right after its device; one whose device sits in a rack goes at the end.
        let changing = self.blank.as_ref().and_then(|b| b.change.as_ref()).map(|c| c.key.clone());
        let tail = changing.as_ref().is_some_and(|k| !cards.iter().any(|c| matches!(c, Card::Slot { key, .. } if key == k)));
        // Review shows only the plug-ins Claude's newest ask changed.
        let claude = self.claude.clone();
        let changed = |key: &str| claude.keys().any(|(k, _)| k == key);
        // Review on a track Claude's newest ask left alone draws as Graphic; the pref stays Review, so a track it changed
        // still opens in Review (Leo 2026-12-04, "review on not mine plugins": the empty line sat on Add Plug-in).
        let review = self.view == editor_core::look::View::Review && self.has_review(&t);
        let mut hidden = 0;
        // Pick 17: on a MIDI track the chain is MIDI devices, the instrument, effects; a mark stands where notes become sound.
        let flags: Vec<bool> = cards.iter().map(|c| matches!(c, Card::Slot { key, .. } if t.fx.iter().any(|s| &s.key == key && project::edit::is_note_fx(s)))).collect();
        let mark = notes_mark_at(&flags).filter(|_| !review);
        // Meters stand between the plug-ins, not inside them (Leo 2026-12-04, "meters should be before and after plugin not
        // inside"): before a plug-in its input, after the last one its output; between two the second's input, which is
        // the first's output. An instrument has no input (notes), so the meter before it is the device before's output.
        let mut out_after: Option<String> = None;
        for (ci, c) in cards.iter().enumerate() {
            if mark == Some(ci) { row.push(self.notes_mark(window)); }
            if review {
                let any = match c { Card::Slot { key, .. } => changed(key), Card::Rack { inner, .. } => inner.iter().any(|(k, _, _)| changed(k)) };
                // A hidden card still sits between its neighbours: the one before keeps its own output meter.
                if !any { hidden += 1; if let Some(m) = self.meter_flush(&t, &mut out_after, cx) { row.push(Self::plain_gap(Some(m))); } continue; }
            }
            let slot = match c { Card::Slot { key, .. } => t.fx.iter().find(|s| &s.key == key).cloned(), Card::Rack { .. } => None };
            if matches!(c, Card::Slot { .. }) && slot.is_none() { continue; }
            // Pick 15: a "+" in each gap, over the meter there.
            let m = self.meter_before(&t, slot.as_ref(), &mut out_after, cx);
            let at = first_index(&t, &c.unit()).unwrap_or(t.fx.len());
            if review { if !row.is_empty() || m.is_some() { row.push(Self::plain_gap(m)); } } else { let n = c.name().to_string(); row.push(self.gap(at, Some(&n), m, cx)); }
            let el = match &slot {
                Some(s) => self.slot_unit(&t, s, window, cx),
                None => self.rack_unit(&t, c, window, cx),
            };
            row.push(el);
            // A Change with Claude chat beside its device: the device's output meter stands before the chat, not after it.
            if let Card::Slot { key, .. } = c { if let Some(b) = self.blank_card(&t.id, Some(key), false, window, cx) {
                row.push(Self::plain_gap(self.meter_flush(&t, &mut out_after, cx)));
                row.push(b);
            } }
        }
        let m = self.meter_flush(&t, &mut out_after, cx);
        if review || row.is_empty() { if m.is_some() { row.push(Self::plain_gap(m)); } } else { row.push(self.gap(t.fx.len(), None, m, cx)); }
        if let Some(b) = self.blank_card(&t.id, None, tail, window, cx) { row.push(b); }
        if review && hidden > 0 && !row.is_empty() {
            let words = format!("{hidden} more Claude didn't change");
            row.push(div().flex_none().w(px(ADD_W)).px(theme::sp(1.)).h(px(theme::H_CTL)).flex().items_center().text_size(px(theme::T_XS)).line_height(px(LEAD_XS)).text_color(theme::c(theme::FG_2)).child(words).into_any_element());
        }
        let midi = t.midi;
        let adding = self.pick == Some(Pick::Add) || matches!(self.pick, Some(Pick::Insert(i, None)) if i >= t.fx.len());
        let add = crate::targets::mark(div().id("fx-add"), if midi { "Add Plug-in or Instrument" } else { "Add Plug-in" }, "control")
            .drag_over::<FxDrag>(|s, _, _, _| s.border_color(theme::c(theme::ACCENT)))
            .drag_over::<PluginDrag>(|s, _, _, _| s.border_color(theme::c(theme::ACCENT)))
            .on_drop(cx.listener(|p, d: &FxDrag, w, cx| p.dropped(d, None, w.modifiers().alt, cx)))
            .on_drop(cx.listener(|p, d: &PluginDrag, _, cx| p.dropped_plugin(d, None, cx)))
            .role(gpui::Role::Button)
            .aria_label(if midi { "Add Plug-in or Instrument" } else { "Add Plug-in" })
            // Lighter panels P-b (Leo 2026-12-03): "+ Add Plug-in" as words at the top, no dashed card; the whole column
            // still takes the click and a drop (its edge lights while something is over it).
            .flex().flex_col().flex_none().items_start().w(px(ADD_W))
            .rounded(px(theme::R2)).border_1().border_color(crate::kit::line::clear())
            .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
            .hover(|s| s.text_color(theme::c(theme::FG)))
            .on_click(cx.listener(|p, _, w, cx| p.open_picker(Pick::Add, w, cx)))
            // While a pick waits for the chain's end the words stay lit, so what was pressed and the marked gap agree.
            .child(div().flex().items_center().h(px(theme::H_CTL)).px(theme::sp(1.)).rounded(px(theme::R1))
                .when(adding, |d| d.bg(theme::c(theme::ACCENT_WASH)).text_color(theme::c(theme::FG)))
                .child(if midi { "+ Add Plug-in or Instrument" } else { "+ Add Plug-in" }));
        let menu = self.menu.clone().map(|(unit, at)| {
            let items = self.menu_items(&unit, cx);
            let this = cx.entity().downgrade();
            let close = move |_: &mut Window, cx: &mut gpui::App| { let _ = this.update(cx, |p, cx| { p.menu = None; cx.notify(); }); };
            deferred(anchored().position(point(px(at.0), px(at.1))).snap_to_window_with_margin(theme::sp(2.)).child(div().occlude().child(Menu::new("fx-menu", items).min_w(180.).on_close(close))))
        });
        // Lighter panels P-b (Leo 2026-12-03): the devices 4 px apart on the page, no black group round and between them
        // (was edge to edge with 1 px of the line between). The group's 1 px edge stays, clear, so the first card holds.
        // The "+" columns are the gaps (Leo 2026-12-07): cards stand one column apart, stitched by the "+" and the meter.
        let group = (!row.is_empty()).then(|| div().flex().flex_none().items_stretch()
            .border_1().border_color(crate::kit::line::clear()).children(row));
        let banner = group.is_some().then(|| self.chain_note(cx)).flatten().map(|n| crate::info::tip(div().id("fx-chain-note"), n.clone())
            .self_start().flex().flex_col().flex_none().gap(theme::sp(1.)).w(px(ADD_W)).p(theme::sp(1.5)).rounded(px(theme::R2))
            .bg(theme::c(theme::WARNING_WASH)).text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING))
            .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Info, theme::ICON).text_color(theme::c(theme::WARNING))).child(n));
        if std::mem::take(&mut self.reveal) { self.scroll.scroll_to_item(banner.is_some() as usize + group.is_some() as usize); }
        // Drawn unseen only when narrowing could change it: a card that can narrow, and a row that may not fit the
        // panel as it last was (Leo 2026-12-04, "when select track … i see flicker with track plugin": every track
        // switch blanked the plug-ins for a frame or more, an empty chain's Add Plug-in too).
        let can_narrow = self.widths.iter().any(|(_, save, can)| *can && *save > 0.5);
        let room = f32::from(self.scroll.bounds().size.width);
        let gaps = (cards.len() as f32 + 3.0) * f32::from(theme::sp(2.));
        let fits = room > 0.0 && self.row_w + ADD_W + gaps + FIT_SLACK <= room;
        let fitting = self.fit_pending && matches!(self.view, editor_core::look::View::Graphic | editor_core::look::View::Detailed) && can_narrow && !fits;
        if fitting {
            self.fit_drawn = true;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        } else { self.fit_pending = false; }
        let chain = div().id("devices-chain").flex().flex_1().min_w_0().h_full().items_stretch()
            .overflow_x_scroll().track_scroll(&self.scroll).child(crate::targets::scroll_area())
            .when(fitting, |d| d.opacity(0.)) // ds-ok: drawn unseen once to be measured (fit on open)
            .children(banner).children(group)
            .child(add);
        base.child(chain)
            .children(menu)
            .children(self.preset_overlay(&t, window, cx))
            .children(self.surf_overlay(cx))
            .children(self.look_pop(window, cx))
            .into_any_element()
    }
}

impl DevicePanel {
    /// Pick 9: the chain just drawn unseen; if it runs past the panel, cards narrow from the far end until it fits.
    fn fit_now(&mut self) {
        if !std::mem::take(&mut self.fit_pending) { return; }
        let over = f32::from(self.scroll.max_offset().x);
        let cards: Vec<(f32, bool)> = self.widths.iter().map(|(k, save, can)| (*save, *can && !self.sel.contains(k))).collect();
        for (i, n) in editor_core::look::fit_from_end(&cards, over).into_iter().enumerate() {
            if n { self.fit.insert(self.widths[i].0.clone()); }
        }
    }
}

fn note(s: &str) -> gpui::Div {
    div().p(theme::sp(2.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_values_read_with_a_true_minus() {
        assert_eq!(true_minus("-6.0 dB".into()), "\u{2212}6.0 dB");
        assert_eq!(true_minus("-inf".into()), "\u{2212}inf");
        assert_eq!(true_minus("Lo-Fi".into()), "Lo-Fi", "a hyphen in words stays");
        assert_eq!(true_minus("1:-2".into()), "1:-2");
        assert_eq!(true_minus("L/-3".into()), "L/\u{2212}3");
    }

    #[test]
    fn the_notes_mark_stands_after_the_midi_devices_before_the_instrument() {
        assert_eq!(notes_mark_at(&[true, true, false, false]), Some(2));
        assert_eq!(notes_mark_at(&[false, false]), None, "no MIDI device, no mark");
        assert_eq!(notes_mark_at(&[true]), None, "nothing it plays into yet");
        assert_eq!(notes_mark_at(&[]), None);
    }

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

    /// Leo 2026-12-07 ("like in bitwig, from browser panel not dropdown"): a "+" or Swap… waits for a plug-in picked in
    /// the browser, says where it goes, and puts it there; the same "+" again stops waiting.
    #[gpui::test]
    fn a_plug_in_picked_in_the_browser_goes_where_the_plus_or_swap_said(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Pick").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio" && !t.midi).map(|t| t.id.clone()).unwrap());
        let t2 = track.clone();
        let fx = |k: &str, n: &str| NewFx { key: k.into(), plugin: format!("AU:Apple:{n}"), name: n.into(), vendor: "Apple".into(), format: "AU".into(), inst: false };
        doc.update(cx, |d, cx| { d.write("Add", cx, |e| { e.add_fx(&t2, &fx("eq1", "AUNBandEQ"), true); e.add_fx(&t2, &fx("dly1", "AUDelay"), true); }); });
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let lib = cx.new(|_| Library { plugins: vec![pd("AU:Apple:AUFilter", "AUFilter", "Effect"), pd("AU:Apple:AUPeakLimiter", "AUPeakLimiter", "Effect")], ..Default::default() });
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx).with_library(lib.clone(), cx));
        let name = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.id == track).unwrap().name.clone());
        let order = |cx: &mut gpui::TestAppContext| doc.read_with(cx, |d, _| {
            let t = d.song.tracks.iter().find(|t| t.id == track).unwrap();
            let mut v: Vec<&FxSlot> = t.fx.iter().collect();
            v.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap());
            v.iter().map(|s| s.name.clone()).collect::<Vec<_>>()
        });
        let filter = pd("AU:Apple:AUFilter", "AUFilter", "Effect");
        let limiter = pd("AU:Apple:AUPeakLimiter", "AUPeakLimiter", "Effect");

        // The gap's "+" before the second plug-in: the browser's strip names the place, the header marks it.
        panel.update(cx, |p, cx| p.start_pick(Pick::Insert(1, None), cx));
        let place = panel.read_with(cx, |p, cx| p.placing(cx)).expect("a pick waits");
        assert_eq!(place.words, format!("Insert on {name} before AUDelay"));
        assert_eq!(place.at, PlaceMark::Before(1));
        panel.update(cx, |p, cx| p.place(&filter, None, cx)).unwrap();
        assert_eq!(order(cx), ["AUNBandEQ", "AUFilter", "AUDelay"]);
        assert!(!panel.read_with(cx, |p, _| p.picking()), "placed: nothing waits");

        // Swap…: the pick takes that plug-in's place.
        panel.update(cx, |p, cx| p.start_pick(Pick::Swap("eq1".into()), cx));
        assert_eq!(panel.read_with(cx, |p, cx| p.placing(cx)).unwrap().words, format!("Replace AUNBandEQ on {name}"));
        panel.update(cx, |p, cx| p.place(&limiter, None, cx)).unwrap();
        assert_eq!(order(cx), ["AUPeakLimiter", "AUFilter", "AUDelay"]);

        // The same "+" pressed again stops waiting; the browser's Cancel too.
        panel.update(cx, |p, cx| p.start_pick(Pick::Add, cx));
        assert_eq!(panel.read_with(cx, |p, cx| p.placing(cx)).unwrap().at, PlaceMark::Before(3));
        panel.update(cx, |p, cx| p.start_pick(Pick::Add, cx));
        assert!(!panel.read_with(cx, |p, _| p.picking()));
        panel.update(cx, |p, cx| p.start_pick(Pick::Add, cx));
        panel.update(cx, |p, cx| p.cancel_pick(cx));
        assert!(!panel.read_with(cx, |p, _| p.picking()));

        // With nothing waiting, a pick goes at the end of the chain, as the browser's double-click always did.
        panel.update(cx, |p, cx| p.place(&filter, None, cx)).unwrap();
        assert_eq!(order(cx).last().map(String::as_str), Some("AUFilter"));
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

    /// A device's momentary button: 1 while the mouse holds it, back to 0 when it lets go, and no Undo step either way.
    #[gpui::test]
    fn a_button_is_on_only_while_held_and_writes_no_step(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Button").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "ben").unwrap());
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        let s = FxSlot { key: "dev1".into(), plugin: "Togeda:Device".into(), name: "Looper".into(), ..Default::default() };
        let k = KnobView { i: 0, id: "fire".into(), name: "Fire".into(), v: 0.0, text: "Off".into(), steps: 2, def: Some(0.0) };
        panel.update(cx, |p, cx| p.button_down("t1", &s, &k, cx));
        assert_eq!(panel.read_with(cx, |p, _| p.knob.as_ref().map(|d| (d.held, d.v))), Some((true, 1.0)), "held: 1");
        panel.update(cx, |p, cx| p.knob_move(&gpui::MouseMoveEvent { position: gpui::point(gpui::px(0.0), gpui::px(-300.0)), ..Default::default() }, cx));
        assert_eq!(panel.read_with(cx, |p, _| p.knob.as_ref().map(|d| d.v)), Some(1.0), "a drag doesn't turn a button");
        panel.update(cx, |p, cx| p.knob_end(cx));
        assert!(panel.read_with(cx, |p, _| p.knob.is_none()));
        assert_eq!(doc.read_with(cx, |d, _| d.last_step.clone()), None, "a press is no Undo step");
    }

    /// Leo 2026-12-04, "review on not mine plugins": on a track Claude's newest ask left alone, Review can't be picked
    /// and a stored Review draws as Graphic (no empty line on Add Plug-in); a track Claude changed still opens in Review.
    #[gpui::test]
    fn review_draws_as_graphic_on_a_track_claude_left_alone(cx: &mut gpui::TestAppContext) {
        use editor_core::look::View;
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Review").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        let t2 = track.clone();
        doc.update(cx, |d, cx| { d.write("Add Plug-in", cx, |e| e.add_fx(&t2, &NewFx { key: "eq1".into(), plugin: "AU:Apple:AUNBandEQ".into(), name: "AUNBandEQ".into(), vendor: "Apple".into(), format: "AU".into(), inst: false }, true)); });
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        panel.update(cx, |p, cx| p.view_for_picture(View::Review, cx));
        assert_eq!(panel.read_with(cx, |p, cx| p.shown_view(cx)), View::Graphic, "nothing to review: drawn as Graphic");
        assert_eq!(panel.read_with(cx, |p, _| p.view), View::Review, "the pick stays Review");
        // Claude's newest ask changed this track's plug-in: Review shows.
        panel.update(cx, |p, _| p.claude = std::rc::Rc::new([(("eq1".to_string(), "gain".to_string()), Some(0.5))].into_iter().collect()));
        assert_eq!(panel.read_with(cx, |p, cx| p.shown_view(cx)), View::Review);
    }

    /// Leo 2026-12-04, "i want it to be more graphic on default not detailed": an EQ with many parameters opens as its
    /// curve over its top five rows and a search (Graphic, the default view); Detailed shows its blocks.
    #[gpui::test]
    fn a_plug_in_card_is_graphic_by_default_and_detailed_on_request(cx: &mut gpui::TestAppContext) {
        use editor_core::look::{Kind, View};
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Graphic").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        // Its own prefs folder: picking Detailed below is kept in prefs (`cardView`), never this Mac's real ones.
        let _g = crate::commands::PREFS_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("DAW_BRIDGE_DATA", dir.path()); }
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        let t2 = track.clone();
        doc.update(cx, |d, cx| { d.write("Add Plug-in", cx, |e| {
            e.add_fx(&t2, &NewFx { key: "eq1".into(), plugin: "VST3:FabFilter:Pro-Q 4".into(), name: "Pro-Q 4".into(), vendor: "FabFilter".into(), format: "VST3".into(), inst: false }, true);
            e.set_fx_look(&t2, "eq1", Some(Some("eq")), None);
            let mut list = vec![serde_json::json!({"id": "f", "name": "Band 1 Frequency", "unit": "Hz", "text": "240"}), serde_json::json!({"id": "g", "name": "Band 1 Gain", "unit": "dB", "text": "-2.5"}), serde_json::json!({"id": "q", "name": "Band 1 Q", "unit": "", "text": "0.71"})];
            for i in 0..30 { list.push(serde_json::json!({"id": format!("p{i}"), "name": format!("Mod {i}"), "unit": "", "text": "0"})); }
            e.set_fx_window_state(&t2, "eq1", "VST3:FabFilter:Pro-Q 4", None, &serde_json::Value::Array(list), &Default::default());
            e.set_fx_param(&t2, "eq1", "f", 0.4, true);
        }); });
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        let look = |panel: &gpui::Entity<DevicePanel>, cx: &mut gpui::TestAppContext| panel.update(cx, |p, cx| {
            let (t, s) = p.slot_of(&track, "eq1", cx).unwrap();
            let (all, running, _) = p.knobs_of_all(&t.id, &s, cx);
            let mut cl = p.card_look_h(&t, &s, &all, running, 6.0, cx);
            p.apply_view(&s, &mut cl, 6.0);
            cl.r
        });
        assert_eq!(panel.read_with(cx, |p, _| p.view), View::Graphic, "Graphic is the default view");
        let r = look(&panel, cx);
        let kinds: Vec<Kind> = r.slots.iter().map(|s| s.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == Kind::Display).count(), 1, "the curve: {kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == Kind::Row).count(), editor_core::look::GRAPHIC_TOP, "the top five as rows");
        assert!(kinds.contains(&Kind::Search) && r.search, "the rest a search away");
        assert_eq!(r.w, 3.0, "one picture wide");
        panel.update(cx, |p, cx| p.set_view(View::Detailed, cx));
        let d = look(&panel, cx);
        assert!(d.w > r.w && d.shown().len() > editor_core::look::GRAPHIC_TOP, "Detailed: its blocks, wider ({} units, {} shown)", d.w, d.shown().len());
    }

    /// Leo 2026-12-04, "meters should be before and after plugin not inside": the levels stand in the chain between the
    /// cards: the first's input before it, one meter between two (the second's input, the first's output), the last's
    /// output after it.
    #[gpui::test]
    fn meters_stand_before_and_after_the_plug_ins_not_inside(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Meters").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        for (key, name) in [("a", "Little Radiator"), ("b", "EchoBoy")] {
            let t2 = track.clone();
            doc.update(cx, |d, cx| { d.write("Add Plug-in", cx, |e| e.add_fx(&t2, &NewFx { key: key.into(), plugin: format!("AU:Soundtoys:{name}"), name: name.into(), vendor: "Soundtoys".into(), format: "AU".into(), inst: false }, true)); });
        }
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(420.))); // ds-ok: a test's own layout
        let mut shown = Shown::default();
        for key in ["a", "b"] {
            let k = (track.clone(), key.to_string());
            shown.status.insert(k.clone(), applink::msg::SlotStatus { key: key.into(), plugin: String::new(), name: None, status: "ok".into(), error: None, warning: None, latency: None, editor: None });
            shown.levels.insert(k, (-12.0, -9.0));
        }
        panel.update(cx, |p, cx| { p.shown = Some(shown); cx.notify() });
        cx.run_until_parked();
        let x = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).map(|b| f32::from(b.origin.x));
        let (in_a, in_b, out_b) = (x(cx, "fx-meter-in-a").expect("a's input before it"), x(cx, "fx-meter-in-b").expect("one meter between"), x(cx, "fx-meter-out-b").expect("b's output after it"));
        assert!(x(cx, "fx-meter-out-a").is_none(), "between two plug-ins one meter, not two");
        assert!(in_a < in_b && in_b < out_b, "in order along the chain: {in_a} {in_b} {out_b}");
        assert!(in_b - in_a > 100.0 && out_b - in_b > 100.0, "a card stands between each two meters: {in_a} {in_b} {out_b}");
    }

    /// A chain of running plug-ins `keys` on the fixture's first audio track, its panel 1280 by 420, `prep` run on the
    /// doc first (a rack, Claude's changes). A key starting "dev" is a device Claude made.
    fn metered_chain<'a>(cx: &'a mut gpui::TestAppContext, keys: &[&str], prep: impl FnOnce(&mut super::super::Doc, &str, &mut gpui::Context<super::super::Doc>)) -> (gpui::Entity<DevicePanel>, &'a mut gpui::VisualTestContext, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Meters").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        for key in keys {
            let t2 = track.clone();
            doc.update(cx, |d, cx| { d.write("Add Plug-in", cx, |e| e.add_fx(&t2, &NewFx { key: key.to_string(), plugin: if key.starts_with("dev") { editor_core::devices::PLUGIN_ID.into() } else { format!("AU:Soundtoys:{key}") }, name: format!("Plug {key}"), vendor: "Soundtoys".into(), format: "AU".into(), inst: false }, true)); });
        }
        doc.update(cx, |d, cx| prep(d, &track, cx));
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
        cx.simulate_resize(gpui::size(gpui::px(1800.), gpui::px(420.))); // ds-ok: a test's own layout
        let mut shown = Shown::default();
        for key in keys {
            let k = (track.clone(), key.to_string());
            shown.status.insert(k.clone(), applink::msg::SlotStatus { key: key.to_string(), plugin: String::new(), name: None, status: "ok".into(), error: None, warning: None, latency: None, editor: None });
            shown.levels.insert(k, (-12.0, -9.0));
        }
        panel.update(cx, |p, cx| { p.shown = Some(shown); cx.notify() });
        cx.run_until_parked();
        (panel, cx, dir)
    }

    /// CodeRabbit on PR 734: the devices in an open rack have their meters between them too, inside the rack.
    #[gpui::test]
    fn a_racks_devices_have_their_meters_between_them(cx: &mut gpui::TestAppContext) {
        let (_panel, cx, _dir) = metered_chain(cx, &["a", "b"], |d, t, cx| { let t = t.to_string(); d.write("Group", cx, |e| e.group_fx(&t, &["a".into(), "b".into()])).expect("a rack"); });
        let x = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).map(|b| f32::from(b.origin.x));
        let (in_a, in_b, out_b) = (x(cx, "fx-meter-in-a").expect("a's input in the rack"), x(cx, "fx-meter-in-b").expect("one between a and b"), x(cx, "fx-meter-out-b").expect("b's output"));
        assert!(x(cx, "fx-meter-out-a").is_none(), "one meter between two");
        assert!(in_a < in_b && in_b < out_b, "along the rack: {in_a} {in_b} {out_b}");
    }

    /// CodeRabbit on PR 734: in Review a hidden plug-in still sits between its neighbours, so the one before keeps its
    /// output meter and the one after its input meter (no shared bar across the hidden one).
    #[gpui::test]
    fn review_keeps_both_meters_round_a_hidden_plug_in(cx: &mut gpui::TestAppContext) {
        let (panel, cx, _dir) = metered_chain(cx, &["a", "b", "c"], |d, _, _| {
            d.claude_params_for_test([(("a".to_string(), "gain".to_string()), Some(0.5)), (("c".to_string(), "gain".to_string()), Some(0.5))].into_iter().collect());
        });
        panel.update(cx, |p, cx| p.view_for_picture(editor_core::look::View::Review, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("fx-meter-in-b").is_none() && cx.debug_bounds("fx-meter-out-b").is_none(), "b is hidden in Review");
        assert!(cx.debug_bounds("fx-meter-out-a").is_some(), "a keeps its output: b sits after it");
        assert!(cx.debug_bounds("fx-meter-in-c").is_some(), "c keeps its input");
        assert!(cx.debug_bounds("fx-meter-out-c").is_some(), "c's output ends the row");
    }

    /// CodeRabbit on PR 734: a device with its Change with Claude chat open keeps its output meter beside it, before the
    /// chat, and the device after the chat has its own input meter.
    #[gpui::test]
    fn a_change_chat_stands_after_its_devices_output_meter(cx: &mut gpui::TestAppContext) {
        let (panel, cx, _dir) = metered_chain(cx, &["dev", "b"], |_, _, _| {});
        let track = panel.read_with(cx, |p, cx| p.doc.read(cx).song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        panel.update(cx, |p, cx| p.change_device(&track, "dev", cx)).expect("a chat on the device");
        cx.run_until_parked();
        let x = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).map(|b| f32::from(b.origin.x));
        let (out_a, chat, in_b) = (x(cx, "fx-meter-out-dev").expect("the device's output before its chat"), x(cx, "fx-blank").expect("the chat"), x(cx, "fx-meter-in-b").expect("b's input after the chat"));
        assert!(out_a < chat && chat < in_b, "the device, its output, the chat, b's input: {out_a} {chat} {in_b}");
    }

    /// Leo 2026-12-04, "cant write text there": on a card, Ask Agent for a Look's field takes typing when it opens and
    /// after a single click in it; the card round it doesn't take the keyboard back.
    #[gpui::test]
    fn ask_for_a_look_takes_typing_on_a_single_click(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Ask").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        let t2 = track.clone();
        doc.update(cx, |d, cx| { d.write("Add Plug-in", cx, |e| e.add_fx(&t2, &NewFx { key: "rad".into(), plugin: "AU:Soundtoys:Little Radiator".into(), name: "Little Radiator".into(), vendor: "Soundtoys".into(), format: "AU".into(), inst: false }, true)); });
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(420.))); // ds-ok: a test's own layout
        cx.run_until_parked();
        let t3 = track.clone();
        cx.update(|w, cx| panel.update(cx, |p, cx| p.open_ask(&t3, "rad", w, cx)));
        cx.run_until_parked();
        cx.simulate_keystrokes("a");
        let text = |cx: &mut gpui::VisualTestContext| panel.read_with(cx, |p, cx| p.looks.ask.as_ref().map(|a| a.field.read(cx).text().to_string()));
        assert_eq!(text(cx).as_deref(), Some("a"), "typing goes in as it opens");
        // Elsewhere on the card first (the card takes the keyboard), then one click in the field: typing goes in.
        let b = cx.debug_bounds("look-ask-field").expect("the field is drawn");
        cx.simulate_click(gpui::point(b.origin.x + gpui::px(4.), b.origin.y + b.size.height + gpui::px(30.)), gpui::Modifiers::default());
        let foc = |cx: &mut gpui::VisualTestContext| cx.update(|w, cx| { let f = panel.read(cx).looks.ask.as_ref().unwrap().field.clone(); gpui::Focusable::focus_handle(f.read(cx), cx).is_focused(w) });
        assert!(!foc(cx), "the card took the keyboard");
        cx.simulate_click(b.origin + gpui::point(gpui::px(12.), gpui::px(8.)), gpui::Modifiers::default());
        assert!(foc(cx), "one click in the field gives it the keyboard");
        cx.simulate_keystrokes("space b i g");
        assert_eq!(text(cx).as_deref(), Some("a big"), "one click, then typing");
    }

    /// Rec 2 of the device onboarding page (Leo 2026-12-03): New Device… puts a blank card on the selected track that
    /// is never in the project; Esc takes it away, and it goes once a device comes onto the track.
    #[gpui::test]
    fn a_blank_device_is_only_on_screen_and_goes_when_the_device_comes(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Blank").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        let fx_before = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.id == track).unwrap().fx.len());
        panel.update(cx, |p, cx| p.new_device(cx)).unwrap();
        assert!(panel.read_with(cx, |p, _| p.blank.as_ref().is_some_and(|b| b.track == track)));
        assert_eq!(doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.id == track).unwrap().fx.len()), fx_before, "nothing written");
        // Esc in its field: gone.
        let field = panel.read_with(cx, |p, _| p.blank.as_ref().unwrap().field.clone());
        field.update(cx, |_, cx| cx.emit(FieldEvent::Cancel));
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()));
        // Asked (a thread working), then the device comes onto the track: the blank card goes.
        panel.update(cx, |p, cx| { p.new_device(cx).unwrap(); { let b = p.blank.as_mut().unwrap(); b.thread = Some("c1".into()); b.running = true; } });
        doc.update(cx, |d, _| { d.agent.working.insert("c1".into(), Default::default()); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert!(panel.read_with(cx, |p, _| p.blank.is_some()), "still building");
        let t = track.clone();
        doc.update(cx, |d, cx| { d.write("Add Device", cx, |e| e.add_fx(&t, &NewFx { key: "dv".into(), plugin: editor_core::devices::PLUGIN_ID.into(), name: "Ducker".into(), vendor: "Claude".into(), format: "Togeda".into(), inst: false }, true)); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()), "the device's own card stands there now");
        // Esc closes the card while Claude builds; Claude goes on, so New Device still waits.
        panel.update(cx, |p, cx| { p.new_device(cx).unwrap(); let b = p.blank.as_mut().unwrap(); b.thread = Some("c1".into()); b.running = true; });
        let f = panel.read_with(cx, |p, _| p.blank.as_ref().unwrap().field.clone());
        f.update(cx, |_, cx| cx.emit(FieldEvent::Cancel));
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()));
        // The card went but Claude still works on that ask: no second New Device until it ends.
        panel.update(cx, |p, _| p.building = Some("c1".into()));
        assert!(panel.update(cx, |p, cx| p.new_device(cx)).is_err());
        // Nor a new track for one dropped below the tracks: the tracks and the selection stay as they were.
        let (n, sel) = doc.read_with(cx, |d, _| (d.song.tracks.len(), d.selected_track.clone()));
        doc.update(cx, |_, cx| cx.emit(super::super::DocEvent::AddPluginOnNewTrack { id: editor_core::devices::NEW.into() }));
        cx.run_until_parked();
        assert_eq!(doc.read_with(cx, |d, _| (d.song.tracks.len(), d.selected_track.clone())), (n, sel));
        doc.update(cx, |d, _| { d.agent.working.remove("c1"); });
        // A run that ends without a device (the one device was there before): the card says so and Build asks again.
        panel.update(cx, |p, cx| { p.new_device(cx).unwrap(); { let b = p.blank.as_mut().unwrap(); b.thread = Some("c2".into()); b.running = true; } });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert_eq!(panel.read_with(cx, |p, _| p.blank.as_ref().map(|b| (b.running, b.said.is_some()))), Some((false, true)));
        // The device that was there went and another came, same count: still Claude's new device, the card goes.
        panel.update(cx, |p, _| { let b = p.blank.as_mut().unwrap(); b.thread = Some("c3".into()); b.running = true; b.before = ["gone".to_string()].into(); });
        doc.update(cx, |d, _| { d.agent.working.insert("c3".into(), Default::default()); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()), "a slot it didn't have counts, not the number of slots");
        // While Claude builds one, New Device… doesn't start a second.
        panel.update(cx, |p, cx| { p.new_device(cx).unwrap(); let b = p.blank.as_mut().unwrap(); b.thread = Some("c3".into()); b.running = true; });
        assert!(panel.update(cx, |p, cx| p.new_device(cx)).is_err());
        doc.update(cx, |d, _| { d.agent.working.clear(); });
        panel.update(cx, |p, _| p.blank = None);
        // On a return the card stays (the Track View shows returns too).
        let ret = doc.update(cx, |d, cx| d.write("Add Return", cx, |e| e.add_return("Verb")));
        let ret = ret.or_else(|| doc.read_with(cx, |d, _| d.song.returns.first().map(|t| t.id.clone()))).expect("a return");
        doc.update(cx, |d, cx| d.select_track(Some(ret.clone()), cx));
        panel.update(cx, |p, cx| p.new_device(cx)).unwrap();
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert!(panel.read_with(cx, |p, _| p.blank.as_ref().is_some_and(|b| b.track == ret)));
    }

    /// Leo 2026-12-03, "make chat window in plugins more chat": the blank card reads as a chat, Claude asking first,
    /// then your words as you typed them (not the "Build a device on …:" lead the Chat keeps), then the rest of the thread.
    #[gpui::test]
    fn the_blank_card_is_a_chat_with_claude(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Blank").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        doc.update(cx, |d, cx| d.select_track(Some(track.clone()), cx));
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        // A project opened Read-only can't keep what Claude builds: no card.
        doc.update(cx, |d, _| d.read_only = true);
        assert!(panel.update(cx, |p, cx| p.new_device(cx)).unwrap_err().contains("Read-only"));
        doc.update(cx, |d, _| d.read_only = false);
        panel.update(cx, |p, cx| p.new_device(cx)).unwrap();
        let lines = panel.read_with(cx, |p, cx| p.blank_lines(cx));
        assert_eq!(lines, vec![super::blank::Line { mine: false, words: editor_core::devices::greeting(false).into() }]);
        let name = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.id == track).map(|t| t.name.clone()).unwrap());
        let body = editor_core::devices::build_ask(&name, false, "a delay that ducks");
        let th = doc.update(cx, |d, _| {
            let id = d.edit.ed.add_comment(&serde_json::json!({ "k": "time", "s": 0, "e": null, "track": track, "piece": { "k": "track" } }), &body, &[], None).unwrap();
            d.edit.ed.reply(&id, "and a Wobble knob", &[]);
            id
        });
        panel.update(cx, |p, _| { let b = p.blank.as_mut().unwrap(); b.thread = Some(th); b.asked_on = Some(name.clone()); });
        let words: Vec<_> = panel.read_with(cx, |p, cx| p.blank_lines(cx)).into_iter().map(|l| (l.mine, l.words)).collect();
        assert_eq!(words[1..], [(true, "a delay that ducks".to_string()), (true, "and a Wobble knob".to_string())]);
        // Renamed while the card is open: the first message still shows only the person's words.
        doc.update(cx, |d, _| { d.edit.ed.set_track(&track, project::edit::TrackFields { name: Some("Lead".into()), ..Default::default() }); d.changed_quiet(); });
        let first = panel.read_with(cx, |p, cx| p.blank_lines(cx)).remove(1).words;
        assert_eq!(first, "a delay that ducks");
    }

    /// Leo 2026-12-03, "chat for changing existing plugin?" (option 1): Change with Claude on a device opens the same
    /// chat beside that device; its message goes on the device in your own words, the chat stays after Claude's run,
    /// and taking the device off takes the chat with it.
    #[gpui::test]
    fn change_with_claude_is_a_chat_beside_the_device(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Change").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        doc.update(cx, |d, _| {
            d.edit.ed.add_fx(&track, &project::edit::NewFx { key: "dev1".into(), plugin: editor_core::devices::PLUGIN_ID.into(), name: "Tape Wobble".into(), ..Default::default() }, true);
            d.changed_quiet();
        });
        let panel = cx.new(|cx| DevicePanel::new(doc.clone(), cx));
        assert!(panel.update(cx, |p, cx| p.change_device(&track, "nope", cx)).is_err(), "only a device on the track");
        panel.update(cx, |p, cx| p.change_device(&track, "dev1", cx)).unwrap();
        let lines = panel.read_with(cx, |p, cx| p.blank_lines(cx));
        assert_eq!(lines, vec![super::blank::Line { mine: false, words: editor_core::devices::change_greeting("Tape Wobble") }]);
        // Its first message is the person's words as typed, on the device.
        let th = doc.update(cx, |d, _| {
            let id = d.edit.ed.add_comment(&super::blank::device_anchor("dev1", "Tape Wobble", "x"), "add a Mix knob", &[], None).unwrap();
            d.edit.ed.reply(&id, "Done: v2 has a Mix knob.", &[]);
            id
        });
        panel.update(cx, |p, _| { let b = p.blank.as_mut().unwrap(); b.thread = Some(th.clone()); b.running = true; });
        let words: Vec<_> = panel.read_with(cx, |p, cx| p.blank_lines(cx)).into_iter().map(|l| l.words).collect();
        assert_eq!(words[1..], ["add a Mix knob".to_string(), "Done: v2 has a Mix knob.".to_string()]);
        // The run ends (nothing working on the thread): the chat stays open for the next change, with nothing to warn.
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert_eq!(panel.read_with(cx, |p, _| p.blank.as_ref().map(|b| (b.running, b.said.clone()))), Some((false, None)));
        // A follow-up asked on the same thread from the Chat: the card shows it working and Send waits for it.
        doc.update(cx, |d, _| { d.agent.working.insert(th.clone(), Default::default()); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert_eq!(panel.read_with(cx, |p, _| p.blank.as_ref().map(|b| b.running)), Some(true));
        doc.update(cx, |d, _| { d.agent.working.remove(&th); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert_eq!(panel.read_with(cx, |p, _| p.blank.as_ref().map(|b| (b.running, b.said.clone()))), Some((false, None)));
        // The project turned Read-only while the chat was open: Send posts nothing and says why.
        doc.update(cx, |d, _| d.read_only = true);
        let replies = doc.read_with(cx, |d, _| d.edit.ed.threads().iter().find(|t| t.id == th).map(|t| t.replies.len()));
        let field = panel.read_with(cx, |p, _| p.blank.as_ref().unwrap().field.clone());
        field.update(cx, |f, cx| f.set_text("and a softer top", cx));
        panel.update(cx, |p, cx| p.build_blank(cx));
        assert_eq!(doc.read_with(cx, |d, _| d.edit.ed.threads().iter().find(|t| t.id == th).map(|t| t.replies.len())), replies);
        assert!(panel.read_with(cx, |p, _| p.blank.as_ref().and_then(|b| b.said.clone())).unwrap().contains("Read-only"));
        doc.update(cx, |d, _| d.read_only = false);
        // The device taken off the track: the chat goes with it.
        doc.update(cx, |d, _| { d.edit.ed.remove_units(&track, &["dev1".to_string()]); d.changed_quiet(); });
        panel.update(cx, |p, cx| p.settle_blank(cx));
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()));
    }

    /// A change run that ended shows as ended on the very next frame: the chat beside its device is drawn after the
    /// run is settled, so Send is on again (CodeRabbit on PR 689).
    #[gpui::test]
    fn a_finished_change_shows_on_the_next_frame(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Drawn").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        doc.update(cx, |d, cx| {
            d.edit.ed.add_fx(&track, &project::edit::NewFx { key: "dev1".into(), plugin: editor_core::devices::PLUGIN_ID.into(), name: "Tape Wobble".into(), ..Default::default() }, true);
            d.changed_quiet();
            d.select_track(Some(track.clone()), cx);
        });
        let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
        panel.update(cx, |p, cx| p.change_device(&track, "dev1", cx)).unwrap();
        let th = doc.update(cx, |d, _| d.edit.ed.add_comment(&super::blank::device_anchor("dev1", "Tape Wobble", "x"), "add a Mix knob", &[], None).unwrap());
        // Claude was working on it and has stopped since (nothing works on the thread): the next frame shows it ended.
        panel.update(cx, |p, cx| { let b = p.blank.as_mut().unwrap(); b.thread = Some(th); b.running = true; cx.notify(); });
        cx.run_until_parked();
        assert_eq!(panel.read_with(cx, |p, _| p.blank.as_ref().map(|b| (b.running, b.drawn_running))), Some((false, false)));
    }

    /// Esc closes a change chat even after a click on a device took the keyboard from its field (CodeRabbit on PR 689).
    #[gpui::test]
    fn esc_closes_the_change_chat_from_the_devices(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Esc").unwrap().togeda;
        let doc = cx.new(|_| super::super::Doc::open(&file, "anna").unwrap());
        let track = doc.read_with(cx, |d, _| d.song.tracks.iter().find(|t| t.kind == "audio").map(|t| t.id.clone()).unwrap());
        doc.update(cx, |d, cx| {
            d.edit.ed.add_fx(&track, &project::edit::NewFx { key: "dev1".into(), plugin: editor_core::devices::PLUGIN_ID.into(), name: "Tape Wobble".into(), ..Default::default() }, true);
            d.changed_quiet();
            d.select_track(Some(track.clone()), cx);
        });
        let (panel, cx) = cx.add_window_view(|_, cx| DevicePanel::new(doc.clone(), cx));
        panel.update(cx, |p, cx| p.change_device(&track, "dev1", cx)).unwrap();
        cx.run_until_parked();
        // A device was clicked: the panel has the keyboard, not the chat's field.
        cx.update(|window, cx| { let h = panel.read(cx).focus.clone(); window.focus(&h, cx); });
        cx.simulate_keystrokes("escape");
        assert!(panel.read_with(cx, |p, _| p.blank.is_none()), "Esc closes the chat");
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

/// A My Devices entry's settings, read from its file now (issue #631); None for any other plug-in.
/// A device from My Devices: its settings, knobs and whether it is a MIDI device (DEV-12).
fn my_device(p: &PluginDesc) -> Result<Option<(String, Vec<project::edit::FxParam>, bool)>, String> {
    if !p.id.starts_with(editor_core::devices::MINE) { return Ok(None); }
    let dir = editor_core::devices::dir().ok_or("No home folder for My Devices.")?;
    let d = editor_core::devices::of_entry(&dir, &p.id).ok_or_else(|| format!("{} changed and doesn't check out: togeda device check shows why.", p.name))?;
    let (state, params) = editor_core::devices::slot_settings(&d);
    Ok(Some((state, params, d.kind == "midi")))
}

/// Puts a device's settings into its slot: inline, or (samples in, DEV-14) by hash in the project's plug-in parts,
/// which the caller filled first (`keep_device`).
fn set_device(e: &mut project::edit::Editor, t: &str, k: &str, state: &str, params: &[project::edit::FxParam]) {
    if state.len() <= project::edit::kit::MAX_FX_STATE { e.set_fx_state(t, k, editor_core::devices::PLUGIN_ID, state, params); }
    else if let Some((h, _)) = editor_core::devices::part_of(state) { e.set_fx_state_hash(t, k, editor_core::devices::PLUGIN_ID, &h, params); }
}

/// What A/B changes: the other side's values that differ from now's.
fn ab_moves(now: &[(String, i64, f32)], other: &[(String, i64, f32)]) -> Vec<(String, i64, f32)> {
    other.iter().filter(|(id, _, v)| now.iter().find(|n| &n.0 == id).is_none_or(|n| (n.2 - v).abs() > 1e-6)).cloned().collect()
}

#[cfg(test)]
mod ab_tests {
    #[test]
    fn a_b_moves_only_the_parameters_that_differ_and_the_first_press_moves_none() {
        let now = vec![("cut".to_string(), 0, 0.5), ("res".to_string(), 1, 0.2)];
        assert!(super::ab_moves(&now, &now).is_empty());
        let other = vec![("cut".to_string(), 0, 0.9), ("res".to_string(), 1, 0.2)];
        assert_eq!(super::ab_moves(&now, &other), vec![("cut".to_string(), 0, 0.9)]);
    }
}
