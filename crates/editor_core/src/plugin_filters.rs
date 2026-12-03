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

/// A preset of a plug-in: a file (its name, the folder it is in under the plug-in's own folder) or one built into the
/// plug-in (`builtin`: an AU factory preset or VST3 program, no path), as the app's list names them.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PresetFile { pub name: String, pub folder: String, pub path: PathBuf, pub builtin: bool }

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
                out.push(PresetFile { name, folder, path: p, builtin: false });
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

/// Where makers keep presets in their own formats (native plugin_host/VendorPresets.cpp `vendorRoots`): a test's folder
/// (`TOGEDA_VENDOR_PRESETS`), else the user's and the computer's.
#[derive(Clone, Debug, Default)]
pub struct VendorRoots { pub documents: Vec<PathBuf>, pub support: Vec<PathBuf>, pub presets: Vec<PathBuf>, pub music: Vec<PathBuf> }
pub fn vendor_roots() -> VendorRoots {
    if let Some(t) = std::env::var_os("TOGEDA_VENDOR_PRESETS").filter(|v| !v.is_empty()).map(PathBuf::from) {
        return VendorRoots { documents: vec![t.join("Documents")], support: vec![t.join("Application Support")], presets: vec![t.join("Presets")], music: vec![t.join("Music")] };
    }
    let mut r = VendorRoots::default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        r.documents.push(home.join("Documents"));
        r.support.push(home.join("Library/Application Support"));
        r.presets.push(home.join("Library/Audio/Presets"));
        r.music.push(home.join("Music"));
    }
    if cfg!(target_os = "macos") { r.support.push("/Library/Application Support".into()); r.presets.push("/Library/Audio/Presets".into()); }
    r
}
fn key_of(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }
/// Two names of one SSL plug-in ("SSL Native Bus Compressor 2" as the preset says and as the plug-in does).
fn same_name(a: &str, b: &str) -> bool {
    let strip = |s: &str| { let k = key_of(s); let k = k.strip_prefix("ssl").map(str::to_string).unwrap_or(k); k.strip_prefix("native").map(str::to_string).unwrap_or(k) };
    let (a, b) = (strip(a), strip(b));
    !a.is_empty() && a == b
}
/// Files ending in `ext` under `dir` (four folders deep), named by their sub-folder of `dir`.
fn walk_ext(dir: &Path, ext: &str, limit: usize, out: &mut Vec<PresetFile>, keep: &dyn Fn(&Path) -> bool) {
    fn go(dir: &Path, base: &Path, ext: &str, depth: usize, limit: usize, out: &mut Vec<PresetFile>, keep: &dyn Fn(&Path) -> bool) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if out.len() >= limit { return; }
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() { if depth < 4 { go(&p, base, ext, depth + 1, limit, out, keep); } continue; }
            if !ft.is_file() || !p.extension().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext)) || !keep(&p) { continue; }
            let folder = p.parent().and_then(|d| d.strip_prefix(base).ok()).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            out.push(PresetFile { name: p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), folder, path: p, builtin: false });
        }
    }
    go(dir, dir, ext, 0, limit, out, keep);
}
/// A plug-in's name without its maker's word in front ("Eventide UltraTap" = "ultratap").
fn without_word(name: &str, word: &str) -> String {
    let k = key_of(name);
    match k.strip_prefix(word) { Some(r) if !r.is_empty() => r.to_string(), _ => k }
}
/// UADx's folder of a plug-in's presets: the .lunacomponent whose id ("uaudio_pultec_eqp-1a") is the longest the
/// plug-in's name ("UADx Pultec EQP-1A EQ") starts with.
fn ua_component(roots: &VendorRoots, name: &str) -> Option<PathBuf> {
    let want = without_word(name, "uadx");
    let mut best: Option<(usize, PathBuf)> = None;
    for b in &roots.support {
        let Ok(rd) = std::fs::read_dir(b.join("Universal Audio/Plug-Ins")) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case("lunacomponent")) { continue; }
            let id = without_word(&p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), "uaudio");
            if id.len() >= 3 && want.starts_with(&id) && best.as_ref().is_none_or(|(n, _)| id.len() > *n) { best = Some((id.len(), p)); }
        }
    }
    best.map(|(_, p)| p)
}
fn dirs_starting(base: &Path, word: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(base) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(word))).collect();
    v.sort();
    v
}

