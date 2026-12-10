// The engine snapshot bytes (daw/snapshot_io.h): reads snapshot_v1.bin, which
// the Rust writer makes (crates/snapshot/tests/fixture.rs checks that it still
// does; TOGEDA_WRITE_FIXTURE=1 rewrites it), back field by field; refuses what isn't a snapshot or is cut short,
// and skips records it doesn't know.
#include "daw/snapshot_io.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iterator>
#include <vector>

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

bool read(const std::vector<uint8_t>& b, daw::Snapshot& s) { return daw::readSnapshot(b.data(), b.size(), s); }

}  // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::fprintf(stderr, "usage: snapshot_test snapshot_v1.bin\n");
        return 2;
    }
    std::ifstream in(argv[1], std::ios::binary);
    const std::vector<uint8_t> bytes((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    check(bytes.size() > 8, "the fixture is there");

    daw::Snapshot s;
    check(read(bytes, s), "reads");
    check(s.tracks.size() == 3, "3 tracks");
    if (s.tracks.size() == 3) {
        const auto& a = s.tracks[0];
        check(a.gain == 0.5f && a.pan == -0.25f && !a.mute && a.solo && a.link == -1, "track 0: gain, pan, solo");
        check(a.vca == 0.75f, "track 0 follows a VCA at 0.75");
        check(a.send[1] == 0.375f && a.sendPre[1] && a.send[0] == 0.0f, "track 0 sends pre-fader to return 1");
        check(a.volLane == 0 && a.panLane == -1, "track 0 has its volume lane");
        const auto& b = s.tracks[1];
        check(b.mute && !b.solo && b.link == 3 && b.out == 0, "track 1: muted, plug-ins on link 3, plays into track 0");
        check(s.tracks[2].ret == 1, "track 2 is return 1");
        check(!a.cue && !a.cueOnly && !b.cue && b.cueOnly && s.tracks[2].cue && !s.tracks[2].cueOnly,
              "cue: return track 2 cued, track 1 on the cue alone");
    }
    check(s.cueGain == 0.5f, "the cue bus's volume");
    check(s.lanes.size() == 2, "2 lanes");
    if (s.lanes.size() == 2) {
        check(s.lanes[0].at == std::vector<int64_t>{0, 48000} && s.lanes[0].v[1] == 0.5f, "the volume lane's points");
        check(s.masterLane == 1 && s.lanes[1].at[0] == 100 && s.lanes[1].v[0] == 0.625f, "Main's lane");
    }
    check(s.master == 0.875f && s.masterLink == -1, "Main's volume and no plug-ins");
    check(s.envs.size() == 1 && s.envs[0].at == std::vector<int64_t>{1000, 2000} && s.envs[0].db[0] == -6.0f,
          "one gain line");
    check(s.clips.size() == 2, "2 clips");
    if (s.clips.size() == 2) {
        const auto& c = s.clips[0];
        check(c.track == 0 && c.start == 48000 && c.length == 96000 && c.source == 4 && c.offset == 120 &&
                  c.channel == -1 && c.gain == 0.5f,
              "clip 0: place, source, gain");
        check(c.fadeIn == 480 && c.fadeOut == 960 && c.inShape == daw::FadeShape::EqualPower &&
                  c.outShape == daw::FadeShape::Linear && c.outCurve == -0.5f,
              "clip 0: fades and shapes");
        check(c.order == 7 && c.env == 0 && c.xfadeIn && c.xfadeOut && c.stream == 5 && c.streamAt == 77,
              "clip 0: order, gain line, crossfades, stream");
        const auto& d = s.clips[1];
        check(d.length == int64_t(1) << 33, "clip 1: a length past 32 bits");
        check(d.channel == 1 && d.inCurve == 0.25f && d.env == -1 && !d.xfadeIn && d.stream == -1,
              "clip 1: defaults");
    }

    check(s.notes.size() == 1, "1 note");
    if (s.notes.size() == 1) {
        const auto& n = s.notes[0];
        check(n.track == 1 && n.start == 24000 && n.length == 4800 && n.inc == 0.0125 && n.gain == 0.5f,
              "note: track, place, pitch increment, gain");
        check(n.pitch == 60 && n.velocity == 100 && n.out, "note: MIDI pitch, velocity, played by the instrument");
    }
    check(s.ctrls.size() == 1, "1 controller change");
    if (s.ctrls.size() == 1) {
        const auto& c = s.ctrls[0];
        check(c.track == 0 && c.frame == 12000 && c.status == 0xB0 && c.data1 == 1 && c.data2 == 64,
              "controller: track, frame, status, data");
    }

    // Not a snapshot, or cut short: refused.
    daw::Snapshot bad;
    std::vector<uint8_t> b = bytes;
    b[0] = 'X';
    check(!read(b, bad), "a wrong magic is refused");
    for (std::size_t cut : {std::size_t(4), std::size_t(10), bytes.size() - 1}) {
        daw::Snapshot t;
        check(!read(std::vector<uint8_t>(bytes.begin(), bytes.begin() + long(cut)), t), "a cut-short snapshot is refused");
    }
    b = bytes;
    const uint32_t huge = 0xffffff00u;
    std::memcpy(b.data() + 9, &huge, 4);  // the begin record's length
    daw::Snapshot t;
    check(!read(b, t), "a record longer than the bytes is refused");

    // A frame that isn't a number or is past what an int64 holds: the record is refused, never cast (undefined).
    for (const double v : {std::nan(""), 1e30, -1e30, HUGE_VAL}) {
        std::vector<uint8_t> c = {'E', 'S', 'N', '1', 1, 0, 0, 0, 1, 8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0};
        const uint8_t head[] = {13, 15, 0, 0, 0, 0, 0, 0, 0};  // ctrl, 15 bytes, track 0
        c.insert(c.end(), std::begin(head), std::end(head));
        uint8_t f[8];
        std::memcpy(f, &v, 8);
        c.insert(c.end(), std::begin(f), std::end(f));
        const uint8_t rest[] = {0xB0, 1, 64};
        c.insert(c.end(), std::begin(rest), std::end(rest));
        daw::Snapshot u;
        check(!read(c, u) && u.ctrls.empty(), "a NaN, infinite or out-of-range frame is refused, not cast");
    }

    // A record of a later version is skipped, and a longer record of a known
    // op keeps the fields it knows.
    b = bytes;
    const uint8_t later[] = {200, 3, 0, 0, 0, 1, 2, 3};
    b.insert(b.begin() + 8, std::begin(later), std::end(later));
    const uint8_t longer[] = {8, 8, 0, 0, 0, 0, 0, 0x80, 0x3e, 9, 9, 9, 9};  // master 0.25 and 4 bytes more
    b.insert(b.end(), std::begin(longer), std::end(longer));
    daw::Snapshot u;
    check(read(b, u) && u.clips.size() == 2 && u.master == 0.25f, "unknown records and fields are skipped");

    // Points that don't go forward are dropped from a gain line, dB clamped.
    std::vector<uint8_t> e = {'E', 'S', 'N', '1', 1, 0, 0, 0, 10, 40, 0, 0, 0, 3, 0, 0, 0};
    auto point = [&e](double f, float db) {
        e.insert(e.end(), reinterpret_cast<uint8_t*>(&f), reinterpret_cast<uint8_t*>(&f) + 8);
        e.insert(e.end(), reinterpret_cast<uint8_t*>(&db), reinterpret_cast<uint8_t*>(&db) + 4);
    };
    point(10, -200);
    point(10, 0);
    point(20, 100);
    daw::Snapshot plain;  // no cue records: the cue bus at unity, no track cued
    check(read(e, plain) && plain.cueGain == 1.0f, "no cue records: the cue volume's default");
    daw::Snapshot g;
    check(read(e, g) && g.envs.size() == 1 && g.envs[0].at == std::vector<int64_t>{10, 20} &&
              g.envs[0].db[0] == -144.0f && g.envs[0].db[1] == 48.0f,
          "a gain line keeps rising points, dB clamped");

    if (failures) return 1;
    std::printf("snapshot_test passed\n");
    return 0;
}
