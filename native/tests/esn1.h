// A small ESN1 snapshot writer for the native tests (layout: native/include/daw/snapshot_io.h): tracks with
// returns, sends, Audio To, VCAs, automation, clips and notes, written the way the editor's build_snapshot does.
// The older tests keep their own copies; new ones share this.
#pragma once

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

namespace esn1 {

struct Bytes {
    std::vector<uint8_t> b;
    template <typename T>
    void put(T v) {
        const auto* p = reinterpret_cast<const uint8_t*>(&v);
        b.insert(b.end(), p, p + sizeof(T));
    }
};

struct Track {
    float gain = 0.8f, pan = 0;
    bool mute = false, solo = false;
    int link = -1;
    int ret = -1;            // a return (0-3)
    int out = -1;            // Audio To
    float vca = -1;          // a VCA's gain on top (<0: none)
    float send[4] = {0, 0, 0, 0};
    std::vector<std::pair<double, float>> vol, pan_;  // automation points (frame, value)
};
struct Clip {
    int track = 0;
    double start = 0, length = 0;
    int source = 0;
    double offset = 0;
    int channel = -1;
    float gain = 1;
    int fadeIn = 0, fadeOut = 0;
};
struct Note {
    int track = 0;
    double start = 0, length = 0;
    int pitch = 60, velocity = 100;
    bool out = false;  // to the track's instrument (else the test tone)
};

struct Song {
    std::vector<Track> tracks;
    std::vector<Clip> clips;
    std::vector<Note> notes;
    float master = 1;
    int masterLink = -1;
    std::vector<std::pair<double, float>> masterVol;
    double rate = 48000;  // for the test tone's pitch

    std::vector<uint8_t> bytes() const {
        Bytes s;
        s.b = {'E', 'S', 'N', '1'};
        s.put(uint16_t(1)), s.put(uint16_t(0));
        auto rec = [&](uint8_t op, const Bytes& f) {
            s.put(op), s.put(uint32_t(f.b.size()));
            s.b.insert(s.b.end(), f.b.begin(), f.b.end());
        };
        Bytes f;
        f.put(uint32_t(tracks.size())), f.put(uint32_t(clips.size()));
        rec(1, f);
        for (std::size_t i = 0; i < tracks.size(); ++i) {
            const Track& t = tracks[i];
            f = {};
            f.put(uint32_t(i)), f.put(t.gain), f.put(t.pan), f.put(uint8_t(t.mute)), f.put(uint8_t(t.solo)), f.put(int32_t(t.link));
            rec(2, f);
            if (t.vca >= 0) f = {}, f.put(uint32_t(i)), f.put(t.vca), rec(3, f);
            if (t.ret >= 0) f = {}, f.put(uint32_t(i)), f.put(uint32_t(t.ret)), rec(4, f);
            for (int r = 0; r < 4; ++r)
                if (t.send[r] > 0) f = {}, f.put(uint32_t(i)), f.put(uint32_t(r)), f.put(t.send[r]), f.put(uint8_t(0)), rec(5, f);
            if (t.out >= 0) f = {}, f.put(uint32_t(i)), f.put(int32_t(t.out)), rec(6, f);
            for (int kind = 0; kind < 2; ++kind) {
                const auto& pts = kind == 0 ? t.vol : t.pan_;
                if (pts.empty()) continue;
                f = {};
                f.put(int32_t(i)), f.put(uint8_t(kind)), f.put(uint32_t(pts.size()));
                for (auto [a, v] : pts) f.put(a), f.put(v);
                rec(7, f);
            }
        }
        if (!masterVol.empty()) {
            f = {};
            f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(uint32_t(masterVol.size()));
            for (auto [a, v] : masterVol) f.put(a), f.put(v);
            rec(7, f);
        }
        f = {}, f.put(master), rec(8, f);
        if (masterLink >= 0) f = {}, f.put(int32_t(masterLink)), rec(9, f);
        int order = 0;
        for (const Clip& c : clips) {
            f = {};
            f.put(int32_t(c.track)), f.put(c.start), f.put(c.length), f.put(int32_t(c.source)), f.put(c.offset), f.put(int32_t(c.channel));
            f.put(c.gain), f.put(int32_t(c.fadeIn)), f.put(int32_t(c.fadeOut)), f.put(0.0f), f.put(0.0f), f.put(double(order++));
            f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
            rec(11, f);
        }
        for (const Note& n : notes) {
            f = {};
            const double hz = 440.0 * std::pow(2.0, (n.pitch - 69) / 12.0);
            f.put(int32_t(n.track)), f.put(n.start), f.put(n.length), f.put(hz / rate), f.put(float(n.velocity) / 127.0f * 0.3f);
            f.put(uint8_t(n.pitch)), f.put(uint8_t(n.velocity)), f.put(uint8_t(n.out));
            rec(12, f);
        }
        return s.b;
    }
};

// A 16-bit or float WAV of `ch` channels at `rate`: a sine of `hz` on every channel (each channel a little
// quieter than the last), `frames` long.
inline std::vector<uint8_t> sineWav(int rate, int ch, int64_t frames, double hz, bool asFloat = false, double amp = 0.5) {
    Bytes w;
    const int bytesPer = asFloat ? 4 : 2;
    const uint32_t data = uint32_t(frames * ch * bytesPer);
    w.b = {'R', 'I', 'F', 'F'};
    w.put(uint32_t(36 + data));
    for (char c : std::string("WAVEfmt ")) w.put(c);
    w.put(uint32_t(16)), w.put(uint16_t(asFloat ? 3 : 1)), w.put(uint16_t(ch)), w.put(uint32_t(rate));
    w.put(uint32_t(rate * ch * bytesPer)), w.put(uint16_t(ch * bytesPer)), w.put(uint16_t(bytesPer * 8));
    for (char c : std::string("data")) w.put(c);
    w.put(data);
    for (int64_t i = 0; i < frames; ++i)
        for (int c = 0; c < ch; ++c) {
            const double v = amp * (1.0 - 0.1 * c) * std::sin(2 * M_PI * hz * double(i) / rate);
            if (asFloat) w.put(float(v));
            else w.put(int16_t(std::lround(v * 32767)));
        }
    return w.b;
}

inline bool writeBytes(const std::string& path, const std::vector<uint8_t>& b) {
    FILE* f = std::fopen(path.c_str(), "wb");
    if (!f) return false;
    const bool ok = std::fwrite(b.data(), 1, b.size(), f) == b.size();
    return std::fclose(f) == 0 && ok;
}

}  // namespace esn1
