//! Settings changed inside a plug-in's own window count (web client.ts "editor", panel.ts `saveState`, model.ts
//! `setFxStateHash` and `syncParams`; Leo 2026-11-28, "i made different presets from omni, its not count as changes?"):
//! a patch or preset loaded there moves no parameter, so the app is asked for the plug-in's settings when the window
//! closes and every 3 s while one is open, and the project only changes when they did. A read that says what the slot
//! holds already writes nothing: no edit, no Undo step.
use applink::msg::{ClientMsg, ParamInfo, ServerMsg};
use base64::Engine as _;
use project::types::{FxSlot, Song};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// How often an open window's settings are read.
pub const POLL_SECS: u64 = 3;
/// What the project keeps of a plug-in's parameters (`info`).
const MAX_INFO: usize = 512;
/// What a settings blob may be (the api's limit; the project file keeps it by hash).
const MAX_STATE_BYTES: usize = 4 << 20;

/// One answer of the app: a slot's settings (base64) and parameters as the plug-in reports them.
#[derive(Clone, Debug, PartialEq)]
pub struct Read { pub track: String, pub key: String, pub plugin: String, pub data: String, pub params: Vec<ParamInfo> }

/// The plug-in windows that are open and the reads waiting to be written.
#[derive(Default, Debug)]
pub struct Windows {
    open: BTreeSet<(String, String)>,
    /// Slots the app said changed (`dirty`: a knob turned in the plug-in's own window): read on the next poll.
    dirty: BTreeSet<(String, String)>,
    reads: Vec<Read>,
    /// Slots that surf presets (surf.rs): what they report is a sound being tried, not the project's.
    surfing: BTreeSet<(String, String)>,
}

/// A print's copy (`render:`) or Render with Plug-in's preview (`preview:`): its settings aren't the project's.
fn not_the_projects(track: &str) -> bool { track.starts_with("render:") || track.starts_with("preview:") }

impl Windows {
    /// Folds one message in; what to send the app back (a closed window's last read).
    pub fn take(&mut self, msg: &ServerMsg) -> Vec<ClientMsg> {
        match msg {
            ServerMsg::Editor { track, key, open } => {
                let k = (track.clone(), key.clone());
                if *open { self.open.insert(k); } else {
                    self.open.remove(&k);
                    return vec![ClientMsg::State { track: track.clone(), key: key.clone(), req: None }];
                }
            }
            ServerMsg::Dirty { track, key } if !not_the_projects(track) => { self.dirty.insert((track.clone(), key.clone())); }
            // Our own asks carry no `req`; a print's or preset's reply is somebody else's.
            ServerMsg::State { track, key, plugin, data, params, req: None } if !not_the_projects(track) && !self.surfing.contains(&(track.clone(), key.clone())) => {
                self.reads.push(Read { track: track.clone(), key: key.clone(), plugin: plugin.clone(), data: data.clone(), params: params.clone() });
            }
            _ => {}
        }
        vec![]
    }
    /// A slot's window is open (as the app last said).
    pub fn is_open(&self, track: &str, key: &str) -> bool { self.open.contains(&(track.to_string(), key.to_string())) }
    /// How many plug-in windows are open: Track View redraws when it changes, so a card's window button lights.
    pub fn open_len(&self) -> usize { self.open.len() }
    /// Tracks with a plug-in window open (their tracks play with a short lead in Native: focus.rs).
    pub fn open_tracks(&self) -> impl Iterator<Item = &str> { self.open.iter().map(|(t, _)| t.as_str()).filter(|t| !not_the_projects(t)) }
    /// Whether a slot surfs presets (what its window moves is a sound being tried, not the project's).
    pub fn is_surfing(&self, track: &str, key: &str) -> bool { self.surfing.contains(&(track.to_string(), key.to_string())) }
    /// A slot starts or ends surfing: its window's reads are left alone meanwhile (and those waiting are dropped).
    pub fn set_surfing(&mut self, track: &str, key: &str, on: bool) {
        let k = (track.to_string(), key.to_string());
        if on { self.reads.retain(|r| (&r.track, &r.key) != (&k.0, &k.1)); self.surfing.insert(k); } else { self.surfing.remove(&k); }
    }
    /// The project's settings for a slot went to its plug-in (`setState`): reads taken before are of what it held then.
    pub fn forget(&mut self, track: &str, key: &str) { self.reads.retain(|r| (r.track.as_str(), r.key.as_str()) != (track, key)); }
    /// Every 3 s: the settings of each open window, and of each slot the app said changed since (not while surfing).
    pub fn poll(&mut self) -> Vec<ClientMsg> {
        let dirty = std::mem::take(&mut self.dirty);
        self.open.iter().chain(dirty.iter().filter(|k| !self.open.contains(*k))).filter(|k| !self.surfing.contains(*k)).map(|(t, k)| ClientMsg::State { track: t.clone(), key: k.clone(), req: None }).collect::<Vec<_>>()
    }
    /// Before the project lets go of the engine (a tab sent behind, Quit, a new Engine Rate): every open window and every
    /// slot the app said changed is asked once more, so nothing set there since the last poll is lost. The slots asked.
    pub fn ask_last(&mut self) -> (Vec<ClientMsg>, BTreeSet<(String, String)>) {
        let keys: BTreeSet<(String, String)> = std::mem::take(&mut self.dirty).into_iter().chain(self.open.iter().cloned())
            .filter(|k| !self.surfing.contains(k) && !not_the_projects(&k.0)).collect();
        let asks = keys.iter().map(|(t, k)| ClientMsg::State { track: t.clone(), key: k.clone(), req: None }).collect();
        (asks, keys)
    }
    /// Whether a read waits for every one of `keys`.
    pub fn has_reads(&self, keys: &BTreeSet<(String, String)>) -> bool {
        keys.iter().all(|(t, k)| self.reads.iter().any(|r| (&r.track, &r.key) == (t, k)))
    }
    /// The reads that came, oldest first.
    pub fn drain(&mut self) -> Vec<Read> {
        let surfing = &self.surfing;
        std::mem::take(&mut self.reads).into_iter().filter(|r| !surfing.contains(&(r.track.clone(), r.key.clone()))).collect()
    }
}

