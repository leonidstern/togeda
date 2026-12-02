// Plug-in settings and sound through save and reopen (rec 6, from Logic's and Pro Tools' release notes: "plug-in
// settings not recalled when reopening a project"). For every plug-in the host has (the test plug-ins, the CLAP
// and VST3 ones it finds; on a Mac Apple's Audio Units, or every scanned one with --all):
//
//   1. make it, turn up to 12 parameters away from where they are, and play 2 s through it (a test signal, or
//      notes for an instrument) after a reset, twice: the two must agree (else it isn't deterministic, and
//      that difference is its tolerance, reported);
//   2. save its settings (state()) and the parameter values, as a project keeps them (the slot's state and p:);
//   3. in a new process of this program (a reopened project), make it again from the settings alone, then the
//      way the app does (startPlugin: the settings, then the values by id on top), and compare every parameter
//      and the 2 s of sound with the first.
//
// Pass: the app's way gives the same parameters (within 1e-4) and the same sound (within 1e-6, or within the
// plug-in's own run-to-run difference). Settings alone that miss a parameter the values then bring back are
// reported, not failed (the project keeps both).
//
//   plugin-reopen-test [--all] [--only <text>]     about 1 s a plug-in
//   Linux: the test plug-ins, plus CLAP and VST3 from DAW_BRIDGE_CLAP_PATH / DAW_BRIDGE_VST3_PATH and the
//   standard folders. Mac: the test plug-ins and Apple's AUs; --all adds every AU, VST3 and CLAP already
//   scanned (opening third-party plug-ins: licence windows can show).
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <fstream>
#include <map>
#include <mutex>
#include <sstream>
#include <thread>

#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

#include <nlohmann/json.hpp>

#include "Host.h"
#include "Scan.h"
#ifdef DAW_BRIDGE_VST3
#include "Vst3Host.h"
#endif
#ifdef DAW_BRIDGE_CLAP
#include "ClapHost.h"
#endif
#ifdef DAW_BRIDGE_AU
#include <CoreFoundation/CoreFoundation.h>
namespace bridge {
std::unique_ptr<Host> makeAuHost();
}
#endif

extern char** environ;

using namespace bridge;
using json = nlohmann::json;

namespace {

constexpr int kRate = 48000, kBlock = 512, kFrames = 2 * kRate;

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}

// The main thread's queue (CLAP's host posts to it); on a Mac the run loop does that job.
std::mutex gMutex;
std::deque<std::function<void()>> gQueue;
void post(std::function<void()> fn) {
#ifdef DAW_BRIDGE_AU
    auto* heap = new std::function<void()>(std::move(fn));
    CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopDefaultMode, ^{
      (*heap)();
      delete heap;
    });
    CFRunLoopWakeUp(CFRunLoopGetMain());
#else
    std::lock_guard<std::mutex> l(gMutex);
    gQueue.push_back(std::move(fn));
#endif
}
void pump() {
#ifdef DAW_BRIDGE_AU
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.005, true);
#else
    std::deque<std::function<void()>> q;
    {
        std::lock_guard<std::mutex> l(gMutex);
        q.swap(gQueue);
    }
    for (auto& f : q) f();
    if (q.empty()) std::this_thread::sleep_for(std::chrono::milliseconds(2));
#endif
}

std::vector<std::string> dirsFrom(const char* var) {
    std::vector<std::string> dirs;
    const char* v = std::getenv(var);
    std::stringstream ss(v ? v : "");
    for (std::string d; std::getline(ss, d, kPathListSeparator);)
        if (!d.empty()) dirs.push_back(d);
    return dirs;
}

std::unique_ptr<Host> hostFor(const std::string& format, const fs::path& data) {
    (void)data;
    if (format == "Test") return makeTestHost();
#ifdef DAW_BRIDGE_AU
    if (format == "AU") return makeAuHost();
#endif
#ifdef DAW_BRIDGE_VST3
    if (format == "VST3") return makeVst3Host(data, dirsFrom("DAW_BRIDGE_VST3_PATH"));
#endif
#ifdef DAW_BRIDGE_CLAP
    if (format == "CLAP") return makeClapHost(data, dirsFrom("DAW_BRIDGE_CLAP_PATH"), post);
#endif
    return nullptr;
}

template <typename F>
bool waitFor(F done, int ms) {
    const auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(ms);
    while (!done()) {
        if (std::chrono::steady_clock::now() > end) return false;
        pump();
    }
    return true;
}

