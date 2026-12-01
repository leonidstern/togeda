// Spectrasonics library reading (services/Library.h) for preset surfing: a fake STEAM with one .db (a file table, then
// the patches) lists its patches by folder and name, gives a patch's <SynthEngine>, and swaps it into part 1 or 2 of
// a saved state's XML. The property list edit is Mac only (CoreFoundation), checked there.
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>

#include "Library.h"

namespace fs = std::filesystem;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}
}  // namespace

int main() {
    const fs::path root = fs::temp_directory_path() / "togeda-library-test";
    fs::remove_all(root);
    const fs::path dir = root / "Omnisphere" / "Settings Library" / "Patches" / "Factory";
    fs::create_directories(dir);
    const std::string a = "<AmberPatch><SynthEngine name=\"Rhodes\">AAA</SynthEngine></AmberPatch>";
    const std::string b = "<AmberPatch><SynthEngine name=\"Wurli &amp; Tape\">BBBB</SynthEngine></AmberPatch>";
    const std::string table = "<FileSystem><DIR name=\"Keys\"><DIR name=\"Electric Piano\">"
        "<FILE name=\"Humble Rhodes.prt_omn\" offset=\"0\" size=\"" + std::to_string(a.size()) + "\"/>"
        "<FILE name=\"Wurli &amp; Tape.prt_omn\" offset=\"" + std::to_string(a.size()) + "\" size=\"" + std::to_string(b.size()) + "\"/>"
        "</DIR></DIR><FILE name=\"Read Me.txt\" offset=\"0\" size=\"1\"/></FileSystem>";
    std::ofstream(dir / "Core Library.db", std::ios::binary) << table << "\n" << a << b;
#ifdef _WIN32
    _putenv_s("TOGEDA_STEAM", root.string().c_str());
#else
    setenv("TOGEDA_STEAM", root.string().c_str(), 1);
#endif

    const auto all = library::patches("Omnisphere");
    check(all->size() == 2, "two patches listed (not the .txt)");
    check(all->size() == 2 && (*all)[0].folder == "Core Library/Keys/Electric Piano" && (*all)[0].name == "Humble Rhodes", "folder and name");
    check(all->size() == 2 && (*all)[1].name == "Wurli & Tape", "names are unescaped");
    check(library::patches("Keyscape")->empty(), "a product with no library lists nothing");
    check(library::patches("Serum")->empty(), "an unknown product lists nothing");

    const std::string e = library::engine("Omnisphere", "Core Library/Keys/Electric Piano", "Wurli & Tape");
    check(e == "<SynthEngine name=\"Wurli &amp; Tape\">BBBB</SynthEngine>", "a patch's SynthEngine");
    check(library::engine("Omnisphere", "Core Library/Keys", "Humble Rhodes").empty(), "wrong folder: nothing");

    const std::string state = "<Multi><SynthEngine>one</SynthEngine><SynthEngine>two</SynthEngine></Multi>";
    check(library::withPatch(state, 1, "<SynthEngine>new</SynthEngine>") == "<Multi><SynthEngine>new</SynthEngine><SynthEngine>two</SynthEngine></Multi>", "into part 1");
    check(library::withPatch(state, 2, "<SynthEngine>new</SynthEngine>") == "<Multi><SynthEngine>one</SynthEngine><SynthEngine>new</SynthEngine></Multi>", "into part 2");
    check(library::withPatch(state, 3, "x").empty(), "no part 3");

    fs::remove_all(root);
    std::printf("%s\n", failures ? "library-test FAILED" : "library-test passed");
    return failures ? 1 : 0;
}
