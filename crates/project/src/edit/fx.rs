//! A track's plug-in chain and racks (model.ts "Plug-in slots"): each slot is a map under the track key `fx:<key>`
//! (so two people inserting, bypassing or moving plug-ins merge), a rack is `rack:<id>`; positions are `pos` numbers,
//! a rack's slots carry its id in `rack`. Removing marks `deleted` ({by, at}), as the page does, so Undo and a
//! collaborator's edit of the same slot meet in one map. Every function is one commit unless it takes `commit`.
use super::*;
use crate::read::read_fx;
use std::collections::BTreeMap;

/// What a new slot is (the plug-in's id from the app's scan, and how it shows).
/// A MIDI device (user devices, DEV-12): the slot's `notefx` key.
pub fn is_note_fx(s: &FxSlot) -> bool { s.extra.get("notefx").and_then(|v| v.as_bool()) == Some(true) }

/// A MIDI track's notes go to its chain, not the engine's test tone, when a user device there hears them (a MIDI
/// device or a modulator on a track with no instrument, Leo 2026-12-03: as Live, such a track is silent but the
/// device plays its part); one bypassed, or in a bypassed rack, doesn't count. The plug-in id is user devices' (`Togeda:Device`).
pub fn device_hears_notes(t: &crate::types::Track) -> bool {
    t.midi && t.fx.iter().any(|s| s.plugin == "Togeda:Device" && !crate::types::fx_off(t, s))
}

/// The track a slot hears as its sidechain (user devices: key `sc`, a track or return id), if any.
pub fn fx_side(s: &FxSlot) -> Option<&str> { s.extra.get("sc").and_then(|v| v.as_str()).filter(|v| !v.is_empty()) }

/// The sidechain a track's chain hears: the first playing slot's (the engine sends one per track).
pub fn side_of(t: &crate::types::Track) -> Option<String> {
    t.fx.iter().filter(|s| !s.bypass).find_map(fx_side).filter(|f| *f != t.id).map(str::to_string)
}

/// One knob a device's modulation output moves (user devices, DEV-13): the source slot's key
/// `mod:<output>:<slot>:<param id>` = depth (-1..1). The knob turns to its own value plus depth × the output (-1..1).
#[derive(Clone, Debug, PartialEq)]
pub struct ModMap { pub output: String, pub slot: String, pub param: String, pub depth: f64 }

/// A modulation map's key `mod:<output>:<slot>:<param>` with its slot through `f` (a copy's new keys); None when
/// `k` isn't one or `f` has no slot for it.
pub(crate) fn mod_key_with(k: &str, f: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    let (output, rest) = k.strip_prefix("mod:")?.split_once(':')?;
    let (slot, param) = rest.split_once(':')?;
    Some(format!("mod:{output}:{}:{param}", f(slot)?))
}
/// A plug-in lane's target `fx:<slot>:<param>` with its slot through `f`; None when `t` isn't one or `f` has none.
pub(crate) fn fx_target_with(t: &str, f: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    let (slot, param) = t.strip_prefix("fx:")?.split_once(':')?;
    Some(format!("fx:{}:{param}", f(slot)?))
}

/// A slot's modulation maps, in key order.
pub fn mod_maps(s: &FxSlot) -> Vec<ModMap> {
    s.extra.iter().filter_map(|(k, v)| {
        let (output, rest) = k.strip_prefix("mod:")?.split_once(':')?;
        let (slot, param) = rest.split_once(':')?;
        let depth = v.as_f64()?;
        (!output.is_empty() && !slot.is_empty() && !param.is_empty()).then(|| ModMap { output: output.into(), slot: slot.into(), param: param.into(), depth: depth.clamp(-1.0, 1.0) })
    }).collect()
}

/// A slot or a whole rack as it was when copied (`Editor::unit_copy`): each slot's key and values (not its place or
/// rack), and the rack's values when it is a rack. Pasted with `Editor::paste_unit`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnitCopy { pub slots: Vec<(String, Vec<(String, LoroValue)>)>, pub rack: Option<Vec<(String, LoroValue)>> }

impl UnitCopy {
    fn slot_value<'a>(vals: &'a [(String, LoroValue)], k: &str) -> Option<&'a LoroValue> { vals.iter().find(|(x, _)| x == k).map(|(_, v)| v) }
    /// The instrument among its slots, by name (an instrument goes only where adding one could).
    pub fn instrument(&self) -> Option<String> {
        self.slots.iter().find(|(_, v)| matches!(Self::slot_value(v, "inst"), Some(LoroValue::Bool(true))))
            .map(|(_, v)| match Self::slot_value(v, "name") { Some(LoroValue::String(n)) => n.to_string(), _ => "The plug-in".into() })
    }
}

#[derive(Clone, Debug, Default)]
pub struct NewFx { pub key: String, pub plugin: String, pub name: String, pub vendor: String, pub format: String, pub inst: bool }

/// A rack's fields that `set_rack` writes (None: left as it is).
#[derive(Clone, Debug, Default)]
pub struct RackFields {
    pub name: Option<String>, pub bypass: Option<bool>, pub folded: Option<bool>,
    pub show_macros: Option<bool>, pub show_devices: Option<bool>, pub macro_count: Option<i64>,
}

