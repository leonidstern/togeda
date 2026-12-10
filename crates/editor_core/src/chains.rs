//! Which tracks' plug-in chains run in the app, and through which engine link (crates/applink/src/client.rs
//! `sync` and `syncLinks`). Main first, then returns, then tracks, so with more plug-in tracks than links the last
//! tracks play dry, never the whole mix. A chain goes to the app again only when its plug-ins, order or bypass
//! changed; a link plays through its chain once the app runs at least one of its plug-ins (a stopped one counts: it
//! passes its sound lined up, as bypass does).
use applink::msg::{ChainSlot, ClientMsg, SlotStatus};
use base64::Engine as _;
use project::types::{FxSlot, Track};
use project::Song;
use std::collections::{BTreeMap, BTreeSet};

/// daw::kBridgeLinks.
pub const LINKS: u32 = 64;

#[derive(Default, Debug)]
pub struct Chains {
    /// Track id → its engine link (kept while the track has plug-ins).
    links: BTreeMap<String, u32>,
    /// Track id → the signature of the chain the app has.
    sent: BTreeMap<String, String>,
    /// Track id → what the app says of each slot (`chain` answers).
    pub status: BTreeMap<String, Vec<SlotStatus>>,
    /// Tracks with plug-ins that play without them: every link is taken.
    pub unlinked: BTreeSet<String>,
    /// Main's id: its link goes in the snapshot as its own record.
    pub main: Option<String>,
    /// Counts the changes a card shows (statuses, links): the panel draws again when it moves.
    pub ticks: u64,
    /// Print copies (`render:<n>:<track>`) loaded for an export the app makes: what the app says of each slot,
    /// None until it answers (client.ts loadPrint).
    pub prints: BTreeMap<String, Option<Vec<SlotStatus>>>,
    next_print: u64,
    /// Bypass (Main's check, for me only): the snapshot carries no links, so every plug-in is skipped.
    pub bypass: bool,
    /// Safe mode (web client.ts `safe`): this project plays without its plug-ins and the app loads none.
    pub safe: bool,
    /// Tracks brought back one at a time in safe mode (Load Next, a track's Load Plug-ins; REAPER's FX online one at
    /// a time): their chains load while the rest stay off, so the one that crashes can be found.
    pub safe_on: BTreeSet<String>,
    /// Keep Off was pressed: the safe bar stays away while tracks come back from the Audio menu.
    pub safe_quiet: bool,
    /// Parameters a held knob is recording (track, slot key, parameter id): their lanes are left out of the chain's
    /// `auto` so the lane lets go while the hand is on the knob (web bridge.holdFx / syncAuto).
    held: BTreeSet<(String, String, String)>,
    /// (track, slot key) → the settings the plug-in holds now, as `state_id` says ("" = its own defaults): set from every
    /// chain sent, every `setState` sent and every read of the plug-in (client.ts `inPlugin`).
    in_plugin: BTreeMap<(String, String), String>,
    /// (track, slot key) → the slot's kept parameter values and settings id as the plug-in last got them (with its chain,
    /// a `setState`, or one `set` each): a value that changes with the same settings (Undo or Redo of a card's knob, a
    /// collaborator's or an agent's turn) goes to the plug-in as a `set` by id; one that comes with new settings (a
    /// window's read, a preset) is already what the plug-in holds.
    in_params: BTreeMap<(String, String), (String, BTreeMap<String, f64>)>,
    /// (track, slot key) → the values the last chain sent carried (what a `reload` makes a new copy with).
    chain_params: BTreeMap<(String, String), BTreeMap<String, f64>>,
    /// (track, slot key) → kept values (and the laned parameters) waiting for a slot that loads: sent once it runs.
    waiting: BTreeMap<(String, String), (BTreeMap<String, f64>, BTreeSet<String>)>,
    /// (track, slot key) → the project's settings as of the last `plan` (what a read of the plug-in is judged against).
    expected: BTreeMap<(String, String), String>,
    /// Slots a `setState` went to that the app hasn't answered: a read in that time is from before it (client.ts `pushing`).
    pushing: BTreeSet<(String, String)>,
    /// Slots that surf presets: the plug-in plays a sound only this person hears, the project's settings stay (client.ts `surfing`).
    surfing: BTreeSet<(String, String)>,
    /// Drum kits: their settings are Togeda's own, a read of AUSampler never says what the project holds.
    kits: BTreeSet<(String, String)>,
    /// The playhead (ticks) as of the last `plan`: chains go to the app heard-first from there (rec 2).
    pub at: f64,
}

/// What names a slot's settings: the sha256 of their bytes ("" for none). None while settings kept by hash aren't in
/// `states` yet (the chain waits for them, as it does in the web).
fn state_id(s: &FxSlot, states: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    match &s.state_hash {
        Some(h) => states.contains_key(h).then(|| h.clone()),
        None => Some(s.state.as_deref().map(id_of_b64).unwrap_or_default()),
    }
}
/// Adds the settings in `from` that `have` lacks (by hash); true when any came. Nothing is copied when none are new.
pub fn add_missing_states(have: &mut std::sync::Arc<BTreeMap<String, Vec<u8>>>, from: &BTreeMap<String, Vec<u8>>) -> bool {
    if from.keys().all(|h| have.contains_key(h)) { return false; }
    let m = std::sync::Arc::make_mut(have);
    for (h, b) in from { if !m.contains_key(h) { m.insert(h.clone(), b.clone()); } }
    true
}
/// The id of settings as the app reports them (base64).
fn id_of_b64(b64: &str) -> String {
    if b64.trim().is_empty() { return String::new(); }
    match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
        Ok(b) if !b.is_empty() => project::audio::sha256_hex(&b),
        _ => String::new(),
    }
}
/// A print copy's / preview's slots aren't the project's.
fn not_the_projects(track: &str) -> bool { track.starts_with("render:") || track.starts_with("preview:") }

/// Why a print copy can't play, as client.ts `notUsable` says it.
fn not_usable(x: &SlotStatus) -> String {
    let e = x.error.clone().unwrap_or_default();
    let why = match x.status.as_str() {
        "failed" => format!("didn't load ({e})"),
        "missing" => "not installed".into(),
        "limit" => "too many plug-ins open".into(),
        "stopped" => format!("stopped working ({e})"),
        "away" => if e.is_empty() { "its gear is on another Mac".into() } else { e },
        s => s.into(),
    };
    format!("{}: {why}", x.name.clone().unwrap_or_else(|| x.plugin.clone()))
}

/// The tracks whose plug-ins print in an export (prints.ts `chains`): Main, returns and tracks with one on.
pub fn print_tracks(song: &Song) -> Vec<String> {
    ranked(song).into_iter().filter(|t| t.fx.iter().any(|s| !fx_off(t, s))).map(|t| t.id.clone()).collect()
}

/// A track's slots as the app takes them: settings kept by hash come from the project file.
fn slots_of(song: &Song, t: &Track, states: &BTreeMap<String, Vec<u8>>, held: &BTreeSet<(String, String, String)>) -> Vec<ChainSlot> {
    let auto = fx_automation_held(song, &t.id, held);
    let state = |s: &FxSlot| match &s.state_hash {
        Some(h) => states.get(h).map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
        None => s.state.clone(),
    };
    t.fx.iter().map(|s| ChainSlot {
        key: s.key.clone(), plugin: s.plugin.clone(), bypass: fx_off(t, s), state: state(s), by: s.by.clone(),
        params: s.params.clone(), auto: auto.get(&s.key).cloned().unwrap_or_else(|| serde_json::json!({})),
        mods: mods_of(t, s),
    }).collect()
}

/// A device's modulation maps as the app takes them (DEV-13): to slots still on the track, each with the knob's own
/// value when the project keeps one. Null when none.
fn mods_of(t: &Track, s: &FxSlot) -> serde_json::Value {
    let maps: Vec<serde_json::Value> = project::edit::mod_maps(s).into_iter().filter_map(|m| {
        let to = t.fx.iter().find(|x| x.key == m.slot)?;
        let mut v = serde_json::json!({"output": m.output, "to": m.slot, "param": m.param, "depth": m.depth});
        if let Some(b) = to.params.get(&m.param) { v["base"] = serde_json::json!(b); }
        Some(v)
    }).collect();
    if maps.is_empty() { serde_json::Value::Null } else { serde_json::Value::Array(maps) }
}

/// The plug-in lanes a track's chain plays (automation.ts `fxAutomation`, sent as each slot's `auto`): only lanes in
/// Read with points, per slot key then parameter id, each point `[frame at 48 kHz with the tempo map, value rounded
/// to 5 places]` in the lane's order. Slots with no lane are left out.
pub fn fx_automation(song: &Song, node: &str) -> BTreeMap<String, serde_json::Value> {
    fx_automation_held(song, node, &BTreeSet::new())
}

