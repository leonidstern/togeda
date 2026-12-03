//! The browser's plug-in filters and a plug-in's preset files (Leo 2026-12-02, options 1 and 5 of the browser
//! variants page, after Bitwig's browser): Kind, Vendor, Category and Format narrow the plug-ins (a picked filter
//! shows its pick, × clears it), and a plug-in's row opens its sounds in place (Library, Its Presets, Mine). What
//! needs no window is here; the panel is crates/app/src/panels/browser.rs.
use applink::msg::PluginDesc;
use std::path::{Path, PathBuf};

/// Instruments, effects (Bitwig's instrument and audio FX icons; no note FX here) or Devices: the person's own, from
/// My Devices (Leo 2026-12-03, rec 1 of the device onboarding page; Live's Max for Live beside Audio Effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Instrument, Effect, Device }
pub const KINDS: [Kind; 3] = [Kind::Instrument, Kind::Effect, Kind::Device];
impl Kind {
    pub fn label(self) -> &'static str { match self { Kind::Instrument => "Instruments", Kind::Effect => "Audio Effects", Kind::Device => "Devices" } }
}

/// An instrument plays a MIDI track's notes from its first slot (client.ts isInstrument).
pub fn is_instrument(p: &PluginDesc) -> bool {
    p.category == "Instrument" || (p.format.eq_ignore_ascii_case("clap") && p.tags.as_deref().unwrap_or("").split('|').any(|t| t == "instrument"))
}
/// A device from My Devices (format "Togeda").
pub fn is_device(p: &PluginDesc) -> bool { p.format.eq_ignore_ascii_case("togeda") }
pub fn kind_of(p: &PluginDesc) -> Kind { if is_device(p) { Kind::Device } else if is_instrument(p) { Kind::Instrument } else { Kind::Effect } }