/// A plug-in's preset files in its maker's own format (Leo 2026-12-03, "show all plug-in presets in the browser"):
/// FabFilter's .ffp in ~/Documents/FabFilter/Presets/<plug-in>, Valhalla's .vpreset in Application Support's
/// "Valhalla DSP, LLC"/<plug-in>/Presets (Room's in Audio/Presets), SSL's preset XML in Application Support's
/// Solid State Logic/PlugIns/Presets by its PluginName (or, the older kind, its root's name), Eventide's .tide in
/// ~/Music/Eventide/<plug-in>/Presets, UADx's JSON in its .lunacomponent's presets. The same files, names and folders as the app lists after the
/// plug-in's own (native plugin_host/VendorPresets.cpp), so a pick is found there by name; the app loads them.
pub fn vendor_files_in(roots: &VendorRoots, vendor: &str, name: &str, limit: usize) -> Vec<PresetFile> {
    let mut out = vec![];
    if name.is_empty() { return out; }
    let v = vendor.to_lowercase();
    let all = |_: &Path| true;
    if v.contains("fabfilter") {
        for d in &roots.documents { walk_ext(&d.join("FabFilter/Presets").join(name), "ffp", limit, &mut out, &all); }
    } else if v.contains("valhalla") {
        for b in &roots.support { for d in dirs_starting(b, "valhalla") { walk_ext(&d.join(name).join("Presets"), "vpreset", limit, &mut out, &all); } }
        for b in &roots.presets { for d in dirs_starting(b, "valhalla") { walk_ext(&d.join(name), "vpreset", limit, &mut out, &all); } }
    } else if v.contains("solid state") || v == "ssl" {
        let ours = |p: &Path| {
            let head: Vec<u8> = std::fs::read(p).map(|b| b.into_iter().take(600).collect()).unwrap_or_default();
            let head = String::from_utf8_lossy(&head);
            if head.contains("<SSL_PRESET") {
                // PluginName = "…" or '…', as the app's attribute reader takes it.
                let Some(at) = head.find("PluginName") else { return false };
                let rest = head[at + 10..].trim_start();
                let Some(rest) = rest.strip_prefix('=').map(str::trim_start) else { return false };
                let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { return false };
                return rest[1..].split(q).next().is_some_and(|n| same_name(n, name));
            }
            // The older kind (Drumstrip): the root named as the plug-in, its values in <Parameters>.
            let root = head.split('<').find(|t| !t.starts_with('?') && !t.starts_with('!') && !t.is_empty()).unwrap_or("");
            let root = root.split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("");
            head.contains("<Parameters") && same_name(root, name)
        };
        for b in &roots.support {
            let Ok(rd) = std::fs::read_dir(b.join("Solid State Logic/PlugIns/Presets")) else { continue };
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs { walk_ext(&d, "xml", limit, &mut out, &ours); }
        }
    } else if v.contains("eventide") {
        let want = without_word(name, "eventide");
        for m in &roots.music {
            let Ok(rd) = std::fs::read_dir(m.join("Eventide")) else { continue };
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| without_word(&n.to_string_lossy(), "eventide") == want)).collect();
            dirs.sort();
            for d in dirs { walk_ext(&d.join("Presets"), "tide", limit, &mut out, &all); }
        }
    } else if v.contains("universal audio") || v.contains("uadx") {
        // Its files say "Acoustic_Gtr_Presence" for "Acoustic Gtr Presence".
        let from = out.len();
        if let Some(c) = ua_component(roots, name) { walk_ext(&c.join("algo.bundle/Contents/Resources/presets"), "json", limit, &mut out, &all); }
        for f in &mut out[from..] { f.name = f.name.replace('_', " "); }
    }
    out.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    out.truncate(limit);
    out
}
pub fn vendor_files(p: &PluginDesc) -> Vec<PresetFile> { vendor_files_in(&vendor_roots(), &p.vendor, &p.name, 2000) }

