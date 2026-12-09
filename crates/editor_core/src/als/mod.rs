//! Open an Ableton Live Set (.als) as a new local project (Leo 2026-12-09, "do 1-9" on the Ableton import page): our own
//! reader of Live 10, 11 and 12 sets (gzipped XML) builds the DAWproject import's plan, and the same code makes the
//! project, so both imports bring the same things. What comes: tempo and signature (with their automation), audio and
//! MIDI tracks, groups, returns (up to 4) with sends, Output to another track, volume, pan, mute, clips with warping,
//! loops written out, fades and clip gain, notes with chance, VST3 and AU plug-ins with their settings and racks,
//! volume, pan and plug-in automation, frozen tracks as their freeze audio, stand-ins for EQ Eight, Delay and Utility,
//! Session View clips and scenes, locators, take lanes, clip envelopes and the groove pool. The samples are found on
//! this Mac (find.rs) and copied into Audio Files. What doesn't come is in the report.
use crate::dawproject::Report;
use anyhow::{anyhow, bail, Result};
use std::io::Read;
use std::path::Path;

pub mod find;
pub mod read;
pub mod standins;

/// The most XML a set may unpack to.
const MAX_XML: u64 = 1 << 30;

/// The set's XML (gunzipped; a set saved uncompressed is read as it is).
pub fn xml_of(file: &Path) -> Result<String> {
    let raw = std::fs::read(file)?;
    let bytes = if raw.starts_with(&[0x1f, 0x8b]) {
        let mut out = vec![];
        flate2::read::MultiGzDecoder::new(&raw[..]).take(MAX_XML).read_to_end(&mut out).map_err(|_| anyhow!("That Live Set couldn't be unpacked."))?;
        out
    } else { raw };
    String::from_utf8(bytes).map_err(|_| anyhow!("That isn't an Ableton Live Set."))
}

/// Reads `file` and makes a new project in `root` from it.
pub fn import_new(file: &Path, root: &Path) -> Result<Report> { import_as(file, root, None) }

/// The same, named `name` (the CLI's `togeda new <folder> --from <set.als>`), else after the set's file.
pub fn import_as(file: &Path, root: &Path, name: Option<&str>) -> Result<Report> {
    let xml = xml_of(file)?;
    let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() })
        .map_err(|_| anyhow!("That isn't an Ableton Live Set."))?;
    let root_el = doc.root_element();
    if root_el.tag_name().name() != "Ableton" || read::kid(root_el, "LiveSet").is_none() { bail!("That isn't an Ableton Live Set."); }
    let mut finder = find::Finder::new(file);
    let mut plan = read::build(root_el, &mut finder);
    let off = bypass_missing(&mut plan, &Installed::here());
    if !plan.tracks.iter().any(|t| !t.is_return) { bail!("That Live Set has no tracks."); }
    let name = name.map(str::to_string).unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Live Set".into()));
    let mut rep = crate::dawproject::apply_plan(&plan, &name, root, "Import Live Set", "not found on this Mac", &|p| {
        // A set can name any file: only audio files are read and kept (never a key or document a set points at).
        if p.starts_with("?/") || !audio_name(p) { return None; }
        std::fs::read(p).ok().filter(|b| looks_like_audio(b))
    })?;
    if !off.is_empty() {
        let shown: Vec<&str> = off.iter().take(5).map(String::as_str).collect();
        let more = if off.len() > shown.len() { format!(" and {} more", off.len() - shown.len()) } else { String::new() };
        rep.changed.push(format!("Not on this Mac, so they came in bypassed: {}{more}. Install them and turn them on.", shown.join(", ")));
    }
    if finder.found_by_search > 0 { rep.changed.push(format!("{} sample{} found by name in another folder.", finder.found_by_search, if finder.found_by_search == 1 { " was" } else { "s were" })); }
    // Missing samples as one line.
    let pre = "not found on this Mac: ";
    let missing: Vec<String> = rep.skipped.iter().filter_map(|s| s.strip_prefix(pre)).filter(|n| !n.is_empty()).map(str::to_string).collect();
    rep.skipped.retain(|s| !s.starts_with(pre));
    if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().take(5).map(String::as_str).collect();
        let more = if missing.len() > shown.len() { format!(" and {} more", missing.len() - shown.len()) } else { String::new() };
        rep.skipped.push(format!("{} sample{} not found on this Mac ({}{more}): in Live, File › Collect All and Save, then open the set again",
            missing.len(), if missing.len() == 1 { "" } else { "s" }, shown.join(", ")));
    }
    Ok(rep)
}

