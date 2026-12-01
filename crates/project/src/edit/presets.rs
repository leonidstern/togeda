//! Rack and plug-in presets in a chain (model.ts `presetOf`, `samePreset`, `placePreset`, `setPresetRef`) and the rack
//! macros' values (`setMacro` plus the parameters it turns). A preset body is the web's `PresetBody` (peer.rs checks
//! the same shape on a project's `preset` key): the plug-ins in chain order with their settings by hash, parameter
//! values, on/off and look, and for a rack its name, switch and macros (mappings name plug-ins by their place in
//! `slots`). Loading one is one commit, so one Undo step; its plug-ins get new keys so the app loads them fresh.
use super::fx::MACROS;
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetLook { pub kind: Option<String>, pub knobs: Option<Vec<String>> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetSlot {
    pub plugin: String, pub name: String, pub vendor: String, pub format: String, pub bypass: bool,
    pub sh: Option<String>, pub params: BTreeMap<String, f64>, pub info: Option<Value>, pub look: PresetLook,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetMap { pub slot: usize, pub param: String, pub min: f64, pub max: f64 }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetMacro { pub v: f64, pub name: Option<String>, pub maps: Vec<PresetMap> }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRack { pub name: String, pub bypass: bool, pub show_macros: bool, pub macros: Vec<PresetMacro> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetBody { pub v: u8, pub slots: Vec<PresetSlot>, pub rack: Option<PresetRack> }

/// A rack (`rack:<id>`) or slot of a track as a preset; None when it isn't there.
pub fn preset_of(t: &Track, unit: &str) -> Option<PresetBody> {
    let rack_id = unit.strip_prefix("rack:");
    let mut slots: Vec<&FxSlot> = t.fx.iter().filter(|s| match rack_id { Some(r) => s.rack.as_deref() == Some(r), None => s.key == unit }).collect();
    if slots.is_empty() { return None; }
    slots.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    let rack = rack_id.and_then(|r| t.racks.iter().find(|x| x.id == r));
    Some(PresetBody {
        v: 1,
        slots: slots.iter().map(|s| PresetSlot {
            plugin: s.plugin.clone(), name: s.name.clone(), vendor: s.vendor.clone(), format: s.format.clone(), bypass: s.bypass,
            sh: s.state_hash.clone(), params: s.params.clone(), info: s.info.clone(),
            look: PresetLook { kind: s.look.kind.clone(), knobs: s.look.knobs.clone() },
        }).collect(),
        rack: rack.map(|r| PresetRack {
            name: r.name.clone(), bypass: r.bypass, show_macros: r.show_macros,
            macros: r.macros.iter().map(|m| PresetMacro {
                v: m.v, name: m.name.clone(),
                maps: m.maps.iter().filter_map(|x| slots.iter().position(|s| s.key == x.slot).map(|i| PresetMap { slot: i, param: x.param.clone(), min: x.min, max: x.max })).collect(),
            }).collect(),
        }),
    })
}

/// Parameter values as Changed compares them: to three places.
fn print(b: &PresetBody) -> Value {
    let r = |x: f64| (x * 1000.0).round() as i64;
    serde_json::json!([
        b.slots.iter().map(|s| serde_json::json!([s.plugin, s.bypass, s.look.kind, s.look.knobs, s.params.iter().map(|(k, v)| (k.clone(), r(*v))).collect::<Vec<_>>()])).collect::<Vec<_>>(),
        b.rack.as_ref().map(|k| serde_json::json!([k.bypass, k.macros.iter().map(|m| serde_json::json!([r(m.v), m.name, m.maps.iter().map(|x| serde_json::json!([x.slot, x.param, r(x.min), r(x.max)])).collect::<Vec<_>>()])).collect::<Vec<_>>()])),
    ])
}

/// Whether a rack or plug-in as it is now sounds and turns the same as its preset. A value the preset has but the
/// project doesn't was never touched since (a preset saved from a running plug-in holds every value), so only the
/// parameters `now` has are compared.
pub fn same_preset(now: &PresetBody, preset: &PresetBody) -> bool {
    let mut p = preset.clone();
    for (i, s) in p.slots.iter_mut().enumerate() {
        let have: Vec<&String> = now.slots.get(i).map(|n| n.params.keys().collect()).unwrap_or_default();
        s.params.retain(|k, _| have.contains(&k));
        for k in &have { s.params.entry((*k).clone()).or_insert(f64::NAN); }
    }
    print(now) == print(&p)
}

/// Whether macro `n` of a rack shows: inside its count, mapped or named (model.ts macroShown), or being mapped.
pub fn macro_shown(r: &FxRack, n: usize) -> bool {
    r.macros.get(n).is_some_and(|m| (n as i64) < r.macro_count || !m.maps.is_empty() || m.name.is_some())
}

fn strip_info(r: &Value) -> Value {
    let mut r = r.clone();
    if let Some(slots) = r.pointer_mut("/base/slots").and_then(Value::as_array_mut) {
        for s in slots { if let Some(o) = s.as_object_mut() { o.insert("info".into(), Value::Null); } }
    }
    r
}

/// For each old slot (chain order) the first unused slot of the preset with the same plug-in.
fn match_plugins(old: &[FxSlot], body: &PresetBody) -> Vec<Option<usize>> {
    let mut used = vec![false; body.slots.len()];
    old.iter().map(|o| {
        let i = body.slots.iter().enumerate().position(|(i, p)| !used[i] && p.plugin == o.plugin)?;
        used[i] = true;
        Some(i)
    }).collect()
}

fn as_f(v: &LoroValue) -> f64 { match v { LoroValue::I64(i) => *i as f64, LoroValue::Double(d) => *d, _ => 0.0 } }

impl Editor {
    /// Puts a preset into a chain so it starts at `index` in the chain as it is without `replace` (a slot key or
    /// `rack:<id>`, taken out). Its plug-ins get new keys. A rack preset brings its own rack (after a rack it lands
    /// in); a plug-in preset replacing a slot in a rack keeps that place and the macro mappings, and one dropped inside
    /// a rack joins it. A preset of the same plug-in goes into the playing slot (same key). Returns the new unit.
    pub fn place_preset(&mut self, track: &str, body: &PresetBody, index: usize, replace: Option<&str>, pref: Option<&Value>) -> Option<String> {
        if self.shut(track) || body.slots.is_empty() { return None; }
        let d = self.fx_node(track)?;
        let gone = self.gone();
        let mut fx = Self::chain(&d);
        let stored = pref.map(strip_info);
        if let Some(rep) = replace.filter(|r| !r.starts_with("rack:") && body.rack.is_none() && body.slots.len() == 1) {
            let p = &body.slots[0];
            if let (Some(same), Some(sh)) = (fx.iter().find(|s| s.key == rep), p.sh.as_ref()) {
                if same.plugin == p.plugin {
                    let m = Self::fx_map(&d, rep)?;
                    m.insert("bypass", p.bypass).unwrap();
                    m.insert("sh", sh.as_str()).unwrap();
                    if m.get("state").is_some() { m.delete("state").unwrap(); }
                    if let Some(i) = &p.info { m.insert("info", lv(i)).unwrap(); }
                    for k in m.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
                        if k.starts_with("p:") && !p.params.contains_key(&k[2..]) { m.delete(&k).unwrap(); }
                    }
                    for (id, v) in &p.params { m.insert(&format!("p:{id}"), lnum(*v)).unwrap(); }
                    if let Some(k) = &p.look.kind { m.insert("kind", k.as_str()).unwrap(); }
                    if let Some(k) = &p.look.knobs { m.insert("knobs", llist(k.iter().take(16).map(|x| LoroValue::from(x.as_str())).collect())).unwrap(); }
                    match &stored { Some(r) => { m.insert("preset", lv(r)).unwrap(); } None => { if m.get("preset").is_some() { m.delete("preset").unwrap(); } } }
                    self.commit();
                    return Some(rep.to_string());
                }
            }
        }
        let keys: Vec<String> = body.slots.iter().map(|_| self.new_id()).collect();
        let mut joins: Option<String> = None;
        let mut lane_moves: Vec<(String, usize)> = vec![];
        if let Some(rep) = replace {
            let rack_id = rep.strip_prefix("rack:");
            let old: Vec<FxSlot> = fx.iter().filter(|s| match rack_id { Some(r) => s.rack.as_deref() == Some(r), None => s.key == rep }).cloned().collect();
            if rack_id.is_none() && body.rack.is_none() {
                if let Some(r) = old.first().and_then(|o| o.rack.clone()) {
                    // the same place in its rack, and the macros that turned it
                    if let Some(rm) = Self::rack_map(&d, &r) {
                        for k in rm.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
                            let parts: Vec<&str> = k.split(':').collect();
                            if parts.len() >= 4 && parts[0] == "map" && parts[2] == rep {
                                if let Some(v) = getv(&rm, &k) { rm.insert(&format!("map:{}:{}:{}", parts[1], keys[0], parts[3..].join(":")), v).unwrap(); }
                            }
                        }
                    }
                    joins = Some(r);
                }
            }
            lane_moves = old.iter().zip(match_plugins(&old, body)).filter_map(|(o, n)| n.map(|n| (o.key.clone(), n))).collect();
            for s in &old { if let Some(m) = Self::fx_map(&d, &s.key) { m.insert("deleted", gone.clone()).unwrap(); } }
            if rack_id.is_some() { if let Some(r) = Self::rack_map(&d, &rep[5..]) { r.insert("deleted", gone.clone()).unwrap(); } }
            fx.retain(|s| !old.iter().any(|o| o.key == s.key));
        }
        let at0 = index.min(fx.len());
        let inside = match (at0.checked_sub(1).and_then(|j| fx.get(j)), fx.get(at0)) {
            (Some(a), Some(b)) if a.rack.is_some() && a.rack == b.rack => b.rack.clone(),
            _ => None,
        };
        let mut at = at0;
        if body.rack.is_some() {
            if let Some(r) = &inside { while at < fx.len() && fx[at].rack.as_ref() == Some(r) { at += 1; } }
        } else if joins.is_none() { joins = inside; }
        let before = at.checked_sub(1).and_then(|j| fx.get(j)).map(|s| s.pos);
        let after = fx.get(at).map(|s| s.pos);
        let n = keys.len() as f64;
        let pos = |i: usize| { let i = i as f64; match (before, after) {
            (Some(b), Some(a)) => b + (a - b) * (i + 1.0) / (n + 1.0), (Some(b), None) => b + 1.0 + i, (None, Some(a)) => a - n + i, _ => i } };
        let rack_id = if body.rack.is_some() { Some(self.new_id()) } else { joins };
        for (i, p) in body.slots.iter().enumerate() {
            let m = d.insert_container(&format!("fx:{}", keys[i]), LoroMap::new()).unwrap();
            for (k, v) in [("plugin", p.plugin.as_str()), ("name", &p.name), ("vendor", &p.vendor), ("format", &p.format)] { m.insert(k, v).unwrap(); }
            m.insert("bypass", p.bypass).unwrap();
            m.insert("pos", lnum(pos(i))).unwrap();
            m.insert("by", self.user.as_str()).unwrap();
            if let Some(sh) = &p.sh { m.insert("sh", sh.as_str()).unwrap(); }
            if let Some(info) = &p.info { m.insert("info", lv(info)).unwrap(); }
            for (id, v) in &p.params { m.insert(&format!("p:{id}"), lnum(*v)).unwrap(); }
            if let Some(k) = &p.look.kind { m.insert("kind", k.as_str()).unwrap(); }
            if let Some(k) = &p.look.knobs { m.insert("knobs", llist(k.iter().take(16).map(|x| LoroValue::from(x.as_str())).collect())).unwrap(); }
            if let Some(r) = &rack_id { m.insert("rack", r.as_str()).unwrap(); }
            if body.rack.is_none() { if let Some(r) = &stored { m.insert("preset", lv(r)).unwrap(); } }
        }
        if let (Some(k), Some(id)) = (&body.rack, &rack_id) {
            let r = d.insert_container(&format!("rack:{id}"), LoroMap::new()).unwrap();
            r.insert("name", k.name.trim().chars().take(64).collect::<String>().as_str()).unwrap();
            if k.name.trim().is_empty() { r.insert("name", "Rack").unwrap(); }
            r.insert("by", self.user.as_str()).unwrap();
            if k.bypass { r.insert("bypass", true).unwrap(); }
            if !k.show_macros { r.insert("macros", false).unwrap(); }
            for (n, m) in k.macros.iter().take(MACROS as usize).enumerate() {
                if m.v != 0.0 { r.insert(&format!("mv:{n}"), lnum(m.v)).unwrap(); }
                if let Some(name) = &m.name { r.insert(&format!("mn:{n}"), name.chars().take(64).collect::<String>().as_str()).unwrap(); }
                for x in &m.maps {
                    if let Some(key) = keys.get(x.slot) { r.insert(&format!("map:{n}:{key}:{}", x.param), llist(vec![lnum(x.min), lnum(x.max)])).unwrap(); }
                }
            }
            if let Some(r2) = &stored { r.insert("preset", lv(r2)).unwrap(); }
        }
        let moves: Vec<(String, String)> = lane_moves.into_iter().map(|(o, n)| (o, keys[n].clone())).collect();
        self.move_fx_lanes(track, &d, &moves);
        self.commit();
        Some(match body.rack { Some(_) => format!("rack:{}", rack_id.unwrap()), None => keys[0].clone() })
    }

    /// Points automation lanes of plug-in slots at their replacements (`fx:<old>:<param>` to `fx:<new>:<param>`): the
    /// lane's `auto:` key and read flag on the track, its points in `autoPts` and its written ranges in `autoWr`.
    /// Part of the caller's commit.
    fn move_fx_lanes(&mut self, track: &str, d: &LoroMap, moves: &[(String, String)]) {
        if moves.is_empty() { return; }
        let swap = |t: &str| -> Option<String> {
            let rest = t.strip_prefix("fx:")?;
            let (slot, param) = rest.split_once(':')?;
            moves.iter().find(|(o, _)| o == slot).map(|(_, n)| format!("fx:{n}:{param}"))
        };
        for k in d.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
            let Some(t) = k.strip_prefix("auto:") else { continue };
            let Some(nt) = swap(t) else { continue };
            if let Some(v) = getv(d, &k) { d.insert(&format!("auto:{nt}"), v).unwrap(); }
            d.delete(&k).unwrap();
        }
        let prefix = format!("{track}/");
        for root in ["autoPts", "autoWr"] {
            let map = self.doc.get_map(root);
            for id in map.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
                let Some(LoroValue::List(l)) = getv(&map, &id) else { continue };
                let mut v: Vec<LoroValue> = l.iter().cloned().collect();
                let Some(LoroValue::String(r)) = v.first() else { continue };
                let Some(nt) = r.strip_prefix(&prefix).and_then(swap) else { continue };
                v[0] = LoroValue::from(format!("{prefix}{nt}").as_str());
                map.insert(&id, llist(v)).unwrap();
            }
        }
    }

    /// Which preset a rack (`rack:<id>`) or slot is now (after Save), or none.
    pub fn set_preset_ref(&mut self, track: &str, unit: &str, pref: Option<&Value>) {
        if self.shut(track) { return; }
        let Some(d) = self.fx_node(track) else { return };
        let m = match unit.strip_prefix("rack:") { Some(r) => Self::rack_map(&d, r), None => Self::fx_map(&d, unit) };
        let Some(m) = m else { return };
        match pref { Some(r) => { m.insert("preset", lv(&strip_info(r))).unwrap(); } None => { if m.get("preset").is_some() { m.delete("preset").unwrap(); } } }
        self.commit();
    }

    /// A macro's value, 0..1, and every parameter it turns (`map:<n>:<slot>:<param>` = [min, max]) at that value: one
    /// commit, so a knob's drag released is one Undo step.
    pub fn set_macro_value(&mut self, track: &str, rack: &str, n: i64, v: f64) {
        if self.shut(track) || !(0..MACROS).contains(&n) { return; }
        let Some(d) = self.fx_node(track) else { return };
        let Some(r) = Self::rack_map(&d, rack) else { return };
        let v = v.clamp(0.0, 1.0);
        r.insert(&format!("mv:{n}"), lnum(v)).unwrap();
        let prefix = format!("map:{n}:");
        for k in r.keys().map(|k| k.to_string()).collect::<Vec<_>>() {
            let Some(rest) = k.strip_prefix(&prefix) else { continue };
            let Some((slot, param)) = rest.split_once(':') else { continue };
            let Some(LoroValue::List(range)) = getv(&r, &k) else { continue };
            let num = |x: &LoroValue| matches!(x, LoroValue::Double(_) | LoroValue::I64(_));
            if range.len() < 2 || !num(&range[0]) || !num(&range[1]) { continue; }
            let (lo, hi) = (as_f(&range[0]), as_f(&range[1]));
            // Only plug-ins still in this rack (a moved one keeps its old mapping hidden, as the rack view does).
            let Some(m) = Self::fx_map(&d, slot) else { continue };
            if !matches!(getv(&m, "rack"), Some(LoroValue::String(r)) if r.as_str() == rack) { continue; }
            m.insert(&format!("p:{param}"), lnum(lo + (hi - lo) * v)).unwrap();
        }
        self.commit();
    }
}