std::unique_ptr<Plugin> make(Host& h, const std::string& id, std::string& error) {
    // Shared with the callback: a plug-in that loads after the minute is up finds it still there (and is dropped).
    struct Made {
        std::mutex m;
        std::unique_ptr<Plugin> got;
        std::string error;
        bool done = false;
    };
    auto made = std::make_shared<Made>();
    h.create(id, kRate, kBlock, [made](std::unique_ptr<Plugin> p, std::string e) {
        std::lock_guard<std::mutex> l(made->m);
        made->got = std::move(p), made->error = std::move(e), made->done = true;
    });
    const bool done = waitFor([&] { std::lock_guard<std::mutex> l(made->m); return made->done; }, 60000);
    std::lock_guard<std::mutex> l(made->m);
    error = done ? made->error : "it didn't load within a minute";
    if (!made->got && error.empty()) error = "it didn't load";
    return done ? std::move(made->got) : nullptr;
}

// 2 s through the plug-in after a reset and a quarter second of silence: a test signal (a sine and soft noise
// in bursts, stereo) into an effect, notes into an instrument. Planar, left then right.
std::vector<float> play(Plugin& p) {
    std::vector<float> out(size_t(2 * kFrames));
    float l[kBlock], r[kBlock];
    BlockTime t;
    t.rate = kRate, t.playing = true;
    p.reset();
    for (int at = 0; at < kRate / 4; at += kBlock) {
        std::fill(l, l + kBlock, 0.0f), std::fill(r, r + kBlock, 0.0f);
        t.sample = at;
        p.process(l, r, kBlock, t);
    }
    p.reset();
    uint32_t noise = 0x12345678u;
    const bool inst = p.instrument();
    for (int at = 0; at < kFrames; at += kBlock) {
        std::vector<MidiEvent> ev;
        for (int i = 0; i < kBlock; ++i) {
            const int f = at + i;
            float x = 0, y = 0;
            if (!inst) {
                noise = noise * 1664525u + 1013904223u;
                const float n = (float(noise >> 8) / float(1 << 24) - 0.5f) * 0.1f;
                const bool on = (f / 6000) % 2 == 0;  // bursts: tails and gates show
                x = on ? 0.4f * std::sin(2.0f * 3.14159265f * 220.0f * float(f) / kRate) + n : 0;
                y = on ? 0.3f * std::sin(2.0f * 3.14159265f * 330.0f * float(f) / kRate) - n : 0;
            } else if (f % 12000 == 0) {
                ev.push_back({i, 0x90, uint8_t(48 + (f / 12000) * 3 % 24), 100, 0});
            } else if (f % 12000 == 9000) {
                ev.push_back({i, 0x80, uint8_t(48 + (f / 12000) * 3 % 24), 0, 0});
            }
            l[i] = x, r[i] = y;
        }
        if (inst) p.midi(ev.data(), int(ev.size()));
        t.sample = at;
        p.process(l, r, kBlock, t);
        for (int i = 0; i < kBlock && at + i < kFrames; ++i) out[size_t(at + i)] = l[i], out[size_t(kFrames + at + i)] = r[i];
    }
    return out;
}

double diff(const std::vector<float>& a, const std::vector<float>& b, long& off) {
    double d = 0;
    off = 0;
    for (size_t i = 0; i < a.size() && i < b.size(); ++i) {
        const double e = std::isfinite(a[i]) && std::isfinite(b[i]) ? std::fabs(double(a[i]) - b[i])
                         : (std::isnan(a[i]) && std::isnan(b[i])) || a[i] == b[i] ? 0  // the same NaN or infinity
                                                                                   : 1e9;
        if (e > 0) ++off;
        d = std::max(d, e);
    }
    return d;
}

std::map<std::string, std::pair<std::string, float>> valuesOf(Plugin& p) {
    std::map<std::string, std::pair<std::string, float>> v;
    for (const auto& pi : p.params())
        if (!pi.id.empty()) v[pi.id] = {pi.name, pi.value};
    return v;
}

bool writeBin(const fs::path& f, const void* d, size_t n) {
    std::ofstream o(f, std::ios::binary);
    o.write(static_cast<const char*>(d), std::streamsize(n));
    return bool(o);
}
std::vector<uint8_t> readBin(const fs::path& f) {
    std::ifstream i(f, std::ios::binary);
    return {std::istreambuf_iterator<char>(i), std::istreambuf_iterator<char>()};
}

