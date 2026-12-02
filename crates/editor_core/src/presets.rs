//! This person's rack and plug-in presets in the native editor (web arrange/presets.ts, web kept.ts). On the web they
//! live in the account (api `presets`) and are kept offline; the native editor keeps them in one JSON file in the
//! app's data folder (`presets.json`, next to `editor-prefs.json`), per person on this computer, never in a project.
//! Loading one copies it into the project (`Editor::place_preset`), so collaborators hear it without the file.
//! A preset's plug-in settings are named by hash (`sh`), as in the web's body. Saving keeps a copy of each beside the
//! list (`preset-states/<hash>`, as the web keeps them in the account at `preset/<user>/<hash>`), and loading puts
//! the ones a project lacks into it, so a preset sounds the same in any project.
use project::edit::presets::{preset_of, PresetBody};
use project::types::{FxSlot, Track};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The five collections of the Save sheet, Live-style colored folders (web collections.ts, first is Favorites).
pub const COLLECTIONS: [&str; 5] = ["Favorites", "Orange", "Yellow", "Green", "Blue"];

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// "rack" or "plugin".
    pub kind: String,
    pub name: String,
    /// A plug-in preset's plug-in, as `plugin_key`.
    pub plugin: Option<String>,
    /// Name, vendor and format of each plug-in in it.
    pub plugins: Vec<(String, String, String)>,
    /// Bit per collection.
    pub colors: i64,
    pub updated_at: f64,
    pub body: PresetBody,
}

/// One key for a plug-in in every format: maker and name, case and spacing aside (collections.ts pluginKey).
pub fn plugin_key(vendor: &str, name: &str) -> String { format!("{}\t{}", vendor.trim().to_lowercase(), name.trim().to_lowercase()) }

