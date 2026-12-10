//! Preset surfing on a plug-in card (web arrange/surf.ts; Leo 2026-11-30, "surf options for fx/vst presets right
//! away", "in plugins itself", "need without map dependencies"). The card's ‹ name ▾ › line steps through the
//! plug-in's sounds and each one goes straight into the plug-in that plays (the app's `setState`, `loadPreset`: no new
//! copy, no gap):
//!  - Library: a Spectrasonics plug-in's patches, read by the app from the person's own library files;
//!  - Its Presets: the plug-in's own (factory and preset files, as the app lists them);
//!  - Mine: the person's saved presets for this plug-in (presets.rs);
//!  - Claude: settings an agent offered for this slot (offers.rs, `togeda offer`), first when there are any.
//!
//! Each step plays only for this person: the project's settings are never written and an open plug-in window's
//! reads are ignored while a slot surfs (window_settings.rs `surfing`). Keep puts the sound into the project as one
//! Undo step; Back plays the settings from before again. Keep also keeps those settings as the slot's Before surfing
//! ("save state if was changed by user so i can return to it"), one per slot, at the top of the list.
//! This file is what needs no app: the lists, what plays, and what Keep writes. The app talks in panels/surf.rs.
use crate::offers::{self, OFFER_FOLDER};
use crate::presets::{Entry, Store};
use base64::Engine as _;
use project::types::FxSlot;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src { Claude, Lib, Own, Mine }
impl Src {
    /// The heading of its group in the list.
    pub fn label(self) -> &'static str { match self { Src::Claude => "Claude", Src::Lib => "Library", Src::Own => "Its Presets", Src::Mine => "Mine" } }
}

/// One sound in a list.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Lib { name: String, folder: String },
    /// The plug-in's own preset number `at` in the app's list; `builtin` when it is one inside the plug-in (an AU
    /// factory preset, a VST3 program), not a file: the browser names it before the app's list is there.
    Own { name: String, folder: String, at: usize, builtin: bool },
    Mine { name: String, id: String },
    Claude { name: String, id: String, why: String },
    /// The settings from before surfing, with the preset's name they had.
    Was { folder: String },
}
impl Item {
    pub fn name(&self) -> &str {
        match self { Item::Lib { name, .. } | Item::Own { name, .. } | Item::Mine { name, .. } | Item::Claude { name, .. } => name, Item::Was { .. } => "Before surfing" }
    }
    pub fn folder(&self) -> &str {
        match self { Item::Lib { folder, .. } | Item::Own { folder, .. } | Item::Was { folder } => folder, Item::Mine { .. } => "", Item::Claude { .. } => OFFER_FOLDER }
    }
    fn same(&self, o: &Item) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(o) && self.name() == o.name() && self.folder() == o.folder()
    }
}

/// The slot as the project had it when the surf began (the project's `was`, plus the preset reference).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start { pub sh: Option<String>, pub st: Option<String>, pub p: BTreeMap<String, f64>, pub name: Option<String>, pub reference: Option<Value> }

impl Start {
    /// What the slot holds now.
    pub fn of(s: &FxSlot) -> Start {
        Start { sh: s.state_hash.clone(), st: if s.state_hash.is_some() { None } else { s.state.clone() }, p: s.params.clone(), name: preset_name(s), reference: s.preset.clone() }
    }
    /// The project's `was` value (all four keys; null where empty).
    pub fn was_value(&self) -> Value { json!({ "sh": self.sh, "st": self.st, "p": self.p, "name": self.name }) }
    pub fn has_settings(&self) -> bool { self.sh.is_some() || self.st.is_some() }
}
fn preset_name(s: &FxSlot) -> Option<String> { s.preset.as_ref()?.get("name")?.as_str().map(str::to_string) }

/// What plays now in a surf: the settings (base64), their kept values, and the preset reference Keep writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Played { pub item: Item, pub data: String, pub values: BTreeMap<String, f64>, pub reference: Option<Value>, /** Before surfing kept from an earlier surf plays: keeping it keeps this surf's start as the new one. */ pub swap: bool }