pub(crate) const MACROS: i64 = 8;

/// One parameter a plug-in reports with its settings.
#[derive(Clone, Debug, Default)]
pub struct FxParam { pub id: String, pub name: String, pub unit: String, pub text: String, pub steps: i64, pub v: f64 }

/// A plug-in's parameter list as a slot keeps it: names and texts, at most 512 (model.ts fxInfo).
fn fx_info(params: &[FxParam]) -> Value {
    Value::Array(params.iter().take(512).map(|p| {
        let mut o = serde_json::Map::new();
        o.insert("id".into(), p.id.clone().into()); o.insert("name".into(), p.name.clone().into());
        o.insert("unit".into(), p.unit.clone().into()); o.insert("text".into(), p.text.clone().into());
        if p.steps > 1 { o.insert("steps".into(), p.steps.into()); }
        Value::Object(o)
    }).collect())
}
/// Kept `p:` values follow the plug-in's own (model.ts syncParams); true when any moved.
fn sync_fx_params(m: &LoroMap, params: &[FxParam], laned: &std::collections::HashSet<String>) -> bool {
    let mut synced = false;
    if params.is_empty() { return false; }
    let now: std::collections::HashMap<&str, f64> = params.iter().filter(|p| !laned.contains(&p.id)).map(|p| (p.id.as_str(), p.v)).collect();
    for k in m.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
        let Some(id) = k.strip_prefix("p:") else { continue };
        let Some(&v) = now.get(id) else { continue };
        let cur = match getv(m, &k) { Some(LoroValue::Double(x)) => x, Some(LoroValue::I64(x)) => x as f64, _ => -1.0 };
        if !v.is_finite() || (cur - v).abs() < 1e-6 { continue; }
        m.insert(&k, lnum(v.clamp(0.0, 1.0))).unwrap();
        synced = true;
    }
    synced
}

