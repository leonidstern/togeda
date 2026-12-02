//! Each person's things the old window kept, into the native editor's places (D3-D9, D13, D14 of the migration
//! check). The old key (web/src/arrange/**, appState) and where it goes:
//!
//! | old (app-state.json, else the account's user metadata) | native |
//! | --- | --- |
//! | `togeda.keys`, account `togedaKeys` | prefs `keys` |
//! | `togeda.collections`, account `togedaCollections` | prefs `collections` |
//! | `togeda.fades`, account `togedaFades` | prefs `fadePresets` |
//! | `togeda.pins`, account `togedaPins`; `togeda.localProjects[].trashed` | prefs `projects` (by .togeda path) |
//! | `daw.infoHelp` "0"/"1" | `infoHelp` |
//! | `togeda.launcher` | `launcher` |
//! | `daw.follow` "page"/"center"/"off" | `follow` (off: false) |
//! | `daw.stopReturn` | `stopReturn` |
//! | `daw.overview` | `overview` |
//! | `togeda.autoFollows` | `autoFollows` |
//! | `daw.sessionMixer` (px) | `sessionMixer` |
//! | `togeda.nativeBuffer` (frames) | `buffer` |
//! | `togeda.inputMonitor` | `inputMonitor` |
//! | `daw-plugin-sleep` | `sleepSilent` |
//! | `daw.detailHidden` | `detailHidden` |
//! | `daw.previewOn` | `previewOn` |
//! | `daw.picture` {overlay} | `picture` {overlay} |
//! | `daw.strip` | `strip` |
//! | `daw.heights.<project>` [[track, px]] | `track_heights` {track: px} |
//! | `daw.view.<project>` {scrollTick, pxPerTick, scrollY, stopTick} | `view:<.togeda path>` {x, y, ppb, playhead} |
//! | `daw.hidden.<project>` [track] | `hidden:<.togeda path>` [track] |
//! | `togeda.roll` | roll.json |
//! | `daw.midi`, account `togedaMidi`; doc map `midi`[name] | midi-map.json (global; by .togeda path) |
//! | Kept `presets:<who>`, `preset:<id>`, `state:<hash>` | presets.json, preset-states/ |
//! | `togeda.agentSessions` {thread: session} | `<folder>/.togeda-agent-sessions.json` |
//!
//! `togeda.originalsOk` is read by the native editor under its old name (originals.rs) and needs nothing.
use super::{Old, Prefs};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// "1" true, "0" false, else nothing.
fn flag(v: Option<&str>) -> Option<bool> { match v? { "1" => Some(true), "0" => Some(false), _ => None } }

