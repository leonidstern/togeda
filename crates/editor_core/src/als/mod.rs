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
    let plan = read::build(root_el, &mut finder);
    if !plan.tracks.iter().any(|t| !t.is_return) { bail!("That Live Set has no tracks."); }
    let name = name.map(str::to_string).unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Live Set".into()));
    let mut rep = crate::dawproject::apply_plan(&plan, &name, root, "Import Live Set", "not found on this Mac", &|p| {
        if p.starts_with("?/") { None } else { std::fs::read(p).ok() }
    })?;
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

#[cfg(test)]
mod tests;