/// `fx_automation` without the parameters in `held` (a knob being recorded: the lane lets go of it).
fn fx_automation_held(song: &Song, node: &str, held: &BTreeSet<(String, String, String)>) -> BTreeMap<String, serde_json::Value> {
    let mut out: BTreeMap<String, serde_json::Map<String, serde_json::Value>> = BTreeMap::new();
    for l in song.auto_lanes.iter().filter(|l| l.node == node && l.read && !l.pts.is_empty()) {
        let Some((slot, param)) = crate::lanes::values::parse_fx(&l.target) else { continue };
        if held.contains(&(node.to_string(), slot.clone(), param.clone())) { continue; }
        let pts = l.pts.iter().map(|p| serde_json::json!([crate::export::frames_at(song, p.tick).round(), (p.v * 1e5).round() / 1e5])).collect();
        out.entry(slot).or_default().insert(param, serde_json::Value::Array(pts));
    }
    out.into_iter().map(|(k, v)| (k, serde_json::Value::Object(v))).collect()
}

/// What a plug-in's card says under its title (TrackView.tsx `badge`), and whether it is a problem.
/// `app`: the Togeda app is connected; `unlinked`: the track's chain has no engine link.
/// A card's line while safe mode keeps the project's plug-ins off (TrackView.tsx badge).
pub const SAFE_BADGE: &str = "Plays without it: plug-ins are off for this project (safe mode, in the Audio menu)";

pub fn badge(app: bool, unlinked: bool, status: Option<&SlotStatus>) -> (String, bool) {
    if !app { return ("Plays without it: the audio engine didn't start".into(), true); }
    if unlinked { return (format!("Plays without it: Togeda runs plug-ins on {LINKS} tracks at most"), true); }
    let Some(s) = status else { return (String::new(), false) };
    match s.status.as_str() {
        "ok" => (s.warning.clone().unwrap_or_default(), false),
        "loading" => ("Loading…".into(), false),
        "failed" => (format!("Didn't load: {}", s.error.clone().unwrap_or_default()), true),
        // It ran, then stopped working (the app passes the track's sound past it, in time): Reload makes it again.
        "stopped" => ("Stopped working · Plays without it".into(), true),
        "missing" => ("Not installed on this Mac · plays without it".into(), true),
        "limit" => ("Too many plug-ins on this track · plays without it".into(), true),
        other => (format!("{other} · plays without it"), true),
    }
}

pub use project::types::fx_off;

/// The tracks that can hold plug-ins, in the order they take links.
fn ranked(song: &Song) -> Vec<&Track> {
    song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()).filter(|t| !t.fx.is_empty()).collect()
}

/// How soon each track is heard from tick `at` (rec 2, Leo 2026-12-05: "load the tracks at the playhead first"): 0
/// with a clip playing there, else the ticks to its next clip; a group as soon as any track in it. Tracks with no clip
/// from there on aren't listed (heard last); Main and the returns, heard through everything, count as 0.
fn heard_from(song: &Song, at: f64) -> BTreeMap<&str, f64> {
    let mut soon: BTreeMap<&str, f64> = BTreeMap::new();
    for t in song.main.iter().chain(song.returns.iter()) { soon.insert(t.id.as_str(), 0.0); }
    let parent: BTreeMap<&str, &str> = song.tracks.iter().filter_map(|t| t.parent.as_deref().map(|p| (t.id.as_str(), p))).collect();
    for c in &song.clips {
        if c.span.s + c.span.n <= at { continue; }
        let d = (c.span.s - at).max(0.0);
        let mut id = Some(c.span.t.as_str());
        // A group's own chain is heard as soon as a track in it is (a parent loop can't hold: at most every track).
        for _ in 0..=song.tracks.len() {
            let Some(t) = id else { break };
            let e = soon.entry(t).or_insert(f64::INFINITY);
            *e = e.min(d);
            id = parent.get(t).copied();
        }
    }
    soon
}

impl Chains {
    /// What to send the app for the project as it is now: `chain` for a track whose chain changed, `unchain` for
    /// one that has none any more. `states` are the project file's `plugins/<sha256>` (slots that keep their
    /// settings by hash).
    ///
    /// A chain the app already runs keeps its plug-ins, so new settings for them go with `setState` (Load Preset of the
    /// same plug-in, Compare, Undo, a collaborator's change; web `pushStates`), or `reload` when they went back to none.
    /// `has_file`: whether a kit's sound (by sha256) is in this project's folder: a kit goes again once they all are
    /// (until then the app holds it back).
    pub fn plan(&mut self, song: &Song, states: &BTreeMap<String, Vec<u8>>, has_file: &dyn Fn(&str) -> bool, project: &str, project_name: &str, rate: f64) -> Vec<ClientMsg> {
        self.main = song.main.as_ref().map(|m| m.id.clone());
        let fx: Vec<&Track> = if self.safe { ranked(song).into_iter().filter(|t| self.safe_on.contains(&t.id)).collect() } else { ranked(song) };
        let has: BTreeSet<&str> = fx.iter().take(LINKS as usize).map(|t| t.id.as_str()).collect();
        self.links.retain(|id, _| has.contains(id.as_str()));
        let used: BTreeSet<u32> = self.links.values().copied().collect();
        let mut free = (0..LINKS).filter(|k| !used.contains(k));
        for t in &fx {
            if self.links.contains_key(&t.id) { continue; }
            let Some(k) = free.next() else { break };
            self.links.insert(t.id.clone(), k);
        }
        self.unlinked = fx.iter().filter(|t| !self.links.contains_key(&t.id)).map(|t| t.id.clone()).collect();

        let mut out = vec![];
        let mut want = BTreeMap::new();
        let linked: BTreeSet<String> = self.links.keys().cloned().collect();
        // Heard-first from the playhead (rec 2): plug-ins load in the order their chains arrive, so the tracks playing
        // where play starts come up first and the rest follow; links stay in the project's order.
        let soon = heard_from(song, self.at);
        let mut order: Vec<&&Track> = fx.iter().filter(|t| linked.contains(&t.id)).collect();
        order.sort_by(|a, b| soon.get(a.id.as_str()).unwrap_or(&f64::INFINITY).total_cmp(soon.get(b.id.as_str()).unwrap_or(&f64::INFINITY)));
        for t in order {
            // The lanes are part of the signature: an edit to one sends the chain again.
            let kit_here = |s: &FxSlot| s.kit && Self::slot_state(s, states).map(|st| crate::kitpads::kit_zones(&st).iter().all(|z| has_file(&z.hash))).unwrap_or(false);
            let sig = serde_json::to_string(&(t.fx.iter().map(|s| (&s.key, &s.plugin, fx_off(t, s), s.kit.then(|| kit_here(s)), mods_of(t, s))).collect::<Vec<_>>(), fx_automation_held(song, &t.id, &self.held))).unwrap_or_default();
            let again = self.sent.get(&t.id) != Some(&sig);
            if again {
                for s in &t.fx { self.chain_params.insert((t.id.clone(), s.key.clone()), s.params.clone()); }
                out.push(ClientMsg::Chain {
                    track: t.id.clone(), track_name: t.name.clone(), project: project.into(), project_name: project_name.into(), rate,
                    slots: slots_of(song, t, states, &self.held),
                });
            }
            self.push_states(t, states, &mut out);
            if again {
                for s in &t.fx {
                    let k = (t.id.clone(), s.key.clone());
                    self.in_plugin.insert(k.clone(), state_id(s, states).unwrap_or_default());
                    // A slot the app keeps doesn't take a chain's values (only a new one does): `push_params` sends what changed.
                    self.in_params.entry(k.clone()).or_insert_with(|| (state_id(s, states).unwrap_or_default(), s.params.clone()));
                    self.pushing.remove(&k);
                }
            }
            self.push_params(song, t, states, &mut out);
            for s in &t.fx {
                let k = (t.id.clone(), s.key.clone());
                if let Some(id) = state_id(s, states) { self.expected.insert(k.clone(), id); }
                if s.kit { self.kits.insert(k); } else { self.kits.remove(&k); }
            }
            want.insert(t.id.clone(), sig);
        }
        for id in self.sent.keys() {
            if !want.contains_key(id) {
                out.push(ClientMsg::Unchain { track: id.clone() });
                self.status.remove(id);
                self.in_plugin.retain(|k, _| &k.0 != id);
                self.in_params.retain(|k, _| &k.0 != id);
                self.chain_params.retain(|k, _| &k.0 != id);
                self.waiting.retain(|k, _| &k.0 != id);
                self.expected.retain(|k, _| &k.0 != id);
                self.pushing.retain(|k| &k.0 != id);
                self.kits.retain(|k| &k.0 != id);
            }
        }
        self.sent = want;
        if !out.is_empty() { self.ticks += 1; }
        out
    }

    /// Settings the project has now for slots of a chain the app already runs (web `pushStates`): the plug-in that
    /// plays takes them with `setState` (no new copy, no gap); settings gone back to none need a new copy (`reload`).
    fn push_states(&mut self, t: &Track, states: &BTreeMap<String, Vec<u8>>, out: &mut Vec<ClientMsg>) {
        for s in &t.fx {
            let k = (t.id.clone(), s.key.clone());
            let Some(had) = self.in_plugin.get(&k) else { continue }; // not in a chain the app has yet: it gets them with it
            if self.surfing.contains(&k) { continue; } // a sound only this person hears, until Keep or Back
            let Some(now) = state_id(s, states) else { continue }; // kept by hash, not here yet
            if &now == had { continue; }
            self.in_plugin.insert(k.clone(), now.clone());
            match Self::slot_state(s, states).filter(|_| !now.is_empty()) {
                Some(data) => {
                    self.pushing.insert(k);
                    out.push(ClientMsg::SetState { track: t.id.clone(), key: s.key.clone(), data, params: Some(s.params.clone()) });
                }
                None => out.push(ClientMsg::Reload { track: t.id.clone(), key: s.key.clone() }),
            }
        }
    }

