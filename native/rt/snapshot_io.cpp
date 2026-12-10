// Reads the engine snapshot bytes (daw/snapshot_io.h) into a Snapshot.

#include "daw/snapshot_io.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace daw {

namespace {

// Fields of one record, read in order; a read past its end fails the record.
struct Fields {
    const uint8_t* p;
    std::size_t n;
    bool ok = true;
    template <typename T>
    T get() {
        T v{};
        if (n < sizeof(T)) { ok = false; n = 0; return v; }
        std::memcpy(&v, p, sizeof(T));
        p += sizeof(T);
        n -= sizeof(T);
        return v;
    }
    int32_t i32() { return get<int32_t>(); }
    uint32_t u32() { return get<uint32_t>(); }
    float f32() { return get<float>(); }
    double f64() { return get<double>(); }
    uint8_t u8() { return get<uint8_t>(); }
    // A whole frame; a NaN, an infinity or one past +-2^62 frames fails the record (the cast would be undefined).
    int64_t frame() {
        const double v = f64();
        if (!(std::fabs(v) < 4.6e18)) { ok = false; n = 0; return 0; }
        return int64_t(v);
    }
};

// A shape: 2 for equal power, otherwise a linear fade's bend (-1..1).
void shape(float v, FadeShape& s, float& curve) {
    s = v > 1.5f ? FadeShape::EqualPower : FadeShape::Linear;
    curve = v > 1.5f ? 0.0f : std::clamp(v, -1.0f, 1.0f);
}

// Points of a lane or gain line: n x (f64 frame, f32 value), each 12 bytes.
template <typename Add>
bool points(Fields& f, Add add) {
    const uint32_t n = f.u32();
    if (!f.ok || f.n / 12 < n) return false;
    for (uint32_t k = 0; k < n; ++k) {
        const int64_t at = f.frame();
        add(at, f.f32());
    }
    return f.ok;
}

}  // namespace

