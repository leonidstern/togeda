//! My Devices in the editor (issue #631, DEV-6, DEV-7): the person's device files in ~/Music/Togeda/Devices offered
//! in the plug-in browser beside installed plug-ins, and what a slot needs to play one (its program as the slot's
//! settings, its knobs as the slot's parameters). Reading and checking a file is crates/device.
use std::path::{Path, PathBuf};
use togeda_device::{self as device, Device};
use project::edit::FxParam;

/// Ids of My Devices in the browser: `Togeda:Device:<file name>`; the slot itself keeps `Togeda:Device`.
pub const MINE: &str = "Togeda:Device:";
pub use togeda_device::PLUGIN_ID;
pub use togeda_device::inside;
/// The browser's New Device… line (Leo 2026-12-03, recs 1 and 2 of the device onboarding page): not a file, a blank
/// card on the track that asks Claude to build one.
pub const NEW: &str = "Togeda:NewDevice";

/// What a blank card's field asks for (an effect, or a sound on a MIDI track) and the line under it.
pub fn blank_words(midi: bool) -> (&'static str, &'static str) {
    if midi { ("Describe the sound…", "e.g. a glassy pad that swells with velocity") } else { ("Describe the effect…", "e.g. a delay that ducks under the vocal") }
}

/// Claude's first line in a blank card's chat: what it wants to know.
pub fn greeting(midi: bool) -> &'static str {
    if midi { "What should it sound like? For example, a glassy pad that swells with velocity." } else { "What should the effect do? For example, a delay that ducks under the vocal." }
}

/// Claude's first line in a device's Change with Claude chat (Leo 2026-12-03, "chat for changing existing plugin?").
pub fn change_greeting(name: &str) -> String {
    format!("What should change in {name}? For example, a Mix knob, or a softer top end.")
}

/// The Chat message a blank card's Build sends: the person's words, said as a device to build on this track.
pub fn build_ask(track: &str, midi: bool, words: &str) -> String {
    let what = if midi { "an instrument device" } else { "a device" };
    format!("Build {what} on {track}: {}", words.trim())
}

/// The person's own words in a Build message (the card's chat shows those, not the "Build a device on …:" lead):
/// the exact lead for this track taken off, else the message as it is.
pub fn asked_words<'a>(body: &'a str, track: &str, midi: bool) -> &'a str {
    body.strip_prefix(build_ask(track, midi, "").as_str()).unwrap_or(body)
}

/// The keys of a track's device slots (a blank card goes once a device slot is there that wasn't when it asked).
pub fn keys_on(t: &project::types::Track) -> std::collections::BTreeSet<String> {
    t.fx.iter().filter(|s| s.plugin == PLUGIN_ID).map(|s| s.key.clone()).collect()
}

/// Whether a device slot is on the track that wasn't among `before`.
pub fn new_device_on(t: &project::types::Track, before: &std::collections::BTreeSet<String>) -> bool {
    t.fx.iter().any(|s| s.plugin == PLUGIN_ID && !before.contains(&s.key))
}

pub fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Music").join("Togeda").join("Devices"))
}

/// A device file's text, if it is no bigger than the format allows (a huge or endless file is never read whole).
fn read_file(p: &Path) -> Option<String> {
    use std::io::Read;
    // Regular files only: a pipe or device in the folder would block the list.
    if !std::fs::metadata(p).ok()?.is_file() { return None; }
    let mut s = String::new();
    std::fs::File::open(p).ok()?.take(device::MAX_FILE as u64 + 1).read_to_string(&mut s).ok()?;
    (s.len() <= device::MAX_FILE).then_some(s)
}

/// The device files in `dir` that check out, by name.
pub fn list_in(dir: &Path) -> Vec<(String, Device)> {
    let mut out: Vec<(String, Device)> = std::fs::read_dir(dir).ok().into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "togeda-device"))
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().to_string();
            let d = device::read(&read_file(&p)?).ok()?;
            Some((stem, d))
        }).collect();
    out.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()));
    out
}