    /// Kept values that changed while the slot's settings stayed the same (Undo or Redo of a card's knob, row, switch or
    /// XY; a collaborator's or an agent's turn): each goes to the plug-in that plays as a `set` by id, so it sounds and
    /// its card shows what the project holds. A value that came with new settings (a window's read, a preset, a
    /// `setState` just sent) is what the plug-in holds already and isn't sent; nor are values a lane plays (the lane
    /// has the parameter) or a surfing slot's.
    fn push_params(&mut self, song: &Song, t: &Track, states: &BTreeMap<String, Vec<u8>>, out: &mut Vec<ClientMsg>) {
        for s in &t.fx {
            let k = (t.id.clone(), s.key.clone());
            if !self.in_plugin.contains_key(&k) || self.surfing.contains(&k) { continue; }
            let Some(id) = state_id(s, states) else { continue };
            let pushed = out.iter().any(|m| matches!(m, ClientMsg::SetState { track, key, .. } | ClientMsg::Reload { track, key } if *track == t.id && *key == s.key));
            let Some((_, had)) = self.in_params.get(&k).cloned() else { self.in_params.insert(k, (id, s.params.clone())); continue };
            // New settings that went with their values. New settings not sent were read from the plug-in (it holds
            // them, and `plugin_holds` has its values): a value changed since still goes.
            if pushed { self.in_params.insert(k.clone(), (id, s.params.clone())); self.waiting.remove(&k); continue; }
            let laned = crate::window_settings::laned_params(song, &t.id, &s.key);
            if had == s.params { self.in_params.insert(k.clone(), (id, had)); self.waiting.remove(&k); continue; }
            // A slot still loading (or stopped) refuses a `set` (`no-slot`): the values wait until the app says it runs.
            if self.slot(&t.id, &s.key).is_none_or(|x| x.status != "ok") { self.waiting.insert(k, (s.params.clone(), laned)); continue; }
            if had.keys().any(|p| !s.params.contains_key(p) && !laned.contains(p)) {
                // A value the project no longer keeps (Undo of a parameter's first turn): the plug-in goes back to what its
                // settings say, with the values still kept.
                self.in_plugin.insert(k.clone(), id.clone());
                match Self::slot_state(s, states).filter(|_| !id.is_empty()) {
                    Some(data) => {
                        self.pushing.insert(k.clone());
                        out.push(ClientMsg::SetState { track: t.id.clone(), key: s.key.clone(), data, params: Some(s.params.clone()) });
                        self.in_params.insert(k, (id, s.params.clone()));
                    }
                    None => {
                        // A new copy is made from the chain the app was last sent: its values, until the copy runs and
                        // gets the rest (`take_ready`).
                        out.push(ClientMsg::Reload { track: t.id.clone(), key: s.key.clone() });
                        self.in_params.insert(k.clone(), (id, self.chain_params.get(&k).cloned().unwrap_or_default()));
                        if let Some(x) = self.status.get_mut(&t.id).and_then(|v| v.iter_mut().find(|x| x.key == s.key)) { x.status = "loading".into(); }
                        self.waiting.insert(k, (s.params.clone(), laned));
                    }
                }
                continue;
            }
            Self::sets_to(&k, &had, &s.params, &laned, out);
            self.in_params.insert(k.clone(), (id, s.params.clone()));
            self.waiting.remove(&k);
        }
    }
    /// A `set` by id for each value of `want` the plug-in doesn't hold (`had`), lanes' values left out.
    fn sets_to(k: &(String, String), had: &BTreeMap<String, f64>, want: &BTreeMap<String, f64>, laned: &BTreeSet<String>, out: &mut Vec<ClientMsg>) {
        for (p, v) in want {
            if laned.contains(p) || had.get(p).is_some_and(|w| (w - v).abs() < 1e-9) { continue; }
            out.push(ClientMsg::Set { track: k.0.clone(), key: k.1.clone(), i: None, id: Some(p.clone()), v: *v });
        }
    }
    /// After a chain answer: the values that waited for slots now running, as `set`s (sent by the caller).
    pub fn take_ready(&mut self) -> Vec<ClientMsg> {
        let ready: Vec<(String, String)> = self.waiting.keys().filter(|(t, k)| self.slot(t, k).is_some_and(|x| x.status == "ok")).cloned().collect();
        let mut out = vec![];
        for k in ready {
            let Some((want, laned)) = self.waiting.remove(&k) else { continue };
            let Some((id, had)) = self.in_params.get(&k).cloned() else { continue };
            Self::sets_to(&k, &had, &want, &laned, &mut out);
            let mut now = had;
            now.extend(want.iter().map(|(p, v)| (p.clone(), *v)));
            self.in_params.insert(k, (id, now));
        }
        out
    }

    /// Values read from the plug-in (its window, a surf's Keep) that are about to be kept: it holds them already, so the
    /// next `plan` doesn't send them back (a read is up to 3 s old: sending it would take back a knob still moving there).
    pub fn plugin_holds(&mut self, track: &str, key: &str, params: &BTreeMap<String, f64>) {
        if let Some((_, had)) = self.in_params.get_mut(&(track.to_string(), key.to_string())) {
            for (p, v) in params { had.insert(p.clone(), *v); }
        }
    }

    /// The app read a plug-in's settings (a window's poll or close): what it holds now, so it is never sent back to it
    /// (client.ts `inPlugin`). Not while a `setState` is unanswered (the read is from before it), not for a surfing slot
    /// or a kit, nor for a print's copy.
    pub fn on_state(&mut self, track: &str, key: &str, data: &str) {
        let k = (track.to_string(), key.to_string());
        if not_the_projects(track) || self.pushing.contains(&k) || self.surfing.contains(&k) || self.kits.contains(&k) { return; }
        if self.in_plugin.contains_key(&k) { self.in_plugin.insert(k, id_of_b64(data)); }
    }
    /// The app answered a `setState` (`stateSet`, or an `error` for it): reads count again.
    pub fn on_state_set(&mut self, track: &str, key: &str) { self.pushing.remove(&(track.to_string(), key.to_string())); }
    /// A slot starts or ends surfing presets: its settings aren't pushed meanwhile.
    pub fn set_surfing(&mut self, track: &str, key: &str, on: bool) {
        let k = (track.to_string(), key.to_string());
        if on { self.surfing.insert(k); } else { self.surfing.remove(&k); }
    }
    /// Whether a read of this slot's window should be left alone: a `setState` is out, or the project's settings for
    /// it changed since the last `plan` (an Undo, a collaborator's change: the next plan pushes them, and the read is
    /// of what the plug-in held before; writing it would take the change back), or the slot names settings nobody
    /// holds (a version's, Bring Back Tracks): the plug-in never got them, so what it reports is its defaults, and
    /// writing that would put defaults over the slot's own settings.
    pub fn read_is_stale(&self, track: &str, slot: &FxSlot, states: &BTreeMap<String, Vec<u8>>) -> bool {
        let k = (track.to_string(), slot.key.clone());
        if self.pushing.contains(&k) { return true; }
        match (self.expected.get(&k), state_id(slot, states)) { (_, None) => true, (Some(was), Some(now)) => *was != now, _ => false }
    }

    /// A knob on `track`'s plug-in `slot` is being recorded: its lane lets go. True when that changed what is sent
    /// (the next `plan` sends the chain again).
    pub fn hold(&mut self, track: &str, slot: &str, param: &str) -> bool {
        self.held.insert((track.into(), slot.into(), param.into()))
    }
    /// The knob was let go: the lane plays it again. True when it was held.
    pub fn release(&mut self, track: &str, slot: &str, param: &str) -> bool {
        self.held.remove(&(track.to_string(), slot.to_string(), param.to_string()))
    }

    /// The app's answer for a track's chain. True when that changed which links play.
    pub fn on_status(&mut self, track: &str, slots: Vec<SlotStatus>) -> bool {
        if let Some(p) = self.prints.get_mut(track) { *p = Some(slots); return false; }
        if !self.sent.contains_key(track) { return false; }
        let before = self.live_links();
        self.status.insert(track.to_string(), slots);
        self.ticks += 1;
        self.live_links() != before
    }

    /// Every track that plays through its chain now, with its link (the snapshot's and `nativeSong`'s links).
    pub fn live_links(&self) -> BTreeMap<String, u32> {
        self.links.iter()
            .filter(|(t, _)| self.status.get(*t).is_some_and(|s| s.iter().any(|x| x.status == "ok" || x.status == "stopped")))
            .map(|(t, k)| (t.clone(), *k))
            .collect()
    }