bool readSnapshot(const uint8_t* data, std::size_t size, Snapshot& s) {
    if (!data || size < 8 || std::memcmp(data, "ESN1", 4) != 0) return false;
    uint16_t version;
    std::memcpy(&version, data + 4, 2);
    if (version < 1) return false;
    const auto track = [&s](uint32_t i) -> TrackPlay* { return i < s.tracks.size() ? &s.tracks[i] : nullptr; };
    std::size_t at = 8;
    while (at < size) {
        if (size - at < 5) return false;
        const uint8_t op = data[at];
        uint32_t len;
        std::memcpy(&len, data + at + 1, 4);
        at += 5;
        if (len > size - at) return false;
        Fields f{data + at, len};
        at += len;
        switch (op) {
            case 1: {  // begin
                const uint32_t tracks = f.u32(), clips = f.u32();
                if (!f.ok) return false;
                s.tracks.assign(std::min<std::size_t>(tracks, kMaxTracks), TrackPlay{});
                s.clips.reserve(std::min<std::size_t>(clips, size / 86));  // a clip record is 86 bytes
                break;
            }
            case 2: {  // track
                const uint32_t i = f.u32();
                const float gain = f.f32(), pan = f.f32();
                const bool mute = f.u8() != 0, solo = f.u8() != 0;
                const int link = f.i32();
                if (!f.ok) return false;
                if (TrackPlay* t = track(i)) {
                    t->gain = gain;
                    t->pan = pan;
                    t->mute = mute;
                    t->solo = solo;
                    t->link = link;
                }
                break;
            }
            case 3: {  // vca
                const uint32_t i = f.u32();
                const float gain = f.f32();
                if (!f.ok) return false;
                if (TrackPlay* t = track(i)) t->vca = gain;
                break;
            }
            case 4: {  // return
                const uint32_t i = f.u32(), ret = f.u32();
                if (!f.ok) return false;
                if (TrackPlay* t = track(i); t && ret < uint32_t(kMaxReturns)) t->ret = int(ret);
                break;
            }
            case 5: {  // send
                const uint32_t i = f.u32(), ret = f.u32();
                const float gain = f.f32();
                const bool pre = f.u8() != 0;
                if (!f.ok) return false;
                if (TrackPlay* t = track(i); t && ret < uint32_t(kMaxReturns)) {
                    t->send[ret] = gain;
                    t->sendPre[ret] = pre;
                }
                break;
            }
            case 6: {  // out
                const uint32_t i = f.u32();
                const int to = f.i32();
                if (!f.ok) return false;
                if (TrackPlay* t = track(i)) t->out = to;
                break;
            }
            case 15: {  // cue
                const uint32_t i = f.u32();
                const bool only = f.u8() != 0;
                if (!f.ok) return false;
                if (TrackPlay* t = track(i)) (only ? t->cueOnly : t->cue) = true;
                break;
            }
            case 16:  // cuebus
                s.cueGain = std::max(0.0f, f.f32());
                if (!f.ok) return false;
                break;
            case 14: {  // side
                const uint32_t i = f.u32();
                const int from = f.i32();
                if (!f.ok) return false;
                if (TrackPlay* t = track(i)) t->side = from;
                break;
            }
            case 7: {  // auto
                const int i = f.i32();
                const uint8_t kind = f.u8();
                AutoLane lane;
                if (!f.ok || !points(f, [&](int64_t a, float v) { lane.at.push_back(a); lane.v.push_back(v); }))
                    return false;
                if (lane.at.empty() || i >= int(s.tracks.size())) break;
                const int idx = int(s.lanes.size());
                s.lanes.push_back(std::move(lane));
                if (i < 0) s.masterLane = idx;
                else if (kind == 0) s.tracks[std::size_t(i)].volLane = idx;
                else if (kind == 2) s.tracks[std::size_t(i)].vcaLane = idx;
                else s.tracks[std::size_t(i)].panLane = idx;
                break;
            }
            case 8:  // master
                s.master = f.f32();
                if (!f.ok) return false;
                break;
            case 9:  // mlink
                s.masterLink = f.i32();
                if (!f.ok) return false;
                break;
            case 10: {  // env: its index is its place among the env records
                GainEnv e;
                const bool good = points(f, [&e](int64_t a, float db) {
                    if (!e.at.empty() && a <= e.at.back()) return;  // ascending only
                    e.at.push_back(a);
                    e.db.push_back(std::clamp(db, -144.0f, 48.0f));
                });
                if (!good) return false;
                s.envs.push_back(std::move(e));
                break;
            }
            case 11: {  // clip
                ClipPlay c;
                c.track = f.i32();
                c.start = f.frame();
                c.length = f.frame();
                c.source = f.i32();
                c.offset = f.frame();
                c.channel = f.i32();
                c.gain = f.f32();
                c.fadeIn = f.i32();
                c.fadeOut = f.i32();
                shape(f.f32(), c.inShape, c.inCurve);
                shape(f.f32(), c.outShape, c.outCurve);
                c.order = f.frame();
                c.env = f.i32();
                const uint8_t x = f.u8();
                c.xfadeIn = x & 1;
                c.xfadeOut = x & 2;
                c.stream = f.i32();
                c.streamAt = f.frame();
                if (!f.ok) return false;
                if (c.env < 0 || c.env >= int(s.envs.size()) || s.envs[std::size_t(c.env)].at.empty()) c.env = -1;
                s.clips.push_back(c);
                break;
            }
            case 12: {  // note
                NotePlay n;
                n.track = f.i32();
                n.start = f.frame();
                n.length = f.frame();
                n.inc = f.f64();
                n.gain = f.f32();
                if (f.n >= 3) {  // later: the MIDI note, its velocity, and whether an instrument plays it
                    n.pitch = f.u8();
                    n.velocity = f.u8();
                    n.out = f.u8() != 0;
                }
                if (!f.ok) return false;
                if (n.length > 0 && n.track >= 0 && n.track < int(s.tracks.size()) && n.inc > 0.0 && n.inc < 0.5)
                    s.notes.push_back(n);
                break;
            }
            case 13: {  // a controller change for a track's instrument (CtrlPlay)
                CtrlPlay c;
                c.track = f.i32();
                c.frame = f.frame();
                c.status = f.u8();
                c.data1 = f.u8();
                c.data2 = f.u8();
                if (!f.ok) return false;
                const int k = c.status & 0xF0;
                if (c.track >= 0 && c.track < int(s.tracks.size()) && c.frame >= 0 && (k == 0xB0 || k == 0xD0 || k == 0xE0))
                    s.ctrls.push_back(c);
                break;
            }
            default:
                break;  // a later version's record
        }
    }
    return true;
}

}  // namespace daw
