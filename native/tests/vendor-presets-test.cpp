// Makers' own preset files (plugin_host/VendorPresets.h, Leo 2026-12-03 "show all plug-in presets in the browser"):
// FabFilter .ffp, Valhalla .vpreset and SSL preset XML are found where each maker keeps them (laid out as on Leo's
// Mac Studio), read, and loaded into a plug-in: FabFilter's floats into its settings, Valhalla's values into its parameters
// by name, SSL's values in units through the plug-in's own text.
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>

#include "VendorPresets.h"

namespace fs = std::filesystem;
using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}
void put(const fs::path& p, const std::string& s) {
    fs::create_directories(p.parent_path());
    std::ofstream(p, std::ios::binary) << s;
}
std::string ffp(const char* id, uint32_t ver, const std::vector<float>& v) {
    std::string s(id, 4);
    const uint32_t n = uint32_t(v.size());
    s.append(reinterpret_cast<const char*>(&ver), 4);
    s.append(reinterpret_cast<const char*>(&n), 4);
    s.append(reinterpret_cast<const char*>(v.data()), v.size() * 4);
    return s;
}

// A plug-in with a gain in dB (−60..+12, linear), a ratio (1..20) and a 3-way choice, and settings it keeps as given.
struct Fake : Plugin {
    float v[3] = {0.5f, 0.0f, 0.0f};
    std::vector<uint8_t> st;
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool process(float*, float*, int, const BlockTime&) override { return true; }
    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out(3);
        out[0] = {0, "101", "Threshold", "dB", v[0]};
        out[1] = {1, "102", "Ratio", "", v[1]};
        out[2] = {2, "103", "Attack", "ms", v[2]};
        out[2].steps = 3;
        return out;
    }
    void setParam(int i, float n) override { v[i] = n; }
    bool paramValue(int i, float& n, std::string& text) override {
        n = v[i];
        char b[64];
        if (i == 0) std::snprintf(b, sizeof b, "%.1f dB", -60.0 + 72.0 * v[0]);
        else if (i == 1) std::snprintf(b, sizeof b, "%.2f:1", 1.0 + 19.0 * v[1]);
        else { static const char* a[] = {"0.1 ms", "1 ms", "10 ms"}; std::snprintf(b, sizeof b, "%s", a[int(std::lround(v[2] * 2))]); }
        text = b;
        return true;
    }
    std::vector<uint8_t> state() override { return st; }
    bool setState(const std::vector<uint8_t>& d) override { st = d; return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
};
}  // namespace

