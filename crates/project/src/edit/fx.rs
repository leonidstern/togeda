//! A track's plug-in chain and racks (model.ts "Plug-in slots"): each slot is a map under the track key `fx:<key>`
//! (so two people inserting, bypassing or moving plug-ins merge), a rack is `rack:<id>`; positions are `pos` numbers,
//! a rack's slots carry its id in `rack`. Removing marks `deleted` ({by, at}), as the page does, so Undo and a
//! collaborator's edit of the same slot meet in one map. Every function is one commit unless it takes `commit`.
use super::*;
use crate::read::read_fx;

/// What a new slot is (the plug-in's id from the app's scan, and how it shows).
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
        if self.shut(track) { return false; }
        let Some(d) = self.fx_node(track) else { return false };
        let ps: Vec<f64> = Self::chain(&d).iter().map(|x| x.pos).collect();
        let pos = if s.inst { ps.iter().cloned().fold(1.0, f64::min) - 1.0 } else { ps.iter().cloned().fold(-1.0, f64::max) + 1.0 };
        let m = d.insert_container(&format!("fx:{}", s.key), LoroMap::new()).unwrap();
        for (k, v) in [("plugin", s.plugin.as_str()), ("name", &s.name), ("vendor", &s.vendor), ("format", &s.format)] { m.insert(k, v).unwrap(); }
        m.insert("bypass", false).unwrap();
        m.insert("pos", lnum(pos)).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        if s.inst { m.insert("inst", true).unwrap(); }
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    /// Gives a slot a Togeda kit's state (kit.rs `state`): AUSampler's zones, `kit` set so the app fills in its files.
    pub fn set_kit(&mut self, track: &str, key: &str, state: &str, commit: bool) -> bool {
        if self.shut(track) || state.len() > super::kit::MAX_FX_STATE { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return false };
        m.insert("state", state).unwrap();
        if m.get("sh").is_some() { m.insert("sh", LoroValue::Null).unwrap(); }
        m.insert("kit", true).unwrap();
        m.insert("by", self.user.as_str()).unwrap();
        if commit { self.commit(); } else { self.touch(); }
        true
    }
    pub fn set_fx_bypass(&mut self, track: &str, key: &str, bypass: bool) {
        if self.shut(track) { return; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        m.insert("bypass", bypass).unwrap();
        self.commit();
    }
    /// Folds a device to a strip in the chain, or opens it (not refused on a protected track: it's only the view).
    pub fn set_fx_folded(&mut self, track: &str, key: &str, folded: bool) {
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        if folded { m.insert("folded", true).unwrap(); } else { m.delete("folded").unwrap(); }
        self.commit();
    }
    /// Puts a slot at `index` in its chain (0 is first), as a drag drops it.
    pub fn place_fx(&mut self, track: &str, key: &str, index: usize, commit: bool) {
        if self.shut(track) { return; }
        let Some(d) = self.fx_node(track) else { return };
        let Some(m) = Self::fx_map(&d, key) else { return };
        let rest: Vec<FxSlot> = Self::chain(&d).into_iter().filter(|s| s.key != key).collect();
        let i = index.min(rest.len());
        let before = i.checked_sub(1).map(|j| rest[j].pos);
        let after = rest.get(i).map(|s| s.pos);
        let pos = match (before, after) { (None, a) => a.unwrap_or(0.0) - 1.0, (Some(b), None) => b + 1.0, (Some(b), Some(a)) => (b + a) / 2.0 };
        if getv(&m, "pos").map(|v| matches!(v, LoroValue::I64(x) if x as f64 == pos) || matches!(v, LoroValue::Double(x) if x == pos)).unwrap_or(false) { return; }
        m.insert("pos", lnum(pos)).unwrap();
        if commit { self.commit(); } else { self.touch(); }
    }
    /// Moves a slot, or a whole rack (`rack:<id>`), so it starts at `index` in the chain as it is without it. A slot
    /// dropped between two slots of one rack joins that rack; dropped anywhere else, it leaves its rack. A rack dropped
    /// inside another rack goes after it.
    pub fn place_unit(&mut self, track: &str, unit: &str, index: usize) {
        if self.shut(track) { return; }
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
        self.commit();
    }
    /// Removes slots and racks (`rack:<id>`, with their plug-ins) as one commit: Delete in the chain.
    pub fn remove_units(&mut self, track: &str, units: &[String]) {
        if self.shut(track) { return; }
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
        if self.shut(track) { return None; }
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
        if self.shut(track) { return; }
        let Some(d) = self.fx_node(track) else { return };
        for s in Self::chain(&d) {
            if s.rack.as_deref() == Some(rack) { if let Some(m) = Self::fx_map(&d, &s.key) { m.delete("rack").unwrap(); } }
        }
        if let Some(r) = Self::rack_map(&d, rack) { let g = self.gone(); r.insert("deleted", g).unwrap(); }
        self.commit();
    }
    pub fn set_rack(&mut self, track: &str, rack: &str, f: RackFields) {
        if self.shut(track) { return; }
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
    pub fn move_rack(&mut self, track: &str, rack: &str, dir: i32) {
        let Some(d) = self.fx_node(track) else { return };
        let fx = Self::chain(&d);
        // Units in order: a loose slot is its own, a rack's slots one.
        let mut units: Vec<String> = vec![];
        for s in &fx {
            let u = s.rack.as_ref().map_or(s.key.clone(), |r| format!("rack:{r}"));
            if units.last() != Some(&u) { units.push(u); }
        }
        let me = format!("rack:{rack}");
        let Some(i) = units.iter().position(|u| *u == me) else { return };
        let j = i as i64 + dir as i64;
        if j < 0 || j as usize >= units.len() { return; }
        // Where the rack starts in the chain without it, after the move.
        let without: Vec<&String> = units.iter().filter(|u| **u != me).collect();
        let size = |u: &str| match u.strip_prefix("rack:") { Some(r) => fx.iter().filter(|s| s.rack.as_deref() == Some(r)).count(), None => 1 };
        let at: usize = without[..j as usize].iter().map(|u| size(u)).sum();
        self.place_unit(track, &me, at);
    }
    /// Swaps a plug-in for another, as Live's hot-swap: the new one takes the old one's place, rack and on/off, under a
    /// new key (the app loads it fresh); its settings start empty.
    pub fn swap_fx(&mut self, track: &str, key: &str, s: &NewFx) {
        if self.shut(track) { return; }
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
    /// A plug-in parameter's value (0..1), as a knob or the plug-in's window sets it. `commit` false while a drag goes on.
    pub fn set_fx_param(&mut self, track: &str, key: &str, param: &str, v: f64, commit: bool) {
        if self.shut(track) { return; }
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
        if self.shut(track) { return true; }
        let laned = self.laned_params(track, key);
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
        if self.shut(track) { return; }
        let laned = self.laned_params(track, key);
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
    /// The preset or sound a slot was last set from (model.ts setSurfed, `was` left as it is). No commit: the settings
    /// written next commit with it, as one step.
    pub fn set_surfed(&mut self, track: &str, key: &str, preset: &Value) {
        if self.shut(track) { return; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, key)) else { return };
        m.insert("preset", lv(preset)).unwrap();
    }
    /// A macro's value, 0..1 (the caller moves the mapped parameters). `commit` false while a drag goes on.
    pub fn set_macro(&mut self, track: &str, rack: &str, n: i64, v: f64, commit: bool) {
        if self.shut(track) || !(0..MACROS).contains(&n) { return; }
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
        if self.shut(track) || !(0..MACROS).contains(&n) { return; }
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
        if self.shut(track) { return; }
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        let key = format!("map:{n}:{slot}:{param}");
        if r.get(&key).is_none() { return; }
        r.insert(&key, llist(vec![lnum(min.clamp(0.0, 1.0)), lnum(max.clamp(0.0, 1.0))])).unwrap();
        self.commit();
    }
    pub fn unmap_macro(&mut self, track: &str, rack: &str, n: i64, slot: &str, param: &str) {
        if self.shut(track) { return; }
        let Some(r) = self.fx_node(track).and_then(|d| Self::rack_map(&d, rack)) else { return };
        let k = format!("map:{n}:{slot}:{param}");
        if r.get(&k).is_some() { r.delete(&k).unwrap(); }
        self.commit();
    }
}
