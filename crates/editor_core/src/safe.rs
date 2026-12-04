//! Safe mode (web client.ts `safe`, `LoadCrash`; ui/SafeBar.tsx; Ardour's "Disable all Plugins"). While a project's
//! plug-ins load, a marker is kept; if the app ended before they all loaded, the project's crash count goes up. At 2
//! in a row the project opens with its plug-ins off and the bar says which one was loading. Keep Off or Load Plug-ins
//! (which starts the count over); the Audio panel turns safe mode on and off later. Kept per project on this Mac.
//! After a launch that didn't quit cleanly (a crash, or a hang Togeda was forced out of: crash.rs) one time is enough:
//! the project that was loading its plug-ins or playing then opens with them off for this session and the bar asks
//! (Leo 2026-12-02, rec 5). Nothing of it is written into the project.
use serde_json::{json, Value};

/// The app ended while this project's plug-ins loaded: how often in a row, and what was loading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadCrash { pub n: u32, pub plugin: Option<String>, pub track: Option<String>, pub why: Why }

/// What the project was doing when Togeda ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Why {
    /// Its plug-ins loaded (twice in a row, or once before a crash).
    #[default]
    Loading,
    /// It played (or recorded) when Togeda quit unexpectedly.
    Playing,
}

fn crash_key(project: &str) -> String { format!("load-crash:{project}") }
fn marker_key(project: &str) -> String { format!("loading:{project}") }

impl LoadCrash {
    fn to_json(&self) -> Value { json!({ "n": self.n, "plugin": self.plugin, "track": self.track }) }
    fn from_json(v: &Value) -> LoadCrash {
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
        LoadCrash { n: v.get("n").and_then(|x| x.as_u64()).unwrap_or(0) as u32, plugin: text("plugin"), track: text("track"), why: Why::Loading }
    }
}

fn read(key: &str) -> Option<LoadCrash> { crate::prefs::get(key).map(|v| LoadCrash::from_json(&v)) }

/// The crash count at which the project opens in safe mode.
pub const ASK_AT: u32 = 2;

/// What opening does with the marker left from last time and the crash record: the new record (None: nothing to
/// keep) and whether to ask (the count reached `ASK_AT`). A marker means the app ended while plug-ins loaded.
pub fn opened(marker: Option<LoadCrash>, record: Option<LoadCrash>) -> (Option<LoadCrash>, bool) {
    let rec = match marker {
        Some(m) => Some(LoadCrash { n: record.map_or(0, |c| c.n) + 1, plugin: m.plugin, track: m.track, why: Why::Loading }),
        None => record,
    };
    let ask = rec.as_ref().is_some_and(|c| c.n >= ASK_AT);
    (rec, ask)
}

/// The same after the last launch: `crashed` when it didn't quit cleanly, `playing` when this project played then.
/// A crash while loading asks at once; one while playing asks too (nothing is kept for it).
pub fn opened_after(marker: Option<LoadCrash>, record: Option<LoadCrash>, crashed: bool, playing: bool) -> (Option<LoadCrash>, Option<LoadCrash>) {
    let loading = marker.is_some();
    let (rec, ask) = opened(marker, record);
    let asked = if ask || (crashed && loading) { rec.clone() }
        else if crashed && playing { Some(LoadCrash { n: 1, plugin: None, track: None, why: Why::Playing }) }
        else { None };
    (rec, asked)
}

/// A project opens: returns the record when it has reached `ASK_AT` (open in safe mode and ask).
pub fn on_open(project: &str) -> Option<LoadCrash> {
    let marker = read(&marker_key(project));
    let playing = crate::crash::take_playing(project);
    let (rec, ask) = opened_after(marker.clone(), read(&crash_key(project)), crate::crash::unclean(), playing);
    if marker.is_some() {
        if let Some(c) = rec.as_ref() { crate::prefs::set(&crash_key(project), c.to_json()); }
        crate::prefs::remove(&marker_key(project));
    }
    ask
}