/// The per-person settings and each project's view, for every key the native editor hasn't got yet. Returns the
/// native keys written.
pub fn apply(old: &Old, prefs: &mut dyn Prefs, paths: &HashMap<String, PathBuf>) -> Vec<String> {
    let mut out: Vec<(String, Value)> = vec![];
    let mut put = |k: &str, v: Option<Value>| if let Some(v) = v { out.push((k.to_string(), v)); };

    put("keys", old.get("togeda.keys").map(str::to_string).or_else(|| old.account("togedaKeys").and_then(|v| v.as_str().map(str::to_string)))
        .filter(|k| ["pt", "live", "logic"].contains(&k.as_str())).map(Value::String));
    put("collections", old.json("togeda.collections").or_else(|| old.account("togedaCollections")).filter(Value::is_object)
        .map(|v| crate::collections::Collections::from_json(&v).to_json()));
    put("fadePresets", old.json("togeda.fades").or_else(|| old.account("togedaFades"))
        .map(|v| json!(crate::fade_dialog::presets_from_web(&v))).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())));
    for (from, to) in [("daw.infoHelp", "infoHelp"), ("togeda.launcher", "launcher"), ("daw.stopReturn", "stopReturn"), ("daw.overview", "overview"),
        ("togeda.autoFollows", "autoFollows"), ("togeda.inputMonitor", "inputMonitor"), ("daw-plugin-sleep", "sleepSilent"),
        ("daw.detailHidden", "detailHidden"), ("daw.previewOn", "previewOn")] {
        put(to, flag(old.get(from)).map(Value::Bool));
    }
    put("follow", old.get("daw.follow").filter(|v| ["page", "center", "off"].contains(v)).map(|v| Value::Bool(v != "off")));
    let num = |k: &str| old.get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
    put("sessionMixer", num("daw.sessionMixer").filter(|h| *h >= 40.0).map(|h| json!(h)));
    put("buffer", num("togeda.nativeBuffer").filter(|b| crate::audio::BUFFER_SIZES.contains(&(*b as u32))).map(|b| json!(b)));
    put("picture", old.json("daw.picture").and_then(|v| v.get("overlay").cloned()).filter(Value::is_object).map(|o| json!({ "overlay": o })));
    put("strip", old.json("daw.strip").filter(Value::is_object).and_then(|v| {
        let s: project::edit::strip::Settings = serde_json::from_value(v).ok()?;
        serde_json::to_value(s).ok()
    }));
    put("projects", marks(old, paths));
    // Track heights: one table by track id (ids are unique across projects); the first project's height of a track wins.
    let mut heights = Map::new();
    for (_, v) in old.with_prefix("daw.heights.") {
        for pair in serde_json::from_str::<Value>(v).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            if let (Some(id), Some(h)) = (pair.get(0).and_then(Value::as_str), pair.get(1).and_then(Value::as_f64)) {
                heights.entry(id.to_string()).or_insert(json!(h));
            }
        }
    }
    if !heights.is_empty() {
        let mut have = prefs.get("track_heights").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let before = have.len();
        for (k, v) in heights { have.entry(k).or_insert(v); }
        if have.len() > before { out.push(("track_heights".into(), Value::Object(have))); }
    }
    // Each project's view and hidden tracks, under its file's path.
    for (id, v) in old.with_prefix("daw.view.") {
        let (Some(p), Ok(v)) = (paths.get(id), serde_json::from_str::<Value>(v)) else { continue };
        if let Some(view) = view_from_web(&v) { out.push((format!("view:{}", p.display()), view)); }
        // This person's loop there (ticks in the web, beats here).
        if let Some(l) = loop_from_web(&v) { out.push((format!("loop:{}", p.display()), l)); }
    }
    // The armed track (Record Enable) goes into the project's view.
    for (id, v) in old.with_prefix("daw.armed.") {
        let (Some(p), true) = (paths.get(id), !v.is_empty() && v != "null") else { continue };
        let key = format!("view:{}", p.display());
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, view)) => { view["armed"] = json!(v); }
            None => out.push((key, json!({ "armed": v }))),
        }
    }
    for (id, v) in old.with_prefix("daw.hidden.") {
        let Some(p) = paths.get(id) else { continue };
        let ids: Vec<String> = serde_json::from_str::<Value>(v).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default()
            .iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        if !ids.is_empty() { out.push((format!("hidden:{}", p.display()), json!(ids))); }
    }

    let mut wrote = vec![];
    for (k, v) in out {
        // Whatever the native editor keeps already is newer: it stays. (track_heights was merged above.)
        if k != "track_heights" && prefs.get(&k).is_some() { continue; }
        prefs.set(&k, v);
        wrote.push(k);
    }
    wrote
}