/// A file of the computer's shared plug-in cache, where the app keeps scans, load failures and built-in presets
/// (native plugin_host/CachePath.cpp `sharedCachePath`): `DAW_BRIDGE_SCAN_SHARED`'s folder, else the user's caches.
pub fn shared_cache_path(name: &str) -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("DAW_BRIDGE_SCAN_SHARED").filter(|v| !v.is_empty()) {
        return if v == "off" { None } else { Some(PathBuf::from(v).parent()?.join(name)) };
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(if cfg!(target_os = "macos") { home.join("Library/Caches/Togeda").join(name) } else {
        std::env::var_os("XDG_CACHE_HOME").filter(|x| !x.is_empty()).map(|x| PathBuf::from(x).join("togeda")).unwrap_or_else(|| home.join(".cache/togeda")).join(name)
    })
}

/// A plug-in's built-in presets (AU factory presets, VST3 programs) as the app last read them from it
/// (builtin-presets.json, native services/Bridge.cpp `keepBuiltinPresets`), by plug-in id. None when it was never
/// asked: the plug-in has to be opened once to say.
pub fn builtin_presets_in(file: &Path, id: &str) -> Option<Vec<PresetFile>> {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let list = j.get("plugins")?.get(id)?.as_array()?;
    // One name over and over ("Default", "ProgramChan") is a placeholder, not presets (surf::own_items).
    let names: Vec<&str> = list.iter().filter_map(|e| e["name"].as_str()).collect();
    if names.len() > 1 && names.iter().all(|n| *n == names[0]) { return Some(vec![]); }
    Some(list.iter().map(|e| PresetFile {
        name: e["name"].as_str().unwrap_or("").to_string(),
        folder: e["folder"].as_str().unwrap_or("").to_string(),
        path: PathBuf::new(),
        builtin: true,
    }).filter(|e| !e.name.is_empty()).collect())
}
pub fn builtin_presets(id: &str) -> Option<Vec<PresetFile>> { builtin_presets_in(&shared_cache_path("builtin-presets.json")?, id) }