/// What a read changes in the project.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The step's name: "Rhodes: Omnisphere preset → Humble Rhodes" when the settings name another preset, else the plug-in's.
    pub name: String,
    /// The settings' sha256 and bytes when they differ from the slot's (None: same, or a kit, which keeps its own).
    pub state: Option<(String, Vec<u8>)>,
    /// The parameters' names and shown values.
    pub info: Value,
    /// Kept `p:` values that moved to what the plug-in reports.
    pub params: BTreeMap<String, f64>,
}

/// The plug-in parameters of slot `key` a lane in Read plays (model.ts `lanedParams`): the plug-in reports the lane's
/// value for them, which the project must not keep.
pub fn laned_params(song: &Song, track: &str, key: &str) -> BTreeSet<String> {
    song.auto_lanes.iter().filter(|l| l.node == track && l.read && !l.pts.is_empty())
        .filter_map(|l| crate::lanes::values::parse_fx(&l.target))
        .filter(|(slot, _)| slot == key)
        .map(|(_, p)| p)
        .collect()
}

/// A slot's kept parameter values to what the plug-in reports with the settings just read (model.ts `syncParams`): a
/// patch loaded in its window moves no parameter, so values kept from before would undo part of it in every print,
/// bounce and reopen. Lanes' parameters keep theirs; only parameters kept already follow.
pub fn synced_params(slot: &FxSlot, now: &[ParamInfo], laned: &BTreeSet<String>) -> BTreeMap<String, f64> {
    let now: BTreeMap<&str, f64> = now.iter().filter(|p| !laned.contains(&p.id)).map(|p| (p.id.as_str(), p.v)).collect();
    slot.params.iter().filter_map(|(id, kept)| {
        let v = *now.get(id.as_str())?;
        (v.is_finite() && (kept - v).abs() >= 1e-6).then(|| (id.clone(), v.clamp(0.0, 1.0)))
    }).collect()
}

/// The parameters as the project keeps them (model.ts `fxInfo`): `steps` only where a parameter steps.
pub fn info_of(params: &[ParamInfo], steps: &BTreeMap<String, i64>) -> Value {
    Value::Array(params.iter().take(MAX_INFO).map(|p| match steps.get(&p.id) {
        Some(n) if *n > 1 => json!({"id": p.id, "name": p.name, "unit": p.unit, "text": p.text, "steps": n}),
        _ => json!({"id": p.id, "name": p.name, "unit": p.unit, "text": p.text}),
    }).collect())
}