impl Entry {
    pub fn is_rack(&self) -> bool { self.kind == "rack" }
    fn to_json(&self) -> Value {
        json!({ "id": self.id, "kind": self.kind, "name": self.name, "plugin": self.plugin, "colors": self.colors, "updatedAt": self.updated_at,
                "plugins": self.plugins.iter().map(|(n, v, f)| json!({"name": n, "vendor": v, "format": f})).collect::<Vec<_>>(),
                "body": serde_json::to_value(&self.body).unwrap_or(Value::Null) })
    }
    /// One of the old window's kept entries (presets.ts PresetEntry with its body): the same shape presets.json keeps.
    pub fn from_web(v: &Value) -> Option<Entry> { Self::from_json(v) }
    fn from_json(v: &Value) -> Option<Entry> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let body: PresetBody = serde_json::from_value(v.get("body")?.clone()).ok()?;
        if body.slots.is_empty() { return None; }
        Some(Entry {
            id: s("id")?, kind: s("kind").filter(|k| k == "rack" || k == "plugin")?, name: s("name")?, plugin: s("plugin"),
            plugins: v.get("plugins").and_then(Value::as_array).map(|a| a.iter().filter_map(|p| {
                let g = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
                Some((g("name")?, g("vendor")?, g("format")?))
            }).collect()).unwrap_or_default(),
            colors: v.get("colors").and_then(Value::as_i64).unwrap_or(0) & 31,
            updated_at: v.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0),
            body,
        })
    }
    /// The `preset` a rack or slot keeps in the project (model.ts PresetRef): which preset it came from, and the
    /// preset as loaded or last saved, for Changed and Back To.
    pub fn pref(&self, by: &str) -> Value {
        json!({ "id": self.id, "name": self.name, "by": by, "base": serde_json::to_value(&self.body).unwrap_or(Value::Null) })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Store {
    pub entries: Vec<Entry>,
    path: Option<PathBuf>,
    /// A memory store's kept plug-in settings (a file store keeps them in `preset-states/`).
    kept: BTreeMap<String, Vec<u8>>,
}

/// A settings hash as the project names them (SHA-256, 64 lowercase hex), so safe as a file name.
fn hash_ok(h: &str) -> bool { h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }
/// Bytes kept or handed on only under their own hash: a project whose bytes don't match never spreads them.
fn bytes_ok(h: &str, b: &[u8]) -> bool { project::audio::sha256_hex(b) == h }

impl Store {
    pub fn default_path() -> PathBuf { crate::session::default_data_dir().join("presets.json") }
    /// The person's presets on this computer; a missing or broken file is an empty list.
    pub fn load() -> Store { Store::at(Self::default_path()) }
    pub fn at(path: PathBuf) -> Store {
        let entries = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.get("presets").and_then(Value::as_array).map(|a| a.iter().filter_map(Entry::from_json).collect()))
            .unwrap_or_default();
        let mut s = Store { entries, path: Some(path), kept: BTreeMap::new() };
        s.sort();
        s
    }
    /// A store that is never written (tests, no data folder).
    pub fn memory() -> Store { Store::default() }
    fn sort(&mut self) { self.entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())); }
    /// A failure (a read-only folder) only means it isn't remembered.
    pub fn save(&self) {
        let Some(p) = &self.path else { return };
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let v = json!({ "v": 1, "presets": self.entries.iter().map(Entry::to_json).collect::<Vec<_>>() });
        // Written beside and renamed over, so a crash mid-write never empties the list.
        if let Ok(b) = serde_json::to_vec_pretty(&v) {
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, p); }
        }
    }

    fn states_dir(&self) -> Option<PathBuf> { self.path.as_ref().and_then(|p| p.parent()).map(|d| d.join("preset-states")) }
    /// Keeps a copy of the settings the body names (from the project's `states`), so it loads in other projects.
    pub fn keep_states(&mut self, body: &PresetBody, states: &BTreeMap<String, Vec<u8>>) {
        let dir = self.states_dir();
        if let Some(d) = &dir { let _ = std::fs::create_dir_all(d); }
        for h in body.slots.iter().filter_map(|s| s.sh.as_deref()).filter(|h| hash_ok(h)) {
            let Some(b) = states.get(h).filter(|b| bytes_ok(h, b)) else { continue };
            match &dir {
                Some(d) => {
                    let f = d.join(h);
                    if f.exists() { continue; }
                    let tmp = d.join(format!("{h}.tmp"));
                    if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, &f); }
                }
                None => { self.kept.entry(h.to_string()).or_insert_with(|| b.clone()); }
            }
        }
    }
    /// The settings the body names that `have` (the project's) lacks and this store keeps.
    pub fn states_for(&self, body: &PresetBody, have: &BTreeMap<String, Vec<u8>>) -> Vec<(String, Vec<u8>)> {
        let dir = self.states_dir();
        let mut out: Vec<(String, Vec<u8>)> = vec![];
        for h in body.slots.iter().filter_map(|s| s.sh.as_deref()).filter(|h| hash_ok(h) && !have.contains_key(*h)) {
            if out.iter().any(|(k, _)| k == h) { continue; }
            let b = match &dir { Some(d) => std::fs::read(d.join(h)).ok(), None => self.kept.get(h).cloned() };
            if let Some(b) = b.filter(|b| bytes_ok(h, b)) { out.push((h.to_string(), b)); }
        }
        out
    }

    pub fn get(&self, id: &str) -> Option<&Entry> { self.entries.iter().find(|e| e.id == id) }
    pub fn racks(&self) -> Vec<&Entry> { self.entries.iter().filter(|e| e.is_rack()).collect() }
    /// Plug-in presets for this plug-in in this format (settings don't load across formats).
    pub fn for_plugin(&self, s: &FxSlot) -> Vec<&Entry> {
        let k = plugin_key(&s.vendor, &s.name);
        self.entries.iter().filter(|e| !e.is_rack() && e.plugin.as_deref() == Some(k.as_str()) && e.plugins.first().is_some_and(|p| p.2 == s.format)).collect()
    }
    /// The preset with this name among these kinds (a save over it replaces it).
    pub fn named(&self, rack: bool, plugin: Option<&str>, name: &str) -> Option<&Entry> {
        let n = name.trim().to_lowercase();
        self.entries.iter().find(|e| e.is_rack() == rack && e.plugin.as_deref() == plugin && e.name.to_lowercase() == n)
    }

    /// Saves the rack (`rack:<id>`) or plug-in of `t` as a preset called `name` (a same-named one is replaced).
    /// Returns it; None when the unit isn't there.
    pub fn save_unit(&mut self, t: &Track, unit: &str, name: &str, colors: i64, id: String, now: f64, states: &BTreeMap<String, Vec<u8>>) -> Option<Entry> {
        let body = preset_of(t, unit)?;
        let rack = unit.starts_with("rack:");
        let name: String = name.trim().chars().take(64).collect();
        if name.is_empty() { return None; }
        let plugin = if rack { None } else { t.fx.iter().find(|s| s.key == unit).map(|s| plugin_key(&s.vendor, &s.name)) };
        // Replaces a same-named one of the same plug-in and format only (settings don't load across formats).
        let format = if rack { None } else { t.fx.iter().find(|s| s.key == unit).map(|s| s.format.clone()) };
        let n = name.to_lowercase();
        let id = self.entries.iter()
            .find(|e| e.is_rack() == rack && e.plugin == plugin && e.name.to_lowercase() == n && format.as_ref().is_none_or(|f| e.plugins.first().is_some_and(|p| &p.2 == f)))
            .map(|e| e.id.clone()).unwrap_or(id);
        let e = Entry {
            id: id.clone(), kind: if rack { "rack" } else { "plugin" }.into(), name, plugin,
            plugins: body.slots.iter().map(|s| (s.name.clone(), s.vendor.clone(), s.format.clone())).collect(),
            colors: colors & 31, updated_at: now, body,
        };
        self.keep_states(&e.body, states);
        self.entries.retain(|x| x.id != id);
        self.entries.push(e.clone());
        self.sort();
        self.save();
        Some(e)
    }
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let name: String = name.trim().chars().take(64).collect();
        let Some(e) = self.entries.iter_mut().find(|e| e.id == id) else { return false };
        if name.is_empty() { return false; }
        e.name = name;
        self.sort();
        self.save();
        true
    }
    pub fn delete(&mut self, id: &str) {
        self.entries.retain(|e| e.id != id);
        self.save();
    }
}