impl Editor {
    /// The track's data map, with an older project's one-value chain moved to slot maps first (model.ts fxNode).
    pub(crate) fn fx_node(&self, track: &str) -> Option<LoroMap> {
        let d = self.data(self.node(track)?);
        if let Some(LoroValue::List(legacy)) = getv(&d, "fx") {
            for (i, s) in legacy.iter().enumerate() {
                let LoroValue::Map(s) = s else { continue };
                let Some(LoroValue::String(key)) = s.get("key") else { continue };
                let key = key.to_string();
                if d.get(&format!("fx:{key}")).is_some() { continue; }
                let m = d.insert_container(&format!("fx:{key}"), LoroMap::new()).unwrap();
                for (k, v) in s.iter() { if k != "key" && k != "pos" { m.insert(k, v.clone()).unwrap(); } }
                m.insert("pos", LoroValue::I64(i as i64)).unwrap();
            }
            d.delete("fx").unwrap();
        }
        Some(d)
    }
    pub(crate) fn fx_map(d: &LoroMap, key: &str) -> Option<LoroMap> {
        match d.get(&format!("fx:{key}")) {
            Some(ValueOrContainer::Container(Container::Map(m))) if !truthy(getv(&m, "deleted")) => Some(m),
            _ => None,
        }
    }
    pub(crate) fn rack_map(d: &LoroMap, id: &str) -> Option<LoroMap> {
        match d.get(&format!("rack:{id}")) {
            Some(ValueOrContainer::Container(Container::Map(m))) if !truthy(getv(&m, "deleted")) => Some(m),
            _ => None,
        }
    }
    /// The chain as the reader gives it (play order, a rack's slots together).
    pub(crate) fn chain(d: &LoroMap) -> Vec<FxSlot> { read_fx(&d.get_deep_value()) }
    pub(crate) fn gone(&mut self) -> LoroValue { let at = self.now(); lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))]) }
    /// Puts the chain in this order: positions 0, 1, 2 … (only changed ones are written).
    pub(crate) fn order_fx(d: &LoroMap, keys: &[String]) {
        for (i, key) in keys.iter().enumerate() {
            if let Some(m) = Self::fx_map(d, key) {
                if getv(&m, "pos") != Some(LoroValue::I64(i as i64)) && getv(&m, "pos") != Some(LoroValue::Double(i as f64)) {
                    m.insert("pos", LoroValue::I64(i as i64)).unwrap();
                }
            }
        }
    }

    /// Adds a plug-in at the end of the chain (an instrument first, ahead of what it plays into).
    pub fn add_fx(&mut self, track: &str, s: &NewFx, commit: bool) -> bool {
        let Some(d) = self.fx_node(track) else { return false };
        let ps: Vec<f64> = Self::chain(&d).iter().map(|x| x.pos).collect();
        let pos = if s.inst { ps.iter().cloned().fold(1.0, f64::min) - 1.0 } else { ps.iter().cloned().fold(-1.0, f64::max) + 1.0 };
        let m = d.insert_container(&format!("fx:{}", s.key), LoroMap::new()).unwrap();
        for (k, v) in [("plugin", s.plugin.as_str()), ("name", &s.name), ("vendor", &s.vendor), ("format", &s.format)] { m.insert(k, v).unwrap(); }
        m.insert("bypass", false).unwrap();
        m.insert("pos", lnum(pos)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        if s.inst { m.insert("inst", true).unwrap(); Self::settle_note_fx(&d); }
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    /// Marks a slot a MIDI device (user devices, DEV-12: key `notefx`): it plays into the instrument, so it goes
    /// before it, after the MIDI devices already there.
    pub fn set_fx_note_fx(&mut self, track: &str, key: &str, commit: bool) -> bool {
        let Some(d) = self.fx_node(track) else { return false };
        let Some(m) = Self::fx_map(&d, key) else { return false };
        m.insert("notefx", true).unwrap();
        let rest: Vec<String> = Self::chain(&d).into_iter().map(|s| s.key).filter(|k| k != key).collect();
        let mut keys = rest.clone();
        let at = Self::chain(&d).iter().filter(|s| s.key != key && is_note_fx(s)).count();
        keys.insert(at.min(keys.len()), key.to_string());
        Self::order_fx(&d, &keys);
        Self::settle_note_fx(&d);
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    /// Maps (or with `depth` None, unmaps) a device's modulation output `output` to a knob of another slot on the same
    /// track (DEV-13). A slot can't move its own knobs.
    pub fn set_fx_mod(&mut self, track: &str, key: &str, output: &str, slot: &str, param: &str, depth: Option<f64>, commit: bool) -> bool {
        if key == slot || output.contains(':') || slot.contains(':') || output.is_empty() || param.is_empty() { return false; }
        let Some(d) = self.fx_node(track) else { return false };
        let Some(m) = Self::fx_map(&d, key) else { return false };
        if depth.is_some() && Self::fx_map(&d, slot).is_none() { return false; }
        let k = format!("mod:{output}:{slot}:{param}");
        match depth {
            Some(v) => { m.insert(&k, lnum(v.clamp(-1.0, 1.0))).unwrap(); }
            None => { if m.get(&k).is_none() { return false; } m.delete(&k).unwrap(); }
        }
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    /// Gives a slot (or with None, takes away) a sidechain: another track's audio before its plug-ins, which a user
    /// device reads as `sidechain`. A track's chain hears one: setting it on one slot sets it on the track's other
    /// slots that had one, so they never disagree.
    pub fn set_fx_side(&mut self, track: &str, key: &str, from: Option<&str>, commit: bool) -> bool {
        if from == Some(track) { return false; }
        if let Some(f) = from {
            let s = self.song();
            if !s.tracks.iter().chain(s.returns.iter()).any(|t| t.id == f) { return false; }
        }
        let Some(d) = self.fx_node(track) else { return false };
        if Self::fx_map(&d, key).is_none() { return false; }
        for slot in Self::chain(&d) {
            if slot.key != key && fx_side(&slot).is_none() { continue; }
            let Some(m) = Self::fx_map(&d, &slot.key) else { continue };
            match from {
                Some(f) => { m.insert("sc", f).unwrap(); }
                None => { if m.get("sc").is_some() { m.delete("sc").unwrap(); } }
            }
        }
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    /// Parameters a device moves (DEV-13): like a lane's, their kept values stay what the person set, never what the
    /// modulation turned them to.
    fn modded_params(&self, track: &str, key: &str) -> std::collections::HashSet<String> {
        let s = self.song();
        let Some(t) = s.tracks.iter().chain(s.returns.iter()).chain(s.main.iter()).find(|t| t.id == track) else { return Default::default() };
        t.fx.iter().flat_map(mod_maps).filter(|m| m.slot == key).map(|m| m.param).collect()
    }
    /// MIDI devices play first, in their order, then everything else in its order: a drag or a new instrument never
    /// leaves one after the instrument it plays into.
    pub(crate) fn settle_note_fx(d: &LoroMap) {
        let chain = Self::chain(d);
        if !chain.iter().any(is_note_fx) { return; }
        let keys: Vec<String> = chain.iter().filter(|s| is_note_fx(s)).chain(chain.iter().filter(|s| !is_note_fx(s))).map(|s| s.key.clone()).collect();
        if keys.iter().ne(chain.iter().map(|s| &s.key)) { Self::order_fx(d, &keys); }
    }
    /// Gives a slot a Togeda kit's state (kit.rs `state`): AUSampler's zones, `kit` set so the app fills in its files.
    pub fn set_kit(&mut self, track: &str, key: &str, state: &str, commit: bool) -> bool {
        if state.len() > super::kit::MAX_FX_STATE { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        m.insert("state", state).unwrap();
        if m.get("sh").is_some() { m.insert("sh", LoroValue::Null).unwrap(); }
        m.insert("kit", true).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    pub fn set_fx_bypass(&mut self, track: &str, key: &str, bypass: bool) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        m.insert("bypass", bypass).unwrap();
        self.commit();
    }
    /// Renames a plug-in's slot (a user device takes its file's name; issue #631).
    pub fn rename_fx(&mut self, track: &str, key: &str, name: &str) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        m.insert("name", name.trim().chars().take(64).collect::<String>().as_str()).unwrap();
        self.commit();
    }
    /// Folds a device to a strip in the chain, or opens it.
    pub fn set_fx_folded(&mut self, track: &str, key: &str, folded: bool) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        if folded { m.insert("folded", true).unwrap(); } else { m.delete("folded").unwrap(); }
        self.commit();
    }
    /// Puts a slot at `index` in its chain (0 is first), as a drag drops it.
    pub fn place_fx(&mut self, track: &str, key: &str, index: usize, commit: bool) {
        let Some(d) = self.fx_node(track) else { return };
        let Some(m) = Self::fx_map(&d, key) else { return };
        let rest: Vec<FxSlot> = Self::chain(&d).into_iter().filter(|s| s.key != key).collect();
        let i = index.min(rest.len());
        let before = i.checked_sub(1).map(|j| rest[j].pos);
        let after = rest.get(i).map(|s| s.pos);
        let pos = match (before, after) { (None, a) => a.unwrap_or(0.0) - 1.0, (Some(b), None) => b + 1.0, (Some(b), Some(a)) => (b + a) / 2.0 };
        if getv(&m, "pos").map(|v| matches!(v, LoroValue::I64(x) if x as f64 == pos) || matches!(v, LoroValue::Double(x) if x == pos)).unwrap_or(false) { return; }
        m.insert("pos", lnum(pos)).unwrap();
        Self::settle_note_fx(&d);
        if commit { self.commit(); } else { self.touch(); }
    }
    /// Puts a slot into a rack (`Some(id)`) or out of any rack (`None`), keeping its place: a "+" inside a rack adds
    /// there (Leo 2026-12-07, Bitwig's nested chains).
    pub fn set_fx_rack(&mut self, track: &str, key: &str, rack: Option<&str>, commit: bool) {
        let Some(d) = self.fx_node(track) else { return };
        let Some(m) = Self::fx_map(&d, key) else { return };
        match rack { Some(r) => { m.insert("rack", r).unwrap(); } None => { if m.get("rack").is_some() { m.delete("rack").unwrap(); } } }
        if commit { self.commit(); } else { self.touch(); }
    }
    /// Moves a slot, or a whole rack (`rack:<id>`), so it starts at `index` in the chain as it is without it. A slot
    /// dropped between two slots of one rack joins that rack; dropped anywhere else, it leaves its rack. A rack dropped
    /// inside another rack goes after it.
    pub fn place_unit(&mut self, track: &str, unit: &str, index: usize) {
        let Some(d) = self.fx_node(track) else { return };
        let fx = Self::chain(&d);
        let rack_id = unit.strip_prefix("rack:");
        let moving: Vec<FxSlot> = fx.iter().filter(|s| match rack_id { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit }).cloned().collect();
        if moving.is_empty() { return; }
        let mut rest: Vec<FxSlot> = fx.iter().filter(|s| !moving.iter().any(|m| m.key == s.key)).cloned().collect();
        let mut at = index.min(rest.len());
        let inside = match (at.checked_sub(1).and_then(|j| rest.get(j)), rest.get(at)) {
            (Some(a), Some(b)) if a.rack.is_some() && a.rack == b.rack => b.rack.clone(),
            _ => None,
        };
        if rack_id.is_some() { if let Some(r) = &inside { while at < rest.len() && rest[at].rack.as_ref() == Some(r) { at += 1; } } }
        for (n, s) in moving.into_iter().enumerate() { rest.insert(at + n, s); }
        if rack_id.is_none() {
            if let Some(m) = Self::fx_map(&d, unit) {
                match &inside { Some(r) => { m.insert("rack", r.as_str()).unwrap(); } None => { if m.get("rack").is_some() { m.delete("rack").unwrap(); } } }
            }
        }
        Self::order_fx(&d, &rest.iter().map(|s| s.key.clone()).collect::<Vec<_>>());
        Self::settle_note_fx(&d);
        self.commit();
    }
    /// Copies a slot, or a whole rack (`rack:<id>`), with its settings to `index` of another chain (or its own), as
    /// Option-dragging an insert does in Pro Tools; `take_off` moves it instead, off the first chain. Copies get fresh
    /// keys (the app loads them fresh) and a rack its own id; a copied slot plays on its own, not in a rack. Returns the
    /// new unit's name (a key, or `rack:<id>`); None when nothing was there.
    pub fn copy_unit_to(&mut self, from: &str, unit: &str, to: &str, index: usize, take_off: bool) -> Option<String> {
        let copy = self.unit_copy(from, unit)?;
        self.fx_node(to)?;
        if take_off {
            let src = self.fx_node(from)?;
            let g = self.gone();
            for (k, _) in &copy.slots { if let Some(m) = Self::fx_map(&src, k) { m.insert("deleted", g.clone()).unwrap(); } }
            if let Some(r) = unit.strip_prefix("rack:").and_then(|r| Self::rack_map(&src, r)) { r.insert("deleted", g).unwrap(); }
        }
        self.paste_unit(to, &copy, index)
    }
    /// A slot, or a whole rack (`rack:<id>`), as it is now: its slots' values and the rack's (Copy Plug-in keeps this,
    /// so later turns of the source don't change what pastes, #930). None when nothing is there.
    pub fn unit_copy(&self, from: &str, unit: &str) -> Option<UnitCopy> {
        let src = self.fx_node(from)?;
        let rack_id = unit.strip_prefix("rack:");
        let values = |m: &LoroMap, skip: &[&str]| -> Vec<(String, LoroValue)> {
            m.keys().map(|k| k.to_string()).filter(|k| !skip.contains(&k.as_str()))
                .filter_map(|k| match m.get(&k) { Some(ValueOrContainer::Value(v)) => Some((k, v)), _ => None }).collect()
        };
        let slots: Vec<(String, Vec<(String, LoroValue)>)> = Self::chain(&src).into_iter()
            .filter(|s| match rack_id { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit })
            .filter_map(|s| Self::fx_map(&src, &s.key).map(|m| (s.key.clone(), values(&m, &["pos", "rack", "deleted"]))))
            .collect();
        if slots.is_empty() { return None; }
        let rack = rack_id.and_then(|r| Self::rack_map(&src, r)).map(|m| values(&m, &["deleted"]));
        Some(UnitCopy { slots, rack: rack_id.map(|_| rack.unwrap_or_default()) })
    }
    /// Pastes a `unit_copy` at `index` of `to`'s chain with fresh keys (and a rack's own id); a device's modulation maps
    /// follow the slots copied with it, a map to a slot left behind goes. Returns the new unit's name (a key, or
    /// `rack:<id>`).
    pub fn paste_unit(&mut self, to: &str, copy: &UnitCopy, index: usize) -> Option<String> {
        let dst = self.fx_node(to)?;
        let new_rack = copy.rack.as_ref().map(|_| self.new_id());
        let mut fresh: Vec<(String, String)> = vec![];
        let end = Self::chain(&dst).iter().map(|s| s.pos).fold(-1.0, f64::max);
        for (n, (key, vals)) in copy.slots.iter().enumerate() {
            let nk = self.new_id();
            let m = dst.insert_container(&format!("fx:{nk}"), LoroMap::new()).unwrap();
            for (k, v) in vals { m.insert(k, v.clone()).unwrap(); }
            m.insert("by", self.user.as_str()).unwrap();
            m.insert("pos", lnum(end + 1.0 + n as f64)).unwrap();
            if let Some(r) = &new_rack { m.insert("rack", r.as_str()).unwrap(); }
            fresh.push((key.clone(), nk));
        }
        for (_, nk) in &fresh {
            let Some(m) = Self::fx_map(&dst, nk) else { continue };
            for k in m.keys().map(|k| k.to_string()).filter(|k| k.starts_with("mod:")).collect::<Vec<_>>() {
                let Some(ValueOrContainer::Value(v)) = m.get(&k) else { continue };
                m.delete(&k).unwrap();
                if let Some(nk) = mod_key_with(&k, |sl| fresh.iter().find(|(old, _)| old == sl).map(|(_, n)| n.clone())) { m.insert(&nk, v).unwrap(); }
            }
        }
        if let (Some(vals), Some(nr)) = (&copy.rack, &new_rack) {
            let m = dst.insert_container(&format!("rack:{nr}"), LoroMap::new()).unwrap();
            for (k, v) in vals {
                // A macro's map `map:<macro>:<slot>:<param>` follows its slot's new key.
                let key = match k.strip_prefix("map:").and_then(|r| r.split_once(':')).and_then(|(mac, rest)| rest.split_once(':').map(|(slot, param)| (mac, slot, param))) {
                    Some((mac, slot, param)) => match fresh.iter().find(|(o, _)| o == slot) { Some((_, n)) => format!("map:{mac}:{n}:{param}"), None => continue },
                    None => k.clone(),
                };
                m.insert(&key, v.clone()).unwrap();
            }
            m.insert("by", self.user.as_str()).unwrap();
        }
        let name = match &new_rack { Some(r) => format!("rack:{r}"), None => fresh.first()?.1.clone() };
        self.place_unit(to, &name, index);
        Some(name)
    }
    /// Removes slots and racks (`rack:<id>`, with their plug-ins) as one commit: Delete in the chain.
    pub fn remove_units(&mut self, track: &str, units: &[String]) {
        let Some(d) = self.fx_node(track) else { return };
        let gone = self.gone();
        for s in Self::chain(&d) {
            let in_rack = s.rack.as_ref().is_some_and(|r| units.iter().any(|u| u.strip_prefix("rack:") == Some(r)));
            if units.contains(&s.key) || in_rack {
                if let Some(m) = Self::fx_map(&d, &s.key) { m.insert("deleted", gone.clone()).unwrap(); }
            }
        }
        for u in units {
            if let Some(r) = u.strip_prefix("rack:").and_then(|r| Self::rack_map(&d, r)) { r.insert("deleted", gone.clone()).unwrap(); }
        }
        self.commit();
    }
    /// Groups slots into a new rack at the first one's place, in chain order; returns the rack's id.
    pub fn group_fx(&mut self, track: &str, keys: &[String]) -> Option<String> {
        let d = self.fx_node(track)?;
        let fx = Self::chain(&d);
        let first = fx.iter().position(|s| keys.contains(&s.key))?;
        let members: Vec<String> = fx.iter().filter(|s| keys.contains(&s.key)).map(|s| s.key.clone()).collect();
        let id = self.new_id();
        let rack = d.insert_container(&format!("rack:{id}"), LoroMap::new()).unwrap();
        rack.insert("name", "Rack").unwrap();
        rack.insert("by", self.user.as_str()).unwrap();
        for k in &members { if let Some(m) = Self::fx_map(&d, k) { m.insert("rack", id.as_str()).unwrap(); } }
        let mut order: Vec<String> = fx.iter().filter(|s| !keys.contains(&s.key)).map(|s| s.key.clone()).collect();
        let at = fx[..first].iter().filter(|s| !keys.contains(&s.key)).count();
        for (n, k) in members.into_iter().enumerate() { order.insert(at + n, k); }
        Self::order_fx(&d, &order);
        self.commit();
        Some(id)
    }
    /// Takes a rack's slots out of it, where they are, and drops the rack.
    pub fn ungroup_fx(&mut self, track: &str, rack: &str) {
        let Some(d) = self.fx_node(track) else { return };
        for s in Self::chain(&d) {
            if s.rack.as_deref() == Some(rack) { if let Some(m) = Self::fx_map(&d, &s.key) { m.delete("rack").unwrap(); } }
        }
        if let Some(r) = Self::rack_map(&d, rack) { let g = self.gone(); r.insert("deleted", g).unwrap(); }
        self.commit();
    }
    pub fn set_rack(&mut self, track: &str, rack: &str, f: RackFields) {
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        if let Some(v) = f.name { r.insert("name", v.trim().chars().take(64).collect::<String>().as_str()).unwrap(); }
        if let Some(v) = f.bypass { r.insert("bypass", v).unwrap(); }
        if let Some(v) = f.folded { r.insert("folded", v).unwrap(); }
        if let Some(v) = f.show_macros { r.insert("macros", v).unwrap(); }
        if let Some(v) = f.show_devices { r.insert("devices", v).unwrap(); }
        if let Some(v) = f.macro_count { r.insert("mc", LoroValue::I64(v.clamp(1, MACROS))).unwrap(); }
        self.commit();
    }
    /// Moves a rack one unit left (-1) or right (+1), past the slot or rack next to it.
    /// Move Left / Move Right (the insert menu and the card's): a plug-in or a rack (`rack:<id>`) one whole unit along
    /// its chain, past a rack beside it, never into it; a plug-in inside a rack moves among the rack's own.
    pub fn move_unit(&mut self, track: &str, unit: &str, dir: i32) {
        let Some(d) = self.fx_node(track) else { return };
        let fx = Self::chain(&d);
        if let Some(i) = fx.iter().position(|s| s.key == unit && s.rack.is_some()) {
            let j = i as i64 + dir as i64;
            if j >= 0 && fx.get(j as usize).is_some_and(|s| s.rack == fx[i].rack) { self.place_unit(track, unit, j as usize); }
            return;
        }
        // Units in order: a loose slot is its own, a rack's slots one.
        let mut units: Vec<String> = vec![];
        for s in &fx {
            let u = s.rack.as_ref().map_or(s.key.clone(), |r| format!("rack:{r}"));
            if units.last() != Some(&u) { units.push(u); }
        }
        let Some(i) = units.iter().position(|u| u == unit) else { return };
        let j = i as i64 + dir as i64;
        if j < 0 || j as usize >= units.len() { return; }
        // Where the unit starts in the chain without it, after the move.
        let without: Vec<&String> = units.iter().filter(|u| *u != unit).collect();
        let size = |u: &str| match u.strip_prefix("rack:") { Some(r) => fx.iter().filter(|s| s.rack.as_deref() == Some(r)).count(), None => 1 };
        let at: usize = without[..j as usize].iter().map(|u| size(u)).sum();
        self.place_unit(track, unit, at);
    }
    /// Swaps a plug-in for another, as Live's hot-swap: the new one takes the old one's place, rack and on/off, under a
    /// new key (the app loads it fresh); its settings start empty.
    pub fn swap_fx(&mut self, track: &str, key: &str, s: &NewFx) {
        let Some(d) = self.fx_node(track) else { return };
        let Some(old) = Self::fx_map(&d, key) else { return };
        let m = d.insert_container(&format!("fx:{}", s.key), LoroMap::new()).unwrap();
        for (k, v) in [("plugin", s.plugin.as_str()), ("name", &s.name), ("vendor", &s.vendor), ("format", &s.format)] { m.insert(k, v).unwrap(); }
        m.insert("bypass", truthy(getv(&old, "bypass"))).unwrap();
        m.insert("pos", getv(&old, "pos").unwrap_or(LoroValue::I64(0))).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        if let Some(LoroValue::String(r)) = getv(&old, "rack") { m.insert("rack", r.to_string().as_str()).unwrap(); }
        let g = self.gone();
        old.insert("deleted", g).unwrap();
        self.commit();
    }
    /// Configure (Live's term): the picture a card gets (`kind`) and which of its controls are its knobs (`knobs`, at
    /// most 16 ids). Some(None) takes a choice back to automatic; None leaves it.
    pub fn set_fx_look(&mut self, track: &str, key: &str, kind: Option<Option<&str>>, knobs: Option<Option<&[String]>>) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        // An old project's Use Look in Project look (removed, Leo 2026-12-03) goes with the slot's next look write.
        let _ = m.delete("lookFile");
        match kind { Some(Some(k)) => { m.insert("kind", k).unwrap(); } Some(None) => { let _ = m.delete("kind"); } None => {} }
        match knobs {
            Some(Some(k)) => { m.insert("knobs", llist(k.iter().take(16).map(|x| LoroValue::from(x.as_str())).collect())).unwrap(); }
            Some(None) => { let _ = m.delete("knobs"); }
            None => {}
        }
        self.commit();
    }
    /// A plug-in parameter's value (0..1), as a knob or the plug-in's window sets it. `commit` false while a drag goes on.
    pub fn set_fx_param(&mut self, track: &str, key: &str, param: &str, v: f64, commit: bool) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        if param.is_empty() { return; }
        let k = format!("p:{param}");
        let was = match getv(&m, &k) { Some(LoroValue::Double(x)) => x, Some(LoroValue::I64(x)) => x as f64, _ => -1.0 };
        if (was - v).abs() < 1e-6 { return; }
        m.insert(&k, lnum(v)).unwrap();
        if getstr(&m, "by").as_deref() != Some(self.user.as_str()) { m.insert("by", self.user.as_str()).unwrap(); }
        if commit { self.commit(); } else { self.touch(); }
    }
    /// Parameters on a plug-in's automation lanes (model.ts lanedParams): their values stay as the lane plays them.
    fn laned_params(&self, track: &str, key: &str) -> std::collections::HashSet<String> {
        let pre = format!("fx:{key}:");
        self.song().auto_lanes.iter().filter(|l| l.node == track && l.read && !l.pts.is_empty()).filter_map(|l| l.target.strip_prefix(&pre).map(|p| p.replace("%2F", "/").replace("%25", "%"))).collect()
    }
    fn song_fx_info(&self, track: &str, key: &str) -> Option<Value> {
        let s = self.song();
        let t = s.tracks.iter().chain(s.returns.iter()).chain(s.main.iter()).find(|t| t.id == track)?;
        t.fx.iter().find(|x| x.key == key).and_then(|x| x.info.clone())
    }
    /// A plug-in's settings and parameter list as the plug-in reports them (model.ts setFxState): kept `p:` values
    /// follow the plug-in's, `info` is the names and texts (at most 512). Returns false when the settings were too
    /// big to keep inline.
    pub fn set_fx_state(&mut self, track: &str, key: &str, plugin: &str, state: &str, params: &[FxParam]) -> bool {
        let mut laned = self.laned_params(track, key);
        laned.extend(self.modded_params(track, key));
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return true };
        if getstr(&m, "plugin").as_deref() != Some(plugin) { return true; }
        let kit = truthy(getv(&m, "kit"));
        let fits = kit || state.len() <= super::kit::MAX_FX_STATE;
        let old_state = getstr(&m, "state");
        let blob: Option<String> = if kit { old_state.clone() } else if fits { Some(state.to_string()) } else { old_state.clone() };
        let info = fx_info(params);
        let synced = sync_fx_params(&m, params, &laned);
        let info_v = info;
        let same_info = self.song_fx_info(track, key).as_ref() == Some(&info_v);
        if !synced && old_state == blob && same_info { return fits; }
        match &blob { Some(b) => { m.insert("state", b.as_str()).unwrap(); } None => { m.insert("state", LoroValue::Null).unwrap(); } }
        if fits && matches!(getv(&m, "sh"), Some(v) if v != LoroValue::Null) { m.insert("sh", LoroValue::Null).unwrap(); }
        m.insert("info", lv(&info_v)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        self.commit();
        fits
    }
    /// The same for settings kept in the file's plug-in parts under `hash`: only the hash goes into the project, and an
    /// older inline blob is dropped (model.ts setFxStateHash).
    pub fn set_fx_state_hash(&mut self, track: &str, key: &str, plugin: &str, hash: &str, params: &[FxParam]) {
        let mut laned = self.laned_params(track, key);
        laned.extend(self.modded_params(track, key));
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        if getstr(&m, "plugin").as_deref() != Some(plugin) { return; }
        let info = fx_info(params);
        let synced = sync_fx_params(&m, params, &laned);
        let same_info = self.song_fx_info(track, key).as_ref() == Some(&info);
        if truthy(getv(&m, "kit")) {
            if synced || !same_info { m.insert("info", lv(&info)).unwrap(); self.commit(); }
            return;
        }
        let sh = getstr(&m, "sh");
        if !synced && sh.as_deref() == Some(hash) && same_info { return; }
        if sh.as_deref() != Some(hash) { m.insert("sh", hash).unwrap(); }
        if matches!(getv(&m, "state"), Some(v) if v != LoroValue::Null) { m.insert("state", LoroValue::Null).unwrap(); }
        m.insert("info", lv(&info)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        self.commit();
    }
    /// Collect All and Save (#834): a slot's settings with the files they name now in the project. Only the settings
    /// change: inline (`state`, base64) or kept in the file's plug-in parts (`sh`, the bytes' sha256); parameters and
    /// everything else stay. No commit (the caller's step). False when the slot is gone.
    pub fn repoint_fx_state(&mut self, track: &str, key: &str, state: Option<&str>, sh: Option<&str>) -> bool {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        match (state, sh) {
            (Some(b), _) => { m.insert("state", b).unwrap(); }
            (None, Some(h)) => { m.insert("sh", h).unwrap(); if matches!(getv(&m, "state"), Some(v) if v != LoroValue::Null) { m.insert("state", LoroValue::Null).unwrap(); } }
            (None, None) => return false,
        }
        m.insert("by", self.user.as_str()).unwrap();
        true
    }
    /// A plug-in's settings as its own window left them (model.ts `setFxStateHash`): `hash` is the settings' sha256
    /// (the bytes live in the file's `plugins/<sha256>`; None for a kit, which keeps Togeda's own state), `info` the
    /// parameters' names and shown values, `params` the kept `p:` values that moved (the caller decides which; lanes
    /// stay). One commit; false when the slot is gone or belongs to another plug-in, or nothing differs.
    pub fn set_fx_window_state(&mut self, track: &str, key: &str, plugin: &str, hash: Option<&str>, info: &Value, params: &BTreeMap<String, f64>) -> bool {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        if getstr(&m, "plugin").as_deref() != Some(plugin) { return false; }
        let mut changed = false;
        if let Some(h) = hash {
            if getstr(&m, "sh").as_deref() != Some(h) { m.insert("sh", h).unwrap(); changed = true; }
            if m.get("state").is_some() && getv(&m, "state") != Some(LoroValue::Null) { m.insert("state", LoroValue::Null).unwrap(); changed = true; }
        }
        if !info.is_null() && getv(&m, "info").map(|v| serde_json::to_value(&v).unwrap_or(Value::Null)).as_ref() != Some(info) { m.insert("info", lv(info)).unwrap(); changed = true; }
        for (id, v) in params {
            let k = format!("p:{id}");
            let was = match getv(&m, &k) { Some(LoroValue::Double(x)) => x, Some(LoroValue::I64(x)) => x as f64, _ => f64::NAN };
            if was.is_nan() || (was - v).abs() < 1e-6 { continue; } // only values kept already follow the plug-in
            m.insert(&k, lnum(*v)).unwrap();
            changed = true;
        }
        if !changed { return false; }
        if getstr(&m, "by").as_deref() != Some(self.user.as_str()) { m.insert("by", self.user.as_str()).unwrap(); }
        self.commit();
        true
    }
    /// A macro's value, 0..1 (the caller moves the mapped parameters). `commit` false while a drag goes on.
    pub fn set_macro(&mut self, track: &str, rack: &str, n: i64, v: f64, commit: bool) {
        if !(0..MACROS).contains(&n) { return; }
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        r.insert(&format!("mv:{n}"), lnum(v.clamp(0.0, 1.0))).unwrap();
        if commit { self.commit(); } else { self.touch(); }
    }
    /// A macro's name; None or empty: named after what it turns.
    pub fn set_macro_name(&mut self, track: &str, rack: &str, n: i64, name: Option<&str>) {
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        match name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => { r.insert(&format!("mn:{n}"), s.chars().take(64).collect::<String>().as_str()).unwrap(); }
            None => { if r.get(&format!("mn:{n}")).is_some() { r.delete(&format!("mn:{n}")).unwrap(); } }
        }
        self.commit();
    }
    /// Maps a parameter to macro `n` over its whole range; mapped to `n` already, it's unmapped instead (`toggle`). A
    /// parameter turns with one macro only. A macro's first mapping takes the parameter's value `now`, so nothing jumps.
    pub fn map_macro(&mut self, track: &str, rack: &str, n: i64, slot: &str, param: &str, now: f64, toggle: bool) {
        if !(0..MACROS).contains(&n) { return; }
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        let key = format!("map:{n}:{slot}:{param}");
        let had = r.get(&key).is_some();
        if had && !toggle { return; }
        for i in 0..MACROS { let k = format!("map:{i}:{slot}:{param}"); if r.get(&k).is_some() { r.delete(&k).unwrap(); } }
        if !had {
            let empty = !r.keys().any(|k| k.starts_with(&format!("map:{n}:")));
            r.insert(&key, llist(vec![LoroValue::I64(0), LoroValue::I64(1)])).unwrap();
            if empty { r.insert(&format!("mv:{n}"), lnum(now.clamp(0.0, 1.0))).unwrap(); }
        }
        self.commit();
    }
    /// The range a mapped parameter turns over (0..1 each end).
    pub fn set_macro_range(&mut self, track: &str, rack: &str, n: i64, slot: &str, param: &str, min: f64, max: f64) {
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        let key = format!("map:{n}:{slot}:{param}");
        if r.get(&key).is_none() { return; }
        r.insert(&key, llist(vec![lnum(min.clamp(0.0, 1.0)), lnum(max.clamp(0.0, 1.0))])).unwrap();
        self.commit();
    }
    pub fn unmap_macro(&mut self, track: &str, rack: &str, n: i64, slot: &str, param: &str) {
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        let k = format!("map:{n}:{slot}:{param}");
        if r.get(&k).is_some() { r.delete(&k).unwrap(); }
        self.commit();
    }
}