int main() {
    const fs::path root = fs::temp_directory_path() / "togeda-vendor-presets-test";
    fs::remove_all(root);
    setenv("TOGEDA_VENDOR_PRESETS", root.string().c_str(), 1);
    const VendorRoots r = vendorRoots();

    // FabFilter: ~/Documents/FabFilter/Presets/<plug-in>/<category>/*.ffp
    put(root / "Documents/FabFilter/Presets/Pro-Q 3/Vocal.ffp", ffp("FQ3p", 4, {1, 1, 12.67f}));
    put(root / "Documents/FabFilter/Presets/Pro-Q 3/Mastering/Air.ffp", ffp("FQ3p", 4, {0, 1, 14.0f}));
    put(root / "Documents/FabFilter/Presets/Pro-Q 3/notes.txt", "x");
    auto ff = vendorPresetFiles(r, "FabFilter", "Pro-Q 3");
    check(ff.size() == 2, "two FabFilter presets (not the .txt)");
    check(ff.size() == 2 && ff[0].name == "Vocal" && ff[0].folder.empty() && ff[1].name == "Air" && ff[1].folder == "Mastering", "by folder then name");
    check(vendorPresetFiles(r, "FabFilter", "Pro-C 2").empty(), "another plug-in's folder is its own");

    VendorPreset v;
    check(readVendorPreset(ff[0].path, v) && v.ffId == "FQ3p" && v.ffVersion == 4 && v.ffValues.size() == 3 && std::abs(v.ffValues[2] - 12.67f) < 1e-5, ".ffp read: id, version, floats");
    // Pro-Q 3's settings (as captured on Leo's Mac Studio): "FFBS", u32 1, u32 count, floats, then a tail.
    std::vector<uint8_t> st = {'b', 'p', 'l', 'i', 's', 't'};
    const std::string block = "FFBS" + ffp("FFBS", 1, {9, 9, 9, 9}).substr(4);
    st.insert(st.end(), block.begin(), block.end());
    st.push_back(0xAB);
    Fake ffPlug;
    ffPlug.st = st;
    const size_t size = st.size();
    check(applyVendorPreset(ffPlug, v), ".ffp loaded into Pro-Q 3's settings");
    float got[4];
    std::memcpy(got, ffPlug.st.data() + 6 + 12, 16);
    check(ffPlug.st.size() == size && got[0] == 1 && got[1] == 1 && std::abs(got[2] - 12.67f) < 1e-5 && got[3] == 9 && ffPlug.st.back() == 0xAB,
          "its floats in place, a newer parameter and the rest kept, nothing changes size");
    // Pro-C 2's: "FabF", u32 version, the preset's name, u32 0, u32 count, floats.
    std::string c2 = "FabF";
    const uint32_t two = 2, len = 15, zero = 0, three = 3;
    c2.append(reinterpret_cast<const char*>(&two), 4).append(reinterpret_cast<const char*>(&len), 4).append("Default Setting");
    c2.append(reinterpret_cast<const char*>(&zero), 4).append(reinterpret_cast<const char*>(&three), 4);
    const float old3[3] = {5, 5, 5};
    c2.append(reinterpret_cast<const char*>(old3), 12);
    Fake c2Plug;
    c2Plug.st.assign(c2.begin(), c2.end());
    check(applyVendorPreset(c2Plug, v), ".ffp loaded into Pro-C 2's settings");
    std::memcpy(got, c2Plug.st.data() + 35, 12);
    check(got[0] == 1 && got[1] == 1 && std::abs(got[2] - 12.67f) < 1e-5, "after its name, at byte 35");
    Fake other;
    other.st = {'n', 'o', 'p', 'e', 0, 0, 0, 0, 0, 0, 0, 0, 0};
    check(!applyVendorPreset(other, v), "settings without FabFilter's block are left alone");

    // Valhalla: Application Support/Valhalla DSP, LLC/<plug-in>/Presets/…, and Room's in Audio/Presets.
    put(root / "Application Support/Valhalla DSP, LLC/ValhallaVintageVerb/Presets/Factory/Halls/300 Large Hall.vpreset",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ValhallaVintageVerb pluginVersion=\"0.7.5b3\" presetName=\"300 Large Hall\" Mix=\"0.492000014\" PreDelay=\"0\" Decay=\"0.338291258\"/>\n");
    put(root / "Presets/Valhalla DSP, LLC/ValhallaRoom/Rooms/Small.vpreset", "<ValhallaRoom presetName=\"Small\" mix=\"0.3\"/>");
    auto vv = vendorPresetFiles(r, "Valhalla DSP, LLC", "ValhallaVintageVerb");
    check(vv.size() == 1 && vv[0].name == "300 Large Hall" && vv[0].folder == "Factory/Halls", "Valhalla preset under Presets, folder kept");
    check(vendorPresetFiles(r, "Valhalla DSP", "ValhallaRoom").size() == 1, "ValhallaRoom's in Audio/Presets");
    check(readVendorPreset(vv[0].path, v) && v.normalised && v.params.size() == 3 && v.params[0].first == "Mix" && std::abs(v.params[0].second - 0.492) < 1e-6,
          ".vpreset read: attributes but its version and name, values 0..1");
    // Its parameters' names are the attributes, values as they are; an older Room preset's HighCut is HiCut.
    struct Room : Fake {
        std::vector<ParamInfo> params() override {
            std::vector<ParamInfo> out(3);
            out[0] = {0, "48", "Mix", "%", v[0]};
            out[1] = {1, "49", "Decay", "s", v[1]};
            out[2] = {2, "50", "HiCut", "Hz", v[2]};
            return out;
        }
    } room;
    v.params.emplace_back("HighCut", 0.75);
    check(applyVendorPreset(room, v) && std::abs(room.v[0] - 0.492f) < 1e-6 && std::abs(room.v[1] - 0.338291258f) < 1e-6 && room.v[2] == 0.75f,
          ".vpreset loaded through its parameters by name, HighCut into HiCut");
    Fake plain;
    VendorPreset byName;
    byName.params = {{"threshold", 0.25}, {"Nothing Here", 1}};
    check(applyVendorPreset(plain, byName) && std::abs(plain.v[0] - 0.25f) < 1e-6, "parameters matched by name in any case");

    // SSL: Application Support/Solid State Logic/PlugIns/Presets/<short name>/…, matched by PluginName.
    const std::string ssl = "<SSL_PRESET PluginName=\"SSL Native Bus Compressor 2\" Version=\"1.0.0\" PresetName=\"Bass - Warm Comp\" PresetType=\"Factory\">"
        "<PROCESSOR_STATE><PARAM id=\"Attack\" value=\"1.0\"/><PARAM id=\"Ratio\" value=\"3.0\"/><PARAM id=\"Threshold\" value=\"2.800003051757812\"/></PROCESSOR_STATE></SSL_PRESET>";
    put(root / "Application Support/Solid State Logic/PlugIns/Presets/BusComp2/Bass - Warm Comp.xml", ssl);
    put(root / "Application Support/Solid State Logic/PlugIns/Presets/BusComp2/Producer Presets/Andy/Glue.xml", ssl);
    put(root / "Application Support/Solid State Logic/PlugIns/Presets/ChannelStrip2/Vox.xml", "<SSL_PRESET PluginName=\"SSL Native Channel Strip 2\"></SSL_PRESET>");
    auto sl = vendorPresetFiles(r, "Solid State Logic", "SSL Native Bus Compressor 2");
    check(sl.size() == 2 && sl[0].name == "Bass - Warm Comp" && sl[0].folder.empty() && sl[1].folder == "Producer Presets/Andy", "SSL presets of that plug-in only, by PluginName");
    check(readVendorPreset(sl[0].path, v) && !v.normalised && v.params.size() == 3, "SSL preset read: values in units");
    Fake comp;
    check(applyVendorPreset(comp, v), "SSL preset loaded through the plug-in's text");
    float now;
    std::string t0, t1, t2;
    comp.paramValue(0, now, t0), comp.paramValue(1, now, t1), comp.paramValue(2, now, t2);
    check(t0 == "2.8 dB", ("Threshold 2.8 dB (" + t0 + ")").c_str());
    check(t1 == "3.00:1", ("Ratio 3:1 (" + t1 + ")").c_str());
    check(t2 == "1 ms", ("Attack 1 ms, a step (" + t2 + ")").c_str());

    double x;
    check(numberOfText("\xe2\x88\x92" "6.0 dB", x) && x == -6.0, "the true minus");
    check(numberOfText("1.2 kHz", x) && std::abs(x - 1200) < 1e-9, "kilo");
    check(!numberOfText("Off", x), "no number");

    fs::remove_all(root);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
