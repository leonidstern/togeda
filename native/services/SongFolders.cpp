#include "SongFolders.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <ctime>
#include <fstream>

#include <nlohmann/json.hpp>
#include <set>

#include "AudioPriority.h"
#include "Uploads.h"  // sha256File
#include "Zip.h"

#include <mbedtls/sha256.h>
#ifdef _WIN32
#include <process.h>
#else
#include <unistd.h>
#endif

namespace bridge {

using nlohmann::json;

std::string safeName(const std::string& name, const std::string& fallback) {
    std::string out;
    for (unsigned char c : name) {
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\' || c == ':') out += ' ';
        else out += char(c);
    }
    // No leading dots or spaces (hidden files, ".."), no trailing ones (Windows, Finder).
    const size_t a = out.find_first_not_of(". ");
    if (a == std::string::npos) return fallback;
    out = out.substr(a);
    out.erase(out.find_last_not_of(". ") + 1);
    // Runs of spaces as one.
    std::string tidy;
    for (char c : out)
        if (!(c == ' ' && !tidy.empty() && tidy.back() == ' ')) tidy += c;
    // At most 100 bytes, never in the middle of a UTF-8 character.
    if (tidy.size() > 100) {
        size_t cut = 100;
        while (cut > 0 && (static_cast<unsigned char>(tidy[cut]) & 0xC0) == 0x80) cut--;
        tidy.resize(cut);
        tidy.erase(tidy.find_last_not_of(". ") + 1);
    }
    return tidy.empty() ? fallback : tidy;
}

namespace {

bool isHash(const std::string& h) {
    return h.size() == 64 && std::all_of(h.begin(), h.end(), [](char c) { return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'); });
}

// "Kick.wav" -> "Kick 2.wav"
std::string numbered(const std::string& name, int n) {
    const size_t dot = name.rfind('.');
    if (dot == std::string::npos || dot == 0) return name + " " + std::to_string(n);
    return name.substr(0, dot) + " " + std::to_string(n) + name.substr(dot);
}

std::string stamp(double secs) {
    const std::time_t t = std::time_t(secs);
    std::tm tm{};
#ifdef _WIN32
    localtime_s(&tm, &t);
#else
    localtime_r(&t, &tm);
#endif
    char buf[32];
    std::strftime(buf, sizeof buf, "%Y-%m-%d %H.%M.%S", &tm);
    return buf;
}

bool appendTo(const fs::path& p, uint64_t at, const std::vector<uint8_t>& data) {
    std::error_code ec;
    if (at == 0) fs::remove(p, ec);
    else if (!fs::exists(p, ec) || fs::file_size(p, ec) != at) return false;  // pieces come in order
    std::ofstream f(p, std::ios::binary | std::ios::app);
    if (!f) return false;
    f.write(reinterpret_cast<const char*>(data.data()), std::streamsize(data.size()));
    if (!f) return false;
    f.close();  // the last chunk may still be buffered: a failing flush shows here, not in the destructor
    return bool(f);
}

// A name the index stored: one path component, kept exactly as written (safeName would rewrite
// "Kick  Take.wav", a numbered " 2" folder name or one longer than the allocation limit).
std::string storedName(const std::string& name, const std::string& fallback) {
    bool ok = !name.empty() && name.size() <= 255 && name != "." && name != ".." && name.front() != '.' && name.front() != ' ' &&
              name.back() != '.' && name.back() != ' ';
    for (unsigned char c : name)
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\' || c == ':') ok = false;
    return ok ? name : safeName(name, fallback);
}

// A part's file in .togeda-parts: "song.loro", "comments.loro", "versions.json" or "plugins_<sha256>"; "" for any
// other name.
std::string partName(const std::string& name) {
    if (name == "song.loro" || name == "comments.loro" || name == "versions.json") return name;
    if (name.rfind("plugins/", 0) == 0 && isHash(name.substr(8))) return "plugins_" + name.substr(8);
    return "";
}

std::string sha256Of(const std::vector<uint8_t>& b) {
    mbedtls_sha256_context ctx;
    mbedtls_sha256_init(&ctx);
    mbedtls_sha256_starts(&ctx, 0);
    mbedtls_sha256_update(&ctx, b.data(), b.size());
    unsigned char out[32];
    mbedtls_sha256_finish(&ctx, out);
    mbedtls_sha256_free(&ctx);
    static const char* hex = "0123456789abcdef";
    std::string s;
    for (unsigned char c : out) s += {hex[c >> 4], hex[c & 15]};
    return s;
}

}  // namespace

SongFolders::SongFolders(fs::path root, fs::path index) : root_(std::move(root)), index_(std::move(index)) {
    now = [] {
        return double(std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count());
    };
    load();
}

void SongFolders::load() {
    try {
        const json j = json::parse(readFile(index_));
        for (const auto& [project, v] : j.items()) {
            Song s;
            // A folder outside the root (a project opened in place by the native app) is kept as its whole path.
            const std::string f = v.value("folder", "");
            s.folder = fs::path(f).is_absolute() && f.find("/..") == std::string::npos ? f : storedName(f, "");
            s.name = v.value("name", fs::path(s.folder).filename().string());
            s.lastBackup = v.value("lastBackup", 0.0);
            s.locked = v.value("locked", false);
            s.seenTime = v.value("seenTime", int64_t(0));
            s.seenSize = v.value("seenSize", uint64_t(0));
            s.alt = storedName(v.value("alt", ""), "");
            s.altOf = v.value("altOf", "");
            if (s.alt.empty()) s.altOf.clear();
            // Held in a name: iterating items() of the temporary value() made it dangle,
            // and the whole index failed to load after a restart.
            const json audio = v.value("audio", json::object());
            for (const auto& [h, name] : audio.items())
                if (isHash(h) && name.is_string()) s.audio[h] = storedName(name.get<std::string>(), "Audio");
            if (!s.folder.empty()) songs_[project] = std::move(s);
        }
    } catch (...) {
    }
}

void SongFolders::save() const {
    json j = json::object();
    for (const auto& [project, s] : songs_)
        j[project] = {{"folder", s.folder}, {"name", s.name}, {"lastBackup", s.lastBackup}, {"audio", s.audio}, {"locked", s.locked},
                      {"seenTime", s.seenTime}, {"seenSize", s.seenSize}};
    for (const auto& [project, s] : songs_)
        if (!s.alt.empty()) j[project]["alt"] = s.alt, j[project]["altOf"] = s.altOf;
    writeFile(index_, j.dump(1, ' ', false, json::error_handler_t::replace));
}

std::string SongFolders::freeFolderName(const std::string& want, const std::string& project) const {
    const auto takenByOther = [&](const std::string& name) {
        for (const auto& [p, s] : songs_)
            if (p != project && s.alt.empty() && s.folder == name) return true;
        std::error_code ec;
        return fs::exists(root_ / name, ec);
    };
    if (!takenByOther(want)) return want;
    for (int n = 2; n < 1000; n++) {
        const std::string other = want + " " + std::to_string(n);
        if (!takenByOther(other)) return other;
    }
    return "";
}

// ---------- Alternatives (Leo 2026-11-30, recs 1-6 on version control) ----------

const std::string& SongFolders::base(const Song& s) const {
    if (!s.altOf.empty()) {
        const auto m = songs_.find(s.altOf);
        if (m != songs_.end() && m->second.alt.empty()) return m->second.folder;
    }
    return s.folder;
}

fs::path SongFolders::dirOf(const Song& s) const {
    return s.alt.empty() ? root_ / s.folder : root_ / base(s) / "Alternatives" / s.alt;
}

SongFolders::Song& SongFolders::pool(Song& s) {
    if (!s.altOf.empty()) {
        const auto m = songs_.find(s.altOf);
        if (m != songs_.end() && m->second.alt.empty()) return m->second;
    }
    return s;
}
const SongFolders::Song& SongFolders::pool(const Song& s) const {
    if (!s.altOf.empty()) {
        const auto m = songs_.find(s.altOf);
        if (m != songs_.end() && m->second.alt.empty()) return m->second;
    }
    return s;
}

std::string SongFolders::altOf(const std::string& project) const {
    const auto it = songs_.find(project);
    return it == songs_.end() ? "" : it->second.altOf;
}

fs::path SongFolders::songDir(const std::string& project) const {
    const auto it = songs_.find(project);
    return it == songs_.end() ? fs::path() : dirOf(it->second);
}

namespace {
json readAltNote(const fs::path& dir) {
    try {
        std::error_code ec;
        const fs::path f = dir / ".togeda-alt.json";
        if (fs::is_symlink(fs::symlink_status(f, ec)) || fs::file_size(f, ec) > 4096) return {};
        json j = json::parse(readFile(f));
        if (j.is_object() && j.value("project", "").size() && j.value("project", "").size() <= 100) return j;
    } catch (...) {
    }
    return {};
}
}  // namespace

void SongFolders::writeAltNote(const Song& s, const std::string& project) const {
    if (s.alt.empty()) return;
    const fs::path dir = dirOf(s);
    std::error_code ec;
    fs::create_directories(dir, ec);
    const json j = {{"project", project}, {"altOf", s.altOf}, {"name", s.alt}};
    if (readAltNote(dir) == j) return;
    writeFile(dir / ".togeda-alt.json", j.dump(1));
}

std::string SongFolders::freeAltName(const std::string& folder, const std::string& want, const std::string& project) const {
    const fs::path alts = root_ / folder / "Alternatives";
    const auto taken = [&](const std::string& name) {
        std::error_code ec;
        if (!fs::exists(alts / name, ec)) return false;
        return readAltNote(alts / name).value("project", "") != project;
    };
    if (!taken(want)) return want;
    for (int n = 2; n < 1000; n++)
        if (!taken(want + " " + std::to_string(n))) return want + " " + std::to_string(n);
    return "";
}

bool SongFolders::findAlt(const std::string& project) {
    std::error_code ec;
    for (const auto& top : fs::directory_iterator(root_, ec)) {
        std::error_code e2;
        if (!top.is_directory(e2) || top.path().filename().string()[0] == '.') continue;
        const fs::path alts = top.path() / "Alternatives";
        if (!fs::is_directory(alts, e2)) continue;
        for (const auto& a : fs::directory_iterator(alts, e2)) {
            std::error_code e3;
            if (!a.is_directory(e3) || fs::is_symlink(a.symlink_status(e3))) continue;
            const json note = readAltNote(a.path());
            if (note.value("project", "") != project) continue;
            Song s;
            s.folder = top.path().filename().string();
            s.alt = a.path().filename().string();
            s.altOf = note.value("altOf", "");
            s.name = safeName(note.value("name", s.alt), s.alt);
            // Its song is the one whose folder this is, whatever the note says.
            for (const auto& [p, m] : songs_)
                if (m.alt.empty() && m.folder == s.folder) s.altOf = p;
            songs_[project] = std::move(s);
            markSeen(songs_[project]);
            save();
            return true;
        }
    }
    return false;
}

std::vector<SongFolders::Alt> SongFolders::alternatives(const std::string& project) const {
    std::vector<Alt> out;
    const auto it = songs_.find(project);
    if (it == songs_.end() || !it->second.alt.empty()) return out;
    std::set<std::string> seen;
    for (const auto& [p, s] : songs_)
        if (s.altOf == project && !s.alt.empty()) {
            std::error_code ec;
            if (!fs::is_directory(dirOf(s), ec)) continue;
            out.push_back({p, s.name, songFile(s)});
            seen.insert(p);
        }
    // Made by an agent there (togeda alt, togeda fold): known by its note.
    std::error_code ec;
    const fs::path alts = root_ / it->second.folder / "Alternatives";
    for (const auto& a : fs::directory_iterator(alts, ec)) {
        std::error_code e2;
        if (!a.is_directory(e2) || fs::is_symlink(a.symlink_status(e2))) continue;
        const json note = readAltNote(a.path());
        const std::string p = note.value("project", "");
        if (p.empty() || seen.count(p) || p == project) continue;
        const std::string name = a.path().filename().string();
        const fs::path file = a.path() / (name + ".togeda");
        if (!fs::is_regular_file(file, e2)) continue;
        out.push_back({p, safeName(note.value("name", name), name), file});
        seen.insert(p);
    }
    return out;
}

bool SongFolders::toTrash(const fs::path& p) {
    if (trash) return trash(p);
    std::error_code ec;
    const fs::path bin = root_ / ".Trash";
    fs::create_directories(bin, ec);
    std::string name = p.filename().string();
    for (int n = 2; fs::exists(bin / name, ec) && n < 10000; n++) name = p.filename().string() + " " + std::to_string(n);
    fs::rename(p, bin / name, ec);
    return !ec;
}

bool SongFolders::forget(const std::string& project, std::string& error) {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return true;
    if (it->second.alt.empty()) return error = "Only an alternative's folder goes with it.", false;
    std::error_code ec;
    const fs::path dir = dirOf(it->second);
    if (fs::exists(dir, ec) && !toTrash(dir)) return error = "Togeda can't move the alternative's folder to the Trash.", false;
    songs_.erase(it);
    save();
    return true;
}

namespace {
// Moves every plain file of `from` (not into subfolders) into `to` under a free name.
void moveFiles(const fs::path& from, const fs::path& to) {
    std::error_code ec;
    if (!fs::is_directory(fs::symlink_status(from, ec))) return;
    for (const auto& e : fs::directory_iterator(from, ec)) {
        std::error_code e2;
        const std::string name = e.path().filename().string();
        if (name.empty() || name[0] == '.' || !fs::is_regular_file(e.symlink_status(e2))) continue;
        fs::create_directories(to, e2);
        std::string at = name;
        for (int n = 2; fs::exists(to / at, e2) && n < 10000; n++) at = numbered(name, n);
        fs::rename(e.path(), to / at, e2);
    }
}
}  // namespace

bool SongFolders::fold(const std::string& project, const std::string& into, const std::string& want, std::string& error) {
    const auto it = songs_.find(project), main = songs_.find(into);
    if (it == songs_.end() || main == songs_.end()) return error = "Both projects need their folder on this Mac: open each once.", false;
    if (project == into) return error = "That's the same project.", false;
    if (!it->second.alt.empty() || !main->second.alt.empty()) return error = "Only two projects with folders of their own combine.", false;
    std::error_code ec;
    Song& m = main->second;
    const fs::path from = root_ / it->second.folder, to = root_ / m.folder;
    if (!fs::is_directory(from, ec) || !fs::is_directory(to, ec)) return error = "A project's folder is missing.", false;
    if (fs::is_symlink(fs::symlink_status(from, ec)) || fs::is_symlink(fs::symlink_status(to, ec))) return error = "A project's folder is a link to somewhere else.", false;
    const std::string alt = freeAltName(m.folder, safeName(want, "Alternative"), project);
    if (alt.empty()) return error = "The project has no free name for that alternative.", false;
    const fs::path dir = to / "Alternatives" / alt;
    fs::create_directories(dir, ec);
    if (ec) return error = "Togeda can't make the alternative's folder.", false;
    // Its song file and its backups.
    const fs::path file = songFile(it->second);
    if (fs::is_regular_file(file, ec)) {
        fs::rename(file, dir / (alt + ".togeda"), ec);
        if (ec) return error = "Togeda can't move the project file.", false;
    }
    if (fs::is_directory(from / "Backups", ec)) fs::rename(from / "Backups", dir / "Backups", ec);
    ec.clear();
    // Its sounds: one copy of each in the song's Audio Files.
    std::map<std::string, std::string> byHash;
    for (const auto& [h, n] : m.audio) byHash[h] = n;
    if (fs::is_directory(fs::symlink_status(from / "Audio Files", ec))) {
        fs::create_directories(to / "Audio Files", ec);
        for (const auto& e : fs::directory_iterator(from / "Audio Files", ec)) {
            std::error_code e2;
            const std::string name = e.path().filename().string();
            if (name.empty() || name[0] == '.' || !fs::is_regular_file(e.symlink_status(e2))) continue;
            const std::string hash = sha256File(e.path());
            if (!isHash(hash)) continue;
            const auto had = byHash.find(hash);
            if (had != byHash.end() && fs::is_regular_file(to / "Audio Files" / had->second, e2)) continue;  // there already
            std::string at = name;
            for (int n = 2; fs::exists(to / "Audio Files" / at, e2) && n < 10000; n++) at = numbered(name, n);
            fs::rename(e.path(), to / "Audio Files" / at, e2);
            if (e2) continue;
            m.audio[hash] = at;
            byHash[hash] = at;
        }
    }
    moveFiles(from / "Bounced Files", to / "Bounced Files" / alt);
    moveFiles(from / "Picture", to / "Picture");
    // Its own alternatives come along, as the song's.
    std::vector<std::string> kids;
    for (const auto& [p, s] : songs_)
        if (s.altOf == project && !s.alt.empty()) kids.push_back(p);
    for (const auto& k : kids) {
        Song& s = songs_.at(k);
        const fs::path old = from / "Alternatives" / s.alt;
        const std::string name = freeAltName(m.folder, s.alt, k);
        if (name.empty() || !fs::is_directory(old, ec)) continue;
        fs::rename(old, to / "Alternatives" / name, ec);
        if (ec) { ec.clear(); continue; }
        if (name != s.alt) fs::rename(to / "Alternatives" / name / (s.alt + ".togeda"), to / "Alternatives" / name / (name + ".togeda"), ec);
        ec.clear();
        s.folder = m.folder;
        s.alt = name;
        s.altOf = into;
        writeAltNote(s, k);
        markSeen(s);
    }
    Song& s = it->second;
    const std::string oldFolder = s.folder;
    s.folder = m.folder;
    s.alt = alt;
    s.altOf = into;
    s.name = safeName(want, alt);
    s.audio.clear();
    writeAltNote(s, project);
    markSeen(s);
    save();
    // What's left of the old folder (events, an empty Audio Files): to the Trash, so it can still be looked at.
    if (!fs::path(oldFolder).is_absolute()) toTrash(root_ / oldFolder);
    return true;
}

bool SongFolders::move(const std::string& from, const std::string& to) {
    if (to.empty() || to.size() > 100 || safeName(to, "") != to || songs_.count(to)) return false;
    const auto it = songs_.find(from);
    if (it == songs_.end()) return false;
    Song s = std::move(it->second);
    songs_.erase(it);
    songs_.emplace(to, std::move(s));
    for (auto& [p, a] : songs_)
        if (a.altOf == from) a.altOf = to, writeAltNote(a, p);
    if (!songs_.at(to).alt.empty()) writeAltNote(songs_.at(to), to);
    save();
    return true;
}

void SongFolders::setLocked(const std::string& project, bool on) {
    const auto it = songs_.find(project);
    if (it == songs_.end() || it->second.locked == on) return;
    it->second.locked = on;
    save();
}

bool SongFolders::locked(const std::string& project) const {
    const auto it = songs_.find(project);
    return it != songs_.end() && it->second.locked;
}

fs::path SongFolders::folder(const std::string& project) const {
    const auto it = songs_.find(project);
    return it == songs_.end() ? fs::path() : root_ / base(it->second);
}

fs::path SongFolders::audioFile(const std::string& project, const std::string& hash) const {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return {};
    const Song& pl = pool(it->second);
    const auto a = pl.audio.find(hash);
    if (a == pl.audio.end()) return {};
    std::error_code ec;
    const fs::path p = root_ / base(it->second) / "Audio Files" / a->second;
    return fs::is_regular_file(p, ec) ? p : fs::path();
}

// The song's file (web/src/arrange/songFile.ts): the song, its comments and its plug-in settings.
std::string SongFolders::stem(const Song& s) const { return s.alt.empty() ? fs::path(s.folder).filename().string() : s.alt; }

fs::path SongFolders::songFile(const Song& s) const { return dirOf(s) / (stem(s) + ".togeda"); }

std::string SongFolders::projectAt(const fs::path& dir) const {
    for (const auto& [project, s] : songs_) {
        std::error_code ec;  // the same folder, however it's spelled (links, /var and /private/var)
        if (fs::equivalent(dirOf(s), dir, ec) && !ec) return project;
    }
    return "";
}

bool SongFolders::relink(const std::string& project, const fs::path& dir, bool anywhere) {
    const auto it = songs_.find(project);
    if (it == songs_.end() || !it->second.alt.empty() || !projectAt(dir).empty()) return false;
    const Song keep = it->second;
    songs_.erase(it);
    if (!adopt(project, dir, keep.name, anywhere)) {
        songs_.emplace(project, keep);
        return false;
    }
    Song& s = songs_.at(project);
    s.locked = keep.locked;
    s.lastBackup = keep.lastBackup;
    save();
    return true;
}

bool SongFolders::adopt(const std::string& project, const fs::path& dir, const std::string& name, bool anywhere) {
    if (project.empty() || songs_.count(project) || !projectAt(dir).empty()) return false;
    std::error_code ec;
    if (!fs::is_directory(dir, ec) || fs::is_symlink(fs::symlink_status(dir, ec))) return false;
    const bool under = fs::equivalent(dir.parent_path(), root_, ec) && !ec;
    ec.clear();
    if (!under && !(anywhere && dir.is_absolute())) return false;
    const std::string folder = dir.filename().string();
    if (folder.empty() || folder[0] == '.') return false;
    // Its song file takes the folder's name (one .togeda in it; more than one: leave it alone).
    std::vector<fs::path> files;
    for (const auto& e : fs::directory_iterator(dir, ec))
        if (e.is_regular_file(ec) && e.path().extension() == ".togeda" && e.path().filename().string()[0] != '.') files.push_back(e.path());
    if (files.size() > 1) return false;
    const fs::path want = dir / (folder + ".togeda");
    if (files.size() == 1 && files[0] != want) {
        fs::rename(files[0], want, ec);
        if (ec) return false;
    }
    Song s;
    s.folder = under ? folder : fs::weakly_canonical(dir, ec).string();
    if (s.folder.empty()) s.folder = dir.lexically_normal().string();
    s.name = safeName(name, "Untitled");
    auto it = songs_.emplace(project, std::move(s)).first;
    markSeen(it->second);
    save();
    return true;
}

fs::path SongFolders::open(const std::string& project, const std::string& name, std::string& error, const std::string& altOfIn) {
    if (project.empty() || project.size() > 100 || safeName(project, "") != project) {
        error = "That isn't a project Togeda knows.";
        return {};
    }
    std::error_code ec;
    fs::create_directories(root_, ec);
    auto it = songs_.find(project);
    if (it != songs_.end() && !fs::is_directory(dirOf(it->second), ec)) {
        songs_.erase(it);  // moved or deleted in Finder: start a new folder
        it = songs_.end();
    }
    // Folded into another song by an agent (togeda fold) or made there (togeda alt): that alternative.
    if (it == songs_.end() && findAlt(project)) it = songs_.find(project);
    // An alternative (Alternatives/<name>/ in its song's folder); one of an alternative is its song's.
    std::string altOf = altOfIn;
    if (it != songs_.end() && !it->second.alt.empty()) altOf = it->second.altOf;
    if (!altOf.empty() && altOf != project) {
        auto m = songs_.find(altOf);
        if (m != songs_.end() && !m->second.alt.empty()) altOf = m->second.altOf, m = songs_.find(altOf);
        if (m == songs_.end() || !fs::is_directory(root_ / m->second.folder, ec)) {
            error = "Open the project this is an alternative of first.";
            return {};
        }
        const std::string want = safeName(name, "Alternative");
        if (it == songs_.end()) {
            const std::string alt = freeAltName(m->second.folder, want, project);
            if (alt.empty()) return error = "The project has no free name for that alternative.", fs::path();
            Song s;
            s.folder = m->second.folder;
            s.alt = alt;
            s.altOf = altOf;
            s.name = want;
            it = songs_.emplace(project, std::move(s)).first;
        } else if (it->second.name != want || it->second.altOf != altOf) {
            // Renamed: its folder and file follow when the name is free.
            Song& s = it->second;
            const std::string alt = freeAltName(base(s), want, project);
            if (!alt.empty() && alt != s.alt) {
                const fs::path alts = root_ / base(s) / "Alternatives";
                fs::rename(alts / s.alt, alts / alt, ec);
                if (!ec) {
                    std::error_code e2;
                    fs::rename(alts / alt / (s.alt + ".togeda"), alts / alt / (alt + ".togeda"), e2);
                    s.alt = alt;
                }
                ec.clear();
            }
            s.name = want;
            s.altOf = altOf;
        }
        Song& s = it->second;
        s.folder = m->second.folder;
        const fs::path dir = dirOf(s);
        fs::create_directories(dir / "Backups", ec);
        for (const char* sub : {"Audio Files", "Bounced Files"}) fs::create_directories(root_ / s.folder / sub, ec);
        writeAltNote(s, project);
        save();
        return root_ / s.folder;
    }
    const std::string want = safeName(name, "Untitled");
    if (it == songs_.end()) {
        const std::string folder = freeFolderName(want, project);
        if (folder.empty() || !fs::create_directories(root_ / folder, ec)) {
            error = "Togeda can't make the project's folder in " + root_.string() + ".";
            return {};
        }
        Song s;
        s.folder = folder;
        s.name = want;
        it = songs_.emplace(project, std::move(s)).first;
    } else if (it->second.name != want) {
        // The song was renamed: its folder and song file follow when the name is free.
        // Both moves or neither: a failed song-file move puts the folder back and keeps the old name,
        // so the next open tries again.
        Song& s = it->second;
        // A folder outside the root (opened in place) keeps its name: it's the person's, not ours to rename.
        const std::string folder = fs::path(s.folder).is_absolute() ? s.folder : freeFolderName(want, project);
        if (folder.empty()) {
            s.name = want;
        } else if (folder == s.folder) {
            s.name = want;
        } else {
            fs::rename(root_ / s.folder, root_ / folder, ec);
            if (!ec) {
                const fs::path oldFile = root_ / folder / (s.folder + ".togeda");
                std::error_code ec2;
                bool fileOk = true;
                if (fs::exists(oldFile, ec2)) {
                    fs::rename(oldFile, root_ / folder / (folder + ".togeda"), ec2);
                    fileOk = !ec2;
                }
                if (fileOk) {
                    s.folder = folder;
                    s.name = want;
                } else {
                    fs::rename(root_ / folder, root_ / s.folder, ec2);
                }
            }
        }
    }
    const fs::path dir = root_ / it->second.folder;
    for (const char* sub : {"Audio Files", "Bounced Files", "Backups"}) fs::create_directories(dir / sub, ec);
    save();
    return dir;
}

std::vector<std::string> SongFolders::have(const std::string& project) const {
    std::vector<std::string> out;
    const auto it = songs_.find(project);
    if (it == songs_.end()) return out;
    std::error_code ec;
    for (const auto& [h, name] : pool(it->second).audio)
        if (fs::is_regular_file(root_ / base(it->second) / "Audio Files" / name, ec)) out.push_back(h);
    return out;
}

namespace {
// A copy in Backups that is the person's to keep (project::check::is_kept_copy): a recovery copy, a damaged
// original, a copy from before a newer format, a recovery copy declined. Never pruned with the timed backups.
bool keptCopy(const std::string& name) {
    const auto ends = [&](const std::string& t) { return name.size() >= t.size() && name.compare(name.size() - t.size(), t.size(), t) == 0; };
    return ends(" (recovered).togeda") || name.find(" (damaged ") != std::string::npos || name.find(" (before format ") != std::string::npos ||
           name.find(" (not recovered ") != std::string::npos;
}
}  // namespace

void SongFolders::backup(Song& s) {
    const double t = now();
    if (t - s.lastBackup < kBackupEverySec) return;
    std::error_code ec;
    const fs::path dir = dirOf(s) / "Backups";
    fs::create_directories(dir, ec);
    fs::copy_file(songFile(s), dir / (stem(s) + " " + stamp(t) + ".togeda"), fs::copy_options::overwrite_existing, ec);
    if (ec) return;
    s.lastBackup = t;
    // The newest kBackupsKept stay.
    std::vector<fs::directory_entry> all;
    for (const auto& e : fs::directory_iterator(dir, ec))
        if (e.is_regular_file(ec) && e.path().extension() == ".togeda" && !keptCopy(e.path().filename().string())) all.push_back(e);
    std::sort(all.begin(), all.end(), [](const auto& a, const auto& b) {
        std::error_code e1, e2;
        return a.last_write_time(e1) > b.last_write_time(e2);
    });
    for (size_t i = kBackupsKept; i < all.size(); i++) fs::remove(all[i].path(), ec);
}

SongWorker::SongWorker() {
    thread_ = std::thread([this] {
        audio_priority::userInitiated();  // the window waits for it, but never before sound
        std::unique_lock<std::mutex> l(mutex_);
        for (;;) {
            cv_.wait(l, [this] { return quit_ || !jobs_.empty(); });
            if (quit_) return;
            auto job = std::move(jobs_.front());
            jobs_.pop_front();
            l.unlock();
            job();
            l.lock();
        }
    });
}

SongWorker::~SongWorker() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        quit_ = true;
    }
    cv_.notify_all();
    if (thread_.joinable()) thread_.join();
}

void SongWorker::post(std::function<void()> job) {
    {
        std::lock_guard<std::mutex> l(mutex_);
        jobs_.push_back(std::move(job));
    }
    cv_.notify_one();
}

bool SongFolders::write(const Chunk& c, bool& done, bool& skipped, std::string& error, Written* verify) {
    done = skipped = false;
    const auto it = songs_.find(c.project);
    if (it == songs_.end()) return error = "Open the project's folder first.", false;
    Song& s = it->second;
    if (c.size > kMaxSongFile || c.offset > c.size || c.data.size() > c.size - c.offset || c.data.size() > kSongChunk)
        return error = "That piece doesn't fit the file.", false;
    const fs::path dir = root_ / base(s);
    std::error_code ec;

    if (c.kind == "song") {
        fs::create_directories(dirOf(s), ec);
        const fs::path part = dirOf(s) / ("." + stem(s) + ".togeda.part");
        if (!appendTo(part, c.offset, c.data)) return error = "Togeda can't write the project file.", false;
        if (c.offset + c.data.size() < c.size) return true;
        fs::rename(part, songFile(s), ec);
        if (ec) return error = "Togeda can't put the project file in place.", false;
        markSeen(s);
        backup(s);
        save();
        return done = true;
    }

    if (c.kind == "part") {
        const std::string flat = partName(c.name);
        if (flat.empty()) return error = "Togeda doesn't know that part of a project file.", false;
        const fs::path parts = dirOf(s) / ".togeda-parts";  // an alternative's in its own folder
        fs::create_directories(parts, ec);
        if (!appendTo(parts / flat, c.offset, c.data)) return error = "Togeda can't write the project file.", false;
        if (c.offset + c.data.size() == c.size) done = true;
        return true;
    }
    if (c.kind != "audio" || !isHash(c.hash)) return error = "Togeda doesn't know that kind of file.", false;
    const fs::path audioDir = dir / "Audio Files";
    Song& pl = pool(s);  // an alternative's sounds are its song's
    if (c.offset == 0) {
        const auto had = pl.audio.find(c.hash);
        if (had != pl.audio.end() && fs::is_regular_file(audioDir / had->second, ec)) return skipped = done = true;
    }
    const fs::path part = audioDir / ("." + c.hash + ".part");
    fs::create_directories(audioDir, ec);
    if (!appendTo(part, c.offset, c.data)) return error = "Togeda can't write that audio file.", false;
    if (c.offset + c.data.size() < c.size) return true;
    const Written w{c.project, c.hash, c.name, part};
    if (verify) return *verify = w, true;  // hashed elsewhere, then placeWritten
    return done = placeWritten(w, sha256File(part) == c.hash, error);
}

bool SongFolders::placeWritten(const Written& w, bool matched, std::string& error) {
    std::error_code ec;
    // The bytes must be the file the hash names; else a later upload would be told "skipped".
    if (!matched) {
        fs::remove(w.part, ec);
        return error = "That audio file doesn't match its hash. Send it again.", false;
    }
    const auto it = songs_.find(w.project);
    if (it == songs_.end()) return fs::remove(w.part, ec), error = "Open the project's folder first.", false;
    const fs::path audioDir = root_ / base(it->second) / "Audio Files";
    if (w.part.parent_path() != audioDir) return fs::remove(w.part, ec), error = "The project's folder moved. Send it again.", false;
    Song& pl = pool(it->second);  // an alternative's sounds are its song's
    // A free name: "Kick.wav", else "Kick 2.wav", ...
    const std::string base = safeName(w.name, "Audio");
    std::string name = base;
    for (int n = 2; fs::exists(audioDir / name, ec) && n < 10000; n++) name = numbered(base, n);
    fs::rename(w.part, audioDir / name, ec);
    if (ec) return error = "Togeda can't put that audio file in place.", false;
    pl.audio[w.hash] = name;
    save();
    return true;
}

fs::path SongFolders::placeAudio(const std::string& project, const fs::path& from, const std::string& hash, const std::string& want,
                                 std::string& error) {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return error = "Open the project's folder first.", fs::path();
    if (!isHash(hash)) return error = "That audio file has no hash.", fs::path();
    Song& s = pool(it->second);
    const fs::path audioDir = root_ / base(it->second) / "Audio Files";
    std::error_code ec;
    if (fs::is_symlink(fs::symlink_status(root_ / base(it->second), ec)) || fs::is_symlink(fs::symlink_status(audioDir, ec)))
        return error = "The project's folder is a link to somewhere else.", fs::path();
    fs::create_directories(audioDir, ec);
    const auto had = s.audio.find(hash);
    // The same sound made before: only a real file there, never a link, and still the same bytes.
    if (had != s.audio.end() && fs::is_regular_file(fs::symlink_status(audioDir / had->second, ec)) &&
        sha256File(audioDir / had->second) == hash) {
        fs::remove(from, ec);
        return audioDir / had->second;
    }
    const std::string base = safeName(want, "Audio");
    std::string name = base;
    const auto taken = [&](const std::string& n) { return fs::symlink_status(audioDir / n, ec).type() != fs::file_type::not_found; };
    for (int n = 2; taken(name) && n < 10000; n++) name = numbered(base, n);
    if (taken(name)) return error = "Audio Files has no free name for " + base + ".", fs::path();
    fs::rename(from, audioDir / name, ec);
    if (ec) {  // another volume: copied, then the first one goes
        ec.clear();
        fs::copy_file(from, audioDir / name, ec);
        if (ec) return error = "Togeda can't put that audio file in place.", fs::path();  // the render stays where it was
        std::error_code e2;
        fs::remove(from, e2);
    }
    s.audio[hash] = name;
    save();
    return audioDir / name;
}

// ---------- The .togeda written by the app (rec 21) ----------

std::vector<std::string> SongFolders::partsNeed(const std::string& project, const std::vector<std::string>& plugins) {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return plugins;
    Song& s = it->second;
    std::error_code ec;
    fs::remove_all(dirOf(s) / ".togeda-parts", ec);
    const fs::path f = songFile(s);
    const auto t = fs::last_write_time(f, ec);
    const int64_t time = ec ? 0 : int64_t(t.time_since_epoch().count());
    const uint64_t size = ec ? 0 : uint64_t(fs::file_size(f, ec));
    if (!time || time != s.keptTime || size != s.keptSize) {
        // Not the file this app last wrote: what's in it, each setting checked against its name.
        s.kept.clear();
        std::vector<ZipEntry> entries;
        if (time && zipList(f, entries))
            for (const auto& e : entries) {
                std::vector<uint8_t> b;
                if (e.name.rfind("plugins/", 0) == 0 && isHash(e.name.substr(8)) && zipRead(f, e, b) && sha256Of(b) == e.name.substr(8))
                    s.kept.insert(e.name.substr(8));
            }
        s.keptTime = time, s.keptSize = size;
    }
    std::vector<std::string> need;
    for (const auto& h : plugins)
        if (isHash(h) && !s.kept.count(h)) need.push_back(h);
    return need;
}

bool SongFolders::assemble(const std::string& project, const std::string& name, bool comments, const std::vector<std::string>& plugins,
                           std::string& error) {
    Assembly a;
    return startAssemble(project, name, comments, plugins, a, error) && buildAssembly(a, error) && finishAssemble(a, error);
}

bool SongFolders::startAssemble(const std::string& project, const std::string& name, bool comments, const std::vector<std::string>& plugins,
                                Assembly& a, std::string& error) {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return error = "Open the project's folder first.", false;
    const Song& s = it->second;
    const fs::path dir = dirOf(s);
    a.project = project;
    a.parts = dir / ".togeda-parts";
    a.old = songFile(s);
    a.part = dir / ("." + stem(s) + ".togeda.part");
    a.comments = comments;
    a.plugins = plugins;
    a.kept = s.kept;
    a.head = nlohmann::json{{"format", 1}, {"project", project}, {"name", name}, {"at", int64_t(now() * 1000)}}.dump();
    return true;
}

bool SongFolders::buildAssembly(const Assembly& a, std::string& error) {
    const fs::path &parts = a.parts, &old = a.old, &part = a.part;
    const bool comments = a.comments;
    std::error_code ec;
    if (!fs::is_regular_file(parts / "song.loro", ec)) return error = "The project file's parts didn't all come.", false;
    if (comments && !fs::is_regular_file(parts / "comments.loro", ec)) return error = "The project file's parts didn't all come.", false;
    std::vector<ZipEntry> entries;
    if (fs::is_regular_file(old, ec)) zipList(old, entries);
    const auto size = [&](const fs::path& p) { std::error_code e2; return uint64_t(fs::file_size(p, e2)); };
    bool ok;
    {
        ZipWriter zip(part);
        const std::string& head = a.head;
        ok = zip.add("togeda.json", std::vector<uint8_t>(head.begin(), head.end())) &&
             zip.addFile("song.loro", parts / "song.loro", 0, size(parts / "song.loro")) &&
             (!comments || zip.addFile("comments.loro", parts / "comments.loro", 0, size(parts / "comments.loro")));
        // Its versions (a project on this computer, localVersions.ts): sent with each write when there are any.
        if (ok && fs::is_regular_file(parts / "versions.json", ec))
            ok = zip.addFile("versions.json", parts / "versions.json", 0, size(parts / "versions.json"));
        for (const auto& h : a.plugins) {
            if (!ok) break;
            if (!isHash(h)) continue;
            const fs::path sent = parts / ("plugins_" + h);
            if (fs::is_regular_file(sent, ec)) {
                if (sha256File(sent) != h) return fs::remove(part, ec), error = "A plug-in setting didn't match its hash. Save again.", false;
                ok = zip.addFile("plugins/" + h, sent, 0, size(sent));
                continue;
            }
            const auto e = std::find_if(entries.begin(), entries.end(), [&](const ZipEntry& x) { return x.name == "plugins/" + h; });
            if (e == entries.end() || !a.kept.count(h)) return fs::remove(part, ec), error = "A plug-in setting is missing. Save again.", false;
            ok = zip.addFile("plugins/" + h, old, e->at, e->size);
        }
        ok = ok && zip.finish();
    }
    if (!ok) return fs::remove(part, ec), error = "Togeda can't write the project file.", false;
    return true;
}

bool SongFolders::finishAssemble(const Assembly& a, std::string& error) {
    std::error_code ec;
    const auto it = songs_.find(a.project);
    // Renamed, moved or closed meanwhile: the new file isn't put where the song isn't any more.
    if (it == songs_.end() || songFile(it->second) != a.old) return fs::remove(a.part, ec), error = "The project's folder moved. Save again.", false;
    Song& s = it->second;
    const fs::path &parts = a.parts, &old = a.old, &part = a.part;
    const auto& plugins = a.plugins;
    fs::rename(part, old, ec);
    if (ec) return fs::remove(part, ec), error = "Togeda can't put the project file in place.", false;
    fs::remove_all(parts, ec);
    markSeen(s);
    s.kept.clear();
    for (const auto& h : plugins)
        if (isHash(h)) s.kept.insert(h);
    s.keptTime = s.seenTime, s.keptSize = s.seenSize;
    backup(s);
    save();
    return true;
}

// ---------- Edits from outside the window ----------

void SongFolders::markSeen(Song& s) const {
    std::error_code ec;
    const fs::path f = songFile(s);
    const auto t = fs::last_write_time(f, ec);
    s.seenTime = ec ? 0 : int64_t(t.time_since_epoch().count());
    s.seenSize = ec ? 0 : uint64_t(fs::file_size(f, ec));
}

bool SongFolders::changedOutside(const std::string& project) const {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return false;
    const Song& s = it->second;
    std::error_code ec;
    const fs::path f = songFile(s);
    if (!fs::is_regular_file(f, ec)) return false;
    const auto t = fs::last_write_time(f, ec);
    if (ec) return false;
    // Never seen (the window hasn't written it yet, or an index from before this): someone else's until the window
    // has read it (Leo 2026-11-28, "do recs" 0). An agent's `togeda new` in a folder the window had just made was
    // taken as the window's own and written over. songCheck hands it to the window, which marks it seen.
    if (!s.seenTime) return true;
    return int64_t(t.time_since_epoch().count()) != s.seenTime || fs::file_size(f, ec) != s.seenSize;
}

void SongFolders::seen(const std::string& project) {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return;
    markSeen(it->second);
    save();
}

namespace {
// An inbox id: what `togeda` names its asks (hex, at most 32).
bool inboxId(const std::string& id) {
    if (id.empty() || id.size() > 32) return false;
    for (char c : id) if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
    return true;
}
}  // namespace

void SongFolders::heartbeat(const std::string& project, bool inbox, bool dirty, const fs::path& at) {
    const fs::path dir = at.empty() ? songDir(project) : at;
    if (dir.empty()) return;
    const double t = now();
    static std::map<std::string, double> last;
    std::error_code e0;
    static std::map<std::string, int> said;
    const int now = (inbox ? 1 : 0) | (dirty ? 2 : 0);
    const std::string key = project + "\n" + dir.string();
    if (t - last[key] < 1.0 && said[key] == now && fs::exists(dir / ".togeda-window", e0)) return;
    said[key] = now;
    last[key] = t;
#ifdef _WIN32
    const long pid = long(_getpid());
#else
    const long pid = long(getpid());
#endif
    const fs::path f = dir / ".togeda-window", tmp = dir / ".togeda-window.part";
    {
        std::ofstream o(tmp, std::ios::binary | std::ios::trunc);
        if (!o) return;
        o << nlohmann::json{{"pid", pid}, {"at", t}, {"inbox", inbox}, {"dirty", dirty}}.dump();
    }
    std::error_code ec;
    fs::rename(tmp, f, ec);
}

void SongFolders::event(const std::string& project, const std::string& line) {
    const fs::path dir = songDir(project);
    if (dir.empty() || line.empty() || line.size() > 16384 || line.find('\n') != std::string::npos) return;
    const fs::path f = dir / ".togeda-events.jsonl";
    std::error_code ec;
    if (fs::file_size(f, ec) > 2 * 1024 * 1024 && !ec) {  // keep the newest 1 MB, from a whole line
        std::ifstream in(f, std::ios::binary);
        std::string all((std::istreambuf_iterator<char>(in)), {});
        in.close();
        auto from = all.size() - 1024 * 1024;
        from = all.find('\n', from);
        std::ofstream out(f, std::ios::binary | std::ios::trunc);
        if (from != std::string::npos) out << all.substr(from + 1);
    }
    std::ofstream o(f, std::ios::binary | std::ios::app);
    o << line << '\n';
}

size_t SongFolders::inboxWaiting(const std::string& project) const { return inbox(project).size(); }

void SongFolders::heartbeatEnd(const std::string& project, const fs::path& at) {
    const fs::path dir = at.empty() ? songDir(project) : at;
    std::error_code ec;
    if (!dir.empty()) fs::remove(dir / ".togeda-window", ec);
}

std::vector<SongFolders::InboxItem> SongFolders::inbox(const std::string& project) const {
    std::vector<InboxItem> out;
    const fs::path dir = songDir(project);
    if (dir.empty()) return out;
    std::error_code ec;
    const fs::path in = dir / ".togeda-inbox";
    if (!fs::is_directory(in, ec)) return out;
    for (const auto& e : fs::directory_iterator(in, ec)) {
        if (!e.is_regular_file(ec)) continue;
        const std::string name = e.path().filename().string();
        const auto dot = name.rfind('.');
        if (dot == std::string::npos) continue;
        const std::string id = name.substr(0, dot), ext = name.substr(dot + 1);
        if (!inboxId(id) || (ext != "flush" && ext != "togeda" && ext != "ask")) continue;
        std::string body;
        if (ext == "ask") {
            std::ifstream f(e.path(), std::ios::binary);
            body.assign(std::istreambuf_iterator<char>(f), {});
            if (body.size() > 8192) continue;  // an ask is a small JSON object
        }
        out.push_back({id, ext == "flush" ? "flush" : ext == "ask" ? "ask" : "edit", e.path(), body});
        if (out.size() >= 16) break;
    }
    return out;
}

void SongFolders::inboxDone(const std::string& project, const std::string& id, const std::string& answer) {
    const fs::path dir = songDir(project);
    if (dir.empty() || !inboxId(id)) return;
    const fs::path in = dir / ".togeda-inbox";
    std::error_code ec;
    fs::remove(in / (id + ".flush"), ec);
    fs::remove(in / (id + ".togeda"), ec);
    fs::remove(in / (id + ".ask"), ec);
    const fs::path tmp = in / (id + ".done.part");
    {
        std::ofstream o(tmp, std::ios::binary | std::ios::trunc);
        if (!o) return;
        o << answer.substr(0, 256 * 1024);  // an ask's answer (a selection with its notes) can be long
    }
    fs::rename(tmp, in / (id + ".done"), ec);
}

fs::path SongFolders::songPath(const std::string& project) const {
    const auto it = songs_.find(project);
    if (it == songs_.end()) return {};
    std::error_code ec;
    const fs::path f = songFile(it->second);
    return fs::is_regular_file(f, ec) ? f : fs::path();
}

std::vector<std::string> SongFolders::adoptAudio(const std::string& project) {
    std::vector<std::string> out;
    const auto it = songs_.find(project);
    if (it == songs_.end()) return out;
    Song& s = pool(it->second);
    std::set<std::string> known;
    for (const auto& [h, name] : s.audio) known.insert(name);
    std::error_code ec;
    const fs::path dir = root_ / base(it->second) / "Audio Files";
    if (!fs::is_directory(fs::symlink_status(dir, ec))) return out;
    for (const auto& e : fs::directory_iterator(dir, ec)) {
        std::error_code e2;
        const std::string name = e.path().filename().string();
        // Only plain files directly in Audio Files (never a symbolic link: security review 2026-11-09).
        if (name.empty() || name[0] == '.' || known.count(name) || !fs::is_regular_file(e.symlink_status(e2))) continue;
        const std::string hash = sha256File(e.path());
        if (!isHash(hash)) continue;
        if (!s.audio.count(hash)) s.audio[hash] = name;
        out.push_back(name);
        if (out.size() >= 5000) break;
    }
    if (!out.empty()) save();
    return out;
}

}  // namespace bridge