/// A project's view the old window kept (`daw.view.<p>`: scroll and zoom in ticks, the scroll down in px, where Stop
/// left the playhead), as the native timeline keeps it: beats and pixels per beat.
pub fn view_from_web(v: &Value) -> Option<Value> {
    let f = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    let ppt = f("pxPerTick").filter(|x| *x > 0.0)?;
    Some(json!({
        "x": (f("scrollTick").unwrap_or(0.0) / project::PPQ).max(0.0),
        "y": f("scrollY").unwrap_or(0.0).max(0.0),
        "ppb": ppt * project::PPQ,
        "playhead": (f("stopTick").unwrap_or(0.0) / project::PPQ).max(0.0),
        "session": v.get("view").and_then(Value::as_str) == Some("session"),
    })).map(|mut o| {
        // The selection and the selected track, when it kept them.
        let clips: Vec<&str> = v.get("selection").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if !clips.is_empty() { o["clips"] = json!(clips); }
        if let Some(t) = v.get("selectedTrack").and_then(Value::as_str) { o["track"] = json!(t); }
        o
    })
}

/// The web's per-project loop (`{on, s, e}` in ticks) as the native keeps it (beats).
fn loop_from_web(v: &Value) -> Option<Value> {
    let l = v.get("loop")?;
    let (on, s, e) = (l.get("on")?.as_bool()?, l.get("s")?.as_f64()?, l.get("e")?.as_f64()?);
    (s.is_finite() && e.is_finite() && s >= 0.0 && e >= s).then(|| json!({ "on": on, "s": s / project::PPQ, "e": e / project::PPQ }))
}

/// Pins (project ids, first on top) and the old Projects' Trash (`trashed` ms), as the native marks by file path.
fn marks(old: &Old, paths: &HashMap<String, PathBuf>) -> Option<Value> {
    let pins: Vec<String> = old.json("togeda.pins").or_else(|| old.account("togedaPins")).and_then(|v| v.as_array().cloned()).unwrap_or_default()
        .iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
    let mut m = crate::projects::Marks::default();
    for id in pins.iter().rev() { if let Some(p) = paths.get(id) { m.pin(p, true); } }
    for lp in old.local_projects() {
        if let (Some(at), Some(p)) = (lp.trashed, paths.get(&lp.id)) { m.trash(p, true, at); }
    }
    (!m.pins.is_empty() || !m.trashed.is_empty()).then(|| m.to_json())
}

/// The person's presets the old window kept (Kept `presets:<who>` lists, each body at `preset:<id>`, their plug-in
/// settings at `state:<hash>`) into presets.json and preset-states/. A preset already there stays as it is. Returns
/// (presets added, presets left out for want of a body: the account still has them).
pub fn presets(old: &Old, path: &Path) -> (usize, usize) {
    // The lists of every account this Mac kept (and "local", the window before any sign-in), newest of each id.
    let mut list: BTreeMap<String, Value> = BTreeMap::new();
    for (_, v) in old.kept_list("presets:") {
        for e in v.as_array().cloned().unwrap_or_default() {
            let Some(id) = e.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            let at = |x: &Value| x.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0);
            if list.get(&id).is_none_or(|have| at(have) < at(&e)) { list.insert(id, e); }
        }
    }
    if list.is_empty() { return (0, 0); }
    let mut store = crate::presets::Store::at(path.to_path_buf());
    let (mut added, mut without) = (0, 0);
    for (id, e) in list {
        if store.get(&id).is_some() { continue; }
        // {at, body} since presets were kept per revision; a bare body before that.
        let body = old.kept(&format!("preset:{id}")).map(|k| if k.get("at").is_some() && k.get("body").is_some() { k["body"].clone() } else { k });
        let Some(body) = body else { without += 1; continue };
        let mut v = e.clone();
        v["body"] = body;
        let Some(entry) = crate::presets::Entry::from_web(&v) else { without += 1; continue };
        let states: BTreeMap<String, Vec<u8>> = entry.body.slots.iter().filter_map(|s| s.sh.clone()).filter_map(|h| {
            let b = super::b64(old.kept(&format!("state:{h}"))?.as_str()?).or_else(|| old.plugin_state(&h))?;
            Some((h, b))
        }).collect();
        store.keep_states(&entry.body, &states);
        store.entries.push(entry);
        added += 1;
    }
    if added > 0 { store.save(); }
    (added, without)
}

