//! What the app says of each running plug-in's parameters and load (web client.ts `params`, `slotLoad`): the knobs'
//! values and text as the plug-in reports them, and each plug-in's share of one core while playing.
use applink::msg::{Param, ServerMsg};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct PlugParams {
    /// (track, slot key) → the plug-in's parameters.
    pub lists: BTreeMap<(String, String), Vec<Param>>,
    /// (track, slot key) → smoothed share of one core (0..1), kept while stopped.
    pub load: BTreeMap<(String, String), f64>,
    /// (track, slot key) the app says sleeps (silent: nothing playing through it).
    pub asleep: BTreeSet<(String, String)>,
    /// Counts what a card shows: the panel draws again when it moves.
    pub ticks: u64,
}

impl PlugParams {
    /// Folds one message in; true when a card shows something new.
    pub fn take(&mut self, msg: &ServerMsg) -> bool {
        match msg {
            ServerMsg::Params { track, key, list } => {
                self.lists.insert((track.clone(), key.clone()), list.clone());
            }
            ServerMsg::Param { track, key, i, v, text, .. } => {
                let Some(p) = self.lists.get_mut(&(track.clone(), key.clone())).and_then(|l| l.iter_mut().find(|p| p.i == *i)) else { return false };
                if p.v == *v && &p.text == text { return false; }
                p.v = *v;
                p.text = text.clone();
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

    /// This side moved a knob: what the card shows follows at once, the app's echo brings the text.
    pub fn set(&mut self, track: &str, key: &str, i: i64, v: f64) {
        if let Some(p) = self.lists.get_mut(&(track.to_string(), key.to_string())).and_then(|l| l.iter_mut().find(|p| p.i == i)) { p.v = v; }
        self.ticks += 1;
    }
    pub fn list(&self, track: &str, key: &str) -> Option<&Vec<Param>> { self.lists.get(&(track.to_string(), key.to_string())) }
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
}