#[derive(Clone, Debug)]
pub struct Surf {
    pub start: Start,
    pub playing: Option<Played>,
    /// The steps asked for; only the newest one's answer plays on.
    pub seq: u64,
    pub busy: bool,
    pub error: String,
}

/// What [`Surfs::auto_keep`] says to do with a sound put in from the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoKeep { Wait, Keep, Leave }

/// The slots that surf now, by track and key.
#[derive(Default, Debug)]
pub struct Surfs { map: BTreeMap<(String, String), Surf> }

impl Surfs {
    pub fn get(&self, track: &str, key: &str) -> Option<&Surf> { self.map.get(&(track.to_string(), key.to_string())) }
    pub fn get_mut(&mut self, track: &str, key: &str) -> Option<&mut Surf> { self.map.get_mut(&(track.to_string(), key.to_string())) }
    pub fn remove(&mut self, track: &str, key: &str) -> Option<Surf> { self.map.remove(&(track.to_string(), key.to_string())) }
    pub fn all(&self) -> impl Iterator<Item = (&(String, String), &Surf)> { self.map.iter() }
    /// Starts a surf of `slot` (the first step does); false when it surfs already.
    pub fn begin(&mut self, track: &str, slot: &FxSlot) -> bool {
        let k = (track.to_string(), slot.key.clone());
        if self.map.contains_key(&k) { return false; }
        self.map.insert(k, Surf { start: Start::of(slot), playing: None, seq: 0, busy: false, error: String::new() });
        true
    }
    /// A new step asked for: its number, which the answer must still carry to play on.
    pub fn step(&mut self, track: &str, key: &str) -> Option<u64> {
        let sf = self.get_mut(track, key)?;
        sf.seq += 1;
        sf.busy = true;
        sf.error.clear();
        Some(sf.seq)
    }
    /// Step `n`'s answer came: it plays unless a newer step was asked for (or the surf ended). True when it plays.
    pub fn played(&mut self, track: &str, key: &str, n: u64, got: Played) -> bool {
        let Some(sf) = self.get_mut(track, key) else { return false };
        if sf.seq != n { return false; }
        sf.playing = Some(got);
        sf.busy = false;
        true
    }
    /// Step `n` failed (the words show on the line); false when a newer step is waiting.
    pub fn failed(&mut self, track: &str, key: &str, n: u64, why: String) -> bool {
        let Some(sf) = self.get_mut(track, key) else { return false };
        if sf.seq != n { return false; }
        sf.error = why;
        sf.busy = false;
        true
    }
    /// What a sound put in from the browser does next with its step `n`: wait while it loads, keep it once it plays,
    /// or leave it (a newer step, a failed one, or the surf ended): only the person's own Keep keeps another sound.
    pub fn auto_keep(&self, track: &str, key: &str, n: u64) -> AutoKeep {
        match self.get(track, key) {
            Some(sf) if sf.seq == n && sf.busy => AutoKeep::Wait,
            Some(sf) if sf.seq == n && sf.playing.is_some() => AutoKeep::Keep,
            _ => AutoKeep::Leave,
        }
    }
    /// The slots that surf, for the window reads to leave alone.
    pub fn keys(&self) -> Vec<(String, String)> { self.map.keys().cloned().collect() }
}

/// Which Spectrasonics product a slot is, when the app can read its library (Audio Units on a Mac only).
pub fn product_of(slot: &FxSlot, library: bool) -> Option<&'static str> { product_for(&slot.vendor, &slot.name, &slot.format, library) }
/// `product_of` for a plug-in by its maker, name and format (the browser's plug-in rows).
pub fn product_for(vendor: &str, name: &str, format: &str, library: bool) -> Option<&'static str> {
    if !library || !format.eq_ignore_ascii_case("AU") { return None; }
    let n = name.to_lowercase();
    if !vendor.to_lowercase().contains("spectrasonics") && !["omnisphere", "keyscape", "trilian"].iter().any(|p| n.contains(p)) { return None; }
    if n.contains("keyscape") { Some("Keyscape") } else if n.contains("trilian") { Some("Trilian") } else if n.contains("omnisphere") { Some("Omnisphere") } else { None }
}