/// Plug-ins are loading (what is loading now, when known): keep the marker.
pub fn mark_loading(project: &str, track: Option<String>, plugin: Option<String>) {
    let m = LoadCrash { n: 0, plugin, track, why: Why::Loading };
    crate::prefs::set(&marker_key(project), m.to_json());
    crate::prefs::flush(); // on disk before the plug-ins load: a crash during the load must find it
}

/// Every plug-in loaded (or safe mode is on): the marker goes, and so does a crash count that no longer holds.
pub fn loaded(project: &str) {
    crate::prefs::remove(&marker_key(project));
    crate::prefs::remove(&crash_key(project));
}

/// Plug-ins brought back one at a time in safe mode all loaded: the marker goes, the crash count stays (the rest
/// are still off, so it hasn't been shown to hold).
pub fn step_done(project: &str) { crate::prefs::remove(&marker_key(project)); }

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
    let off = "They're off for now, so the project plays without them.";
    match (c.why, c.n >= ASK_AT) {
        (Why::Playing, _) => "Togeda quit unexpectedly while this project played. Its plug-ins are off for now, so it plays without them.".into(),
        (Why::Loading, false) => format!("Togeda quit unexpectedly while loading this project's plug-ins{}. {off}", what.map(|w| format!(", at {w}")).unwrap_or_default()),
        (Why::Loading, true) => format!("Togeda closed twice while loading this project's plug-ins{}. {off}", what.map(|w| format!(", the last time at {w}")).unwrap_or_default()),
    }
}

/// The bar's words while plug-ins come back one track at a time (`off`: tracks still off).
pub fn step_text(off: usize) -> String {
    match off {
        0 => "Every track's plug-ins are back.".into(),
        1 => "Plug-ins come back one track at a time: 1 track is still off.".into(),
        n => format!("Plug-ins come back one track at a time: {n} tracks are still off."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_endings_while_loading_ask_and_one_does_not() {
        let m = || Some(LoadCrash { n: 0, plugin: Some("Omnisphere".into()), track: Some("t1".into()), ..Default::default() });
        let (rec, ask) = opened(m(), None);
        assert!(!ask, "one crash only: no question yet");
        let (rec, ask) = opened(m(), rec);
        let c = rec.unwrap();
        assert!(ask);
        assert_eq!((c.n, c.plugin.as_deref(), c.track.as_deref()), (2, Some("Omnisphere"), Some("t1")));
        assert_eq!(opened(None, None), (None, false), "a clean open keeps nothing");
    }

    #[test]
    fn after_a_crash_once_is_enough_and_playing_counts() {
        let m = || Some(LoadCrash { n: 0, plugin: Some("Omnisphere".into()), track: None, why: Why::Loading });
        // A clean launch: one ending while loading only counts.
        assert!(opened_after(m(), None, false, false).1.is_none());
        // After a crash: asked at once, and the count is kept.
        let (rec, ask) = opened_after(m(), None, true, false);
        assert_eq!((rec.unwrap().n, ask.unwrap().why), (1, Why::Loading));
        // Playing when it crashed: asked, nothing kept.
        let (rec, ask) = opened_after(None, None, true, true);
        assert!(rec.is_none() && ask.as_ref().unwrap().why == Why::Playing);
        assert!(bar_text(&ask.unwrap(), None).starts_with("Togeda quit unexpectedly while this project played."));
        // Playing in a launch that quit cleanly (`crashed` false) asks nothing.
        assert_eq!(opened_after(None, None, false, true), (None, None));
        let once = LoadCrash { n: 1, plugin: Some("Omnisphere".into()), ..Default::default() };
        assert!(bar_text(&once, Some("Keys")).contains("while loading this project's plug-ins, at Omnisphere on Keys."));
    }

    #[test]
    fn the_bar_names_what_was_loading() {
        let c = LoadCrash { n: 2, plugin: Some("Omnisphere".into()), track: Some("t".into()), ..Default::default() };
        assert!(bar_text(&c, Some("Keys")).contains("the last time at Omnisphere on Keys."));
        assert!(!bar_text(&LoadCrash { n: 2, ..Default::default() }, None).contains("last time"));
        assert_eq!(step_text(2), "Plug-ins come back one track at a time: 2 tracks are still off.");
    }
}