// ---- The reopened project: a process of its own ----
int reopen(const fs::path& dir) {
    const json in = json::parse(std::ifstream(dir / "saved.json"));
    const std::string format = in["format"], id = in["id"];
    auto host = hostFor(format, in["data"].get<std::string>());
    json res;
    if (!host) {
        res["error"] = "no " + format + " host here";
        std::ofstream(dir / "reopened.json") << res.dump();
        return 0;
    }
    if (format != "Test" && format != "AU") {  // VST3 and CLAP find their files by scanning (the cache: no helpers)
        std::atomic<bool> no{false};
        host->list(no);
    }
    const std::vector<uint8_t> state = readBin(dir / "state.bin");
    const auto refBytes = readBin(dir / "sound.f32");
    std::vector<float> ref(refBytes.size() / 4);
    std::memcpy(ref.data(), refBytes.data(), ref.size() * 4);
    std::vector<std::pair<std::string, float>> values;
    for (const auto& [k, v] : in["values"].items()) values.push_back({k, v[1].get<float>()});
    for (int way = 0; way < 2; ++way) {  // 0: the settings alone, 1: as the app opens it (settings, then values)
        std::string error;
        auto p = make(*host, id, error);
        json r;
        if (!p) {
            r["error"] = error;
        } else {
            Host::Start s;
            s.state = state;
            if (way == 1) s.values = values;
            const auto started = startPlugin(*p, s);
            r["stateOk"] = started->stateOk;
            const auto now = valuesOf(*p);
            json off = json::array();
            for (const auto& [pid, v] : in["values"].items()) {
                const auto it = now.find(pid);
                const float want = v[1].get<float>();
                if (it == now.end()) off.push_back(v[0].get<std::string>() + " (gone)");
                else if (std::fabs(it->second.second - want) > 1e-4f)
                    off.push_back(v[0].get<std::string>() + " " + std::to_string(it->second.second) + " not " + std::to_string(want));
            }
            r["paramsOff"] = off;
            long n = 0;
            r["worst"] = diff(play(*p), ref, n);
            r["samplesOff"] = n;
        }
        res[way == 0 ? "alone" : "app"] = r;
    }
    std::ofstream(dir / "reopened.json") << res.dump();
    return 0;
}