/// What Compare does on a press (web presets.ts `backToPreset` with `keepEdits`).
#[derive(Clone, Debug, PartialEq)]
pub enum CompareStep {
    /// Put the preset as loaded (or last saved) in the rack; hold the edits until the next press.
    Show(PresetBody),
    /// Put the held edits back.
    Restore(PresetBody),
}

/// Compare, as Pro Tools': the edits wait here while the rack plays the preset as saved. One rack at a time; held per
/// track and rack unit (`rack:<id>`, the key the preset came back as).
#[derive(Clone, Debug, Default)]
pub struct Compare { held: Option<(String, String, PresetBody)> }

impl Compare {
    /// Whether Compare is lit for this unit: its edits are held and the rack still plays the preset as saved.
    /// `changed` is "differs from the preset as loaded now".
    pub fn showing(&self, track: &str, unit: &str, changed: bool) -> bool {
        !changed && self.held.as_ref().is_some_and(|h| h.0 == track && h.1 == unit)
    }
    /// Greyed out: no edits since loading and nothing held.
    pub fn disabled(&self, track: &str, unit: &str, changed: bool) -> bool { !changed && !self.showing(track, unit, changed) }
    /// A press. `now` is the unit's settings now, `base` the preset as saved. None when there is nothing to compare.
    pub fn press(&mut self, track: &str, unit: &str, changed: bool, now: Option<PresetBody>, base: Option<&PresetBody>) -> Option<CompareStep> {
        if self.showing(track, unit, changed) {
            return self.held.take().map(|h| CompareStep::Restore(h.2));
        }
        // Editing while comparing ends it: the new edits win over the held ones.
        self.held = None;
        let (now, base) = (now?, base?);
        if !changed { return None; }
        self.held = Some((track.to_string(), unit.to_string(), now));
        Some(CompareStep::Show(base.clone()))
    }
    /// The preset load gave the unit a new key: the held edits follow it.
    pub fn rekey(&mut self, unit: &str) { if let Some(h) = &mut self.held { h.1 = unit.to_string(); } }
    /// The unit was replaced or saved: its compare ends (another unit's stays).
    pub fn forget(&mut self, track: &str, unit: &str) {
        if self.held.as_ref().is_some_and(|h| h.0 == track && h.1 == unit) { self.held = None; }
    }
    /// Edits made while comparing (or a Save) end the compare.
    pub fn settle(&mut self, track: &str, unit: &str, changed: bool) {
        if changed && self.held.as_ref().is_some_and(|h| h.0 == track && h.1 == unit) { self.held = None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::types::{FxRack, FxSlot};

    fn track() -> Track {
        let s = |k: &str, rack: Option<&str>, pos: f64| FxSlot { key: k.into(), plugin: format!("au:{k}"), name: k.to_uppercase(), vendor: "Apple".into(), format: "au".into(), rack: rack.map(str::to_string), pos, ..Default::default() };
        let rack = FxRack { id: "r".into(), name: "Space".into(), show_macros: true, ..rack0() };
        Track { id: "t".into(), fx: vec![s("a", None, 0.0), s("b", Some("r"), 1.0), s("c", Some("r"), 2.0)], racks: vec![rack], ..Default::default() }
    }
    fn rack0() -> FxRack {
        FxRack { id: String::new(), name: String::new(), bypass: false, folded: false, show_macros: false, show_devices: true, macro_count: 0, macros: vec![], preset: None, extra: Default::default() }
    }

    #[test]
    fn saves_replaces_by_name_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("presets.json");
        let mut s = Store::at(p.clone());
        assert!(s.entries.is_empty());
        let t = track();
        let r = s.save_unit(&t, "rack:r", "Space Verb", 0b101, "p1".into(), 1.0, &BTreeMap::new()).unwrap();
        assert_eq!((r.kind.as_str(), r.plugins.len(), r.colors), ("rack", 2, 5));
        let one = s.save_unit(&t, "a", "Clean", 0, "p2".into(), 2.0, &BTreeMap::new()).unwrap();
        assert_eq!(one.plugin.as_deref(), Some("apple\ta"));
        // Same name: replaced, the id stays.
        let again = s.save_unit(&t, "rack:r", " space verb ", 1, "p3".into(), 3.0, &BTreeMap::new()).unwrap();
        assert_eq!((again.id.as_str(), s.entries.len()), ("p1", 2));
        let back = Store::at(p);
        assert_eq!(back.entries.len(), 2);
        assert_eq!(back.racks().len(), 1);
        assert_eq!(back.for_plugin(&t.fx[0]).len(), 1);
        assert_eq!(back.for_plugin(&t.fx[1]).len(), 0, "another plug-in's presets don't list");
        assert_eq!(back.get("p1").unwrap().colors, 1);
    }

    #[test]
    fn settings_travel_with_the_preset_to_another_project() {
        let dir = tempfile::tempdir().unwrap();
        let h = project::audio::sha256_hex(b"verb");
        let mut t = track();
        t.fx[1].state_hash = Some(h.clone());
        t.fx[2].state_hash = Some("../evil".into());
        t.fx[0].state_hash = Some(project::audio::sha256_hex(b"real"));
        // Slot a's bytes don't match their hash (a damaged project): never kept.
        let here = BTreeMap::from([(h.clone(), b"verb".to_vec()), ("../evil".to_string(), b"x".to_vec()), (project::audio::sha256_hex(b"real"), b"fake".to_vec())]);
        let mut s = Store::at(dir.path().join("presets.json"));
        let e = s.save_unit(&t, "rack:r", "Space", 0, "p1".into(), 1.0, &here).unwrap();
        // Another project (a fresh store reading the same folder) gets the settings it lacks, never a path.
        let back = Store::at(dir.path().join("presets.json"));
        assert_eq!(back.states_for(&back.get("p1").unwrap().body, &BTreeMap::new()), vec![(h.clone(), b"verb".to_vec())]);
        assert!(back.states_for(&e.body, &here).is_empty(), "a project that has them gets nothing");
        assert!(!dir.path().join("evil").exists());
        let one = s.save_unit(&t, "a", "Clean", 0, "p2".into(), 2.0, &here).unwrap();
        assert!(back.states_for(&one.body, &BTreeMap::new()).is_empty(), "bytes that don't match their hash stay behind");
        // A memory store keeps them in memory.
        let mut m = Store::memory();
        m.keep_states(&e.body, &here);
        assert_eq!(m.states_for(&e.body, &BTreeMap::new()).len(), 1);
    }

    #[test]
    fn rename_delete_and_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("presets.json");
        std::fs::write(&p, "not json").unwrap();
        let mut s = Store::at(p);
        assert!(s.entries.is_empty());
        s.save_unit(&track(), "a", "Clean", 0, "p1".into(), 1.0, &BTreeMap::new()).unwrap();
        assert!(s.rename("p1", "Dirty") && !s.rename("p1", "  ") && !s.rename("nope", "x"));
        assert_eq!(s.get("p1").unwrap().name, "Dirty");
        s.delete("p1");
        assert!(s.entries.is_empty());
    }

