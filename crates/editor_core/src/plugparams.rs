//! What the app says of each running plug-in's parameters and load (web client.ts `params`, `slotLoad`): the knobs'
//! values and text as the plug-in reports them, and each plug-in's share of one core while playing.
use applink::msg::{Param, ServerMsg};
use std::collections::{BTreeMap, BTreeSet};

/// A knob moved by hand in a plug-in's own window.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowMove { pub track: String, pub key: String, pub id: String, pub v: f64 }

/// How long a window knob is still "held" after its last move (main.tsx fxAutoMove).
pub const MOVE_QUIET_MS: u64 = 400;

#[derive(Default, Debug)]
pub struct PlugParams {
    /// (track, slot key) → the plug-in's parameters.
    pub lists: BTreeMap<(String, String), Vec<Param>>,
    /// (track, slot key) → smoothed share of one core (0..1), kept while stopped.
    pub load: BTreeMap<(String, String), f64>,
    /// (track, slot key) the app says sleeps (silent: nothing playing through it).
    pub asleep: BTreeSet<(String, String)>,
    /// A hardware plug-in's own state: where its gear is and its MIDI port (`hw`).
    pub hw: BTreeMap<(String, String), crate::hardware::GearHere>,
    /// Ping on a hardware plug-in: running, or how it went.
    pub pings: BTreeMap<(String, String), crate::hardware::Ping>,
    /// Knob moves made in a plug-in's own window (not echoes of this side's own), waiting for the timeline: Touch and
    /// Latch record them (client.ts onAutoParam → fxAutoMove).
    pub moves: Vec<WindowMove>,
    /// Parameters a window move is recording: (track, slot key, parameter id) → when it last moved (ms).
    recording: BTreeMap<(String, String, String), u64>,
    /// Counts what a card shows: the panel draws again when it moves.
    pub ticks: u64,
    /// Slots whose parameters were asked of the app on this connection (a new connection has a new PlugParams).
    asked: BTreeSet<(String, String)>,
}

