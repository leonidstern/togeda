// Fuzz of the MIDI byte parser (io/Midi.cpp MidiParser; Leo 2026-12-06, "yes" to fuzzing MIDI input): every byte a
// controller, a cable or a broken driver sends goes through it before anything else in Togeda sees it. Whatever comes
// in, each message it passes on must be one complete, valid MIDI message (a status byte, then exactly the data bytes
// that status takes, all under 128; SysEx from F0 to F7 within kMaxSysex; real-time alone, never Clock or Active
// Sensing), and how the bytes are split into packets must not change what comes out.
//
// Two ways to run it:
//   midi-parser-fuzz-test [rounds] [seed]   plain build: seeded random streams (MIDI_FUZZ_ROUNDS, default 20000),
//                                           with ctest (label nightly)
//   -DTOGEDA_FUZZ=ON (Clang with libFuzzer: Homebrew's llvm on a Mac): midi-parser-fuzz, a coverage-guided libFuzzer
//                                           program, e.g. `build-fuzz/midi-parser-fuzz -max_total_time=600`
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <random>
#include <string>
#include <vector>

#include "Midi.h"

namespace {

using Msgs = std::vector<std::vector<uint8_t>>;

Msgs parse(const uint8_t* data, size_t n, const std::vector<size_t>& cuts) {
    bridge::MidiParser p;
    Msgs out;
    auto keep = [&](const uint8_t* d, size_t k) { out.emplace_back(d, d + k); };
    size_t at = 0;
    for (size_t c : cuts) {
        if (c <= at || c > n) continue;
        p.feed(data + at, c - at, keep);
        at = c;
    }
    p.feed(data + at, n - at, keep);
    return out;
}

// Empty when the message is valid, else why not.
std::string invalid(const std::vector<uint8_t>& m) {
    if (m.empty()) return "an empty message";
    const uint8_t s = m[0];
    if (s < 0x80) return "starts with a data byte";
    if (s >= 0xF8) {
        if (m.size() != 1) return "a real-time byte with data after it";
        if (s == 0xF8 || s == 0xFE) return "Clock or Active Sensing passed on";
        return "";
    }
    if (s == 0xF0) {
        if (m.size() < 2 || m.back() != 0xF7) return "a SysEx without its F7";
        if (m.size() > bridge::MidiParser::kMaxSysex) return "a SysEx longer than kMaxSysex";
        for (size_t i = 1; i + 1 < m.size(); ++i)
            if (m[i] >= 0x80) return "a status byte inside a SysEx";
        return "";
    }
    if (s == 0xF7) return "a stray F7 passed on";
    const int want = bridge::midiDataBytes(s);
    if (int(m.size()) != 1 + want) return "status " + std::to_string(s) + " with " + std::to_string(m.size() - 1) + " data bytes, not " + std::to_string(want);
    for (size_t i = 1; i < m.size(); ++i)
        if (m[i] >= 0x80) return "a data byte over 127";
    return "";
}

// Checks one stream; the cuts come from its own bytes so a fuzzer explores packet splits too.
bool check(const uint8_t* data, size_t n, std::string& why) {
    const Msgs whole = parse(data, n, {});
    for (const auto& m : whole) {
        why = invalid(m);
        if (!why.empty()) return false;
    }
    std::vector<size_t> cuts;
    for (size_t i = 0; i < n; i += 1 + (data[i] % 7)) cuts.push_back(i);
    if (parse(data, n, cuts) != whole) { why = "split into packets, the bytes gave other messages"; return false; }
    std::vector<size_t> each;
    for (size_t i = 1; i < n; ++i) each.push_back(i);
    if (parse(data, n, each) != whole) { why = "fed a byte at a time, the bytes gave other messages"; return false; }
    return true;
}

}  // namespace

extern "C" int LLVMFuzzerTestOneInput(const uint8_t* data, size_t n) {
    std::string why;
    if (!check(data, n, why)) {
        std::printf("FAIL %s\n", why.c_str());
        std::abort();
    }
    return 0;
}

#ifndef TOGEDA_LIBFUZZER
// Streams like controllers send, with the odd corners: running status, real-time bytes anywhere (inside SysEx too),
// SysEx at and past kMaxSysex, unfinished messages cut by a new status, stray F7s, plain noise.
static std::vector<uint8_t> stream(std::mt19937& r) {
    auto below = [&](uint32_t k) { return k ? r() % k : 0; };
    std::vector<uint8_t> b;
    const size_t parts = 1 + below(60);
    for (size_t i = 0; i < parts; ++i) {
        switch (below(10)) {
            case 0: case 1: case 2: {  // a channel message, maybe in running status, maybe cut short
                const uint8_t s = uint8_t(0x80 + below(0x70));
                if (below(3)) b.push_back(s);
                const int k = bridge::midiDataBytes(s) - (below(6) == 0 ? 1 : 0);
                for (int j = 0; j < k; ++j) b.push_back(uint8_t(below(128)));
                break;
            }
            case 3: b.push_back(uint8_t(0xF8 + below(8))); break;  // real-time
            case 4: {  // SysEx: short, at the limit, or past it; sometimes unfinished
                const size_t len = below(4) == 0 ? bridge::MidiParser::kMaxSysex - 2 + below(4) : below(40);
                b.push_back(0xF0);
                for (size_t j = 0; j < len; ++j) {
                    if (below(30) == 0) b.push_back(uint8_t(0xF8 + below(8)));  // real-time in between, not counted
                    b.push_back(uint8_t(below(128)));
                }
                if (below(5)) b.push_back(0xF7);
                break;
            }
            case 5: b.push_back(uint8_t(0xF1 + below(7))); for (size_t j = below(3); j > 0; --j) b.push_back(uint8_t(below(128))); break;
            case 6: b.push_back(0xF7); break;
            default: for (size_t j = below(12); j > 0; --j) b.push_back(uint8_t(r())); break;  // noise
        }
    }
    return b;
}

int main(int argc, char** argv) {
    const char* env = std::getenv("MIDI_FUZZ_ROUNDS");
    const long rounds = argc > 1 ? std::atol(argv[1]) : env ? std::atol(env) : 20000;
    const unsigned seed = argc > 2 ? unsigned(std::atol(argv[2])) : 20261206u;
    std::mt19937 r(seed);
    for (long i = 0; i < rounds; ++i) {
        const auto b = stream(r);
        std::string why;
        if (!check(b.data(), b.size(), why)) {
            std::printf("FAIL round %ld (seed %u): %s\n  bytes:", i, seed, why.c_str());
            for (uint8_t x : b) std::printf(" %02X", x);
            std::printf("\n");
            return 1;
        }
    }
    std::printf("ok   %ld random MIDI streams (seed %u): every message valid, the same however split\n", rounds, seed);
    return 0;
}
#endif