/// The words of a plug-in's tags that say what it does ("EQ", "Reverb", "Synth"): VST3 subcategories and CLAP
/// features past the kind, each once, in the scan's order (the scan's `category` is only Effect or Instrument). An
/// Audio Unit has no tags: none.
pub fn categories(p: &PluginDesc) -> Vec<String> {
    const KIND: [&str; 13] = ["fx", "instrument", "effect", "audio-effect", "note-effect", "stereo", "mono", "surround", "musiceffect", "generator", "analyzer", "tools", "device"];
    let src = p.tags.clone().unwrap_or_default();
    let mut v: Vec<String> = vec![];
    for w in src.split('|').map(str::trim).filter(|w| !w.is_empty()) {
        if KIND.contains(&w.to_lowercase().as_str()) { continue; }
        let w = nice(w);
        if !v.contains(&w) { v.push(w); }
    }
    v
}
/// "eq" → "EQ", "reverb" → "Reverb", "Delay" stays.
fn nice(w: &str) -> String {
    if w.len() <= 3 { return w.to_uppercase(); }
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The maker as the list groups it.
pub fn vendor_of(p: &PluginDesc) -> String { if p.vendor.is_empty() { "Other".into() } else { p.vendor.clone() } }

/// A plug-in's maker and name, the same for its AU, VST3 and CLAP.
pub fn twin_key(p: &PluginDesc) -> (String, String) { (vendor_of(p).to_lowercase(), p.name.trim().to_lowercase()) }

/// The plug-ins with an Audio Unit's missing tags taken from its VST3 or CLAP twin, so Category finds the plug-in
/// whichever format its line shows.
pub fn share_tags(plugins: &[PluginDesc]) -> Vec<PluginDesc> {
    let tags: std::collections::HashMap<(String, String), String> = plugins.iter()
        .filter_map(|p| p.tags.as_ref().filter(|t| !t.is_empty()).map(|t| (twin_key(p), t.clone())))
        .collect();
    plugins.iter().map(|p| {
        let mut p = p.clone();
        if p.tags.as_deref().unwrap_or("").is_empty() && let Some(t) = tags.get(&twin_key(&p)) { p.tags = Some(t.clone()); }
        p
    }).collect()
}

/// Which filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which { Kind, Vendor, Category, Format }
pub const WHICH: [Which; 4] = [Which::Kind, Which::Vendor, Which::Category, Which::Format];
impl Which {
    pub fn label(self) -> &'static str { match self { Which::Kind => "Kind", Which::Vendor => "Vendor", Which::Category => "Category", Which::Format => "Format" } }
}

/// The picks, None for Any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters { pub kind: Option<Kind>, pub vendor: Option<String>, pub category: Option<String>, pub format: Option<String> }

impl Filters {
    pub fn any(&self) -> bool { self.kind.is_some() || self.vendor.is_some() || self.category.is_some() || self.format.is_some() }
    /// The pick's words, None for Any.
    pub fn shown(&self, w: Which) -> Option<String> {
        match w {
            Which::Kind => self.kind.map(|k| k.label().to_string()),
            Which::Vendor => self.vendor.clone(),
            Which::Category => self.category.clone(),
            Which::Format => self.format.as_ref().map(|f| f.to_uppercase()),
        }
    }
    pub fn clear(&mut self, w: Which) {
        match w { Which::Kind => self.kind = None, Which::Vendor => self.vendor = None, Which::Category => self.category = None, Which::Format => self.format = None }
    }
    /// Sets filter `w` to the option named `value` (as `options` gives it); None clears it.
    pub fn set(&mut self, w: Which, value: Option<&str>) {
        let v = value.map(str::to_string);
        match w {
            Which::Kind => self.kind = value.and_then(|s| KINDS.into_iter().find(|k| k.label() == s)),
            Which::Vendor => self.vendor = v,
            Which::Category => self.category = v,
            Which::Format => self.format = v.map(|s| s.to_lowercase()),
        }
    }
    fn keeps_but(&self, p: &PluginDesc, skip: Option<Which>) -> bool {
        (skip == Some(Which::Kind) || self.kind.is_none_or(|k| kind_of(p) == k))
            && (skip == Some(Which::Vendor) || self.vendor.as_ref().is_none_or(|v| &vendor_of(p) == v))
            && (skip == Some(Which::Category) || self.category.as_ref().is_none_or(|c| categories(p).contains(c)))
            && (skip == Some(Which::Format) || self.format.as_ref().is_none_or(|f| p.format.eq_ignore_ascii_case(f)))
    }
    /// Whether every filter keeps this plug-in.
    pub fn keeps(&self, p: &PluginDesc) -> bool { self.keeps_but(p, None) }
    /// Filter `w`'s choices with how many plug-ins each would show alongside the other picks, by name (Kind in its
    /// own order). A filter with nothing to choose (Audio Units have no categories) gives none.
    pub fn options(&self, plugins: &[PluginDesc], w: Which) -> Vec<(String, usize)> {
        // A plug-in here in two formats counts once (the list shows it on one line).
        let mut seen: std::collections::BTreeMap<String, std::collections::BTreeSet<(String, String)>> = Default::default();
        for p in plugins.iter().filter(|p| self.keeps_but(p, Some(w))) {
            let names = match w {
                Which::Kind => vec![kind_of(p).label().to_string()],
                Which::Vendor => vec![vendor_of(p)],
                Which::Category => categories(p),
                Which::Format => vec![p.format.to_uppercase()],
            };
            for n in names { seen.entry(n).or_default().insert(twin_key(p)); }
        }
        let mut v: Vec<(String, usize)> = seen.into_iter().map(|(n, s)| (n, s.len())).collect();
        if w == Which::Kind {
            // Devices always shows, at 0 too, so the person finds where their own go (and New Device…).
            if !v.iter().any(|(n, _)| n == Kind::Device.label()) { v.push((Kind::Device.label().to_string(), 0)); }
            v.sort_by_key(|(n, _)| KINDS.iter().position(|k| k.label() == n));
        }
        v
    }
}

/// A preset file of a plug-in: its name (the file's) and the folder it is in under the plug-in's own folder.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetFile { pub name: String, pub folder: String, pub path: PathBuf }

/// Where preset files live for a plug-in format: Logic's and the VST3 SDK's folders (native base/Util.cpp
/// vst3PresetRoots, AuHost.mm presets()).
pub fn preset_roots() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if cfg!(target_os = "macos") { v.push(home.join("Library/Audio/Presets")); } else { v.push(home.join(".vst3/presets")); }
    }
    if cfg!(target_os = "macos") { v.push("/Library/Audio/Presets".into()); }
    v
}
fn ext_of(format: &str) -> Option<&'static str> {
    match format.to_lowercase().as_str() { "au" => Some("aupreset"), "vst3" => Some("vstpreset"), _ => None }
}

/// The plug-in's preset files under `roots`/<vendor>/<name> (three folders deep, at most `limit`), by folder then
/// name, as the app lists them after the plug-in's own built-in ones (Its Presets).
pub fn preset_files_in(roots: &[PathBuf], vendor: &str, name: &str, format: &str, limit: usize) -> Vec<PresetFile> {
    let Some(ext) = ext_of(format) else { return vec![] };
    if vendor.is_empty() || name.is_empty() { return vec![]; }
    fn walk(dir: &Path, base: &Path, ext: &str, depth: usize, limit: usize, out: &mut Vec<PresetFile>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if out.len() >= limit { return; }
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 3 { walk(&p, base, ext, depth + 1, limit, out); }
            } else if ft.is_file() && p.extension().is_some_and(|x| x == ext) {
                let folder = p.parent().and_then(|d| d.strip_prefix(base).ok()).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                out.push(PresetFile { name, folder, path: p });
            }
        }
    }
    let mut out = vec![];
    for r in roots {
        let dir = r.join(vendor).join(name);
        if dir.is_dir() { walk(&dir, &dir, ext, 0, limit, &mut out); }
    }
    out.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    out
}
pub fn preset_files(p: &PluginDesc) -> Vec<PresetFile> { preset_files_in(&preset_roots(), &p.vendor, &p.name, &p.format, 5000) }