/// Whether a read changes the slot, and how. None when it says what the slot holds (same settings, same parameters
/// and shown values, no kept value moved): that writes nothing. `states` are the file's `plugins/<sha256>`,
/// `steps` each parameter's step count from the live list (the read has none).
pub fn plan(slot: &FxSlot, track_name: &str, states: &BTreeMap<String, Vec<u8>>, laned: &BTreeSet<String>, steps: &BTreeMap<String, i64>, read: &Read) -> Option<Change> {
    if slot.plugin != read.plugin { return None; }
    let state = if slot.kit { None } else {
        let bytes = base64::engine::general_purpose::STANDARD.decode(read.data.trim()).ok().filter(|b| !b.is_empty() && b.len() <= MAX_STATE_BYTES);
        bytes.and_then(|b| {
            let hash = project::audio::sha256_hex(&b);
            let same = slot.state_hash.as_deref() == Some(hash.as_str()) || (slot.state_hash.is_none() && slot.state.as_deref() == Some(read.data.trim()));
            (!same).then_some((hash, b))
        })
    };
    let params = synced_params(slot, &read.params, laned);
    let info = if read.params.is_empty() { Value::Null } else { info_of(&read.params, steps) };
    let info_same = info.is_null() || slot.info.as_ref() == Some(&info);
    if state.is_none() && params.is_empty() && info_same { return None; }
    let name = match &state {
        Some(_) => {
            let now = preset_name(&read.data);
            let was = slot.state.clone().or_else(|| slot.state_hash.as_ref().and_then(|h| states.get(h)).map(|b| base64::engine::general_purpose::STANDARD.encode(b)));
            match now {
                Some(n) if Some(&n) != was.as_deref().and_then(preset_name).as_ref() => format!("{track_name}: {} preset → {n}", slot.name),
                _ => format!("{}: settings", slot.name),
            }
        }
        None => format!("{}: settings", slot.name),
    };
    Some(Change { name, state, info, params })
}

