#include "VendorPresets.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <optional>

#include "Util.h"

namespace bridge {

namespace {

fs::path envPath(const char* name) {
    const char* v = std::getenv(name);
    return v && *v ? fs::u8path(v) : fs::path();
}

std::string lower(std::string s) {
    for (auto& c : s) c = char(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string u8(const fs::path& p) {
    const auto s = p.generic_u8string();
    return std::string(s.begin(), s.end());
}

// Files with one of `exts` under `dir` (four folders deep), named by their sub-folder of `dir`.
void walk(const fs::path& dir, const std::vector<std::string>& exts, size_t limit, std::vector<VendorFile>& out,
          const std::function<bool(const fs::path&)>& keep = nullptr, int depth = 4) {
    std::error_code ec;
    if (!fs::is_directory(dir, ec)) return;
    for (fs::recursive_directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec), end;
         !ec && it != end && out.size() < limit; it.increment(ec)) {
        if (it.depth() > depth) {
            it.disable_recursion_pending();
            continue;
        }
        const fs::path& p = it->path();
        std::error_code fe;
        if (!it->is_regular_file(fe)) continue;
        const std::string ext = lower(u8(p.extension()));
        if (std::find(exts.begin(), exts.end(), ext) == exts.end()) continue;
        if (keep && !keep(p)) continue;
        const fs::path rel = p.parent_path().lexically_relative(dir);
        out.push_back({p, u8(p.stem()), rel.empty() || rel == "." ? std::string() : u8(rel)});
    }
}

// An attribute's value in an XML start tag ("name" in `tag`), unescaped.
std::optional<std::string> attr(const std::string& tag, const std::string& name) {
    for (size_t at = 0; (at = tag.find(name, at)) != std::string::npos; at += name.size()) {
        if (at > 0 && !std::isspace(static_cast<unsigned char>(tag[at - 1]))) continue;
        size_t i = at + name.size();
        while (i < tag.size() && std::isspace(static_cast<unsigned char>(tag[i]))) ++i;
        if (i >= tag.size() || tag[i] != '=') continue;
        ++i;
        while (i < tag.size() && std::isspace(static_cast<unsigned char>(tag[i]))) ++i;
        if (i >= tag.size() || (tag[i] != '"' && tag[i] != '\'')) continue;
        const char q = tag[i];
        const size_t end = tag.find(q, i + 1);
        if (end == std::string::npos) return std::nullopt;
        std::string v = tag.substr(i + 1, end - i - 1), o;
        for (size_t k = 0; k < v.size(); ++k) {
            if (v[k] != '&') { o += v[k]; continue; }
            static const std::pair<const char*, char> ents[] = {{"&amp;", '&'}, {"&lt;", '<'}, {"&gt;", '>'}, {"&quot;", '"'}, {"&apos;", '\''}};
            bool hit = false;
            for (const auto& [e, c] : ents)
                if (v.compare(k, std::strlen(e), e) == 0) { o += c; k += std::strlen(e) - 1; hit = true; break; }
            if (!hit) o += '&';
        }
        return o;
    }
    return std::nullopt;
}

// Every attribute of an XML start tag `<Name a="1" b="2"/>`, in order (values unescaped).
std::vector<std::pair<std::string, std::string>> attrs(const std::string& tag) {
    std::vector<std::pair<std::string, std::string>> out;
    const auto sp = [&](size_t i) { return i < tag.size() && std::isspace(static_cast<unsigned char>(tag[i])); };
    size_t i = tag.find_first_of(" \t\r\n");
    while (i != std::string::npos && i < tag.size()) {
        while (sp(i)) ++i;
        const size_t n0 = i;
        while (i < tag.size() && tag[i] != '=' && !sp(i) && tag[i] != '/' && tag[i] != '>') ++i;
        if (i == n0) break;
        const std::string name = tag.substr(n0, i - n0);
        while (sp(i)) ++i;
        if (i >= tag.size() || tag[i] != '=') break;
        ++i;
        while (sp(i)) ++i;
        if (i >= tag.size() || (tag[i] != '"' && tag[i] != '\'')) break;
        const size_t q1 = tag.find(tag[i], i + 1);
        if (q1 == std::string::npos) break;
        if (auto v = attr(" " + tag.substr(n0, q1 + 1 - n0), name)) out.emplace_back(name, *v);
        i = q1 + 1;
    }
    return out;
}

// The first element's start tag in `xml` (past a <?xml …?> line and comments).
std::string firstTag(const std::string& xml, size_t from = 0) {
    for (size_t at = xml.find('<', from); at != std::string::npos; at = xml.find('<', at + 1)) {
        if (at + 1 < xml.size() && (xml[at + 1] == '?' || xml[at + 1] == '!')) continue;
        const size_t end = xml.find('>', at);
        return end == std::string::npos ? std::string() : xml.substr(at, end - at + 1);
    }
    return {};
}

bool parseNumber(const std::string& s, double& out) {
    const char* b = s.c_str();
    char* e = nullptr;
    out = std::strtod(b, &e);
    return e != b && std::isfinite(out);
}

// FabFilter names its plug-ins' folders as the plug-ins ("Pro-Q 3"); the maker is "FabFilter".
bool isMaker(const std::string& vendor, const char* word) { return lower(vendor).find(word) != std::string::npos; }

// SSL's preset folders are named in short ("BusComp2"), so a file is the plug-in's by its PluginName.
bool sameName(std::string a, std::string b) {
    a = paramKey(a), b = paramKey(b);
    for (std::string* s : {&a, &b}) {
        if (s->rfind("ssl", 0) == 0) s->erase(0, 3);
        if (s->rfind("native", 0) == 0) s->erase(0, 6);
    }
    return !a.empty() && a == b;
}

}  // namespace

std::string paramKey(const std::string& s) {
    std::string o;
    for (unsigned char c : s)
        if (std::isalnum(c)) o += char(std::tolower(c));
    return o;
}

VendorRoots vendorRoots() {
    VendorRoots r;
    if (const fs::path t = envPath("TOGEDA_VENDOR_PRESETS"); !t.empty()) {
        r.documents = {t / "Documents"};
        r.support = {t / "Application Support"};
        r.presets = {t / "Presets"};
        return r;
    }
    if (const fs::path home = envPath("HOME"); !home.empty()) {
        r.documents.push_back(home / "Documents");
        r.support.push_back(home / "Library/Application Support");
        r.presets.push_back(home / "Library/Audio/Presets");
    }
#if defined(__APPLE__)
    r.support.push_back("/Library/Application Support");
    r.presets.push_back("/Library/Audio/Presets");
#endif
    return r;
}

std::vector<VendorFile> vendorPresetFiles(const VendorRoots& roots, const std::string& vendor, const std::string& name,
                                          size_t limit) {
    std::vector<VendorFile> out;
    if (name.empty()) return out;
    const fs::path n = fs::u8path(name);
    if (isMaker(vendor, "fabfilter")) {
        // ~/Documents/FabFilter/Presets/<plug-in>/<category>/*.ffp (the same files as the bundle's FactoryPresets).
        for (const auto& d : roots.documents) walk(d / "FabFilter" / "Presets" / n, {".ffp"}, limit, out);
    } else if (isMaker(vendor, "valhalla")) {
        // <Library>/Application Support/Valhalla DSP, LLC/<plug-in>/Presets/{Factory,Designer/<name>}/<category>,
        // and ValhallaRoom's in <Library>/Audio/Presets/Valhalla DSP, LLC/<plug-in>/<category>.
        for (const auto& base : roots.support) {
            std::error_code ec;
            for (fs::directory_iterator it(base, fs::directory_options::skip_permission_denied, ec), end; !ec && it != end; it.increment(ec))
                if (lower(u8(it->path().filename())).rfind("valhalla", 0) == 0) walk(it->path() / n / "Presets", {".vpreset"}, limit, out);
        }
        for (const auto& base : roots.presets) {
            std::error_code ec;
            for (fs::directory_iterator it(base, fs::directory_options::skip_permission_denied, ec), end; !ec && it != end; it.increment(ec))
                if (lower(u8(it->path().filename())).rfind("valhalla", 0) == 0) walk(it->path() / n, {".vpreset"}, limit, out);
        }
    } else if (isMaker(vendor, "solid state") || lower(vendor) == "ssl") {
        // <Library>/Application Support/Solid State Logic/PlugIns/Presets/<short name>/[Producer Presets/<who>/]*.xml.
        for (const auto& base : roots.support) {
            const fs::path dir = base / "Solid State Logic" / "PlugIns" / "Presets";
            std::error_code ec;
            for (fs::directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec), end; !ec && it != end; it.increment(ec)) {
                if (!it->is_directory(ec)) continue;
                walk(it->path(), {".xml"}, limit, out, [&](const fs::path& p) {
                    std::string head = readFile(p).substr(0, 600);
                    const auto pn = attr(firstTag(head), "PluginName");
                    return pn && sameName(*pn, name);
                });
            }
        }
    }
    std::sort(out.begin(), out.end(), [](const VendorFile& a, const VendorFile& b) {
        return a.folder != b.folder ? a.folder < b.folder : a.name < b.name;
    });
    if (out.size() > limit) out.resize(limit);
    return out;
}

bool readVendorPreset(const fs::path& file, VendorPreset& out) {
    out = {};
    const std::string data = readFile(file);
    if (data.empty()) return false;
    const std::string ext = lower(u8(file.extension()));
    if (ext == ".ffp") {
        // char[4] id (the AU subtype), u32 version, u32 count, then count little-endian floats.
        if (data.size() < 12) return false;
        uint32_t ver = 0, count = 0;
        std::memcpy(&ver, data.data() + 4, 4);
        std::memcpy(&count, data.data() + 8, 4);
        if (count == 0 || count > 100000 || data.size() < 12 + size_t(count) * 4) return false;
        out.ffId = data.substr(0, 4);
        out.ffVersion = ver;
        out.ffValues.resize(count);
        std::memcpy(out.ffValues.data(), data.data() + 12, size_t(count) * 4);
        return true;
    }
    if (ext == ".vpreset") {
        // <ValhallaVintageVerb pluginVersion="…" presetName="…" Mix="0.49" …/>: parameter ids, values 0..1.
        for (const auto& [k, v] : attrs(firstTag(data))) {
            if (k == "pluginVersion" || k == "presetName") continue;
            double x;
            if (parseNumber(v, x)) out.params.emplace_back(k, x);
        }
        out.normalised = true;
        return !out.params.empty();
    }
    if (ext == ".xml") {
        // <SSL_PRESET …><PROCESSOR_STATE><PARAM id="Threshold" value="2.8"/>…: values in the plug-in's units.
        if (firstTag(data).rfind("<SSL_PRESET", 0) != 0) return false;
        for (size_t at = data.find("<PARAM"); at != std::string::npos; at = data.find("<PARAM", at + 6)) {
            const size_t end = data.find('>', at);
            if (end == std::string::npos) break;
            const std::string tag = data.substr(at, end - at + 1);
            const auto id = attr(tag, "id"), v = attr(tag, "value");
            double x;
            if (id && v && parseNumber(*v, x)) out.params.emplace_back(*id, x);
        }
        out.normalised = false;
        return !out.params.empty();
    }
    return false;
}

bool numberOfText(const std::string& text, double& out) {
    for (size_t i = 0; i < text.size(); ++i) {
        const bool neg = (text[i] == '-' || text.compare(i, 3, "\xe2\x88\x92") == 0);  // "-" or the true minus
        const size_t d = i + (text[i] == '-' ? 1 : neg ? 3 : 0);
        if (d >= text.size() || !(std::isdigit(static_cast<unsigned char>(text[d])) || (text[d] == '.' && d + 1 < text.size() && std::isdigit(static_cast<unsigned char>(text[d + 1])))))
            continue;
        std::string num;
        size_t k = d;
        while (k < text.size() && (std::isdigit(static_cast<unsigned char>(text[k])) || text[k] == '.' || text[k] == ',')) num += text[k] == ',' ? '.' : text[k], ++k;
        double v;
        if (!parseNumber(num, v)) return false;
        while (k < text.size() && text[k] == ' ') ++k;
        if (k < text.size() && (text[k] == 'k' || text[k] == 'K')) v *= 1000.0;
        out = neg ? -v : v;
        return true;
    }
    return false;
}

namespace {

// The normalised value at which `p`'s parameter `i` shows `want` in its own text: each step of a stepped one, else
// a sweep across and halving between the two nearest. Nothing when its text holds no numbers.
std::optional<float> findValue(Plugin& p, const ParamInfo& pi, double want) {
    const auto read = [&](float n) -> std::optional<double> {
        p.setParam(pi.index, n);
        float now;
        std::string text;
        double x;
        if (!p.paramValue(pi.index, now, text) || !numberOfText(text, x)) return std::nullopt;
        return x;
    };
    const auto close = [&](double x) { return std::abs(x - want) <= std::max(1e-3, std::abs(want) * 0.005); };
    if (pi.steps > 1 && pi.steps <= 128) {
        std::optional<float> best;
        double bestD = 1e300;
        for (int k = 0; k < pi.steps; ++k) {
            const float n = float(k) / float(pi.steps - 1);
            if (auto x = read(n)) {
                if (close(*x)) return n;
                if (std::abs(*x - want) < bestD) bestD = std::abs(*x - want), best = n;
            }
        }
        // A choice written as its number ("Oversampling" 0 or 1) when no text says that number.
        if (want >= 0 && want < pi.steps && std::floor(want) == want) return float(want) / float(pi.steps - 1);
        return best;
    }
    constexpr int kSweep = 32;
    std::vector<std::pair<float, double>> pts;
    for (int k = 0; k <= kSweep; ++k) {
        const float n = float(k) / kSweep;
        if (auto x = read(n)) pts.emplace_back(n, *x);
    }
    if (pts.empty()) return std::nullopt;
    for (size_t k = 0; k + 1 < pts.size(); ++k) {
        auto [a, xa] = pts[k];
        auto [b, xb] = pts[k + 1];
        if (close(xa)) return a;
        if ((want - xa) * (want - xb) > 0) continue;
        const bool up = xb > xa;
        for (int it = 0; it < 24; ++it) {
            const float m = (a + b) / 2;
            const auto xm = read(m);
            if (!xm) break;
            if (close(*xm)) return m;
            if ((*xm < want) == up) a = m; else b = m;
        }
        return (a + b) / 2;
    }
    // Past either end: the nearest end.
    const auto nearest = std::min_element(pts.begin(), pts.end(), [&](const auto& l, const auto& r) { return std::abs(l.second - want) < std::abs(r.second - want); });
    return nearest->first;
}

}  // namespace

bool ffpIntoState(std::vector<uint8_t>& state, const VendorPreset& v) {
    // FabFilter keeps the same floats as its .ffp in its settings, in one of two blocks (state capture on Leo's Mac
    // Studio, 2026-12-03): "FFBS", u32 1, u32 count, floats (Pro-Q 3), or "FabF", u32 version, u32 length + the
    // preset's name, u32, u32 count, floats (Pro-C 2). The AU's settings hold it raw inside their property list and
    // the VST3's inside Togeda's DBV3 wrapper, so the floats are written over in place: nothing changes size. An
    // older .ffp's shorter list leaves the newer parameters as they were.
    if (v.ffValues.empty() || state.size() < 12) return false;
    const auto u32at = [&](size_t at) { uint32_t x = 0; std::memcpy(&x, state.data() + at, 4); return x; };
    for (size_t at = 0; at + 12 <= state.size(); ++at) {
        size_t floats = 0;
        uint32_t count = 0;
        if (std::memcmp(state.data() + at, "FFBS", 4) == 0) {
            count = u32at(at + 8);
            floats = at + 12;
        } else if (std::memcmp(state.data() + at, "FabF", 4) == 0) {
            const size_t len = u32at(at + 8);
            if (len > 4096 || at + 12 + len + 8 > state.size()) continue;
            count = u32at(at + 12 + len + 4);
            floats = at + 12 + len + 8;
        } else {
            continue;
        }
        if (count == 0 || count > 100000 || floats + size_t(count) * 4 > state.size()) continue;
        const size_t n = std::min<size_t>(count, v.ffValues.size());
        std::memcpy(state.data() + floats, v.ffValues.data(), n * 4);
        return true;
    }
    return false;
}

bool applyVendorPreset(Plugin& p, const VendorPreset& v) {
    if (!v.ffValues.empty()) {
        auto st = p.state();
        return ffpIntoState(st, v) && p.setState(st);
    }
    if (v.params.empty()) return false;
    // Valhalla's parameter names are its preset's attributes and take its 0..1 values as they are (state capture,
    // 2026-12-03); SSL's ids are its parameters' names. Older ValhallaRoom presets say HighCut where it says HiCut.
    const auto all = p.params();
    const auto find = [&](const std::string& key) {
        const auto it = std::find_if(all.begin(), all.end(), [&](const ParamInfo& pi) { return paramKey(pi.id) == key; });
        return it != all.end() ? it : std::find_if(all.begin(), all.end(), [&](const ParamInfo& pi) { return paramKey(pi.name) == key; });
    };
    int set = 0;
    for (const auto& [k, x] : v.params) {
        const std::string key = paramKey(k);
        auto byName = find(key);
        if (byName == all.end() && key.find("high") != std::string::npos) byName = find(std::string(key).replace(key.find("high"), 4, "hi"));
        if (byName == all.end()) continue;
        if (v.normalised) {
            p.setParam(byName->index, float(std::clamp(x, 0.0, 1.0)));
            ++set;
        } else if (const auto n = findValue(p, *byName, x)) {
            p.setParam(byName->index, *n);
            ++set;
        }
    }
    return set > 0;
}

}  // namespace bridge