bool spawnReopen(const char* self, const fs::path& dir, std::string& why) {
    const std::string d = dir.string();
    const char* args[] = {self, "--reopen", d.c_str(), nullptr};
    pid_t pid = 0;
    if (posix_spawn(&pid, self, nullptr, nullptr, const_cast<char* const*>(args), environ) != 0) return why = "couldn't start", false;
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(120);
    int st = 0;
    for (;;) {
        const pid_t w = waitpid(pid, &st, WNOHANG);
        if (w == pid) break;
        if (std::chrono::steady_clock::now() > end) {
            kill(pid, SIGKILL);
            waitpid(pid, &st, 0);
            return why = "the reopened project hung", false;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    if (!WIFEXITED(st)) return why = "the reopened project crashed (signal " + std::to_string(WTERMSIG(st)) + ")", false;
    return true;
}

}  // namespace

int main(int argc, char** argv) {
    if (int rc = 0; runScanHelper(argc, argv, rc)) return rc;  // VST3 and CLAP scan helpers
    if (argc > 2 && !std::strcmp(argv[1], "--reopen")) return reopen(argv[2]);
    bool all = false;
    std::string only;
    for (int i = 1; i < argc; ++i) {
        if (!std::strcmp(argv[i], "--all")) all = true;
        if (!std::strcmp(argv[i], "--only") && i + 1 < argc) only = argv[++i];
    }
    const fs::path root = fs::temp_directory_path() / ("plugin-reopen-test-" + std::to_string(::getpid()));
    fs::create_directories(root / "data");
    std::vector<std::string> formats = {"Test"};
#ifdef DAW_BRIDGE_AU
    formats.push_back("AU");
    if (all) formats.push_back("VST3"), formats.push_back("CLAP");
#else
    formats.push_back("VST3"), formats.push_back("CLAP");
#endif
    int tried = 0, passed = 0, notDeterministic = 0, stateMisses = 0;
    const auto began = std::chrono::steady_clock::now();
    for (const auto& format : formats) {
        auto host = hostFor(format, root / "data");
        if (!host) continue;
        std::atomic<bool> no{false};
        std::vector<PluginDesc> list = host->list(no);
        for (const auto& d : list) {
            if (format == "AU" && !all && d.id.size() > 4 && d.id.substr(d.id.size() - 4) != "appl") continue;  // Apple's own
            if (!only.empty() && d.name.find(only) == std::string::npos && d.id.find(only) == std::string::npos) continue;
            const std::string name = format + " " + d.name;
            ++tried;
            const fs::path dir = root / std::to_string(tried);
            fs::create_directories(dir);
            std::string error;
            auto p = make(*host, d.id, error);
            if (!p) {
                std::printf("     skip %s: %s\n", name.c_str(), error.c_str());
                --tried;
                continue;
            }
            // Up to 12 parameters, spread over the list, each moved by about a third of its range.
            std::vector<ParamInfo> params = p->params();
            std::vector<ParamInfo> pick;
            for (const auto& pi : params) {
                std::string n = pi.name;
                for (auto& c : n) c = char(std::tolower(static_cast<unsigned char>(c)));
                if (!pi.id.empty() && n.find("bypass") == std::string::npos && n.find("reduction") == std::string::npos) pick.push_back(pi);
            }
            if (pick.size() > 12) {
                std::vector<ParamInfo> spread;
                for (size_t k = 0; k < 12; ++k) spread.push_back(pick[k * pick.size() / 12]);
                pick.swap(spread);
            }
            for (const auto& pi : pick) p->setParam(pi.index, float(std::fmod(double(pi.value) + 0.37, 1.0)));
            const auto values = valuesOf(*p);
            int moved = 0;
            for (const auto& pi : pick)
                if (const auto it = values.find(pi.id); it != values.end() && std::fabs(it->second.second - pi.value) > 1e-4f) ++moved;
            const std::vector<float> a = play(*p), b = play(*p);
            float loud = 0;
            for (float x : a) loud = std::max(loud, std::isfinite(x) ? std::fabs(x) : 0.0f);
            long n = 0;
            const double self = diff(a, b, n);
            if (self > 0) ++notDeterministic;
            const std::vector<uint8_t> state = p->state();
            p.reset();  // closed, as the project is
            json saved;
            saved["format"] = format, saved["id"] = d.id, saved["name"] = d.name, saved["data"] = (root / "data").string();
            for (const auto& [pid, v] : values) saved["values"][pid] = {v.first, v.second};
            if (!saved.contains("values")) saved["values"] = json::object();
            std::ofstream(dir / "saved.json") << saved.dump();
            writeBin(dir / "state.bin", state.data(), state.size());
            writeBin(dir / "sound.f32", a.data(), a.size() * 4);
            std::string why;
            json got;
            if (spawnReopen(argv[0], dir, why)) {
                try {
                    got = json::parse(std::ifstream(dir / "reopened.json"));
                } catch (...) {
                    why = "the reopened project wrote nothing";
                }
            }
            if (!why.empty() || got.contains("error")) {
                expect(false, name + ": " + (why.empty() ? got["error"].get<std::string>() : why));
                continue;
            }
            const json& app = got["app"];
            const json& alone = got["alone"];
            // At least 1e-6 (-120 dB): a reopened AUMultibandCompressor came back under 1e-6 off, a rounding nobody hears.
            const double tol = self >= 0 && self < 1e9 ? std::max(1e-6, 4 * self) : 0;  // a NaN or infinity mismatch never widens it
            const auto line = [&](const json& r) {
                if (r.contains("error")) return std::string("didn't load: ") + r["error"].get<std::string>();
                std::string s = std::to_string(r["paramsOff"].size()) + " parameters off";
                for (const auto& x : r["paramsOff"]) s += "; " + x.get<std::string>();
                return s + ", sound " + (r["samplesOff"].get<long>() == 0 ? std::string("the same to the bit")
                                                                           : std::to_string(r["samplesOff"].get<long>()) + " samples off, worst " +
                                                                                 [&] { char b[32]; std::snprintf(b, sizeof b, "%.3g", r["worst"].get<double>()); return std::string(b); }());
            };
            const bool ok = !app.contains("error") && app["paramsOff"].empty() && app["worst"].get<double>() <= tol;
            passed += ok;
            expect(ok, name + ": " + std::to_string(moved) + " of " + std::to_string(params.size()) + " parameters moved, " +
                           std::to_string(state.size()) + " bytes of settings, peak " + std::to_string(loud).substr(0, 5) + "; reopened " + line(app) +
                           (self > 0 ? " (not deterministic: two plays differ by " + std::to_string(self) + ")" : ""));
            if (!alone.contains("error") && !alone["paramsOff"].empty()) {
                ++stateMisses;
                std::printf("     note: %s's settings alone: %s\n", name.c_str(), line(alone).c_str());
            }
        }
    }
    std::printf("     %d plug-ins, %d pass, %d not deterministic, %d whose settings alone miss parameters, %.1f s\n", tried, passed,
                notDeterministic, stateMisses, std::chrono::duration<double>(std::chrono::steady_clock::now() - began).count());
    if (only.empty()) expect(tried >= 3, "the test plug-ins at least were tried");
    else expect(tried >= 1, "a plug-in matching \"" + only + "\" was tried");
    fs::remove_all(root);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
