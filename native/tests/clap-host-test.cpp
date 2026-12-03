// A CLAP plug-in whose extensions have functions missing (Leo 2026-12-03: Pro-Q 3's CLAP gives a tail with no `get`,
// and calling it crashed the plug-in's process right after it loaded, "Didn't load: the plug-in's process ended").
// The host treats such an extension as absent: the plug-in loads, says no tail and no latency, and plays.
//
//   clap-host-test <folder with Test CLAP Delay.clap>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

#include <unistd.h>

#include "ClapHost.h"
#include "Host.h"
#include "Util.h"

using namespace bridge;

namespace {
int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}
}  // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::fprintf(stderr, "usage: clap-host-test <test-clap folder>\n");
        return 2;
    }
    const fs::path dir = fs::u8path(argv[1]);
    fs::path file;
    for (const auto& e : fs::directory_iterator(dir))
        if (e.path().extension() == ".clap") file = e.path();
    expect(!file.empty(), "the test CLAP is built");
    if (file.empty()) return 1;

    setenv("TEST_CLAP_EMPTY_EXTENSIONS", "1", 1);
    const fs::path data = fs::temp_directory_path() / ("clap-host-test-" + std::to_string(getpid()));
    fs::create_directories(data);
    auto host = makeClapHost(data, {}, [](std::function<void()> f) { f(); });
    host->learn("CLAP:com.dawbridge.test-delay", file.string());
    std::unique_ptr<Plugin> plugin;
    std::string error;
    host->create("CLAP:com.dawbridge.test-delay", 48000, 512, [&](std::unique_ptr<Plugin> p, std::string e) {
        plugin = std::move(p);
        error = std::move(e);
    });
    expect(plugin != nullptr, "a plug-in whose tail and latency hold no functions loads: " + error);
    if (plugin) {
        expect(plugin->tailSeconds() == 0.0, "its tail reads as none, without calling it");
        expect(plugin->latency() == 0, "its latency reads as none, without calling it");
        std::vector<float> l(512, 0.5f), r(512, 0.5f);
        BlockTime t{};
        expect(plugin->process(l.data(), r.data(), 512, t), "and it plays");
    }
    plugin.reset();
    std::error_code ec;
    fs::remove_all(data, ec);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
