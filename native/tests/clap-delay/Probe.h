// What "Test CLAP Delay" writes for each process call when TEST_CLAP_PROBE names a file (transport-probe-test):
// the transport the host handed it, as it got it. Zrythm's pos-probe and pluginval's playhead_probe do the same.
#pragma once
#include <cstdint>

struct ProbeRecord {
    double songBeats = 0;    // song_pos_beats in quarter notes
    double songSeconds = 0;  // song_pos_seconds
    double tempo = 0;
    double barStart = 0;     // bar_start in quarter notes
    int32_t barNumber = 0;
    uint32_t flags = 0;      // clap_transport_flags
    int32_t sigNum = 0, sigDen = 0;
    int32_t frames = 0;
    int32_t hasTransport = 0;
};
