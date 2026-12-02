// Keeps the Mac awake while Togeda plays, records or exports (Leo 2026-12-02, deeper recs 13): one IOKit
// "no idle sleep" assertion while anything holds it, released when the last lets go. The display may still dim
// and sleep; the Mac itself doesn't, so a long bounce or a take isn't cut by idle sleep. Elsewhere: counts only.
//
// Not real time: call it from Play and Stop, the recorder's start and stop and export threads, never the audio thread.
#pragma once

#include <string>

namespace bridge {

class KeepAwake {
public:
    // A named hold on or off (Play, a take): setting it twice holds once.
    static void set(const std::string& who, bool on);
    // A hold for as long as it lives (an export; several at once each count).
    class Scope {
    public:
        explicit Scope(std::string who);
        ~Scope();
        Scope(const Scope&) = delete;
        Scope& operator=(const Scope&) = delete;

    private:
        std::string who_;
    };
    // Tests: whether anything holds it, and whether the Mac's assertion is taken (always false off a Mac).
    static bool held();
    static bool asserted();
};

}  // namespace bridge