/// The sources this slot offers, in the list's order.
pub fn sources_of(slot: &FxSlot, library: bool) -> Vec<Src> {
    let mut v = vec![];
    if offers::parse(slot.offers.as_ref()).iter().any(|x| x.pad.is_none()) { v.push(Src::Claude); }
    if product_of(slot, library).is_some() { v.push(Src::Lib); }
    v.extend([Src::Own, Src::Mine]);
    v
}

pub fn claude_items(slot: &FxSlot) -> Vec<Item> {
    offers::parse(slot.offers.as_ref()).into_iter().filter(|x| x.pad.is_none()).map(|x| {
        let why = [x.why.clone().unwrap_or_default(), x.by.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        Item::Claude { name: x.name, id: x.id, why }
    }).collect()
}
pub fn mine_items(store: &Store, slot: &FxSlot) -> Vec<Item> {
    store.for_plugin(slot).into_iter().map(|e| Item::Mine { name: e.name.clone(), id: e.id.clone() }).collect()
}
/// The plug-in's own presets as the app lists them: a list that is one name over and over ("ProgramChan", "Default")
/// is a placeholder, not presets.
pub fn own_items(list: &[(String, String)]) -> Vec<Item> {
    if list.len() > 1 && list.iter().all(|(n, _)| *n == list[0].0) { return vec![]; }
    list.iter().enumerate().map(|(at, (name, folder))| Item::Own { name: name.clone(), folder: folder.clone(), at, builtin: false }).collect()
}
pub fn lib_items(list: &[(String, String)]) -> Vec<Item> {
    list.iter().map(|(folder, name)| Item::Lib { name: name.clone(), folder: folder.clone() }).collect()
}

/// The slot's Before surfing, as a list line (None when there is none).
pub fn was_item(surfs: &Surfs, track: &str, slot: &FxSlot) -> Option<Item> {
    // The one kept from an earlier surf, else where this surf began, else (before a surf starts, so the list's lines
    // don't move when the first step starts one) the sound as it is now.
    let was: Start = match (&slot.was, surfs.get(track, &slot.key)) {
        (Some(w), _) => start_of_was(w),
        (None, Some(sf)) => sf.start.clone(),
        (None, None) => Start::of(slot),
    };
    was.has_settings().then(|| Item::Was { folder: was.name.unwrap_or_default() })
}
/// A project's `was` value as a start.
pub fn start_of_was(w: &Value) -> Start {
    let s = |k: &str| w.get(k).and_then(Value::as_str).map(str::to_string);
    Start { sh: s("sh"), st: s("st"), name: s("name"), p: w.get("p").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default(), reference: None }
}

/// Whether `item` is what the slot plays now (the surf's, else the kept sound).
pub fn is_playing(surfs: &Surfs, track: &str, slot: &FxSlot, item: &Item) -> bool {
    if let Some(sf) = surfs.get(track, &slot.key) {
        return sf.playing.as_ref().is_some_and(|p| p.item.same(item));
    }
    let Some(r) = &slot.preset else { return false };
    match item {
        Item::Mine { id, .. } => r.get("id").and_then(Value::as_str) == Some(id),
        Item::Was { .. } => false,
        _ => r.get("factory").and_then(Value::as_bool) == Some(true) && r.get("name").and_then(Value::as_str) == Some(item.name())
            && r.get("folder").and_then(Value::as_str).unwrap_or("") == item.folder(),
    }
}

/// The name the line shows: what plays while surfing, else the kept sound, else none.
pub fn shown_name(surfs: &Surfs, track: &str, slot: &FxSlot) -> Option<String> {
    match surfs.get(track, &slot.key).and_then(|s| s.playing.as_ref()) {
        Some(p) => Some(p.item.name().to_string()),
        None => preset_name(slot),
    }
}

/// The next or previous sound in `list` from what plays (‹ ›), or the first (last, going back).
pub fn step_from(surfs: &Surfs, track: &str, slot: &FxSlot, list: &[Item], dir: i32) -> Option<Item> {
    if list.is_empty() { return None; }
    let at = list.iter().position(|x| is_playing(surfs, track, slot, x));
    let i = match at { Some(a) => offers::step_index(list.len(), a, dir), None => if dir > 0 { 0 } else { list.len() - 1 } };
    list.get(i).cloned()
}

/// A preset reference for a sound that isn't one of the person's own (what Keep writes as the slot's `preset`).
pub fn factory_ref(name: &str, by: &str, folder: &str) -> Value {
    let mut r = json!({ "id": null, "name": name, "by": by, "factory": true, "base": null });
    if !folder.is_empty() { r["folder"] = json!(folder); }
    r
}

/// What a step of each source plays, once the app has the settings (the `data` base64 and the plug-in's own values).
pub fn played_of(item: &Item, data: String, values: BTreeMap<String, f64>, by: &str, mine: Option<&Entry>) -> Played {
    let reference = match item {
        Item::Mine { .. } => mine.map(|e| e.pref(by)),
        _ => Some(factory_ref(item.name(), by, item.folder())),
    };
    Played { item: item.clone(), data, values, reference, swap: false }
}

/// The base64 settings of an offer: inline, or by hash from the project's.
pub fn offer_data(o: &offers::Offer, states: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    o.st.clone().or_else(|| o.sh.as_ref().and_then(|h| states.get(h)).map(|b| base64::engine::general_purpose::STANDARD.encode(b)))
}

/// A saved preset's settings (base64) and kept values, from the project's states or the store's copy; None for a
/// rack preset or one without settings.
pub fn mine_data(e: &Entry, store: &Store, have: &BTreeMap<String, Vec<u8>>) -> Option<(String, BTreeMap<String, f64>)> {
    if e.body.rack.is_some() || e.body.slots.len() != 1 { return None; }
    let s = &e.body.slots[0];
    let h = s.sh.as_ref()?;
    let bytes = have.get(h).cloned().or_else(|| store.states_for(&e.body, &BTreeMap::new()).into_iter().find(|(k, _)| k == h).map(|(_, b)| b))?;
    Some((base64::engine::general_purpose::STANDARD.encode(bytes), s.params.clone()))
}

/// The settings of the slot from before surfing (the stored ones of an earlier surf, else this surf's start).
pub fn was_data(was: &Start, states: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    was.st.clone().or_else(|| was.sh.as_ref().and_then(|h| states.get(h)).map(|b| base64::engine::general_purpose::STANDARD.encode(b)))
}

/// The Back step's Played for "Before surfing": from the slot's kept `was` (a swap) or this surf's own start.
pub fn played_was(sf: &Surf, slot: &FxSlot, data: String, by: &str) -> Played {
    let stored = slot.was.as_ref().map(start_of_was);
    let (values, reference, swap) = match &stored {
        Some(w) => (w.p.clone(), w.name.as_ref().map(|n| factory_ref(n, by, "")), true),
        None => (sf.start.p.clone(), sf.start.reference.clone(), false),
    };
    Played { item: Item::Was { folder: stored.as_ref().and_then(|w| w.name.clone()).or_else(|| sf.start.name.clone()).unwrap_or_default() }, data, values, reference, swap }
}

/// What Keep writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Keep {
    /// The Undo step's name: Load Preset “Name”.
    pub step: String,
    /// The slot's new preset line, and its Before surfing (None leaves the one there).
    pub reference: Option<Value>,
    pub was: Option<Value>,
    pub data: String,
}