/// My Devices as entries of the plug-in list.
pub fn as_plugins(dir: &Path) -> Vec<applink::msg::PluginDesc> {
    list_in(dir).into_iter().map(|(stem, d)| applink::msg::PluginDesc {
        id: format!("{MINE}{stem}"), format: "Togeda".into(), name: d.name.clone(),
        vendor: if d.by.is_empty() { "My Devices".into() } else { d.by.clone() }, version: d.version.to_string(),
        category: if d.kind == "instrument" { "Instrument".into() } else { "Effect".into() },
        tags: Some(if d.kind == "midi" { "Device|MIDI".into() } else { "Device".into() }),
    }).collect()
}

/// The device a browser entry stands for, read again from its file.
pub fn of_entry(dir: &Path, id: &str) -> Option<Device> {
    let stem = id.strip_prefix(MINE)?;
    if stem.contains(['/', '\\']) { return None; }
    // Its samples come from beside it (DEV-14).
    device::read_in(&read_file(&dir.join(format!("{stem}.togeda-device")))?, Some(dir), None).ok()
}

/// What a slot keeps for `d`: its settings (base64 of the program, defaults in) and its parameters.
pub fn slot_settings(d: &Device) -> (String, Vec<FxParam>) {
    use base64::Engine;
    let values = d.defaults();
    let program = d.program(Some(&values));
    let params = d.params.iter().zip(&values).map(|(p, v)| FxParam {
        id: p.id.clone(), name: p.label.clone(), unit: p.unit.clone(), text: p.text(p.plain(*v)), steps: if p.steps > 1 { p.steps } else { 0 }, v: *v,
    }).collect();
    (base64::engine::general_purpose::STANDARD.encode(program.as_bytes()), params)
}

/// A device's settings too large to keep inline (samples in, DEV-14) as a plug-in part: its hash and bytes.
pub fn part_of(state: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine;
    if state.len() <= project::edit::kit::MAX_FX_STATE { return None; }
    let b = base64::engine::general_purpose::STANDARD.decode(state.trim()).ok()?;
    Some((project::audio::sha256_hex(&b), b))
}

/// What a device slot's card says about it, read from the slot's settings (base64 of the program).
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub name: String, pub by: String, pub version: i64, pub about: String, pub source: String,
    /// Its modulation outputs (DEV-13), in the file's order.
    pub outputs: Vec<String>,
    /// What the card shows besides knobs (DEV-19), in the file's order: the engine's "levels" for the slot carry
    /// each one's lowest and highest per block (`d`), an XY pad's two knob values.
    pub displays: Vec<ShowInfo>,
    /// It reads `sidechain`: the card offers a track to hear there.
    pub side: bool,
}

/// A display a device file declares (DEV-19): `kind` meter, scope or xy; `range` the values it spans (meter, scope);
/// `x` and `y` the knobs an XY pad moves.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowInfo { pub name: String, pub kind: String, pub label: String, pub range: (f64, f64), pub x: String, pub y: String }

pub fn info_of_state(state: &str) -> Option<SlotInfo> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(state.trim()).ok()?;
    let program = String::from_utf8(bytes).ok().filter(|p| p.starts_with("TDV1\n"))?;
    let source = device::source_of(&program)?.to_string();
    let d = device::read(&source).ok()?;
    let displays = d.displays.iter().map(|x| ShowInfo { name: x.name.clone(), kind: x.kind.clone(), label: x.label.clone(), range: x.range, x: x.x.clone(), y: x.y.clone() }).collect();
    Some(SlotInfo { outputs: d.mods.iter().map(|m| m.0.clone()).collect(), displays, side: d.hears_sidechain(), name: d.name, by: d.by, version: d.version, about: d.about, source })
}

/// A device slot's inside (the card's Inside window, Leo 2026-12-08), from the slot's settings: None when its
/// program carries no source to read.
pub fn inside_of_state(state: &str) -> Option<device::inside::Inside> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(state.trim()).ok()?;
    let program = String::from_utf8(bytes).ok().filter(|p| p.starts_with("TDV1\n"))?;
    let d = device::read(device::source_of(&program)?).ok()?;
    Some(device::inside::Inside::of(&d))
}