    /// A slot the app is still loading: (track id, plug-in name), for the crash marker (safe.rs).
    pub fn loading(&self) -> Option<(String, String)> {
        self.status.iter().find_map(|(t, v)| v.iter().find(|x| x.status == "loading").map(|x| (t.clone(), x.name.clone().unwrap_or_else(|| x.plugin.clone()))))
    }
    /// Every chain sent has an answer and none is loading any more.
    pub fn all_loaded(&self) -> bool {
        self.sent.keys().all(|t| self.status.contains_key(t)) && self.loading().is_none()
    }

    /// In safe mode, the next track whose plug-ins are still off (in the order they take links: Main, returns,
    /// tracks), and how many are off counting it. None when they're all back (or safe mode is off).
    pub fn safe_next<'a>(&self, song: &'a Song) -> Option<(&'a Track, usize)> {
        if !self.safe { return None; }
        let off: Vec<&Track> = ranked(song).into_iter().filter(|t| !self.safe_on.contains(&t.id)).collect();
        off.first().map(|t| (*t, off.len()))
    }

    /// What the app says of one slot.
    pub fn slot(&self, track: &str, key: &str) -> Option<&SlotStatus> {
        self.status.get(track)?.iter().find(|s| s.key == key)
    }

    /// A print copy of `track`'s chain for an export (client.ts loadPrint): its id and the message that loads it,
    /// at `rate` (the engine's: the export's snapshot plays at it) beside the playing one. None when the track has no plug-ins.
    /// `live`: what each running plug-in holds now (slot key → base64 settings, client.ts `printSlots`): the copy takes
    /// those with none of the slot's kept values (they are inside), the project's saved ones for the others.
    pub fn print(&mut self, song: &Song, states: &BTreeMap<String, Vec<u8>>, live: &BTreeMap<String, String>, track: &str, project: &str, project_name: &str, rate: f64) -> Option<(String, ClientMsg)> {
        let t = ranked(song).into_iter().find(|t| t.id == track)?;
        let id = format!("render:{}:{track}", self.next_print);
        self.next_print += 1;
        self.prints.insert(id.clone(), None);
        Some((id.clone(), ClientMsg::Chain {
            track: id, track_name: format!("{} (render)", t.name), project: project.into(), project_name: project_name.into(), rate,
            slots: slots_of(song, t, states, &BTreeSet::new()).into_iter().map(|mut x| {
                if let Some(d) = live.get(&x.key) { x.state = Some(d.clone()); x.params = BTreeMap::new(); }
                x
            }).collect(),
        }))
    }
    /// A print copy of one plug-in with its settings, for Render with Plug-in (client.ts loadPrint with a chain): its id
    /// and the message that loads it, at `rate` (the engine's). The slot's key is "p", as the web's.
    pub fn print_plugin(&mut self, name: &str, plugin: &str, state: Option<String>, params: BTreeMap<String, f64>, project: &str, project_name: &str, rate: f64) -> (String, ClientMsg) {
        let id = format!("render:{}:process", self.next_print);
        self.next_print += 1;
        self.prints.insert(id.clone(), None);
        let slot = ChainSlot { key: "p".into(), plugin: plugin.into(), bypass: false, state, by: String::new(), params, auto: serde_json::json!({}), mods: serde_json::Value::Null };
        (id.clone(), ClientMsg::Chain { track: id, track_name: format!("{name} (render)"), project: project.into(), project_name: project_name.into(), rate, slots: vec![slot] })
    }
    /// A track insert's settings as the app takes them (base64), whether kept in the slot or by hash in the project file.
    pub fn slot_state(s: &FxSlot, states: &BTreeMap<String, Vec<u8>>) -> Option<String> {
        match &s.state_hash {
            Some(h) => states.get(h).map(|b| base64::engine::general_purpose::STANDARD.encode(b)),
            None => s.state.clone(),
        }
    }
    /// Whether a print copy is ready: None while it loads, Err naming the plug-ins that can't play.
    pub fn print_ready(&self, id: &str) -> Option<Result<(), String>> {
        let slots = self.prints.get(id)?.as_ref()?;
        let bad: Vec<String> = slots.iter().filter(|x| x.status != "ok" && x.status != "loading").map(not_usable).collect();
        if !bad.is_empty() { return Some(Err(bad.join("; "))); }
        slots.iter().all(|x| x.status == "ok").then_some(Ok(()))
    }

    /// The app went away or came back: every chain is sent again with the next plan.
    pub fn forget(&mut self) {
        self.sent.clear();
        self.status.clear();
        self.in_plugin.clear();
        self.in_params.clear();
        self.chain_params.clear();
        self.waiting.clear();
        self.expected.clear();
        self.pushing.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    // mix.togeda: Kick has EQ and Comp in a rack, then a limiter; Vox has three plug-ins.
    const KICK: &str = "9@16607850090080060497";
    fn song() -> Song {
        let mut s = project::open_song(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        for t in s.tracks.iter_mut().chain(s.returns.iter_mut()).chain(s.main.iter_mut()) {
            if t.id != KICK { t.fx.clear(); }
        }
        s
    }
    fn plan(c: &mut Chains, s: &Song) -> Vec<ClientMsg> { c.plan(s, &BTreeMap::new(), &|_| false, "p", "P", 48000.0) }
    fn ok(key: &str) -> SlotStatus {
        SlotStatus { key: key.into(), plugin: "p".into(), name: None, status: "ok".into(), error: None, warning: None, latency: None, editor: None }
    }
    fn first_track(s: &Song) -> String { s.tracks.iter().find(|t| t.id != KICK && !t.group && !t.vca).unwrap().id.clone() }

    /// Rec 2 (Leo 2026-12-05, "do recs"): chains go heard-first from the playhead, so their plug-ins load in that
    /// order: the track playing there, then the one whose clip comes next, then one with nothing after it.
    #[test]
    fn chains_go_heard_first_from_the_playhead() {
        let mut s = project::open_song(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/demo.togeda")).unwrap();
        let ids: Vec<String> = s.tracks.iter().filter(|t| !t.group && !t.vca).take(3).map(|t| t.id.clone()).collect();
        assert_eq!(ids.len(), 3, "the fixture has three plain tracks");
        for t in s.tracks.iter_mut().chain(s.returns.iter_mut()).chain(s.main.iter_mut()) { t.fx.clear(); }
        for (i, id) in ids.iter().enumerate() {
            s.tracks.iter_mut().find(|t| &t.id == id).unwrap().fx = vec![FxSlot { key: format!("k{i}"), plugin: "AU:synth".into(), ..Default::default() }];
        }
        let bar = 4.0 * project::PPQ;
        let tpl = s.clips[0].clone();
        let clip = |t: &str, start: f64, len: f64| std::sync::Arc::new(project::types::Clip { span: project::types::Span { t: t.into(), s: start, o: 0.0, n: len }, ..(*tpl).clone() });
        // ids[0]: over by bar 2 (nothing after the playhead); ids[1]: from bar 20; ids[2]: playing at bar 3.
        s.clips = vec![clip(&ids[0], 0.0, 2.0 * bar), clip(&ids[1], 20.0 * bar, bar), clip(&ids[2], 2.0 * bar, 4.0 * bar)];
        let mut c = Chains { at: 3.0 * bar, ..Default::default() };
        let sent: Vec<String> = plan(&mut c, &s).into_iter().filter_map(|m| match m { ClientMsg::Chain { track, .. } => Some(track), _ => None }).collect();
        assert_eq!(sent, vec![ids[2].clone(), ids[1].clone(), ids[0].clone()]);
        // From the start the first track plays first.
        let mut c = Chains::default();
        let sent: Vec<String> = plan(&mut c, &s).into_iter().filter_map(|m| match m { ClientMsg::Chain { track, .. } => Some(track), _ => None }).collect();
        assert_eq!(sent[0], ids[0]);
    }

    #[test]
    fn main_and_returns_take_links_first_and_a_chain_goes_once() {
        let mut s = song();
        let other = first_track(&s);
        s.tracks.iter_mut().find(|t| t.id == other).unwrap().fx = vec![FxSlot { key: "a1".into(), plugin: "AU:eq".into(), ..Default::default() }];
        if s.returns.is_empty() { s.returns.push(Track { id: "ret".into(), kind: "return".into(), ..Default::default() }); }
        s.returns[0].fx = vec![FxSlot { key: "r1".into(), plugin: "AU:verb".into(), ..Default::default() }];
        let ret = s.returns[0].id.clone();
        let mut c = Chains::default();
        let msgs = plan(&mut c, &s);
        let tracks: Vec<&str> = msgs.iter().map(|m| match m { ClientMsg::Chain { track, .. } => track.as_str(), _ => "?" }).collect();
        assert_eq!(tracks[0], ret, "a return before tracks");
        assert_eq!(tracks.len(), 3);
        assert_eq!(c.links[&ret], 0);
        assert!(plan(&mut c, &s).is_empty(), "nothing changed: nothing sent");
        // Nothing plays through a chain before the app says it runs.
        assert!(c.live_links().is_empty());
        assert!(c.on_status(KICK, vec![ok("9@eq")]));
        assert_eq!(c.live_links().len(), 1);
        assert!(!c.on_status(KICK, vec![ok("9@eq")]), "the same answer changes nothing");
    }

    #[test]
    fn safe_mode_brings_tracks_back_one_at_a_time() {
        let mut s = song();
        let other = first_track(&s);
        s.tracks.iter_mut().find(|t| t.id == other).unwrap().fx = vec![FxSlot { key: "a1".into(), plugin: "AU:eq".into(), ..Default::default() }];
        let mut c = Chains { safe: true, ..Default::default() };
        assert!(plan(&mut c, &s).is_empty(), "safe mode loads nothing");
        let (first, left) = c.safe_next(&s).map(|(t, n)| (t.id.clone(), n)).unwrap();
        assert_eq!(left, 2);
        c.safe_on.insert(first.clone());
        let m = plan(&mut c, &s);
        assert!(matches!(&m[..], [ClientMsg::Chain { track, .. }] if *track == first), "only the track let back in loads");
        let (second, left) = c.safe_next(&s).map(|(t, n)| (t.id.clone(), n)).unwrap();
        assert_eq!(left, 1);
        assert_ne!(first, second);
        c.safe_on.insert(second.clone());
        assert!(matches!(&plan(&mut c, &s)[..], [ClientMsg::Chain { track, .. }] if *track == second), "the first one isn't sent again");
        assert!(c.safe_next(&s).is_none(), "all back");
        c.safe = false;
        assert!(plan(&mut c, &s).is_empty(), "safe mode off with every track back: nothing reloads");
    }

    #[test]
    fn bypass_of_a_rack_resends_and_an_emptied_track_is_unchained() {
        let mut s = song();
        let mut c = Chains::default();
        let m = plan(&mut c, &s);
        assert!(matches!(&m[..], [ClientMsg::Chain { slots, .. }] if slots.len() == 3 && !slots[0].bypass));
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        let lim = kick.fx[2].bypass; // outside the rack: keeps its own
        kick.racks[0].bypass = true;
        let m = plan(&mut c, &s);
        assert!(matches!(&m[..], [ClientMsg::Chain { slots, .. }] if slots[0].bypass && slots[1].bypass && slots[2].bypass == lim));
        c.on_status(KICK, vec![ok("9@eq")]);
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx.clear();
        let m = plan(&mut c, &s);
        assert!(matches!(&m[..], [ClientMsg::Unchain { track }] if track == KICK));
        assert!(c.live_links().is_empty());
    }

    #[test]
    fn settings_kept_by_hash_come_from_the_file() {
        let mut s = song();
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        kick.fx[0].state = None;
        kick.fx[0].state_hash = Some("h".into());
        let states = BTreeMap::from([("h".to_string(), b"abc".to_vec())]);
        let m = Chains::default().plan(&s, &states, &|_| false, "p", "P", 48000.0);
        assert!(matches!(&m[..], [ClientMsg::Chain { slots, .. }] if slots[0].state.as_deref() == Some("YWJj")));
    }

    #[test]
    fn a_card_says_why_a_plug_in_plays_without_it() {
        let mut st = ok("k");
        assert_eq!(badge(true, false, Some(&st)), (String::new(), false));
        st.status = "stopped".into();
        assert_eq!(badge(true, false, Some(&st)).0, "Stopped working · Plays without it");
        st.status = "missing".into();
        assert!(badge(true, false, Some(&st)).1);
        assert!(badge(true, true, Some(&st)).0.contains("64 tracks"));
        assert!(badge(false, false, None).0.contains("didn't start"));
    }

    fn auto_song() -> Song {
        project::open_song(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/automation.togeda")).unwrap()
    }
    const AUTO_A: &str = "16@7509895534497236446";

    #[test]
    fn plug_in_lanes_go_as_frames_and_values_per_slot() {
        let s = auto_song();
        let a = fx_automation(&s, AUTO_A);
        // 120 BPM: a quarter note (960 ticks) is 24000 frames; ticks 0, 5760, 13440.
        assert_eq!(a["fxa"], serde_json::json!({"cutoff": [[0.0, 0.2], [144000.0, 0.9], [336000.0, 0.0]]}));
        assert_eq!(a.len(), 1); // vol and pan lanes stay out
        assert!(fx_automation(&s, "nope").is_empty());
        let mut s2 = s.clone();
        for l in &mut s2.auto_lanes { l.read = false; }
        assert!(fx_automation(&s2, AUTO_A).is_empty());
    }

    #[test]
    fn a_lane_edit_sends_the_chain_again() {
        let mut s = auto_song();
        let mut c = Chains::default();
        let first = plan(&mut c, &s);
        let ClientMsg::Chain { slots, .. } = first.iter().find(|m| matches!(m, ClientMsg::Chain { track, .. } if track == AUTO_A)).unwrap() else { unreachable!() };
        assert_eq!(slots[0].auto["cutoff"][1], serde_json::json!([144000.0, 0.9]));
        assert!(plan(&mut c, &s).is_empty());
        for l in &mut s.auto_lanes { if l.target.starts_with("fx:") { l.pts[1].v = 0.5; } }
        let again = plan(&mut c, &s);
        assert_eq!(again.len(), 1);
        assert!(plan(&mut c, &s).is_empty());
    }

    #[test]
    fn a_device_s_modulation_goes_with_its_slot_and_a_change_sends_the_chain_again() {
        // DEV-13: `mod:<output>:<slot>:<param>` = depth; the knob's kept value goes as `base`, a map to a slot not on
        // the track is left out.
        let mut s = auto_song();
        let t = s.tracks.iter_mut().find(|t| t.id == AUTO_A).unwrap();
        let mut dev = t.fx[0].clone();
        dev.key = "dev".into();
        dev.extra.insert("mod:wobble:fxa:cutoff".into(), serde_json::json!(0.5));
        dev.extra.insert("mod:wobble:gone:cutoff".into(), serde_json::json!(0.5));
        t.fx[0].params.insert("cutoff".into(), 0.25);
        t.fx.push(dev);
        let mut c = Chains::default();
        let slots_of_a = |m: &[ClientMsg]| m.iter().find_map(|m| match m {
            ClientMsg::Chain { track, slots, .. } if track == AUTO_A => Some(slots.clone()), _ => None }).unwrap();
        let slots = slots_of_a(&plan(&mut c, &s));
        assert_eq!(slots[1].mods, serde_json::json!([{"output": "wobble", "to": "fxa", "param": "cutoff", "depth": 0.5, "base": 0.25}]));
        assert!(slots[0].mods.is_null());
        assert!(!serde_json::to_string(&slots[0]).unwrap().contains("mods"));
        let t = s.tracks.iter_mut().find(|t| t.id == AUTO_A).unwrap();
        t.fx[1].extra.insert("mod:wobble:fxa:cutoff".into(), serde_json::json!(-0.2));
        assert_eq!(slots_of_a(&plan(&mut c, &s))[1].mods[0]["depth"], serde_json::json!(-0.2));
    }

    #[test]
    fn a_held_knob_takes_its_lane_out_of_the_chain() {
        let s = auto_song();
        let (slot, param) = ("fxa", "cutoff");
        let mut c = Chains::default();
        let auto_of = |m: &[ClientMsg]| m.iter().find_map(|m| match m {
            ClientMsg::Chain { track, slots, .. } if track == AUTO_A => Some(slots[0].auto.clone()), _ => None }).unwrap();
        assert!(auto_of(&plan(&mut c, &s))["cutoff"].is_array());
        assert!(plan(&mut c, &s).is_empty());
        assert!(c.hold(AUTO_A, slot, param));
        assert!(!c.hold(AUTO_A, slot, param));
        let held = plan(&mut c, &s);
        assert_eq!(held.len(), 1);
        assert!(auto_of(&held).get("cutoff").is_none());
        assert!(plan(&mut c, &s).is_empty());
        assert!(c.release(AUTO_A, slot, param));
        assert!(auto_of(&plan(&mut c, &s))["cutoff"].is_array());
    }

    fn hashed(bytes: &[u8]) -> (String, BTreeMap<String, Vec<u8>>) {
        let h = project::audio::sha256_hex(bytes);
        (h.clone(), BTreeMap::from([(h, bytes.to_vec())]))
    }
    fn set_state(s: &mut Song, h: &str) {
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        kick.fx[0].state = None;
        kick.fx[0].state_hash = Some(h.into());
    }
    fn plan_with(c: &mut Chains, s: &Song, st: &BTreeMap<String, Vec<u8>>) -> Vec<ClientMsg> { c.plan(s, st, &|_| false, "p", "P", 48000.0) }

    #[test]
    fn new_settings_for_a_playing_slot_go_with_one_set_state_and_a_second_plan_sends_nothing() {
        let mut s = song();
        let (a, mut st) = hashed(b"one");
        let (b, more) = hashed(b"two");
        st.extend(more);
        set_state(&mut s, &a);
        let mut c = Chains::default();
        assert!(matches!(&plan_with(&mut c, &s, &st)[..], [ClientMsg::Chain { .. }]));
        assert!(plan_with(&mut c, &s, &st).is_empty());
        // Load Preset of the same plug-in: same key and plug-in, other settings.
        set_state(&mut s, &b);
        let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
        let m = plan_with(&mut c, &s, &st);
        assert!(matches!(&m[..], [ClientMsg::SetState { track, key: k, data, .. }] if track == KICK && *k == key && data == "dHdv"), "{m:?}");
        assert!(plan_with(&mut c, &s, &st).is_empty(), "sent once");
        // Undo: back to the first ones.
        set_state(&mut s, &a);
        let m = plan_with(&mut c, &s, &st);
        assert!(matches!(&m[..], [ClientMsg::SetState { data, .. }] if data == "b25l"), "{m:?}");
    }

    #[test]
    fn an_agents_patch_brought_in_reaches_the_playing_plug_in_once_its_settings_are_kept() {
        // The session's settings as the project opened; the agent's patch comes in with settings it never had.
        let mut s = song();
        let (a, opened) = hashed(b"default multi");
        set_state(&mut s, &a);
        let mut session = std::sync::Arc::new(opened.clone());
        let mut c = Chains::default();
        plan_with(&mut c, &s, &session);
        let (b, file) = hashed(b"EL | Kick Me");
        let mut project = opened.clone();
        project.extend(file);
        set_state(&mut s, &b);
        assert!(plan_with(&mut c, &s, &session).is_empty(), "settings it doesn't hold can't be sent: the plug-in keeps playing the old ones");
        assert!(add_missing_states(&mut session, &project));
        let m = plan_with(&mut c, &s, &session);
        assert!(matches!(&m[..], [ClientMsg::SetState { data, .. }] if data == "RUwgfCBLaWNrIE1l"), "{m:?}");
        assert!(!add_missing_states(&mut session, &project), "nothing new: nothing copied");
    }

    #[test]
    fn what_the_plug_in_reports_is_never_sent_back_and_a_surfing_slot_is_left_alone() {
        let mut s = song();
        let (a, mut st) = hashed(b"one");
        let (b, more) = hashed(b"two");
        st.extend(more);
        set_state(&mut s, &a);
        let mut c = Chains::default();
        plan_with(&mut c, &s, &st);
        let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
        // A patch loaded in the plug-in's own window: read, then written to the project.
        c.on_state(KICK, &key, "dHdv");
        set_state(&mut s, &b);
        assert!(plan_with(&mut c, &s, &st).is_empty(), "the plug-in has them already");
        // Surfing: the project's change waits for Keep or Back.
        c.set_surfing(KICK, &key, true);
        set_state(&mut s, &a);
        assert!(plan_with(&mut c, &s, &st).is_empty());
        // A read while a setState is out is from before it.
        c.set_surfing(KICK, &key, false);
        let m = plan_with(&mut c, &s, &st);
        assert!(matches!(&m[..], [ClientMsg::SetState { .. }]));
        c.on_state(KICK, &key, "dHdv");
        assert!(c.read_is_stale(KICK, &s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0], &st), "setState unanswered");
        c.on_state_set(KICK, &key);
        assert!(!c.read_is_stale(KICK, &s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0], &st));
    }

    #[test]
    fn a_read_from_before_an_undo_is_not_the_projects_and_settings_gone_reload_the_plug_in() {
        let mut s = song();
        let (a, mut st) = hashed(b"one");
        let (b, more) = hashed(b"two");
        st.extend(more);
        set_state(&mut s, &a);
        let mut c = Chains::default();
        plan_with(&mut c, &s, &st);
        let slot = |s: &Song| s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].clone();
        assert!(!c.read_is_stale(KICK, &slot(&s), &st));
        set_state(&mut s, &b);
        plan_with(&mut c, &s, &st);
        c.on_state_set(KICK, &slot(&s).key);
        // Undo happened, the next plan hasn't run: a read of "two" must not be written back.
        set_state(&mut s, &a);
        assert!(c.read_is_stale(KICK, &slot(&s), &st));
        plan_with(&mut c, &s, &st);
        c.on_state_set(KICK, &slot(&s).key);
        assert!(!c.read_is_stale(KICK, &slot(&s), &st));
        // Settings nobody holds (a version's, pruned from the file): the plug-in has its defaults, never written over.
        let mut gone = slot(&s);
        gone.state_hash = Some("0".repeat(64));
        assert!(c.read_is_stale(KICK, &gone, &st));
        assert!(Chains::default().read_is_stale(KICK, &gone, &st), "before any plan too");
        // Back to no settings: only a new copy has the plug-in's own defaults.
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        kick.fx[0].state_hash = None;
        kick.fx[0].state = None;
        assert!(matches!(&plan_with(&mut c, &s, &st)[..], [ClientMsg::Reload { track, .. }] if track == KICK));
    }

    #[test]
    fn a_kit_whose_sounds_arrive_later_goes_again_once() {
        let mut s = song();
        let hash = "a".repeat(64);
        let state = project::edit::kit::state(&[project::edit::kit::Zone { key: 36, hash: hash.clone(), gain_db: 0.0 }]).unwrap();
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        kick.fx[0].kit = true;
        kick.fx[0].state = Some(state);
        kick.fx[0].state_hash = None;
        let mut c = Chains::default();
        let none = |_: &str| false;
        let here = |h: &str| h == "a".repeat(64);
        let n = |c: &mut Chains, f: &dyn Fn(&str) -> bool| c.plan(&s, &BTreeMap::new(), f, "p", "P", 48000.0);
        assert!(matches!(&n(&mut c, &none)[..], [ClientMsg::Chain { .. }]));
        assert!(n(&mut c, &none).is_empty());
        assert!(matches!(&n(&mut c, &here)[..], [ClientMsg::Chain { .. }]), "the sounds arrived");
        assert!(n(&mut c, &here).is_empty());
    }

    #[test]
    fn a_print_copy_takes_what_the_plug_in_plays_now() {
        let mut s = song();
        let (a, st) = hashed(b"one");
        set_state(&mut s, &a);
        let kick = s.tracks.iter_mut().find(|t| t.id == KICK).unwrap();
        kick.fx[0].params.insert("gain".into(), 0.4);
        let key0 = kick.fx[0].key.clone();
        let live = BTreeMap::from([(key0.clone(), "bmV3".to_string())]);
        let (_, msg) = Chains::default().print(&s, &st, &live, KICK, "p", "P", 48000.0).unwrap();
        let ClientMsg::Chain { slots, .. } = msg else { unreachable!() };
        assert_eq!(slots[0].state.as_deref(), Some("bmV3"));
        assert!(slots[0].params.is_empty(), "its values are inside");
        assert_eq!(slots[1].state, s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[1].state, "the saved ones for the others");
        let (_, msg) = Chains::default().print(&s, &st, &BTreeMap::new(), KICK, "p", "P", 48000.0).unwrap();
        let ClientMsg::Chain { slots, .. } = msg else { unreachable!() };
        assert_eq!(slots[0].state.as_deref(), Some("b25l"));
        assert_eq!(slots[0].params["gain"], 0.4);
    }

    fn st(key: &str, status: &str, name: &str, error: Option<&str>) -> SlotStatus {
        SlotStatus { key: key.into(), plugin: format!("AU:{key}"), name: Some(name.into()), status: status.into(), error: error.map(Into::into), warning: None, latency: None, editor: None }
    }

    /// An export's print copy of a track's chain (client.ts loadPrint): its own id, 48 kHz, the track's slots; the
    /// app's answers fill `prints` and never move the playing links.
    #[test]
    fn a_print_copy_is_its_own_chain_and_leaves_the_live_links_alone() {
        let s = song();
        let mut c = Chains::default();
        plan(&mut c, &s);
        assert!(c.on_status(KICK, vec![ok("9@eq")]));
        let live = c.live_links();
        assert!(c.print(&s, &BTreeMap::new(), &BTreeMap::new(), "nope", "p", "P", 48000.0).is_none(), "a track with no plug-ins has nothing to print");
        let (id, msg) = c.print(&s, &BTreeMap::new(), &BTreeMap::new(), KICK, "p", "P", 48000.0).unwrap();
        assert_eq!(id, format!("render:0:{KICK}"));
        let ClientMsg::Chain { track, rate, slots, track_name, .. } = msg else { panic!("a Chain") };
        assert_eq!((track.as_str(), rate, slots.len()), (id.as_str(), 48000.0, 3));
        assert!(track_name.ends_with("(render)"));
        assert_eq!(c.print(&s, &BTreeMap::new(), &BTreeMap::new(), KICK, "p", "P", 48000.0).unwrap().0, format!("render:1:{KICK}"), "each print has its own number");
        assert_eq!(c.print_ready(&id), None, "no answer yet");
        assert!(!c.on_status(&id, vec![st("9@eq", "loading", "EQ", None)]), "a print answer changes no live link");
        assert_eq!(c.live_links(), live);
        assert!(!c.status.contains_key(&id), "and is not a playing chain's status");
        assert_eq!(c.print_ready(&id), None, "still loading");
        c.on_status(&id, vec![st("9@eq", "ok", "EQ", None), st("9@comp", "ok", "Comp", None)]);
        assert_eq!(c.print_ready(&id), Some(Ok(())));
    }

    #[test]
    fn a_print_that_cannot_play_names_the_plug_in() {
        let mut c = Chains::default();
        let (id, msg) = c.print_plugin("Test Delay", "AU:delay", Some("AAAA".into()), BTreeMap::from([("mix".to_string(), 0.5)]), "p", "P", 48000.0);
        assert_eq!(id, "render:0:process");
        let ClientMsg::Chain { slots, rate, track_name, .. } = msg else { panic!("a Chain") };
        assert_eq!((rate, slots.len(), slots[0].key.as_str(), slots[0].state.as_deref(), track_name.as_str()), (48000.0, 1, "p", Some("AAAA"), "Test Delay (render)"));
        assert_eq!(slots[0].params["mix"], 0.5);
        for (status, error, want) in [
            ("stopped", Some("crashed"), "Test Delay: stopped working (crashed)"),
            ("failed", Some("no license"), "Test Delay: didn't load (no license)"),
            ("missing", None, "Test Delay: not installed"),
            ("limit", None, "Test Delay: too many plug-ins open"),
            ("away", None, "Test Delay: its gear is on another Mac"),
        ] {
            c.on_status(&id, vec![st("p", status, "Test Delay", error)]);
            assert_eq!(c.print_ready(&id), Some(Err(want.to_string())), "{status}");
        }
        // Two bad ones are both named; a plug-in still loading beside a bad one does not hide it.
        c.on_status(&id, vec![st("p", "missing", "A", None), st("q", "loading", "B", None), st("r", "stopped", "C", Some("x"))]);
        assert_eq!(c.print_ready(&id), Some(Err("A: not installed; C: stopped working (x)".into())));
        assert_eq!(c.print_ready("render:9:none"), None, "an id that was never loaded");
        // A plug-in without a name is named by its id.
        c.on_status(&id, vec![SlotStatus { name: None, ..st("p", "missing", "", None) }]);
        assert_eq!(c.print_ready(&id), Some(Err("AU:p: not installed".into())));
    }

    /// A slot that ran and stopped working still passes sound through its link (lined up), so the track keeps
    /// playing; Reload brings it back to "ok" (plugin-stopped-e2e).
    #[test]
    fn a_stopped_slot_keeps_its_link_and_says_so() {
        let s = song();
        let mut c = Chains::default();
        plan(&mut c, &s);
        c.on_status(KICK, vec![ok("9@eq")]);
        assert_eq!(c.live_links().len(), 1);
        assert!(!c.on_status(KICK, vec![st("9@eq", "stopped", "EQ", Some("crashed"))]), "ok to stopped: the link stays");
        assert_eq!(c.live_links().len(), 1);
        let slot = c.slot(KICK, "9@eq").unwrap();
        assert_eq!(badge(true, false, Some(slot)), ("Stopped working · Plays without it".to_string(), true));
        // One that never loaded does not take the link.
        assert!(c.on_status(KICK, vec![st("9@eq", "failed", "EQ", Some("x"))]));
        assert!(c.live_links().is_empty());
        c.on_status(KICK, vec![ok("9@eq")]);
        assert_eq!(c.live_links().len(), 1);
    }

    fn set_param(s: &mut Song, p: &str, v: f64) {
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0].params.insert(p.into(), v);
    }
    /// The app says every plug-in of Kick runs.
    fn running(c: &mut Chains, s: &Song) {
        let st = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx.iter().map(|f| ok(&f.key)).collect();
        c.on_status(KICK, st);
    }
    fn sets(m: &[ClientMsg]) -> Vec<(String, f64)> {
        m.iter().filter_map(|m| match m { ClientMsg::Set { id: Some(id), v, i: None, .. } => Some((id.clone(), *v)), _ => None }).collect()
    }

    /// Leo 2026-12-07 (Omnisphere's card, Part Level back with Cmd+Z): a card's turn keeps only the parameter's value,
    /// so its Undo and Redo change no settings. The value goes to the running plug-in as a `set` by id, once.
    #[test]
    fn undo_of_a_cards_turn_sets_the_plug_in_back() {
        let mut s = song();
        set_param(&mut s, "lvl", 0.5);
        let mut c = Chains::default();
        plan(&mut c, &s);
        running(&mut c, &s);
        set_param(&mut s, "lvl", 0.76);
        let m = plan(&mut c, &s);
        assert_eq!(sets(&m), vec![("lvl".into(), 0.76)], "{m:?}");
        assert!(plan(&mut c, &s).is_empty(), "sent once");
        // Undo, then Redo.
        set_param(&mut s, "lvl", 0.5);
        assert_eq!(sets(&plan(&mut c, &s)), vec![("lvl".into(), 0.5)]);
        set_param(&mut s, "lvl", 0.76);
        assert_eq!(sets(&plan(&mut c, &s)), vec![("lvl".into(), 0.76)]);
        // A step of two values (an XY, A/B): both go.
        set_param(&mut s, "lvl", 0.1);
        set_param(&mut s, "pan", 0.9);
        let mut got = sets(&plan(&mut c, &s));
        got.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(got, vec![("lvl".into(), 0.1), ("pan".into(), 0.9)]);
    }

    #[test]
    fn values_with_new_settings_a_read_or_a_lane_are_not_sent() {
        let mut s = song();
        let (a, mut st) = hashed(b"one");
        let (b, more) = hashed(b"two");
        st.extend(more);
        set_state(&mut s, &a);
        set_param(&mut s, "lvl", 0.5);
        let mut c = Chains::default();
        plan_with(&mut c, &s, &st);
        running(&mut c, &s);
        let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
        // Undo of a step that changed the settings too: the setState carries the values.
        set_state(&mut s, &b);
        set_param(&mut s, "lvl", 0.7);
        let m = plan_with(&mut c, &s, &st);
        assert!(matches!(&m[..], [ClientMsg::SetState { .. }]), "{m:?}");
        assert!(plan_with(&mut c, &s, &st).is_empty());
        // A window's read kept with the same settings: the plug-in holds it, nothing goes back.
        c.plugin_holds(KICK, &key, &BTreeMap::from([("lvl".to_string(), 0.3)]));
        set_param(&mut s, "lvl", 0.3);
        assert!(plan_with(&mut c, &s, &st).is_empty(), "a read isn't sent back");
        // A surfing slot is left alone.
        c.set_surfing(KICK, &key, true);
        set_param(&mut s, "lvl", 0.4);
        assert!(sets(&plan_with(&mut c, &s, &st)).is_empty());
        c.set_surfing(KICK, &key, false);
        plan_with(&mut c, &s, &st);
        // A value a lane plays is the lane's.
        s.auto_lanes.push(project::types::AutoLane { node: KICK.into(), target: format!("fx:{key}:lvl"), read: true, pts: vec![project::types::AutoPt { id: "a".into(), tick: 0.0, v: 0.2, sub: 0 }], keyed: true, steps: None });
        plan_with(&mut c, &s, &st); // the chain goes again with the lane
        set_param(&mut s, "lvl", 0.9);
        assert!(sets(&plan_with(&mut c, &s, &st)).is_empty(), "laned");
    }

    /// Undo of a parameter's first turn takes its kept value away: the plug-in goes back to its settings (CodeRabbit on #783).
    #[test]
    fn undo_of_a_first_turn_puts_the_settings_back() {
        let mut s = song();
        let (a, st) = hashed(b"one");
        set_state(&mut s, &a);
        let mut c = Chains::default();
        plan_with(&mut c, &s, &st);
        running(&mut c, &s);
        set_param(&mut s, "lvl", 0.8);
        assert_eq!(sets(&plan_with(&mut c, &s, &st)), vec![("lvl".into(), 0.8)]);
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0].params.remove("lvl");
        let m = plan_with(&mut c, &s, &st);
        assert!(matches!(&m[..], [ClientMsg::SetState { data, .. }] if data == "b25l"), "{m:?}");
        // With no settings kept, a new copy of the plug-in (its own defaults).
        let mut s = song();
        let mut c = Chains::default();
        plan(&mut c, &s);
        running(&mut c, &s);
        set_param(&mut s, "lvl", 0.8);
        plan(&mut c, &s);
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0].params.remove("lvl");
        let m = plan(&mut c, &s);
        assert!(matches!(&m[..], [ClientMsg::Reload { .. }]), "{m:?}");
    }

    /// A value that changes while the plug-in still loads waits for it (the app refuses a `set` then), and one that
    /// changes with a bypass (the chain goes again, a kept slot doesn't take its values) still goes.
    #[test]
    fn a_loading_slot_gets_its_value_once_it_runs_and_a_chain_resend_still_sets() {
        let mut s = song();
        set_param(&mut s, "lvl", 0.5);
        let mut c = Chains::default();
        plan(&mut c, &s);
        set_param(&mut s, "lvl", 0.8);
        assert!(sets(&plan(&mut c, &s)).is_empty(), "still loading");
        running(&mut c, &s);
        assert_eq!(sets(&c.take_ready()), vec![("lvl".into(), 0.8)], "sent once it runs");
        assert!(plan(&mut c, &s).is_empty() && c.take_ready().is_empty());
        let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0].bypass = !s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].bypass;
        set_param(&mut s, "lvl", 0.3);
        let m = plan(&mut c, &s);
        assert!(m.iter().any(|m| matches!(m, ClientMsg::Chain { .. })), "{m:?}");
        assert_eq!(sets(&m), vec![("lvl".into(), 0.3)], "{key}");
    }

    /// A reload's new copy is made from the chain last sent: once it runs, the values kept since go to it.
    #[test]
    fn a_reload_copy_gets_the_values_kept_since_the_chain() {
        let mut s = song();
        set_param(&mut s, "gain", 0.5);
        let mut c = Chains::default();
        plan(&mut c, &s);
        running(&mut c, &s);
        set_param(&mut s, "gain", 0.8);
        plan(&mut c, &s);
        set_param(&mut s, "pan", 0.1);
        plan(&mut c, &s);
        s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0].params.remove("pan");
        assert!(matches!(&plan(&mut c, &s)[..], [ClientMsg::Reload { .. }]));
        assert!(c.take_ready().is_empty(), "the copy still loads");
        running(&mut c, &s);
        assert_eq!(sets(&c.take_ready()), vec![("gain".into(), 0.8)]);
    }

    /// A read of the plug-in's window and a collaborator's change after it, in one plan: the change still goes.
    #[test]
    fn a_change_after_a_window_read_in_the_same_plan_still_goes() {
        let mut s = song();
        let (a, mut st) = hashed(b"one");
        let (b, more) = hashed(b"two");
        st.extend(more);
        set_state(&mut s, &a);
        set_param(&mut s, "lvl", 0.5);
        let mut c = Chains::default();
        plan_with(&mut c, &s, &st);
        running(&mut c, &s);
        let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
        c.on_state(KICK, &key, "dHdv");
        c.plugin_holds(KICK, &key, &BTreeMap::from([("lvl".to_string(), 0.3)]));
        set_state(&mut s, &b);
        set_param(&mut s, "lvl", 0.9);
        assert_eq!(sets(&plan_with(&mut c, &s, &st)), vec![("lvl".into(), 0.9)]);
    }

    #[derive(Clone, Debug)]
    enum Press { Turn(u8, u8), Read(u8, u8, bool), Collab(u8, u8), ReadThenCollab(u8, u8, u8, u8), Undo, Redo }

    /// The plug-in as the app runs it: what each message leaves it holding.
    /// The plug-in as the app runs it: what each message leaves it holding. `saved`: each settings blob's values (what a
    /// `setState` of it plays).
    fn hear(plugin: &mut BTreeMap<String, f64>, saved: &BTreeMap<String, BTreeMap<String, f64>>, key: &str, m: &[ClientMsg]) {
        for m in m {
            match m {
                ClientMsg::Chain { track, slots, .. } if track == KICK => if let Some(x) = slots.iter().find(|x| x.key == key) {
                    let b = base64::engine::general_purpose::STANDARD.decode(x.state.as_deref().unwrap_or_default()).unwrap();
                    *plugin = saved[&String::from_utf8(b).unwrap()].clone();
                    plugin.extend(x.params.clone());
                },
                ClientMsg::SetState { key: k, data, params: Some(p), .. } if k == key => {
                    let b = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
                    *plugin = saved[&String::from_utf8(b).unwrap()].clone();
                    plugin.extend(p.clone());
                }
                ClientMsg::Set { key: k, id: Some(id), v, .. } if k == key => { plugin.insert(id.clone(), *v); }
                ClientMsg::Reload { key: k, .. } if k == key => panic!("every step keeps settings: no reload"),
                _ => {}
            }
        }
    }

    use proptest::prelude::*;
    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 64, ..Default::default() })]
        /// Card turns, window reads (with new settings or values only), Undos and Redos in any order: after each, the
        /// running plug-in holds every value the project keeps (the card shows the plug-in's).
        #[test]
        fn the_plug_in_follows_undo_and_redo_of_card_turns(presses in proptest::collection::vec(proptest::prop_oneof![
            4 => (0u8..3, 0u8..=100).prop_map(|(p, v)| Press::Turn(p, v)),
            1 => (0u8..3, 0u8..=100, proptest::bool::ANY).prop_map(|(p, v, new)| Press::Read(p, v, new)),
            1 => (0u8..3, 0u8..=100).prop_map(|(p, v)| Press::Collab(p, v)),
            1 => (0u8..3, 0u8..=100, 0u8..3, 0u8..=100).prop_map(|(p, v, q, w)| Press::ReadThenCollab(p, v, q, w)),
            3 => proptest::strategy::Just(Press::Undo),
            2 => proptest::strategy::Just(Press::Redo),
        ], 1..60)) {
            let mut s = song();
            let ids = ["lvl", "Part 1 Level", "Part 2 Level"];
            let mut st = BTreeMap::new();
            let mut saved = BTreeMap::new();
            // A history entry: the settings blob's name and the kept values. Only "lvl" is kept at first: a Part Level's
            // first turn adds its value, and Undo of that takes it away again.
            let put = |s: &mut Song, st: &mut BTreeMap<String, Vec<u8>>, (b, p): &(String, BTreeMap<String, f64>)| {
                let (h, more) = hashed(b.as_bytes());
                st.extend(more);
                let f = &mut s.tracks.iter_mut().find(|t| t.id == KICK).unwrap().fx[0];
                f.state = None; f.state_hash = Some(h); f.params = p.clone();
            };
            saved.insert("0".to_string(), ids.iter().map(|i| (i.to_string(), 0.5)).collect::<BTreeMap<_, _>>());
            let mut hist = vec![("0".to_string(), BTreeMap::from([("lvl".to_string(), 0.5)]))];
            let mut at = 0;
            put(&mut s, &mut st, &hist[0]);
            let key = s.tracks.iter().find(|t| t.id == KICK).unwrap().fx[0].key.clone();
            let mut c = Chains::default();
            let mut plugin = BTreeMap::new();
            hear(&mut plugin, &saved, &key, &plan_with(&mut c, &s, &st));
            running(&mut c, &s);
            for (n, p) in presses.iter().enumerate() {
                match p {
                    Press::Turn(i, v) | Press::Read(i, v, _) => {
                        let (id, v) = (ids[usize::from(*i)].to_string(), f64::from(*v) / 100.0);
                        let mut next = hist[at].clone();
                        match p {
                            // A card's turn: the drag sets the plug-in live, the project keeps the value.
                            Press::Turn(..) => { plugin.insert(id.clone(), v); next.1.insert(id, v); }
                            // Turned in the plug-in's window, then read with new settings: kept values follow it.
                            Press::Read(_, _, true) => {
                                plugin.insert(id.clone(), v);
                                let name = format!("{n}");
                                saved.insert(name.clone(), plugin.clone());
                                for (k, x) in next.1.iter_mut() { *x = plugin[k]; }
                                next.0 = name.clone();
                                c.on_state(KICK, &key, &base64::engine::general_purpose::STANDARD.encode(&name));
                                c.plugin_holds(KICK, &key, &next.1);
                            }
                            // Read with the same settings: only a kept value follows (set_fx_window_state).
                            _ => {
                                if !next.1.contains_key(&id) { continue; }
                                plugin.insert(id.clone(), v);
                                next.1.insert(id, v);
                                c.plugin_holds(KICK, &key, &next.1);
                            }
                        }
                        if next == hist[at] { continue; }
                        hist.truncate(at + 1);
                        hist.push(next);
                        at += 1;
                    }
                    // Someone else's turn arrives: only the project changes (an edit made here is in its history too).
                    Press::Collab(i, v) => {
                        let mut next = hist[at].clone();
                        next.1.insert(ids[usize::from(*i)].into(), f64::from(*v) / 100.0);
                        if next == hist[at] { continue; }
                        hist.truncate(at + 1); hist.push(next); at += 1;
                    }
                    // A window read kept, then someone else's turn, both before the next plan.
                    Press::ReadThenCollab(i, v, j, w) => {
                        let mut next = hist[at].clone();
                        plugin.insert(ids[usize::from(*i)].into(), f64::from(*v) / 100.0);
                        let name = format!("{n}");
                        saved.insert(name.clone(), plugin.clone());
                        for (k, x) in next.1.iter_mut() { *x = plugin[k]; }
                        next.0 = name.clone();
                        c.on_state(KICK, &key, &base64::engine::general_purpose::STANDARD.encode(&name));
                        c.plugin_holds(KICK, &key, &next.1);
                        next.1.insert(ids[usize::from(*j)].into(), f64::from(*w) / 100.0);
                        hist.truncate(at + 1); hist.push(next); at += 1;
                    }
                    Press::Undo => { if at == 0 { continue; } at -= 1; }
                    Press::Redo => { if at + 1 == hist.len() { continue; } at += 1; }
                }
                put(&mut s, &mut st, &hist[at]);
                let m = plan_with(&mut c, &s, &st);
                hear(&mut plugin, &saved, &key, &m);
                if m.iter().any(|m| matches!(m, ClientMsg::SetState { .. })) { c.on_state_set(KICK, &key); }
                let (blob, kept) = &hist[at];
                let want: BTreeMap<String, f64> = saved[blob].iter().map(|(k, x)| (k.clone(), *kept.get(k).unwrap_or(x))).collect();
                prop_assert_eq!(&plugin, &want, "after press {} ({:?}): {:?}", n, p, m);
            }
        }
    }
}
