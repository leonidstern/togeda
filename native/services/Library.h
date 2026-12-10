// Spectrasonics libraries on this computer (Omnisphere, Keyscape, Trilian), for preset surfing on a plug-in card
// (Leo 2026-11-30, "surf options for fx/vst presets right away", "need without map dependencies"): the patches are
// read straight from the person's own library files (STEAM/<product>/Settings Library/Patches/**.db), no sound map,
// and one goes into the plug-in that plays. Read only; nothing leaves the computer. The same reading as the CLI's
// web/scripts/headless/libraries.ts (deleted with the web editor) (spectrasonicsPatchIndex, spectrasonicsPatchAt, withPatch in togeda.ts).
#pragma once
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <vector>

namespace library {

struct Patch {
    std::string folder;   // "<db name>/<dir>/<dir>", as the CLI's library names it
    std::string name;     // without its .prt_ extension
    std::string file;     // the .db it's in
    uint64_t at = 0;      // where its XML starts in that file
    uint64_t size = 0;
};

/** Whether `product` is one this reads ("Omnisphere", "Keyscape", "Trilian"). */
bool known(const std::string& product);
/** Every patch of `product` in its library files, by folder then name (a file table per .db, kept after the first read). */
std::shared_ptr<const std::vector<Patch>> patches(const std::string& product);
/** One patch's <SynthEngine> element, or "" when it isn't there. */
std::string engine(const std::string& product, const std::string& folder, const std::string& name);
/** `xml` (a saved state's XML) with part `part`'s <SynthEngine> (1 = the first) swapped for `engine`; "" if it has no such part. */
std::string withPatch(const std::string& xml, int part, const std::string& engine);
/** A Spectrasonics Audio Unit's saved settings (a property list whose data0 is the plug-in's XML) with its XML
 *  changed by `edit`. False when they aren't that kind (no data0) or off a Mac. */
bool editAuState(std::vector<uint8_t>& state, const std::function<std::string(const std::string& xml)>& edit);

}  // namespace library
