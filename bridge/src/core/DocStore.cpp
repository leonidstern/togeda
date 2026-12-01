#include "DocStore.h"

#include <algorithm>
#include <cctype>
#include <cstdio>

#include <nlohmann/json.hpp>

#ifdef _WIN32
#include <windows.h>
#else
#include <cerrno>
#include <csignal>
#include <unistd.h>
#endif

namespace bridge {

namespace {

std::string seqName(uint64_t seq, bool acked) {
    char b[40];
    std::snprintf(b, sizeof b, "%012llu%s.upd", (unsigned long long)seq, acked ? ".acked" : "");
    return b;
}

// "000000000012.upd" -> 12, acked false; anything else -> 0.
uint64_t seqOf(const std::string& file, bool& acked) {
    if (file.size() < 16 || file.compare(file.size() - 4, 4, ".upd") != 0) return 0;
    for (int i = 0; i < 12; i++)
        if (file[i] < '0' || file[i] > '9') return 0;
    const std::string rest = file.substr(12);
    if (rest != ".upd" && rest != ".acked.upd") return 0;
    acked = rest == ".acked.upd";
    return std::stoull(file.substr(0, 12));
}

bool writeWhole(const fs::path& p, const std::string& data) { return writeFile(p, data, true); }

}  // namespace

DocStore::DocStore(fs::path root) : root_(std::move(root)) {}

std::string DocStore::docName(const std::string& project, bool comments) {
    if (project.empty() || project.size() > 100) return "";
    for (const char c : project)
        if (!(std::isalnum((unsigned char)c) || c == '-' || c == '_')) return "";
    return comments ? project + "-comments" : project;
}

int64_t DocStore::selfPid() {
#ifdef _WIN32
    return int64_t(GetCurrentProcessId());
#else
    return int64_t(getpid());
#endif
}

bool DocStore::alive(int64_t pid) {
    if (pid <= 0) return false;
#ifdef _WIN32
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, DWORD(pid));
    if (!h) return false;
    DWORD code = 0;
    const bool running = GetExitCodeProcess(h, &code) && code == STILL_ACTIVE;
    CloseHandle(h);
    return running;
#else
    return ::kill(pid_t(pid), 0) == 0 || errno == EPERM;
#endif
}

int64_t DocStore::holder(const std::string& name) const {
    const std::string text = readFile(dir(name) / "lock");
    if (text.empty()) return 0;
    int64_t pid = 0;
    try {
        pid = std::stoll(text);
    } catch (...) {
        return 0;
    }
    return alive(pid) ? pid : 0;
}

bool DocStore::lock(const std::string& name, int64_t pid) {
    if (name.empty()) return false;
    const int64_t now = holder(name);
    if (now && now != pid) return false;
    std::error_code ec;
    fs::create_directories(dir(name) / "log", ec);
    return writeWhole(dir(name) / "lock", std::to_string(pid));
}

void DocStore::unlock(const std::string& name, int64_t pid) {
    if (name.empty() || holder(name) != pid) return;
    std::error_code ec;
    fs::remove(dir(name) / "lock", ec);
}

template <class F>
bool DocStore::locked(const std::string& name, F write) {
    const int64_t me = selfPid();
    const bool had = holder(name) == me;
    if (!lock(name, me)) return false;
    const bool ok = write();
    if (!had) unlock(name, me);
    return ok;
}

bool DocStore::read(const std::string& name, DocContents& out) const {
    out = {};
    if (name.empty()) return false;
    const fs::path d = dir(name);
    std::error_code ec;
    if (!fs::is_directory(d, ec)) return false;
    out.snap = readFile(d / "snap.loro");
    const std::string kv = readFile(d / "kv.json");
    if (!kv.empty()) out.kv = kv;
    for (const auto& e : fs::directory_iterator(d / "log", ec)) {
        bool acked = false;
        const uint64_t seq = seqOf(e.path().filename().string(), acked);
        if (!seq) continue;
        out.log.push_back({seq, acked, readFile(e.path())});
    }
    std::sort(out.log.begin(), out.log.end(), [](const DocLogEntry& a, const DocLogEntry& b) { return a.seq < b.seq; });
    return true;
}