#[cfg(test)]
mod tests {
    use super::*;
    fn pd(name: &str, vendor: &str, format: &str, category: &str, tags: Option<&str>) -> PluginDesc {
        PluginDesc { id: format!("{format}:{name}"), format: format.into(), name: name.into(), vendor: vendor.into(), version: "1".into(), category: category.into(), tags: tags.map(str::to_string) }
    }

    #[test]
    fn categories_are_the_words_past_the_kind() {
        assert_eq!(categories(&pd("Pro-Q 4", "FabFilter", "vst3", "Effect", Some("Fx|EQ"))), vec!["EQ"]);
        assert_eq!(categories(&pd("Diva", "u-he", "vst3", "Instrument", Some("Instrument|Synth"))), vec!["Synth"]);
        assert_eq!(categories(&pd("Surge", "Surge", "clap", "Instrument", Some("instrument|synthesizer|stereo"))), vec!["Synthesizer"]);
        assert!(categories(&pd("AUDelay", "Apple", "au", "Effect", None)).is_empty(), "an Audio Unit says only its kind");
    }

    #[test]
    fn a_filter_counts_its_options_alongside_the_other_picks() {
        let all = vec![
            pd("Pro-Q 4", "FabFilter", "vst3", "Effect", Some("Fx|EQ")),
            pd("Pro-Q 4", "FabFilter", "au", "Effect", None),
            pd("Pro-C 2", "FabFilter", "vst3", "Effect", Some("Fx|Dynamics")),
            pd("Diva", "u-he", "vst3", "Instrument", Some("Instrument|Synth")),
        ];
        let mut f = Filters::default();
        assert_eq!(f.options(&all, Which::Kind), vec![("Instruments".to_string(), 1), ("Audio Effects".to_string(), 2), ("Devices".to_string(), 0)], "Pro-Q 4 counts once; Devices always shows");
        f.set(Which::Kind, Some("Audio Effects"));
        assert_eq!(f.options(&all, Which::Vendor), vec![("FabFilter".to_string(), 2)], "u-he makes no effect here");
        f.set(Which::Format, Some("VST3"));
        assert_eq!(f.shown(Which::Format).as_deref(), Some("VST3"));
        assert_eq!(all.iter().filter(|p| f.keeps(p)).count(), 2);
        f.set(Which::Category, Some("EQ"));
        assert_eq!(all.iter().filter(|p| f.keeps(p)).map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Pro-Q 4"]);
        f.clear(Which::Category);
        f.clear(Which::Format);
        f.clear(Which::Kind);
        assert!(!f.any());
    }

    #[test]
    fn my_devices_are_their_own_kind() {
        let dev = pd("Glass Pad", "Claude", "Togeda", "Instrument", Some("Device"));
        assert_eq!(kind_of(&dev), Kind::Device, "a device, even an instrument one");
        assert!(categories(&dev).is_empty(), "Device is its kind, not a category");
        let mut f = Filters::default();
        f.set(Which::Kind, Some("Devices"));
        assert!(f.keeps(&dev) && !f.keeps(&pd("Diva", "u-he", "vst3", "Instrument", None)));
    }

    #[test]
    fn an_audio_unit_takes_its_twins_categories() {
        let all = share_tags(&[pd("Pro-Q 4", "FabFilter", "au", "Effect", None), pd("Pro-Q 4", "FabFilter", "vst3", "Effect", Some("Fx|EQ")), pd("AUDelay", "Apple", "au", "Effect", None)]);
        assert_eq!(categories(&all[0]), vec!["EQ"]);
        assert!(categories(&all[2]).is_empty(), "no twin, no words");
        let mut f = Filters::default();
        f.set(Which::Category, Some("EQ"));
        assert_eq!(all.iter().filter(|p| f.keeps(p)).map(|p| p.format.as_str()).collect::<Vec<_>>(), vec!["au", "vst3"]);
    }

    #[test]
    fn preset_files_are_the_plug_ins_own_folder_by_folder() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("FabFilter/Pro-Q 4");
        std::fs::create_dir_all(base.join("Mastering")).unwrap();
        std::fs::write(base.join("Vocal Air.aupreset"), b"x").unwrap();
        std::fs::write(base.join("Mastering/Gentle.aupreset"), b"x").unwrap();
        std::fs::write(base.join("Mastering/notes.txt"), b"x").unwrap();
        std::fs::write(base.join("Other.vstpreset"), b"x").unwrap();
        let got = preset_files_in(&[dir.path().to_path_buf()], "FabFilter", "Pro-Q 4", "AU", 100);
        let names: Vec<(&str, &str)> = got.iter().map(|f| (f.folder.as_str(), f.name.as_str())).collect();
        assert_eq!(names, vec![("", "Vocal Air"), ("Mastering", "Gentle")]);
        assert_eq!(preset_files_in(&[dir.path().to_path_buf()], "FabFilter", "Pro-Q 4", "VST3", 100).len(), 1);
        assert!(preset_files_in(&[dir.path().to_path_buf()], "FabFilter", "Pro-Q 4", "CLAP", 100).is_empty(), "CLAP keeps no preset files here");
    }
}
