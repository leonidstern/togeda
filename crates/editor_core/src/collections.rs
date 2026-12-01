//! Plug-in collections (web collections.ts, Live's five colored folders): which plug-ins are in which, kept per person
//! as one pref `collections` = `{n: [names the person gave], m: {plug-in key: bit per collection}}`, the web's shape.
//! A plug-in is known by its maker and name, so it stays in a collection in every format and through rescans.
use crate::presets::{plugin_key, COLLECTIONS};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The most plug-ins the collections hold in all (the account keeps them in its sign-in token on the web).
pub const MAX_MEMBERS: usize = 100;
const ALL: u32 = (1 << COLLECTIONS.len()) - 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collections { pub names: Vec<String>, pub members: BTreeMap<String, u32> }

impl Collections {
    pub fn from_json(v: &Value) -> Collections {
        let names = (0..COLLECTIONS.len()).map(|i| v["n"][i].as_str().unwrap_or("").trim().chars().take(24).collect()).collect();
        let mut members = BTreeMap::new();
        if let Some(m) = v["m"].as_object() {
            for (k, b) in m {
                let bits = b.as_u64().unwrap_or(0) as u32 & ALL;
                if members.len() < MAX_MEMBERS && k.contains('\t') && k.len() < 300 && bits != 0 { members.insert(k.clone(), bits); }
            }
        }
        Collections { names, members }
    }
    pub fn to_json(&self) -> Value { json!({ "n": self.names, "m": self.members }) }
    pub fn load() -> Collections { crate::prefs::get("collections").map(|v| Collections::from_json(&v)).unwrap_or_default() }
    pub fn save(&self) { crate::prefs::set("collections", self.to_json()); }
    /// The name the person gave collection `i`, else the default.
    pub fn name(&self, i: usize) -> String {
        self.names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| COLLECTIONS[i].to_string())
    }
    pub fn has(&self, vendor: &str, name: &str, i: usize) -> bool { self.members.get(&plugin_key(vendor, name)).is_some_and(|b| b & (1 << i) != 0) }
    /// Plug-ins in collection `i`.
    pub fn count(&self, i: usize) -> usize { self.members.values().filter(|b| *b & (1 << i) != 0).count() }
    /// Puts a plug-in in collection `i` or takes it out; `None` takes it out of all. False when the collections are full.
    pub fn toggle(&mut self, vendor: &str, name: &str, i: Option<usize>) -> bool {
        let k = plugin_key(vendor, name);
        let bits = match i { None => 0, Some(i) => self.members.get(&k).copied().unwrap_or(0) ^ (1 << i) };
        if bits != 0 && !self.members.contains_key(&k) && self.members.len() >= MAX_MEMBERS { return false; }
        if bits == 0 { self.members.remove(&k); } else { self.members.insert(k, bits); }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plugin_joins_and_leaves_in_every_format() {
        let mut c = Collections::default();
        assert!(c.toggle("Valhalla DSP", "VintageVerb", Some(0)));
        assert!(c.has(" valhalla dsp", "vintageverb ", 0));
        assert_eq!(c.count(0), 1);
        c.toggle("Valhalla DSP", "VintageVerb", Some(2));
        assert!(c.has("Valhalla DSP", "VintageVerb", 2));
        c.toggle("Valhalla DSP", "VintageVerb", None);
        assert_eq!(c.count(0) + c.count(2), 0);
    }
    #[test]
    fn it_reads_and_writes_the_webs_shape() {
        let mut c = Collections::default();
        c.toggle("A", "B", Some(4));
        c.names = vec!["".into(), "Drums".into(), "".into(), "".into(), "".into()];
        let back = Collections::from_json(&c.to_json());
        assert_eq!(back, c);
        assert_eq!(back.name(1), "Drums");
        assert_eq!(back.name(0), "Favorites");
    }
}