/// The plug-ins this computer has, as far as can be known: VST3 from the shared scan the app keeps, AU from the
/// Components folders' Info.plists (Apple's own are always there). None for a format it can't tell.
pub(crate) struct Installed { vst3: Option<std::collections::HashSet<String>>, au: Option<Vec<Vec<u8>>> }

impl Installed {
    fn here() -> Self {
        let vst3 = crate::plugin_filters::shared_cache_path("vst3-scan.json").and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).map(|j| Self::vst3_uids(&j)).filter(|s| !s.is_empty());
        let au = if cfg!(target_os = "macos") {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
            let mut plists = vec![];
            for dir in [home.join("Library/Audio/Plug-Ins/Components"), "/Library/Audio/Plug-Ins/Components".into()] {
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    if let Ok(b) = std::fs::read(e.path().join("Contents/Info.plist")) { plists.push(b); }
                }
            }
            (!plists.is_empty()).then_some(plists)
        } else { None };
        Installed { vst3, au }
    }
    /// The VST3 class ids in the shared scan. The scan keeps bundles it saw once; only those still on disk count.
    fn vst3_uids(scan: &serde_json::Value) -> std::collections::HashSet<String> {
        scan["bundles"].as_object().into_iter().flat_map(|m| m.iter()).filter(|(path, _)| std::path::Path::new(path.as_str()).exists())
            .flat_map(|(_, e)| e["classes"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["uid"].as_str().map(str::to_ascii_uppercase)).collect()
    }
    /// Some(true) when it's here, Some(false) when it isn't, None when this Mac can't tell.
    fn has(&self, plugin: &str) -> Option<bool> {
        if let Some(uid) = plugin.strip_prefix("VST3:") { return self.vst3.as_ref().map(|s| s.contains(&uid.to_ascii_uppercase())); }
        let codes: Vec<&str> = plugin.strip_prefix("AU:")?.split(':').collect();
        let [ty, sub, man] = codes.as_slice() else { return None };
        if *man == "appl" { return Some(true); }
        let has = |b: &[u8], w: &str| b.windows(4).any(|x| x == w.as_bytes());
        self.au.as_ref().map(|l| l.iter().any(|b| has(b, ty) && has(b, sub) && has(b, man)))
    }
}

/// Plug-ins a set uses that this computer doesn't have come in bypassed, so the set plays and bounces without them
/// (Leo 2026-12-09, "Import missing ones bypassed"); their names, once each.
pub(crate) fn bypass_missing(plan: &mut crate::dawproject::read::Plan, here: &Installed) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for f in plan.tracks.iter_mut().flat_map(|t| t.fx.iter_mut()).chain(plan.main.fx.iter_mut()) {
        if here.has(&f.plugin) == Some(false) {
            f.bypass = true;
            if !names.contains(&f.name) { names.push(f.name.clone()); }
        }
    }
    names
}

/// A sample's file name ends in an audio format Live plays.
fn audio_name(p: &str) -> bool {
    let ext = Path::new(p).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "wav" | "wave" | "aif" | "aiff" | "aifc" | "flac" | "mp3" | "m4a" | "aac" | "mp4" | "ogg" | "caf")
}

/// The file's first bytes are an audio format's (WAV, AIFF, FLAC, MP3, MPEG-4, Ogg, CAF).
fn looks_like_audio(b: &[u8]) -> bool {
    let at = |o: usize, m: &[u8]| b.len() >= o + m.len() && &b[o..o + m.len()] == m;
    ((at(0, b"RIFF") || at(0, b"RF64") || at(0, b"BW64")) && at(8, b"WAVE")) || (at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")))
        || at(0, b"fLaC") || at(0, b"ID3") || (b.len() >= 2 && b[0] == 0xff && b[1] & 0xe0 == 0xe0) || at(4, b"ftyp") || at(0, b"OggS") || at(0, b"caff")
}

#[cfg(test)]
mod tests;