uint64_t DocStore::nextSeq(const std::string& name) const {
    uint64_t top = 0;
    std::error_code ec;
    for (const auto& e : fs::directory_iterator(dir(name) / "log", ec)) {
        bool acked = false;
        top = std::max(top, seqOf(e.path().filename().string(), acked));
    }
    // A compaction drops the log: the snapshot's own last seq keeps numbers from going back.
    const std::string last = readFile(dir(name) / "log" / "last");
    if (!last.empty()) try {
            top = std::max<uint64_t>(top, std::stoull(last));
        } catch (...) {
        }
    return top + 1;
}

uint64_t DocStore::append(const std::string& name, const std::string& bytes) {
    uint64_t seq = 0;
    locked(name, [&] {
        seq = nextSeq(name);
        if (!writeWhole(dir(name) / "log" / seqName(seq, false), bytes)) return seq = 0, false;
        return writeWhole(dir(name) / "log" / "last", std::to_string(seq));
    });
    return seq;
}

bool DocStore::ack(const std::string& name, uint64_t upTo) {
    return locked(name, [&] {
        std::error_code ec;
        for (const auto& e : fs::directory_iterator(dir(name) / "log", ec)) {
            bool acked = false;
            const uint64_t seq = seqOf(e.path().filename().string(), acked);
            if (seq && !acked && seq <= upTo) fs::rename(e.path(), e.path().parent_path() / seqName(seq, true), ec);
        }
        return true;
    });
}

bool DocStore::compact(const std::string& name, const std::string& snap, uint64_t upTo) {
    return locked(name, [&] {
        if (!writeWhole(dir(name) / "snap.loro", snap)) return false;  // whole first, then the log it covers goes
        std::error_code ec;
        std::vector<fs::path> drop;
        for (const auto& e : fs::directory_iterator(dir(name) / "log", ec)) {
            bool acked = false;
            const uint64_t seq = seqOf(e.path().filename().string(), acked);
            if (seq && seq <= upTo) drop.push_back(e.path());
        }
        for (const auto& p : drop) fs::remove(p, ec);
        return true;
    });
}

bool DocStore::putKv(const std::string& name, const std::string& kvJson) {
    const auto j = nlohmann::json::parse(kvJson, nullptr, false);
    if (!j.is_object()) return false;
    return locked(name, [&] { return writeWhole(dir(name) / "kv.json", j.dump(1)); });
}

bool DocStore::replace(const std::string& name, const DocContents& doc) {
    const auto kv = nlohmann::json::parse(doc.kv, nullptr, false);
    if (!kv.is_object()) return false;
    return locked(name, [&] {
        const fs::path d = dir(name);
        std::error_code ec;
        // The new log beside the old, then swapped: a crash leaves one whole log or the other.
        const fs::path fresh = d / "log.new", old = d / "log.old";
        fs::remove_all(fresh, ec);
        fs::create_directories(fresh, ec);
        uint64_t last = 0;
        for (const auto& e : doc.log) {
            if (!e.seq || !writeWhole(fresh / seqName(e.seq, e.acked), e.bytes)) return false;
            last = std::max(last, e.seq);
        }
        if (!writeWhole(fresh / "last", std::to_string(last))) return false;
        if (doc.snap.empty()) fs::remove(d / "snap.loro", ec);
        else if (!writeWhole(d / "snap.loro", doc.snap)) return false;
        if (!writeWhole(d / "kv.json", kv.dump(1))) return false;
        fs::remove_all(old, ec);
        fs::rename(d / "log", old, ec);
        ec.clear();
        fs::rename(fresh, d / "log", ec);
        if (ec) return false;
        fs::remove_all(old, ec);
        return true;
    });
}

}  // namespace bridge