impl PlugParams {
    /// Every slot of the project that runs (`ok`) but has no parameter list yet and wasn't asked for one: each is
    /// marked asked. The app asks for all of them as soon as they run, so a card opens with its knobs (Leo 2026-12-04,
    /// "plugin card opening not preloaded and blinking"), not only the slots of the track on show.
    pub fn to_ask(&mut self, song: &project::Song, ok: impl Fn(&str, &str) -> bool) -> Vec<(String, String)> {
        let mut out = vec![];
        for t in song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()) {
            for s in &t.fx {
                let k = (t.id.clone(), s.key.clone());
                if self.asked.contains(&k) || self.lists.contains_key(&k) || !ok(&t.id, &s.key) { continue; }
                self.asked.insert(k.clone());
                out.push(k);
            }
        }
        out
    }
    /// A slot whose ask didn't go out (the connection refused it): asked again on the next look.
    pub fn unask(&mut self, track: &str, key: &str) { self.asked.remove(&(track.to_string(), key.to_string())); }
    /// Folds one message in; true when a card shows something new.
    pub fn take(&mut self, msg: &ServerMsg) -> bool {
        match msg {
            ServerMsg::Params { track, key, list } => {
                self.lists.insert((track.clone(), key.clone()), list.clone());
            }
            ServerMsg::Param { track, key, i, v, text, id, echo } => {
                // A move made in the plug-in's own window (the app echoes this side's own sets): the project's slots only.
                if *echo != Some(true) && !track.starts_with("render:") && !track.starts_with("preview:") {
                    let id = id.clone().or_else(|| self.lists.get(&(track.clone(), key.clone())).and_then(|l| l.iter().find(|p| p.i == *i)).map(|p| p.id.clone()));
                    if let Some(id) = id { self.moves.push(WindowMove { track: track.clone(), key: key.clone(), id, v: *v }); }
                }
                let Some(p) = self.lists.get_mut(&(track.clone(), key.clone())).and_then(|l| l.iter_mut().find(|p| p.i == *i)) else { return false };
                if p.v == *v && &p.text == text { return false; }
                p.v = *v;
                p.text = text.clone();
            }
            ServerMsg::Hw { track, key, here, mac, instrument, port } => {
                let g = crate::hardware::GearHere { here: *here, mac: mac.clone(), instrument: *instrument, port: port.clone() };
                if self.hw.insert((track.clone(), key.clone()), g.clone()) == Some(g) { return false; }
            }
            ServerMsg::HwPing { track, key, ok, frames, error } => {
                self.pings.insert((track.clone(), key.clone()), crate::hardware::Ping::Done { ok: *ok, frames: *frames as i64, error: error.clone() });
            }
            ServerMsg::Stats { tracks, .. } => {
                self.asleep.clear();
                for t in tracks {
                    for s in &t.slots {
                        if s.asleep == Some(true) { self.asleep.insert((t.track.clone(), s.key.clone())); }
                    }
                    // Stopped: keep the last playing figure; a print copy isn't a card.
                    if t.load <= 0.0 || t.track.starts_with("render:") { continue; }
                    for s in &t.slots {
                        let k = (t.track.clone(), s.key.clone());
                        let now = match self.load.get(&k) { Some(was) => was * 0.6 + s.load * 0.4, None => s.load };
                        self.load.insert(k, now);
                    }
                }
            }
            _ => return false,
        }
        self.ticks += 1;
        true
    }

    /// The window moves that came, oldest first.
    pub fn take_moves(&mut self) -> Vec<WindowMove> { std::mem::take(&mut self.moves) }
    /// A window move went to the recorder at `now` (ms).
    pub fn recorded(&mut self, track: &str, key: &str, id: &str, now: u64) {
        self.recording.insert((track.into(), key.into(), id.into()), now);
    }
    /// The window knobs that haven't moved for MOVE_QUIET_MS: let go (they leave the list).
    pub fn quiet(&mut self, now: u64) -> Vec<(String, String, String)> {
        let done: Vec<_> = self.recording.iter().filter(|(_, at)| now.saturating_sub(**at) >= MOVE_QUIET_MS).map(|(k, _)| k.clone()).collect();
        for k in &done { self.recording.remove(k); }
        done
    }

    /// This side moved a knob: what the card shows follows at once, the app's echo brings the text.
    pub fn set(&mut self, track: &str, key: &str, i: i64, v: f64) {
        if let Some(p) = self.lists.get_mut(&(track.to_string(), key.to_string())).and_then(|l| l.iter_mut().find(|p| p.i == i)) { p.v = v; }
        self.ticks += 1;
    }
    /// This side set a parameter by id (an Undo's value going back to the plug-in): the card shows it at once.
    pub fn set_id(&mut self, track: &str, key: &str, id: &str, v: f64) {
        if let Some(p) = self.lists.get_mut(&(track.to_string(), key.to_string())).and_then(|l| l.iter_mut().find(|p| p.id == id)) { p.v = v; }
        self.ticks += 1;
    }
    /// A Ping was sent: the card says "Pinging…" until the app answers.
    pub fn pinging(&mut self, track: &str, key: &str) {
        self.pings.insert((track.to_string(), key.to_string()), crate::hardware::Ping::Busy);
        self.ticks += 1;
    }
    /// This side picked a MIDI port: the card shows it before the app echoes.
    pub fn set_port(&mut self, track: &str, key: &str, port: &str) {
        if let Some(g) = self.hw.get_mut(&(track.to_string(), key.to_string())) { g.port = port.to_string(); }
        self.ticks += 1;
    }
    pub fn list(&self, track: &str, key: &str) -> Option<&Vec<Param>> { self.lists.get(&(track.to_string(), key.to_string())) }
}

/// One line of the Audio menu's "Heaviest" list.
#[derive(Clone, Debug, PartialEq)]
pub struct Heavy { pub track: String, pub key: String, pub name: String, pub track_name: String, pub load: f64, pub asleep: bool }