/// The person's global MIDI mappings (`daw.midi`, else the account's `togedaMidi`: a JSON list as text) into
/// midi-map.json, when it has none. Returns how many.
pub fn midi_global(old: &Old, path: &Path) -> usize {
    let raw = old.get("daw.midi").map(str::to_string).filter(|s| !s.is_empty())
        .or_else(|| old.account("togedaMidi").and_then(|v| v.as_str().map(str::to_string)));
    let Some(list) = raw.and_then(|r| serde_json::from_str::<Value>(&r).ok()).filter(Value::is_array) else { return 0 };
    let mut store = std::fs::read_to_string(path).map(|t| crate::midimap::Store::parse(&t)).unwrap_or_default();
    if !store.global.is_empty() { return 0; }
    store.global = crate::midimap::Store::parse(&json!({ "global": list }).to_string()).global;
    let n = store.global.len();
    if n > 0 { write(path, &store.to_json()); }
    n
}

/// This person's mappings in one project (doc map `midi`, under the name the old window wrote with) into
/// midi-map.json under the project's file, when it has none there. A project that only ever lived on this Mac
/// (`local`) has no one else's: every name's mappings in it are the person's (signed out, then in, or a session
/// the Keychain keeps), joined.
pub fn midi_project(old: &Old, doc: &loro::LoroDoc, key: &str, path: &Path, local: bool) -> usize {
    let map = doc.get_map("midi");
    let text = |n: &str| map.get(n).and_then(|v| v.into_value().ok()).and_then(|v| v.as_string().map(|s| s.to_string()));
    let lists: Vec<String> = if local { map.keys().filter_map(|k| text(&k)).collect() } else { old.names().iter().filter_map(|n| text(n)).take(1).collect() };
    let mut all: Vec<Value> = vec![];
    for l in lists.iter().filter_map(|r| serde_json::from_str::<Value>(r).ok()).filter_map(|v| v.as_array().cloned()) {
        for m in l { if !all.iter().any(|x| x.get("id") == m.get("id")) { all.push(m); } }
    }
    if all.is_empty() { return 0; }
    let list = Value::Array(all);
    let mut store = std::fs::read_to_string(path).map(|t| crate::midimap::Store::parse(&t)).unwrap_or_default();
    if store.projects.get(key).is_some_and(|l| !l.is_empty()) { return 0; }
    let got = crate::midimap::Store::parse(&json!({ "global": list }).to_string()).global;
    let n = got.len();
    if n > 0 { store.projects.insert(key.to_string(), got); write(path, &store.to_json()); }
    n
}

/// The piano roll's lanes, lane height, row height and Expand (`togeda.roll`, the same keys roll.json reads) when the
/// native roll has no file yet.
pub fn roll(old: &Old, path: &Path) {
    if path.exists() { return; }
    let Some(v) = old.get("togeda.roll").filter(|v| serde_json::from_str::<Value>(v).is_ok_and(|v| v.is_object())) else { return };
    write(path, &crate::roll::prefs::Prefs::parse(v).to_json());
}

/// The Claude sessions of this project's asked threads (`togeda.agentSessions` was one table for all projects), into
/// the project folder's own, where it has none for a thread.
pub fn agent_sessions(old: &Old, folder: &Path, threads: &[String]) -> usize {
    let Some(all) = old.json("togeda.agentSessions").and_then(|v| v.as_object().cloned()) else { return 0 };
    let mut have = crate::agent_ask::Sessions::load(folder);
    let mut n = 0;
    for t in threads {
        let Some(s) = all.get(t).and_then(Value::as_str) else { continue };
        if have.get(t).is_none() && crate::agent_ask::thread_ok(t) { have.keep(folder, t, s); n += 1; }
    }
    n
}

fn write(path: &Path, text: &str) {
    if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() { let _ = std::fs::rename(&tmp, path); }
}
