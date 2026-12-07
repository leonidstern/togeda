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


// JSON, as far as presets need it: an object's top-level members, values kept as written.
constexpr size_t npos = std::string::npos;
size_t skipWs(const std::string& s, size_t i) {
    while (i < s.size() && std::isspace(static_cast<unsigned char>(s[i]))) ++i;
    return i;
}
size_t skipString(const std::string& s, size_t i) {  // s[i] is the opening quote
    for (++i; i < s.size(); ++i) {
        if (s[i] == '\\') ++i;
        else if (s[i] == '"') return i + 1;
    }
    return npos;
}
size_t skipValue(const std::string& s, size_t i) {
    i = skipWs(s, i);
    if (i >= s.size()) return npos;
    if (s[i] == '"') return skipString(s, i);
    if (s[i] == '{' || s[i] == '[') {
        int depth = 0;
        for (; i < s.size(); ++i) {
            if (s[i] == '"') {
                if ((i = skipString(s, i)) == npos) return npos;
                --i;
            } else if (s[i] == '{' || s[i] == '[') {
                ++depth;
            } else if ((s[i] == '}' || s[i] == ']') && --depth == 0) {
                return i + 1;
            }
        }
        return npos;
    }
    const size_t b = i;
    while (i < s.size() && !std::strchr(",}] \t\r\n", s[i])) ++i;
    return i > b ? i : npos;
}
struct JsonMember {
    std::string key;    // as written, escapes kept
    std::string value;  // as written
};
std::optional<std::vector<JsonMember>> jsonMembers(const std::string& s, size_t from, size_t* end = nullptr) {
    if (from == npos) return std::nullopt;
    size_t i = skipWs(s, from);
    if (i >= s.size() || s[i] != '{') return std::nullopt;
    std::vector<JsonMember> out;
    i = skipWs(s, i + 1);
    if (i < s.size() && s[i] == '}') {
        if (end) *end = i + 1;
        return out;
    }
    for (;;) {
        i = skipWs(s, i);
        if (i >= s.size() || s[i] != '"') return std::nullopt;
        const size_t k = skipString(s, i);
        if (k == npos) return std::nullopt;
        std::string key = s.substr(i + 1, k - i - 2);
        i = skipWs(s, k);
        if (i >= s.size() || s[i] != ':') return std::nullopt;
        const size_t vs = skipWs(s, i + 1), ve = skipValue(s, vs);
        if (ve == npos) return std::nullopt;
        out.push_back({std::move(key), s.substr(vs, ve - vs)});
        i = skipWs(s, ve);
        if (i < s.size() && s[i] == ',') {
            ++i;
            continue;
        }
        if (i < s.size() && s[i] == '}') {
            if (end) *end = i + 1;
            return out;
        }
        return std::nullopt;
    }
}
// A JSON value with the white space outside its strings left out.
std::string compactJson(const std::string& v) {
    std::string o;
    for (size_t i = 0; i < v.size(); ++i) {
        if (v[i] == '"') {
            const size_t e = skipString(v, i);
            if (e == npos) return v;
            o.append(v, i, e - i);
            i = e - 1;
        } else if (!std::isspace(static_cast<unsigned char>(v[i]))) {
            o += v[i];
        }
    }
    return o;
}
// A member's string value, its escaped slashes undone (base64 in a UADx preset).
std::optional<std::string> jsonString(const std::vector<JsonMember>& ms, const std::string& key) {
    for (const auto& m : ms) {
        if (m.key != key || m.value.size() < 2 || m.value.front() != '"') continue;
        std::string o;
        for (size_t i = 1; i + 1 < m.value.size(); ++i) {
            if (m.value[i] == '\\' && i + 2 < m.value.size()) ++i;
            o += m.value[i];
        }
        return o;
    }
    return std::nullopt;
}

// The first `n` bytes of a file: enough to tell whose preset it is without reading a big one whole.
std::string readHead(const fs::path& p, size_t n) {
    std::string out(n, '\0');
    std::FILE* f = openFile(p, "rb");
    if (!f) return {};
    out.resize(std::fread(out.data(), 1, n, f));
    std::fclose(f);
    return out;
}

