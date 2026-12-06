#include "SongFolders.h"

#include <algorithm>
#include <cstdio>
#include <fstream>

#include <nlohmann/json.hpp>
#include <set>

#include "AudioPriority.h"
#include "Uploads.h"  // sha256File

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

// A name the index stored: one path component, kept exactly as written (safeName would rewrite
// "Kick  Take.wav", a numbered " 2" folder name or one longer than the allocation limit).
std::string storedName(const std::string& name, const std::string& fallback) {
    bool ok = !name.empty() && name.size() <= 255 && name != "." && name != ".." && name.front() != '.' && name.front() != ' ' &&
              name.back() != '.' && name.back() != ' ';
    for (unsigned char c : name)
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\' || c == ':') ok = false;
    return ok ? name : safeName(name, fallback);
}

}  // namespace

SongFolders::SongFolders(fs::path root, fs::path index) : root_(std::move(root)), index_(std::move(index)) {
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
            s.locked = v.value("locked", false);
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
        j[project] = {{"folder", s.folder}, {"name", s.name}, {"audio", s.audio}, {"locked", s.locked}};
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
            save();
            return true;
        }
    }
    return false;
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

// The song's file (web/src/arrange/songFile.ts (deleted with the web editor)): the song, its comments and its plug-in settings.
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
    songs_.emplace(project, std::move(s));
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