/// The built-in ones of the app's list of a plug-in's presets (name, folder, file), without a placeholder list.
pub fn builtin_of(list: &[(String, String, bool)]) -> Vec<PresetFile> {
    let v: Vec<PresetFile> = list.iter().filter(|(n, _, file)| !file && !n.is_empty())
        .map(|(n, f, _)| PresetFile { name: n.clone(), folder: f.clone(), path: PathBuf::new(), builtin: true }).collect();
    if v.len() > 1 && v.iter().all(|e| e.name == v[0].name) { return vec![]; }
    v
}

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
    fn makers_own_preset_files_are_found_where_they_keep_them() {
        let dir = tempfile::tempdir().unwrap();
        let put = |p: &str, s: &str| { let p = dir.path().join(p); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, s).unwrap(); };
        put("Documents/FabFilter/Presets/Pro-Q 3/Vocal.ffp", "FQ3p");
        put("Documents/FabFilter/Presets/Pro-Q 3/Mastering/Air.ffp", "FQ3p");
        put("Application Support/Valhalla DSP, LLC/ValhallaVintageVerb/Presets/Factory/Halls/300 Large Hall.vpreset", "<x/>");
        put("Presets/Valhalla DSP, LLC/ValhallaRoom/Rooms/Small.vpreset", "<x/>");
        put("Application Support/Solid State Logic/PlugIns/Presets/BusComp2/Bass - Warm Comp.xml", "<SSL_PRESET PluginName=\"SSL Native Bus Compressor 2\">");
        put("Application Support/Solid State Logic/PlugIns/Presets/BusComp2/Producer Presets/Andy/Glue.xml", "<SSL_PRESET PluginName=\"SSL Native Bus Compressor 2\">");
        put("Application Support/Solid State Logic/PlugIns/Presets/ChannelStrip2/Vox.xml", "<SSL_PRESET PluginName=\"SSL Native Channel Strip 2\">");
        put("Application Support/Solid State Logic/PlugIns/Presets/ChannelStrip2/Air.xml", "<SSL_PRESET PluginName = 'SSL Native Channel Strip 2'>");
        put("Application Support/Solid State Logic/PlugIns/Presets/Drumstrip/Snare.xml", "<?xml version=\"1.0\"?>\n<Drumstrip><Parameters input=\"0.5\"/></Drumstrip>");
        put("Music/Eventide/UltraReverb/Presets/Halls/1 - Large Hall.tide", "{}");
        put("Music/Eventide/UltraTap/Presets/x.tide", "{}");
        let ua = "Application Support/Universal Audio/Plug-Ins";
        put(&format!("{ua}/uaudio_pultec_eqp-1a.lunacomponent/algo.bundle/Contents/Resources/presets/Acoustic_Gtr.json"), "{}");
        put(&format!("{ua}/uaudio_pultec.lunacomponent/algo.bundle/Contents/Resources/presets/Other.json"), "{}");
        let r = VendorRoots { documents: vec![dir.path().join("Documents")], support: vec![dir.path().join("Application Support")], presets: vec![dir.path().join("Presets")], music: vec![dir.path().join("Music")] };
        let names = |v: Vec<PresetFile>| v.into_iter().map(|f| (f.folder, f.name)).collect::<Vec<_>>();
        assert_eq!(names(vendor_files_in(&r, "FabFilter", "Pro-Q 3", 100)), [("".into(), "Vocal".into()), ("Mastering".into(), "Air".into())]);
        assert_eq!(names(vendor_files_in(&r, "Valhalla DSP, LLC", "ValhallaVintageVerb", 100)), [("Factory/Halls".to_string(), "300 Large Hall".to_string())]);
        assert_eq!(vendor_files_in(&r, "Valhalla DSP", "ValhallaRoom", 100).len(), 1, "Room's in Audio/Presets");
        assert_eq!(names(vendor_files_in(&r, "Solid State Logic", "SSL Native Bus Compressor 2", 100)), [("".into(), "Bass - Warm Comp".into()), ("Producer Presets/Andy".into(), "Glue".into())], "by PluginName, not its folder's short name");
        assert_eq!(names(vendor_files_in(&r, "Solid State Logic", "SSL Native Drumstrip", 100)), [("".into(), "Snare".into())], "the older kind by its root");
        assert_eq!(names(vendor_files_in(&r, "Eventide", "UltraReverb", 100)), [("Halls".into(), "1 - Large Hall".into())]);
        assert_eq!(names(vendor_files_in(&r, "Universal Audio (UADx)", "UADx Pultec EQP-1A EQ", 100)), [("".into(), "Acoustic Gtr".into())], "the longest bundle id");
        assert_eq!(names(vendor_files_in(&r, "Solid State Logic", "SSL Native Channel Strip 2", 100)), [("".into(), "Air".into()), ("".into(), "Vox".into())], "either quote");
        assert!(vendor_files_in(&r, "Apple", "AUDelay", 100).is_empty());
    }

    #[test]
    fn built_in_presets_come_from_the_computers_cache() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("builtin-presets.json");
        std::fs::write(&f, r#"{"plugins":{"AU:aufx:x:y":[{"name":"Warm","folder":""},{"name":"Bright","folder":"Bank A"}],"VST3:z":[{"name":"Default","folder":""},{"name":"Default","folder":""}]}}"#).unwrap();
        let got = builtin_presets_in(&f, "AU:aufx:x:y").unwrap();
        assert_eq!(got.iter().map(|p| (p.name.as_str(), p.folder.as_str(), p.builtin)).collect::<Vec<_>>(), [("Warm", "", true), ("Bright", "Bank A", true)]);
        assert_eq!(builtin_presets_in(&f, "VST3:z"), Some(vec![]), "one name over and over is a placeholder");
        assert_eq!(builtin_presets_in(&f, "CLAP:never"), None, "never asked");
        let l = builtin_of(&[("A".into(), "".into(), false), ("file".into(), "x".into(), true)]);
        assert_eq!(l.len(), 1);
        assert!(l[0].builtin);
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
