//! What's on a controller's knobs and keys for a plug-in (pick 2): AutoMap's proposal until the person (or the o11
//! app) puts their own, which is kept per person per plug-in (`controller-maps.json` in their settings folder), so a
//! Diva maps the same in every project and every track. Never in the project: a collaborator's controller is theirs.
use super::automap::{self, Shape};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// "on" is the slot's own on/off (its bypass); anything else a parameter's id.
pub const DEVICE_ON: &str = "on";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotMap {
    pub knobs: Vec<Option<String>>,
    pub keys: Vec<Option<String>>,
    /// The person's, not AutoMap's.
    pub user: bool,
}

impl SlotMap {
    /// AutoMap's proposal for a plug-in's parameters (`automated`: the ids with a lane in the project).
    pub fn auto(list: &[applink::msg::Param], automated: &dyn Fn(&str) -> bool) -> SlotMap {
        let ps = automap::from_params(list, automated);
        let m = automap::propose(&ps, &Shape::default());
        let id = |i: Option<usize>| i.map(|i| if i == 0 { DEVICE_ON.to_string() } else { list[i - 1].id.clone() });
        SlotMap { knobs: m.knobs.into_iter().map(id).collect(), keys: m.keys.into_iter().map(id).collect(), user: false }
    }
    fn to_json(&self) -> Value { json!({ "knobs": self.knobs, "keys": self.keys }) }
    fn read(v: &Value) -> Option<SlotMap> {
        let list = |k: &str| -> Option<Vec<Option<String>>> { Some(v.get(k)?.as_array()?.iter().take(64).map(|x| x.as_str().map(str::to_string)).collect()) };
        Some(SlotMap { knobs: list("knobs")?, keys: list("keys")?, user: true })
    }
}

/// The person's maps, by plug-in (its id, as a slot's `plugin`).
#[derive(Clone, Debug, Default)]
pub struct Maps { pub by_plugin: BTreeMap<String, SlotMap> }

impl Maps {
    pub fn parse(text: &str) -> Maps {
        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let by_plugin = v.get("plugins").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, m)| Some((k.clone(), SlotMap::read(m)?))).collect()).unwrap_or_default();
        Maps { by_plugin }
    }
    pub fn to_json(&self) -> String {
        let o: serde_json::Map<String, Value> = self.by_plugin.iter().map(|(k, m)| (k.clone(), m.to_json())).collect();
        serde_json::to_string_pretty(&json!({ "plugins": o })).unwrap_or_default()
    }
    /// The map for a plug-in: the person's, else AutoMap's.
    pub fn for_plugin(&self, plugin: &str, list: &[applink::msg::Param], automated: &dyn Fn(&str) -> bool) -> SlotMap {
        self.by_plugin.get(plugin).cloned().unwrap_or_else(|| SlotMap::auto(list, automated))
    }
    /// The person's own map from now on (None: back to AutoMap).
    pub fn put(&mut self, plugin: &str, map: Option<SlotMap>) {
        match map { Some(mut m) => { m.user = true; self.by_plugin.insert(plugin.to_string(), m); } None => { self.by_plugin.remove(plugin); } }
    }
    pub fn path() -> PathBuf { crate::prefs::own_file("controller-maps.json") }
    pub fn load() -> Maps { std::fs::read_to_string(Self::path()).map(|t| Maps::parse(&t)).unwrap_or_default() }
    pub fn save(&self) {
        let p = Self::path();
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = p.with_extension("json.new");
        if std::fs::write(&tmp, self.to_json()).is_ok() { let _ = std::fs::rename(&tmp, &p); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(i: i64, id: &str, name: &str, steps: i64) -> applink::msg::Param {
        applink::msg::Param { i, id: id.into(), name: name.into(), unit: String::new(), v: 0.5, text: String::new(), steps, def: None }
    }

    #[test]
    fn automap_puts_a_synth_in_order_and_device_on_on_key_16() {
        let list = vec![p(0, "a", "Filter Cutoff", 0), p(1, "b", "Osc 1 Wave", 0), p(2, "c", "Amp Attack", 0), p(3, "d", "Filter Type", 1), p(4, "e", "Volume", 0)];
        let m = SlotMap::auto(&list, &|_| false);
        assert_eq!(m.knobs[..3], [Some("b".into()), Some("a".into()), Some("c".into())], "sound's order: oscillator, filter, amp");
        assert_eq!(m.knobs[15].as_deref(), Some("e"), "knob 16 is the volume");
        assert_eq!(m.keys[15].as_deref(), Some(DEVICE_ON));
        assert_eq!(m.keys[1].as_deref(), Some("d"), "Filter Type under the filter's first knob");
        assert!(!m.user);
    }

    #[test]
    fn a_persons_map_is_kept_by_plugin() {
        let mut maps = Maps::default();
        let list = vec![p(0, "a", "Cutoff", 0)];
        maps.put("AU:Diva", Some(SlotMap { knobs: vec![Some("a".into()), None], keys: vec![None], user: false }));
        let back = Maps::parse(&maps.to_json());
        let m = back.for_plugin("AU:Diva", &list, &|_| false);
        assert_eq!((m.knobs.clone(), m.user), (vec![Some("a".into()), None], true));
        assert!(!back.for_plugin("AU:Other", &list, &|_| false).user);
        let mut back = back;
        back.put("AU:Diva", None);
        assert!(back.by_plugin.is_empty());
        assert!(Maps::parse("not json").by_plugin.is_empty());
    }
}