/// Keep: the sound that plays goes into the project, and the settings from before become the slot's Before surfing.
/// Back to this surf's own start keeps the Before surfing it had; anything else (an earlier Before surfing too, so the
/// two swap) keeps where this surf began. None when nothing plays yet (that is Back).
pub fn keep_plan(sf: &Surf) -> Option<Keep> {
    let p = sf.playing.as_ref()?;
    let was = if matches!(p.item, Item::Was { .. }) && !p.swap { None } else if sf.start.has_settings() { Some(sf.start.was_value()) } else { None };
    let name = match &p.item {
        Item::Was { .. } => p.reference.as_ref().and_then(|r| r.get("name")?.as_str()).unwrap_or("Before surfing").to_string(),
        i => i.name().to_string(),
    };
    Some(Keep { step: format!("Load Preset “{name}”"), reference: p.reference.clone(), was, data: p.data.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot() -> FxSlot {
        FxSlot { key: "k1".into(), plugin: "AU:aumu:Omni:-Spc".into(), name: "Omnisphere".into(), vendor: "Spectrasonics".into(), format: "AU".into(), state: Some("AAAA".into()), ..Default::default() }
    }

    #[test]
    fn a_slot_offers_its_sources_in_order() {
        let mut s = slot();
        assert_eq!(sources_of(&s, true), vec![Src::Lib, Src::Own, Src::Mine]);
        assert_eq!(sources_of(&s, false), vec![Src::Own, Src::Mine], "no library without the app's reader");
        s.format = "VST3".into();
        assert_eq!(sources_of(&s, true), vec![Src::Own, Src::Mine]);
        s.offers = Some(json!([{"id": "o", "name": "Dark", "by": "Claude", "at": 0, "why": "warmer", "st": "QUJD"}, {"id": "p", "name": "pad", "by": "x", "at": 0, "pad": 36, "b": "a".repeat(64)}]));
        assert_eq!(sources_of(&s, true), vec![Src::Claude, Src::Own, Src::Mine]);
        assert_eq!(claude_items(&s), vec![Item::Claude { name: "Dark".into(), id: "o".into(), why: "warmer · Claude".into() }], "a pad's file isn't a plug-in sound");
    }

    #[test]
    fn a_placeholder_list_is_no_presets() {
        let same: Vec<(String, String)> = (0..4).map(|_| ("ProgramChan".to_string(), String::new())).collect();
        assert!(own_items(&same).is_empty());
        assert_eq!(own_items(&[("Default".into(), String::new())]).len(), 1, "one preset is a list");
        let two = own_items(&[("A".into(), "Pads".into()), ("B".into(), "Pads".into())]);
        assert_eq!(two[1], Item::Own { name: "B".into(), folder: "Pads".into(), at: 1, builtin: false });
    }

    #[test]
    fn stepping_goes_from_what_plays_and_wraps() {
        let mut s = slot();
        let list = vec![Item::Mine { name: "A".into(), id: "1".into() }, Item::Mine { name: "B".into(), id: "2".into() }, Item::Mine { name: "C".into(), id: "3".into() }];
        let mut surfs = Surfs::default();
        // Nothing plays: ‹ › start at either end.
        assert_eq!(step_from(&surfs, "t", &s, &list, 1), Some(list[0].clone()));
        assert_eq!(step_from(&surfs, "t", &s, &list, -1), Some(list[2].clone()));
        // The kept sound counts as what plays.
        s.preset = Some(json!({"id": "2", "name": "B", "by": "me", "base": null}));
        assert_eq!(step_from(&surfs, "t", &s, &list, 1), Some(list[2].clone()));
        assert_eq!(shown_name(&surfs, "t", &s).as_deref(), Some("B"));
        // A surf's own step wins, and an old answer never plays over a newer step.
        assert!(surfs.begin("t", &s));
        let a = surfs.step("t", "k1").unwrap();
        let b = surfs.step("t", "k1").unwrap();
        let played = |i: &Item| played_of(i, "AA".into(), BTreeMap::new(), "me", None);
        assert!(!surfs.played("t", "k1", a, played(&list[0])), "a newer step is waiting");
        assert!(surfs.played("t", "k1", b, played(&list[2])));
        assert_eq!(shown_name(&surfs, "t", &s).as_deref(), Some("C"));
        assert_eq!(step_from(&surfs, "t", &s, &list, 1), Some(list[0].clone()), "wraps");
        assert!(is_playing(&surfs, "t", &s, &list[2]) && !is_playing(&surfs, "t", &s, &list[1]));
    }

    #[test]
    fn keep_makes_the_start_the_before_surfing() {
        let mut s = slot();
        s.preset = Some(factory_ref("Init", "me", ""));
        let mut surfs = Surfs::default();
        surfs.begin("t", &s);
        assert!(keep_plan(surfs.get("t", "k1").unwrap()).is_none(), "nothing plays yet");
        let n = surfs.step("t", "k1").unwrap();
        let item = Item::Lib { name: "Warm Pad".into(), folder: "Pads".into() };
        surfs.played("t", "k1", n, played_of(&item, "QkJC".into(), BTreeMap::new(), "me", None));
        let k = keep_plan(surfs.get("t", "k1").unwrap()).unwrap();
        assert_eq!(k.step, "Load Preset “Warm Pad”");
        assert_eq!(k.was.as_ref().unwrap()["st"], "AAAA");
        assert_eq!(k.was.as_ref().unwrap()["name"], "Init");
        let r = k.reference.unwrap();
        assert_eq!((r["name"].as_str(), r["folder"].as_str(), r["factory"].as_bool()), (Some("Warm Pad"), Some("Pads"), Some(true)));
        assert_eq!(k.data, "QkJC");
    }

    #[test]
    fn going_back_to_before_surfing_keeps_the_one_it_had() {
        let s = slot();
        let mut surfs = Surfs::default();
        surfs.begin("t", &s);
        let n = surfs.step("t", "k1").unwrap();
        let sf = surfs.get("t", "k1").unwrap().clone();
        surfs.played("t", "k1", n, played_was(&sf, &s, "AAAA".into(), "me"));
        let k = keep_plan(surfs.get("t", "k1").unwrap()).unwrap();
        assert!(k.was.is_none(), "Before surfing stays what it was");
        assert_eq!(k.step, "Load Preset “Before surfing”");
        // With an earlier surf's Before surfing in the slot, picking it swaps: this surf's start becomes the new one.
        let mut s2 = slot();
        s2.was = Some(json!({"sh": null, "st": "T0xE", "p": {"a": 0.5}, "name": "Old"}));
        let mut surfs = Surfs::default();
        surfs.begin("t", &s2);
        let n = surfs.step("t", "k1").unwrap();
        let sf = surfs.get("t", "k1").unwrap().clone();
        let p = played_was(&sf, &s2, "T0xE".into(), "me");
        assert!(p.swap);
        surfs.played("t", "k1", n, p);
        let k = keep_plan(surfs.get("t", "k1").unwrap()).unwrap();
        assert_eq!(k.was.unwrap()["st"], "AAAA");
        assert_eq!(k.step, "Load Preset “Old”");
        assert_eq!(was_item(&surfs, "t", &s2), Some(Item::Was { folder: "Old".into() }));
    }

    #[test]
    fn a_sound_from_the_browser_is_kept_only_while_its_own_step_plays() {
        let s = slot();
        let item = Item::Mine { name: "A".into(), id: "1".into() };
        let played = |i: &Item| played_of(i, "AA".into(), BTreeMap::new(), "me", None);
        // No preview meanwhile: it waits while loading, then keeps what it asked for.
        let mut surfs = Surfs::default();
        surfs.begin("t", &s);
        let n = surfs.step("t", "k1").unwrap();
        assert_eq!(surfs.auto_keep("t", "k1", n), AutoKeep::Wait);
        surfs.played("t", "k1", n, played(&item));
        assert_eq!(surfs.auto_keep("t", "k1", n), AutoKeep::Keep);
        // A preview picked on the card is a newer step: it waits for the person's own Keep.
        let m = surfs.step("t", "k1").unwrap();
        surfs.played("t", "k1", m, played(&Item::Mine { name: "B".into(), id: "2".into() }));
        assert_eq!(surfs.auto_keep("t", "k1", n), AutoKeep::Leave);
        // A surf that ended (kept or Back) keeps nothing.
        surfs.remove("t", "k1");
        assert_eq!(surfs.auto_keep("t", "k1", n), AutoKeep::Leave);
    }

    #[test]
    fn the_library_belongs_to_spectrasonics_audio_units_only() {
        let mut s = slot();
        assert_eq!(product_of(&s, true), Some("Omnisphere"));
        s.name = "Keyscape".into();
        assert_eq!(product_of(&s, true), Some("Keyscape"));
        s.vendor = "Other".into();
        s.name = "Piano".into();
        assert_eq!(product_of(&s, true), None);
    }
}
