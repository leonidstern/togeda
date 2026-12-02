//! Safe mode (web client.ts `safe`, `LoadCrash`; ui/SafeBar.tsx; Ardour's "Disable all Plugins"). While a project's
//! plug-ins load, a marker is kept; if the app ended before they all loaded, the project's crash count goes up. At 2
//! in a row the project opens with its plug-ins off and the bar says which one was loading. Keep Off or Load Plug-ins
//! (which starts the count over); the Audio panel turns safe mode on and off later. Kept per project on this Mac.
use serde_json::{json, Value};

/// The app ended while this project's plug-ins loaded: how often in a row, and what was loading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadCrash { pub n: u32, pub plugin: Option<String>, pub track: Option<String> }

fn crash_key(project: &str) -> String { format!("load-crash:{project}") }
fn marker_key(project: &str) -> String { format!("loading:{project}") }

impl LoadCrash {
    fn to_json(&self) -> Value { json!({ "n": self.n, "plugin": self.plugin, "track": self.track }) }
    fn from_json(v: &Value) -> LoadCrash {
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
        LoadCrash { n: v.get("n").and_then(|x| x.as_u64()).unwrap_or(0) as u32, plugin: text("plugin"), track: text("track") }
    }
}

fn read(key: &str) -> Option<LoadCrash> { crate::prefs::get(key).map(|v| LoadCrash::from_json(&v)) }

/// The crash count at which the project opens in safe mode.
pub const ASK_AT: u32 = 2;

/// What opening does with the marker left from last time and the crash record: the new record (None: nothing to
/// keep) and whether to ask (the count reached `ASK_AT`). A marker means the app ended while plug-ins loaded.
pub fn opened(marker: Option<LoadCrash>, record: Option<LoadCrash>) -> (Option<LoadCrash>, bool) {
    let rec = match marker {
        Some(m) => Some(LoadCrash { n: record.map_or(0, |c| c.n) + 1, plugin: m.plugin, track: m.track }),
        None => record,
    };
    let ask = rec.as_ref().is_some_and(|c| c.n >= ASK_AT);
    (rec, ask)
}

/// A project opens: returns the record when it has reached `ASK_AT` (open in safe mode and ask).
pub fn on_open(project: &str) -> Option<LoadCrash> {
    let marker = read(&marker_key(project));
    let (rec, ask) = opened(marker.clone(), read(&crash_key(project)));
    if marker.is_some() {
        if let Some(c) = rec.as_ref() { crate::prefs::set(&crash_key(project), c.to_json()); }
        crate::prefs::remove(&marker_key(project));
    }
    rec.filter(|_| ask)
}

/// Plug-ins are loading (what is loading now, when known): keep the marker.
pub fn mark_loading(project: &str, track: Option<String>, plugin: Option<String>) {
    let m = LoadCrash { n: 0, plugin, track };
    crate::prefs::set(&marker_key(project), m.to_json());
}

/// Every plug-in loaded (or safe mode is on): the marker goes, and so does a crash count that no longer holds.
pub fn loaded(project: &str) {
    crate::prefs::remove(&marker_key(project));
    crate::prefs::remove(&crash_key(project));
}

/// Load Plug-ins: try again from a clean count.
pub fn reset(project: &str) { loaded(project); }

/// The bar's words, as SafeBar.tsx says them. `track` is the track's name when known.
pub fn bar_text(c: &LoadCrash, track: Option<&str>) -> String {
    let what = match (&c.plugin, track) {
        (Some(p), Some(t)) => Some(format!("{p} on {t}")),
        (Some(p), None) => Some(p.clone()),
        (None, Some(t)) => Some(format!("the plug-ins on {t}")),
        _ => None,
    };
    format!("Togeda closed twice while loading this project's plug-ins{}. They're off for now, so the project plays without them.",
        what.map(|w| format!(", the last time at {w}")).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_endings_while_loading_ask_and_one_does_not() {
        let m = || Some(LoadCrash { n: 0, plugin: Some("Omnisphere".into()), track: Some("t1".into()) });
        let (rec, ask) = opened(m(), None);
        assert!(!ask, "one crash only: no question yet");
        let (rec, ask) = opened(m(), rec);
        let c = rec.unwrap();
        assert!(ask);
        assert_eq!((c.n, c.plugin.as_deref(), c.track.as_deref()), (2, Some("Omnisphere"), Some("t1")));
        assert_eq!(opened(None, None), (None, false), "a clean open keeps nothing");
    }

    #[test]
    fn the_bar_names_what_was_loading() {
        let c = LoadCrash { n: 2, plugin: Some("Omnisphere".into()), track: Some("t".into()) };
        assert!(bar_text(&c, Some("Keys")).contains("the last time at Omnisphere on Keys."));
        assert!(!bar_text(&LoadCrash { n: 2, ..Default::default() }, None).contains("last time"));
    }
}