impl PlugParams {
    /// The plug-ins taking the most of one core (Audio menu; main.tsx `heaviestList`): at least 0.1 % or asleep, heaviest first.
    pub fn heaviest(&self, song: &project::Song, n: usize) -> Vec<Heavy> {
        let mut v: Vec<Heavy> = vec![];
        for t in &song.tracks {
            for s in &t.fx {
                let k = (t.id.clone(), s.key.clone());
                let (load, asleep) = (self.load.get(&k).copied().unwrap_or(0.0), self.asleep.contains(&k));
                if load >= 0.001 || asleep { v.push(Heavy { track: t.id.clone(), key: s.key.clone(), name: s.name.clone(), track_name: t.name.clone(), load, asleep }); }
            }
        }
        v.sort_by(|a, b| b.load.total_cmp(&a.load));
        v.truncate(n);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(v: serde_json::Value) -> ServerMsg { serde_json::from_value(v).unwrap() }

    #[test]
    fn params_values_and_load_follow_the_app() {
        let mut c = PlugParams::default();
        assert!(c.take(&msg(json!({"t": "params", "track": "t1", "key": "k", "list": [
            {"i": 0, "id": "gain", "name": "Gain", "unit": "dB", "v": 0.5, "text": "0.0", "steps": 0}]}))));
        assert!(c.take(&msg(json!({"t": "param", "track": "t1", "key": "k", "i": 0, "id": "gain", "v": 0.75, "text": "6.0"}))));
        let p = &c.list("t1", "k").unwrap()[0];
        assert_eq!((p.v, p.text.as_str()), (0.75, "6.0"));
        assert!(!c.take(&msg(json!({"t": "param", "track": "t1", "key": "k", "i": 0, "id": "gain", "v": 0.75, "text": "6.0"}))), "same value: nothing new");
        c.take(&msg(json!({"t": "stats", "cpu": 0.1, "tracks": [{"track": "t1", "load": 0.2, "slots": [{"key": "k", "load": 0.1}]}]})));
        c.take(&msg(json!({"t": "stats", "tracks": [{"track": "t1", "load": 0.2, "slots": [{"key": "k", "load": 0.2}]}]})));
        assert!((c.load[&("t1".into(), "k".into())] - 0.14).abs() < 1e-9);
        // Stopped: the last figure stays.
        c.take(&msg(json!({"t": "stats", "tracks": [{"track": "t1", "load": 0, "slots": [{"key": "k", "load": 0}]}]})));
        assert!((c.load[&("t1".into(), "k".into())] - 0.14).abs() < 1e-9);
    }

    #[test]
    fn the_heaviest_list_ranks_by_load_and_keeps_sleepers() {
        let mut song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        for t in song.tracks.iter_mut() { t.fx.clear(); }
        let slot = |k: &str, n: &str| project::types::FxSlot { key: k.into(), name: n.into(), ..Default::default() };
        let tid = song.tracks[0].id.clone();
        song.tracks[0].fx = vec![slot("a", "EQ"), slot("b", "Reverb"), slot("c", "Comp"), slot("d", "Idle")];
        let mut c = PlugParams::default();
        c.load.insert((tid.clone(), "a".into()), 0.05);
        c.load.insert((tid.clone(), "b".into()), 0.30);
        c.load.insert((tid.clone(), "d".into()), 0.0001);
        c.asleep.insert((tid.clone(), "c".into()));
        let v = c.heaviest(&song, 5);
        assert_eq!(v.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["Reverb", "EQ", "Comp"], "Idle is under 0.1 %");
        assert!(v[2].asleep);
        assert_eq!(c.heaviest(&song, 1).len(), 1);
    }

    #[test]
    fn every_running_plug_in_on_every_track_is_asked_for_its_parameters_once() {
        let mut song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        for t in song.tracks.iter_mut().chain(song.returns.iter_mut()).chain(song.main.iter_mut()) { t.fx.clear(); }
        let slot = |k: &str| project::types::FxSlot { key: k.into(), name: k.into(), ..Default::default() };
        let (a, b) = (song.tracks[0].id.clone(), song.tracks[1].id.clone());
        song.tracks[0].fx = vec![slot("eq"), slot("off")];
        song.tracks[1].fx = vec![slot("verb"), slot("listed")];
        let mut p = PlugParams::default();
        p.lists.insert((b.clone(), "listed".into()), vec![]);
        let ok = |_: &str, k: &str| k != "off";
        let first = p.to_ask(&song, ok);
        assert_eq!(first, vec![(a.clone(), "eq".into()), (b.clone(), "verb".into())], "the track not on show is asked too; a listed or stopped one isn't");
        assert!(p.to_ask(&song, ok).is_empty(), "asked once");
        p.unask(&a, "eq");
        assert_eq!(p.to_ask(&song, ok), vec![(a, "eq".into())], "an ask that didn't go out goes again");
    }

    fn param(track: &str, id: Option<&str>, echo: Option<bool>, v: f64) -> ServerMsg {
        ServerMsg::Param { track: track.into(), key: "k".into(), i: 3, id: id.map(Into::into), v, text: String::new(), echo }
    }
    #[test]
    fn a_move_in_the_plug_ins_window_is_queued_but_not_an_echo_or_a_print() {
        let mut p = PlugParams::default();
        p.lists.insert(("t".into(), "k".into()), vec![Param { i: 3, id: "gain".into(), name: "Gain".into(), unit: String::new(), v: 0.0, text: String::new(), steps: 0, def: None }]);
        p.take(&param("t", None, None, 0.5));
        p.take(&param("t", Some("gain"), Some(true), 0.6));
        p.take(&param("render:1:t", Some("gain"), None, 0.7));
        p.take(&param("preview:t", Some("gain"), None, 0.8));
        assert_eq!(p.take_moves(), vec![WindowMove { track: "t".into(), key: "k".into(), id: "gain".into(), v: 0.5 }]);
        assert!(p.take_moves().is_empty());
    }
    #[test]
    fn a_window_knob_lets_go_400_ms_after_its_last_move() {
        let mut p = PlugParams::default();
        p.recorded("t", "k", "gain", 1000);
        assert!(p.quiet(1399).is_empty());
        p.recorded("t", "k", "gain", 1300);
        assert!(p.quiet(1600).is_empty());
        assert_eq!(p.quiet(1700), vec![("t".to_string(), "k".to_string(), "gain".to_string())]);
        assert!(p.quiet(9000).is_empty());
    }
}
