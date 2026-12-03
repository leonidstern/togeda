// Preset files in a maker's own format (Leo 2026-12-03, "show all plug-in presets in the browser", then "check em"):
// FabFilter's .ffp, Valhalla's .vpreset, SSL's preset XML (both kinds), Eventide's .tide and UADx's preset JSON, where
// each maker keeps them (preset survey on Leo's Mac Studio,
// 2026-12-03). Listed after a plug-in's own presets (Host::presets), loaded through the plug-in's settings or its
// parameters, so they work for every format and in a helper process alike.
// crates/editor_core/src/plugin_filters.rs `vendor_files` lists the same files with the same names and folders.
#pragma once

#include <filesystem>
#include <string>
#include <utility>
#include <vector>

#include "Host.h"

namespace bridge {

namespace fs = std::filesystem;

struct VendorFile {
    fs::path path;
    std::string name;    // the file's name without its extension
    std::string folder;  // the sub-folder it lies in ("" at the top), "/" between folders
};

// Where the makers keep them: a test's folder (TOGEDA_VENDOR_PRESETS, standing for both Library folders and the
// user's Documents), else the user's and the computer's.
struct VendorRoots {
    std::vector<fs::path> documents;  // ~/Documents (FabFilter)
    std::vector<fs::path> support;    // ~/Library/Application Support, /Library/Application Support (Valhalla, SSL)
    std::vector<fs::path> presets;    // ~/Library/Audio/Presets, /Library/Audio/Presets (Valhalla Room)
    std::vector<fs::path> music;      // ~/Music (Eventide)
};
VendorRoots vendorRoots();

// The plug-in's preset files in its maker's own format, sorted by folder then name, at most `limit`.
std::vector<VendorFile> vendorPresetFiles(const VendorRoots& roots, const std::string& vendor, const std::string& name,
                                          size_t limit = 2000);

// What one of them sets.
struct VendorPreset {
    // Parameters by id, else by name (`paramKey`): normalised 0..1 (`normalised`), else in the
    // plug-in's own units, found through its text.
    std::vector<std::pair<std::string, double>> params;
    bool normalised = true;
    // FabFilter: the .ffp's 4-letter id (the AU subtype), version and values, written into the plug-in's settings.
    std::string ffId;
    uint32_t ffVersion = 0;
    std::vector<float> ffValues;
    // Eventide: the .tide's JSON, which is the plug-in's own settings' JSON (4-letter keys, values in units).
    std::string tideJson;
    // UADx: the preset chunk's normalised values, one per parameter in the plug-in's order.
    std::vector<float> byOrder;
};
bool readVendorPreset(const fs::path& file, VendorPreset& out);

// A parameter name as presets write it: letters and digits only, lower case ("Pre-Delay" = "PreDelay").
std::string paramKey(const std::string& s);

// Loads it into `p`. False when nothing in it fitted the plug-in.
bool applyVendorPreset(Plugin& p, const VendorPreset& v);

// FabFilter's settings with the .ffp's values in place of the ones there (its "FFBS" or "FabF" block). False when
// the settings hold neither.
bool ffpIntoState(std::vector<uint8_t>& state, const VendorPreset& v);

// Eventide's settings with a .tide's values in place of the ones there: every key both hold takes the .tide's value,
// the settings' other keys stay. The JSON is written compact and padded with spaces to its old size, else the VST3
// wrapper's sizes (Togeda's DBV3, JUCE's VstW bank) are fixed. False when the settings hold no JSON it fits.
bool tideIntoState(std::vector<uint8_t>& state, const std::string& tide);

// JUCE's hash of a parameter's text id, which JUCE plug-ins give VST3 hosts as the parameter's number.
uint32_t juceParamHash(const std::string& id);

// The first number in a plug-in's text for a value ("-6.0 dB", "1.2 kHz", "4:1"), "k" as a thousand.
bool numberOfText(const std::string& text, double& out);

}  // namespace bridge