    #[test]
    fn compare_toggles_between_edits_and_the_saved_preset() {
        let t = track();
        let base = preset_of(&t, "rack:r").unwrap();
        let mut edited = base.clone();
        edited.rack.as_mut().unwrap().name = "Edited".into();
        let mut c = Compare::default();
        // No edits: greyed out, a press does nothing.
        assert!(c.disabled("t", "rack:r", false));
        assert_eq!(c.press("t", "rack:r", false, Some(base.clone()), Some(&base)), None);
        // Edited: enabled, shows the saved preset and holds the edits.
        assert!(!c.disabled("t", "rack:r", true));
        assert_eq!(c.press("t", "rack:r", true, Some(edited.clone()), Some(&base)), Some(CompareStep::Show(base.clone())));
        c.rekey("rack:r2");
        // The rack now plays the preset: lit, enabled, and a press restores the edits.
        assert!(c.showing("t", "rack:r2", false) && !c.disabled("t", "rack:r2", false));
        assert!(!c.showing("t", "rack:other", false));
        assert_eq!(c.press("t", "rack:r2", false, Some(base.clone()), Some(&base)), Some(CompareStep::Restore(edited.clone())));
        assert!(!c.showing("t", "rack:r2", false));
        // Editing while comparing ends it.
        c.press("t", "rack:r", true, Some(edited.clone()), Some(&base));
        c.settle("t", "rack:r", true);
        assert!(c.disabled("t", "rack:r", false));
    }
}