// A plug-in's name without its maker's word in front ("Eventide UltraTap" = "UltraTap", "UADx Pultec" = "Pultec").
std::string withoutWord(const std::string& name, const char* word) {
    std::string k = paramKey(name);
    const size_t n = std::strlen(word);
    if (k.size() > n && k.compare(0, n, word) == 0) k.erase(0, n);
    return k;
}

// UADx keeps a plug-in's presets in <Library>/Application Support/Universal Audio/Plug-Ins/<id>.lunacomponent, its id
// the plug-in's bundle name ("uaudio_pultec_eqp-1a"), not its name ("UADx Pultec EQP-1A EQ"): the longest id the
// name starts with.
fs::path uaComponent(const VendorRoots& roots, const std::string& name) {
    const std::string want = withoutWord(name, "uadx");
    fs::path best;
    size_t bestLen = 0;
    for (const auto& base : roots.support) {
        std::error_code ec;
        for (fs::directory_iterator it(base / "Universal Audio" / "Plug-Ins", fs::directory_options::skip_permission_denied, ec), end;
             !ec && it != end; it.increment(ec)) {
            if (lower(u8(it->path().extension())) != ".lunacomponent") continue;
            const std::string id = withoutWord(u8(it->path().stem()), "uaudio");
            if (id.size() >= 3 && id.size() > bestLen && want.compare(0, id.size(), id) == 0) best = it->path(), bestLen = id.size();
        }
    }
    return best;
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
        r.music = {t / "Music"};
        return r;
    }
    if (const fs::path home = envPath("HOME"); !home.empty()) {
        r.documents.push_back(home / "Documents");
        r.support.push_back(home / "Library/Application Support");
        r.presets.push_back(home / "Library/Audio/Presets");
        r.music.push_back(home / "Music");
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
                // Whose file it is, from its start: 1 the plug-in's, 0 not, -1 the start didn't say yet.
                const auto whose = [&](const std::string& head, bool whole) {
                    const std::string tag = firstTag(head);
                    if (tag.empty()) return whole ? 0 : -1;
                    if (tag.rfind("<SSL_PRESET", 0) == 0) {
                        const auto pn = attr(tag, "PluginName");
                        return pn && sameName(*pn, name) ? 1 : 0;
                    }
                    // The older kind (Drumstrip): the root named as the plug-in, its values in <Parameters>.
                    const size_t e = tag.find_first_of(" \t\r\n/>", 1);
                    if (e == npos || !sameName(tag.substr(1, e - 1), name)) return 0;
                    if (head.find("<Parameters") != npos) return 1;
                    return whole ? 0 : -1;
                };
                walk(it->path(), {".xml"}, limit, out, [&](const fs::path& p) {
                    // Most say it in their first 600 bytes; a long comment or header gets one more read of 64 KB.
                    std::string head = readHead(p, 600);
                    int w = whose(head, head.size() < 600);
                    if (w < 0) {
                        head = readHead(p, 64 * 1024);
                        w = whose(head, true);
                    }
                    return w == 1;
                });
            }
        }
    } else if (isMaker(vendor, "eventide")) {
        // ~/Music/Eventide/<plug-in>/Presets/<bank>/*.tide.
        const std::string want = withoutWord(name, "eventide");
        for (const auto& m : roots.music) {
            std::error_code ec;
            for (fs::directory_iterator it(m / "Eventide", fs::directory_options::skip_permission_denied, ec), end; !ec && it != end; it.increment(ec))
                if (!want.empty() && withoutWord(u8(it->path().filename()), "eventide") == want) walk(it->path() / "Presets", {".tide"}, limit, out);
        }
    } else if (isMaker(vendor, "universal audio") || isMaker(vendor, "uadx")) {
        // <Library>/Application Support/Universal Audio/Plug-Ins/<id>.lunacomponent/algo.bundle/Contents/Resources/presets.
        // Its files say "Acoustic_Gtr_Presence" for "Acoustic Gtr Presence".
        const size_t from = out.size();
        if (const fs::path c = uaComponent(roots, name); !c.empty())
            walk(c / "algo.bundle" / "Contents" / "Resources" / "presets", {".json"}, limit, out);
        for (size_t i = from; i < out.size(); ++i) std::replace(out[i].name.begin(), out[i].name.end(), '_', ' ');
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
        // SSL's older kind (Drumstrip): <Drumstrip><Parameters input="0.5" gateOn="1" …/>, values 0..1 by the ids the
        // plug-in hashes into its parameters' numbers (juceParamHash). `bypass` is no parameter.
        if (firstTag(data).rfind("<SSL_PRESET", 0) != 0) {
            const size_t at = data.find("<Parameters");
            if (at == npos) return false;
            for (const auto& [k, v] : attrs(firstTag(data, at))) {
                double x;
                if (k != "bypass" && parseNumber(v, x)) out.params.emplace_back(k, x);
            }
            out.normalised = true;
            return !out.params.empty();
        }
        // <SSL_PRESET …><PROCESSOR_STATE><PARAM id="Threshold" value="2.8"/>…: values in the plug-in's units.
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
    if (ext == ".tide") {
        // {"preset_name": …, "mmix": 50.27, …}: the plug-in's own settings' JSON (state capture, 2026-12-03).
        const auto ms = jsonMembers(data, data.find('{'));
        if (!ms || ms->empty()) return false;
        out.tideJson = data;
        return true;
    }
    if (ext == ".json") {
        // UADx: {"plugin_id": "uaudio_…", "chunk": base64 of u32 version, zeros, then from byte 40 one float per
        // parameter, 0..1 in the plug-in's order} (all 62 Pultec presets, 2026-12-03).
        const auto ms = jsonMembers(data, data.find('{'));
        if (!ms) return false;
        const auto id = jsonString(*ms, "plugin_id"), chunk = jsonString(*ms, "chunk");
        std::vector<uint8_t> b;
        if (!id || !chunk || !base64Decode(*chunk, b) || b.size() < 44) return false;
        // Only a preset of the component it lies in (…/<id>.lunacomponent/…): another model's values would land on
        // the wrong parameters.
        for (fs::path d = file.parent_path(); !d.empty() && d != d.parent_path(); d = d.parent_path())
            if (lower(u8(d.extension())) == ".lunacomponent") {
                if (u8(d.stem()) != *id) return false;
                break;
            }
        out.byOrder.resize((b.size() - 40) / 4);
        std::memcpy(out.byOrder.data(), b.data() + 40, out.byOrder.size() * 4);
        // All or nothing: a value that isn't a number refuses the whole preset before anything is set.
        return std::all_of(out.byOrder.begin(), out.byOrder.end(), [](float x) { return std::isfinite(x); });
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
std::optional<float> findValueTrying(Plugin& p, const ParamInfo& pi, double want);
std::optional<float> findValue(Plugin& p, const ParamInfo& pi, double want) {
    // Every try moves the parameter: when nothing fits it goes back to where it was.
    const auto found = findValueTrying(p, pi, want);
    if (!found) p.setParam(pi.index, pi.value);
    return found;
}
std::optional<float> findValueTrying(Plugin& p, const ParamInfo& pi, double want) {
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


uint32_t juceParamHash(const std::string& id) {
    uint32_t h = 0;
    for (unsigned char c : id) h = h * 31u + c;
    return h;
}

bool tideIntoState(std::vector<uint8_t>& state, const std::string& tide) {
    // Eventide's VST3 settings (state capture, 2026-12-03): Togeda's DBV3 wrapper, JUCE's "VstW" header and bank
    // (160 bytes, big-endian sizes), the JSON, then JUCE's private data. The JSON holds every key of a .tide but its
    // name and lock, plus a few of its own.
    const auto preset = jsonMembers(tide, tide.find('{'));
    if (!preset || preset->empty()) return false;
    const std::string s(state.begin(), state.end());
    for (size_t at = s.find('{'); at != npos; at = s.find('{', at + 1)) {
        size_t end = 0;
        const auto now = jsonMembers(s, at, &end);
        if (!now || now->size() < 2) continue;
        std::string out = "{";
        int same = 0;
        for (const auto& m : *now) {
            const auto it = std::find_if(preset->begin(), preset->end(), [&](const JsonMember& p) { return p.key == m.key; });
            if (it != preset->end()) ++same;
            if (out.size() > 1) out += ',';
            out += '"' + m.key + "\":" + compactJson(it != preset->end() ? it->value : m.value);
        }
        out += '}';
        if (same == 0) continue;
        const size_t old = end - at;
        if (out.size() <= old) {
            out.insert(out.size() - 1, old - out.size(), ' ');
            std::memcpy(state.data() + at, out.data(), old);
            return true;
        }
        // Longer: grow it and the sizes that hold it.
        const size_t grow = out.size() - old;
        const size_t vw = s.rfind("VstW", at);
        if (vw == npos || vw + 176 > at || s.compare(vw + 16, 4, "CcnK") != 0) return false;
        const auto be = [&](size_t i) { return uint32_t(state[i]) << 24 | uint32_t(state[i + 1]) << 16 | uint32_t(state[i + 2]) << 8 | uint32_t(state[i + 3]); };
        const auto setBe = [&](size_t i, uint32_t x) { for (int k = 0; k < 4; ++k) state[i + size_t(k)] = uint8_t(x >> (24 - 8 * k)); };
        if (vw + 176 + be(vw + 172) < end) return false;
        if (s.compare(0, 4, "DBV3") == 0) {
            uint32_t n = 0;
            std::memcpy(&n, state.data() + 4, 4);
            if (8 + size_t(n) < end) return false;
            n += uint32_t(grow);
            std::memcpy(state.data() + 4, &n, 4);
        }
        setBe(vw + 20, be(vw + 20) + uint32_t(grow));
        setBe(vw + 172, be(vw + 172) + uint32_t(grow));
        state.erase(state.begin() + long(at), state.begin() + long(end));
        state.insert(state.begin() + long(at), out.begin(), out.end());
        return true;
    }
    return false;
}

bool applyVendorPreset(Plugin& p, const VendorPreset& v) {
    if (!v.ffValues.empty()) {
        auto st = p.state();
        return ffpIntoState(st, v) && p.setState(st);
    }
    if (!v.tideJson.empty()) {
        auto st = p.state();
        return tideIntoState(st, v.tideJson) && p.setState(st);
    }
    if (!v.byOrder.empty()) {
        const auto all = p.params();
        const size_t n = std::min(all.size(), v.byOrder.size());
        for (size_t i = 0; i < n; ++i) p.setParam(all[i].index, std::clamp(v.byOrder[i], 0.0f, 1.0f));
        return n > 0;
    }
    if (v.params.empty()) return false;
    // Valhalla's parameter names are its preset's attributes and take its 0..1 values as they are (state capture,
    // 2026-12-03); SSL's ids are its parameters' names. Older ValhallaRoom presets say HighCut where it says HiCut.
    const auto all = p.params();
    const auto find = [&](const std::string& key) {
        const auto it = std::find_if(all.begin(), all.end(), [&](const ParamInfo& pi) { return paramKey(pi.id) == key; });
        return it != all.end() ? it : std::find_if(all.begin(), all.end(), [&](const ParamInfo& pi) { return paramKey(pi.name) == key; });
    };
    // A JUCE plug-in's VST3 numbers are its text ids hashed (SSL Drumstrip: "input" is 100358090), often
    // with the top bit off ("gateOn" is 894455818).
    const auto byHash = [&](const std::string& id) {
        const uint32_t h = juceParamHash(id);
        const std::string a = std::to_string(h), b = std::to_string(h & 0x7fffffffu), c = std::to_string(int32_t(h));
        return std::find_if(all.begin(), all.end(), [&](const ParamInfo& pi) { return pi.id == a || pi.id == b || pi.id == c; });
    };
    int set = 0;
    for (const auto& [k, x] : v.params) {
        const std::string key = paramKey(k);
        auto byName = find(key);
        if (byName == all.end()) byName = byHash(k);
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