/// A device file's inside, from its source (lab pictures and tests).
pub fn inside_of_source(src: &str) -> Option<device::inside::Inside> { device::read(src).ok().map(|d| device::inside::Inside::of(&d)) }

/// A project's device into My Devices (the card's Save to My Devices), from the slot's settings (base64 of the
/// program, so its samples go back beside it as WAV files): what to tell the person.
pub fn save_to_library(state: &str) -> Result<String, String> {
    use base64::Engine;
    let dir = dir().ok_or("No home folder for My Devices.")?;
    let program = base64::engine::general_purpose::STANDARD.decode(state.trim()).ok().and_then(|b| String::from_utf8(b).ok()).ok_or("Its settings don't read.")?;
    let (to, said) = device::save_program_to(&dir, &program)?;
    let name = to.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(match said { "already in My Devices" => format!("{name} is already in My Devices."), _ => format!("Saved {name} to My Devices.") })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_blank_card_asks_for_an_effect_or_on_a_midi_track_a_sound() {
        assert_eq!(blank_words(false).0, "Describe the effect…");
        assert_eq!(blank_words(true).0, "Describe the sound…");
        assert_eq!(build_ask("Vocal", false, " a delay that ducks "), "Build a device on Vocal: a delay that ducks");
        assert_eq!(build_ask("Keys", true, "a glassy pad"), "Build an instrument device on Keys: a glassy pad");
        assert_eq!(asked_words(&build_ask("Vox: Lead", false, "a delay: short"), "Vox: Lead", false), "a delay: short");
        assert_eq!(asked_words("make it wider", "Vox", false), "make it wider");
        assert_eq!(change_greeting("Tape Wobble"), "What should change in Tape Wobble? For example, a Mix knob, or a softer top end.");
    }
    #[test]
    fn my_devices_are_offered_as_effects_and_bad_files_are_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("Wide.togeda-device"), "name = \"Wide\"\nby = \"Claude\"\n[params]\nwidth = { range = [0, 1], default = 0.5 }\n[blocks]\nout = { kind = \"pan\", pan = \"width - 0.5\" }\n").unwrap();
        std::fs::write(tmp.path().join("Broken.togeda-device"), "name = \"Broken\"\n").unwrap();
        let l = as_plugins(tmp.path());
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].id.as_str(), l[0].name.as_str(), l[0].vendor.as_str(), l[0].format.as_str()), ("Togeda:Device:Wide", "Wide", "Claude", "Togeda"));
        let d = of_entry(tmp.path(), &l[0].id).unwrap();
        let (state, params) = slot_settings(&d);
        assert_eq!(params[0].text, "0.50");
        use base64::Engine;
        let program = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(&state).unwrap()).unwrap();
        assert!(program.starts_with("TDV1\nname Wide\n") && program.contains("\nvalues 0.5\nsource\n"));
        let info = info_of_state(&state).unwrap();
        assert_eq!((info.name.as_str(), info.by.as_str(), info.version), ("Wide", "Claude", 1));
        assert!(info_of_state("not base64!").is_none());
        // The Inside window reads the same settings: its one block, the knob it reads, the math in words.
        let inside = inside_of_state(&state).unwrap();
        assert_eq!(inside.nodes.len(), 1);
        assert_eq!(inside.nodes[0].knobs, vec!["width".to_string()]);
        assert!(inside_of_state("not base64!").is_none());
        assert!(of_entry(tmp.path(), "Togeda:Device:../x").is_none());
        // A file past the format's size is left out without being read whole.
        std::fs::write(tmp.path().join("Huge.togeda-device"), "#".repeat(togeda_device::MAX_FILE + 10)).unwrap();
        assert_eq!(as_plugins(tmp.path()).len(), 1);
        assert!(of_entry(tmp.path(), "Togeda:Device:Huge").is_none());
        // A folder named like a device file is not read.
        std::fs::create_dir(tmp.path().join("Dir.togeda-device")).unwrap();
        assert_eq!(as_plugins(tmp.path()).len(), 1);
    }
}