/// The preset or patch a plug-in's saved settings name, when they say (presetName.ts): Omnisphere's PatchName and the
/// usual preset-name keys of other plug-ins' settings (XML attributes or elements). None when they don't name one.
pub fn preset_name(b64: &str) -> Option<String> {
    if b64.is_empty() { return None; }
    let cut = if b64.len() > 4_000_000 { &b64[..4_000_000 - 4_000_000 % 4] } else { b64 };
    let bytes = base64::engine::general_purpose::STANDARD.decode(cut.trim()).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    const ATTRS: [&str; 8] = ["OrigPatchName", "PatchName", "patchName", "PresetName", "presetName", "ProgramName", "programName", "preset_name"];
    const ELEMS: [&str; 3] = ["<PatchName>", "<PresetName>", "<ProgramName>"];
    let mut at = 0;
    while at < text.len() {
        if !text.is_char_boundary(at) { at += 1; continue; }
        let rest = &text[at..];
        let found = ATTRS.iter().find_map(|a| {
            let r = rest.strip_prefix(a)?.trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?;
            let end = r.find('"')?;
            (r[..end].chars().count() <= 120).then(|| r[..end].to_string())
        }).or_else(|| ELEMS.iter().find_map(|e| {
            let r = rest.strip_prefix(e)?;
            let end = r.find('<')?;
            (r[..end].chars().count() <= 120).then(|| r[..end].to_string())
        }));
        if let Some(n) = found {
            let n = n.trim();
            if n.chars().any(char::is_alphanumeric) { return Some(n.replace("&amp;", "&").replace("&quot;", "\"").replace("&apos;", "'")); }
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(s: &str) -> String { base64::engine::general_purpose::STANDARD.encode(s.as_bytes()) }
    fn pi(id: &str, v: f64, text: &str) -> ParamInfo { ParamInfo { id: id.into(), name: id.to_uppercase(), unit: String::new(), v, text: text.into() } }
    fn slot(state: &str) -> FxSlot {
        let bytes = state.as_bytes().to_vec();
        FxSlot { key: "k".into(), plugin: "AU:x".into(), name: "Omni".into(), state_hash: Some(project::audio::sha256_hex(&bytes)),
            params: BTreeMap::from([("gain".to_string(), 0.5), ("mix".to_string(), 0.2)]), ..Default::default() }
    }
    fn read(state: &str, params: Vec<ParamInfo>) -> Read { Read { track: "t".into(), key: "k".into(), plugin: "AU:x".into(), data: b64(state), params } }
    fn no() -> (BTreeMap<String, Vec<u8>>, BTreeSet<String>, BTreeMap<String, i64>) { Default::default() }

    #[test]
    fn a_dirty_slot_is_read_on_the_next_poll_even_with_no_window_open() {
        let mut w = Windows::default();
        assert!(w.take(&ServerMsg::Dirty { track: "t".into(), key: "k".into() }).is_empty());
        assert!(w.take(&ServerMsg::Dirty { track: "render:1".into(), key: "k".into() }).is_empty(), "a print's copy is not the project's");
        let ask = w.poll();
        assert_eq!(ask.len(), 1);
        assert!(w.poll().is_empty(), "asked once");
    }

    #[test]
    fn a_read_of_what_the_slot_holds_writes_nothing() {
        let (st, laned, steps) = no();
        let mut s = slot("PatchName=\"Rhodes\"");
        let ps = vec![pi("gain", 0.5, "0 dB"), pi("mix", 0.2, "20 %")];
        s.info = Some(info_of(&ps, &steps));
        assert_eq!(plan(&s, "Keys", &st, &laned, &steps, &read("PatchName=\"Rhodes\"", ps)), None);
    }

    #[test]
    fn new_settings_are_one_named_change_with_the_kept_values_following() {
        let (_, laned, steps) = no();
        let old = "PatchName=\"Rhodes\"";
        let st = BTreeMap::from([(project::audio::sha256_hex(old.as_bytes()), old.as_bytes().to_vec())]);
        let s = slot(old);
        let ps = vec![pi("gain", 0.9, "6 dB"), pi("mix", 0.2, "20 %"), pi("other", 0.3, "x")];
        let c = plan(&s, "Keys", &st, &laned, &steps, &read("PatchName=\"Humble Rhodes\"", ps)).unwrap();
        assert_eq!(c.name, "Keys: Omni preset → Humble Rhodes");
        let (hash, bytes) = c.state.unwrap();
        assert_eq!((hash, bytes), (project::audio::sha256_hex(b"PatchName=\"Humble Rhodes\""), b"PatchName=\"Humble Rhodes\"".to_vec()));
        // Only a value the project keeps follows; `mix` is the same, `other` was never kept.
        assert_eq!(c.params, BTreeMap::from([("gain".to_string(), 0.9)]));
        assert_eq!(c.info.as_array().unwrap().len(), 3);
    }

    #[test]
    fn a_knob_turn_inside_the_window_is_a_change_without_a_preset_name() {
        let (_, laned, steps) = no();
        let old = "PatchName=\"Rhodes\"";
        let st = BTreeMap::from([(project::audio::sha256_hex(old.as_bytes()), old.as_bytes().to_vec())]);
        let s = slot(old);
        let c = plan(&s, "Keys", &st, &laned, &steps, &read("PatchName=\"Rhodes\" cutoff=\"2\"", vec![pi("gain", 0.5, "0 dB")])).unwrap();
        assert_eq!(c.name, "Omni: settings");
        assert!(c.state.is_some() && c.params.is_empty());
    }

    #[test]
    fn lanes_keep_their_values_and_only_shown_text_changes_the_info() {
        let (st, mut laned, steps) = no();
        laned.insert("gain".into());
        let mut s = slot("a");
        let ps = vec![pi("gain", 0.9, "6 dB"), pi("mix", 0.2, "20 %")];
        s.info = Some(info_of(&[pi("gain", 0.5, "0 dB"), pi("mix", 0.2, "20 %")], &steps));
        // The lane plays gain: its value is the lane's, so nothing is kept; the shown text moved, so info is written.
        let c = plan(&s, "T", &st, &laned, &steps, &read("a", ps.clone())).unwrap();
        assert!(c.params.is_empty() && c.state.is_none());
        s.info = Some(info_of(&ps, &steps));
        assert_eq!(plan(&s, "T", &st, &laned, &steps, &read("a", ps)), None);
    }

    #[test]
    fn inline_settings_equal_to_the_read_count_as_the_same_and_kits_keep_their_state() {
        let (st, laned, steps) = no();
        let mut s = FxSlot { plugin: "AU:x".into(), name: "N".into(), state: Some(b64("abc")), ..Default::default() };
        assert_eq!(plan(&s, "T", &st, &laned, &steps, &read("abc", vec![])), None);
        s.kit = true;
        assert_eq!(plan(&s, "T", &st, &laned, &steps, &read("different", vec![])), None, "a kit's state is Togeda's");
        assert_eq!(plan(&slot("a"), "T", &st, &laned, &steps, &Read { plugin: "AU:other".into(), ..read("b", vec![]) }), None, "another plug-in's");
    }

    #[test]
    fn preset_names_come_from_the_usual_keys() {
        assert_eq!(preset_name(&b64("<x PatchName=\"\" OrigPatchName=\"Dark &amp; Deep\"/>")).as_deref(), Some("Dark & Deep"));
        assert_eq!(preset_name(&b64("<ProgramName>Lead 1</ProgramName>")).as_deref(), Some("Lead 1"));
        assert_eq!(preset_name(&b64("presetName = \"--\"")), None);
        assert_eq!(preset_name(&b64("nothing here")), None);
    }

    #[test]
    fn windows_ask_on_close_and_every_poll_and_keep_our_replies_only() {
        let msg = |v: serde_json::Value| -> ServerMsg { serde_json::from_value(v).unwrap() };
        let mut w = Windows::default();
        assert!(w.take(&msg(json!({"t": "editor", "track": "t", "key": "k", "open": true}))).is_empty());
        assert_eq!(w.poll().len(), 1);
        w.take(&msg(json!({"t": "state", "track": "t", "key": "k", "plugin": "AU:x", "data": "YQ==", "params": []})));
        w.take(&msg(json!({"t": "state", "track": "t", "key": "k", "plugin": "AU:x", "data": "YQ==", "params": [], "req": 4})));
        assert_eq!(w.drain().len(), 1, "a reply to somebody's ask isn't ours");
        let asks = w.take(&msg(json!({"t": "editor", "track": "t", "key": "k", "open": false})));
        assert!(matches!(&asks[..], [ClientMsg::State { req: None, .. }]));
        assert!(w.poll().is_empty());
    }

    #[test]
    fn the_last_ask_takes_open_and_dirty_slots_and_waits_for_each() {
        let msg = |v: serde_json::Value| -> ServerMsg { serde_json::from_value(v).unwrap() };
        let mut w = Windows::default();
        w.take(&msg(json!({"t": "editor", "track": "t", "key": "a", "open": true})));
        w.take(&ServerMsg::Dirty { track: "t".into(), key: "b".into() });
        let (asks, keys) = w.ask_last();
        assert_eq!(asks.len(), 2);
        assert!(!w.has_reads(&keys));
        w.take(&msg(json!({"t": "state", "track": "t", "key": "a", "plugin": "AU:x", "data": "YQ==", "params": []})));
        assert!(!w.has_reads(&keys), "b still to come");
        w.take(&msg(json!({"t": "state", "track": "t", "key": "b", "plugin": "AU:x", "data": "YQ==", "params": []})));
        assert!(w.has_reads(&keys));
        assert!(w.poll().len() == 1, "the dirty one was taken; the open window is still polled");
    }

    #[test]
    fn a_surfing_slots_window_reads_are_left_alone() {
        let msg = |v: serde_json::Value| -> ServerMsg { serde_json::from_value(v).unwrap() };
        let mut w = Windows::default();
        w.take(&msg(json!({"t": "editor", "track": "t", "key": "k", "open": true})));
        w.take(&msg(json!({"t": "state", "track": "t", "key": "k", "plugin": "AU:x", "data": "YQ==", "params": []})));
        w.set_surfing("t", "k", true);
        assert!(w.poll().is_empty(), "not asked while it surfs");
        w.take(&msg(json!({"t": "state", "track": "t", "key": "k", "plugin": "AU:x", "data": "Yg==", "params": []})));
        assert!(w.drain().is_empty(), "what it reports is a sound being tried, waiting reads too");
        w.set_surfing("t", "k", false);
        assert_eq!(w.poll().len(), 1);
    }
}
