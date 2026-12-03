// Engine behavior spec EB-T1..T8 (transport) and EB-L1..L6 (loop): docs/specs/engine-behavior.md.
// Sources are ramps (frame i holds i + 1) or constants, so a skipped or repeated frame shows exactly.
#include "daw/player.h"
#include "rt_alloc.h"

#include <sys/mman.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <vector>

namespace {

int failures = 0;
int knownBugs = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}
[[maybe_unused]] void knownBug(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "KNOWN BUG: %s\n", what);
        ++knownBugs;
    }
}
bool near(float a, float b, float eps = 1e-5f) { return std::fabs(a - b) < eps; }

constexpr int64_t kLen = 20000;

std::vector<float> ramp() {
    std::vector<float> v(kLen);
    for (int64_t i = 0; i < kLen; ++i) v[std::size_t(i)] = float(i + 1);
    return v;
}
float at(int64_t f) { return float(f + 1); }  // the ramp song at frame f

// One mono track, one clip over [0, kLen) playing the ramp (song frame f is f + 1).
struct Song {
    std::vector<float> data = ramp();
    daw::Snapshot s;
    Song() {
        s.tracks.push_back({});
        s.sources.push_back({data.data(), kLen, 1});
        daw::ClipPlay c;
        c.length = kLen;
        c.source = 0;
        s.clips.push_back(c);
        s.prepare();
    }
};

struct Rig {
    daw::Player p;
    daw::Transport t;
    std::vector<float> peaks = std::vector<float>(8);
    float master = 0;
    std::vector<float> L, R;
    // Renders `frames` in blocks of `block`, appending to L and R.
    void run(const daw::Snapshot& s, int frames, int block) {
        float l[128], r[128];
        for (int done = 0; done < frames;) {
            const int n = std::min(block, frames - done);
            RT(p.process(s, t, l, r, n, peaks.data(), master));
            L.insert(L.end(), l, l + n);
            R.insert(R.end(), r, r + n);
            done += n;
        }
    }
    void play(int64_t from) {
        t.playing = true;
        t.position = from;
    }
};

// Renders the clean song (declick off) from `from`, optionally looped.
std::vector<float> clean(const daw::Snapshot& s, int64_t from, int frames, int block, bool loop = false, int64_t ls = 0,
                         int64_t le = 0) {
    Rig g;
    g.play(from);
    g.t.loop = loop;
    g.t.loopStart = ls;
    g.t.loopEnd = le;
    g.run(s, frames, block);
    return g.L;
}

// A loop's expected frame for output index k when starting at `from` (before the loop end) with the loop on.
int64_t loopFrame(int64_t from, int64_t ls, int64_t le, int64_t k) {
    int64_t p = from;
    for (int64_t i = 0; i < k; ++i) {
        ++p;
        if (p == le) p = ls;
    }
    return p;
}

}  // namespace

int main() {
    Song song;

    // ---- Transport ----
    {  // EB-T1: the first output sample is song frame P, with no latency of the engine's own.
        for (int64_t P : {0, 1, 127, 128, 1000, 12345}) {
            const auto out = clean(song.s, P, 256, 128);
            check(out[0] == at(P) && out[1] == at(P + 1) && out[255] == at(P + 255),
                  "EB-T1 play from frame P: the first output sample is song frame P");
        }
        // A clip that starts later and reads from its source's middle: still sample exact to the timeline.
        daw::Snapshot s = song.s;
        s.clips[0].start = 500;
        s.clips[0].length = 1000;
        s.clips[0].offset = 100;
        s.prepare();
        const auto out = clean(s, 498, 8, 128);
        check(out[0] == 0.0f && out[1] == 0.0f && out[2] == at(100) && out[3] == at(101),
              "EB-T1 a clip's first sample is at its start frame exactly, with its source offset");
    }
    {  // EB-T2: the position advances by exactly the frames rendered, in blocks of any size.
        Rig g;
        g.play(777);
        int64_t total = 0;
        bool exact = true;
        for (int n : {128, 1, 37, 64, 3, 128, 99, 2, 128, 5}) {
            g.run(song.s, n, n);
            total += n;
            exact = exact && g.t.position == 777 + total;
        }
        check(exact, "EB-T2 after each block the position is P plus the frames rendered");
        check(g.L.size() == std::size_t(total) && g.L[0] == at(777) && g.L.back() == at(777 + total - 1),
              "EB-T2 the audio rendered is the song from P for exactly those frames");
    }
    {  // EB-T3: the same samples at any block size (declick off), also with fades, gain, pan and a crossfade.
        std::vector<float> a(30000), b(30000);
        for (std::size_t i = 0; i < a.size(); ++i) {
            a[i] = std::sin(0.0371f * float(i));
            b[i] = std::cos(0.0113f * float(i)) * 0.7f;
        }
        daw::Snapshot s;
        s.tracks.push_back({});
        s.tracks[0].gain = 0.8f;
        s.tracks[0].pan = 0.35f;
        s.sources.push_back({a.data(), 30000, 1});
        s.sources.push_back({b.data(), 30000, 1});
        daw::ClipPlay c1;
        c1.start = 0; c1.length = 600; c1.source = 0; c1.fadeIn = 90; c1.fadeOut = 150; c1.xfadeOut = true;
        daw::ClipPlay c2;
        c2.start = 450; c2.length = 700; c2.source = 1; c2.offset = 33; c2.gain = 0.6f; c2.fadeIn = 150; c2.xfadeIn = true;
        c2.fadeOut = 70; c2.outShape = daw::FadeShape::EqualPower;
        s.clips = {c1, c2};
        s.master = 0.9f;
        s.prepare();
        const auto ref = clean(s, 0, 1200, 128);
        bool same = true;
        for (int blk : {64, 37, 1}) {
            const auto o = clean(s, 0, 1200, blk);
            for (int i = 0; i < 1200; ++i) same = same && o[std::size_t(i)] == ref[std::size_t(i)];
        }
        check(same, "EB-T3 128, 64, 37 and 1 frame blocks give identical samples (clips, fades, crossfade, pan, master)");
        // A pan lane that is straight in the gain (0 to 1 never crosses center) is block independent too.
        daw::Snapshot sl = s;
        sl.lanes.push_back({{0, 1200}, {0.0f, 1.0f}});
        sl.tracks[0].panLane = 0;
        sl.prepare();
        const auto lr = clean(sl, 0, 1200, 128);
        bool lsame = true;
        for (int blk : {64, 37, 1}) {
            const auto o = clean(sl, 0, 1200, blk);
            for (int i = 0; i < 1200; ++i) lsame = lsame && std::fabs(o[std::size_t(i)] - lr[std::size_t(i)]) < 1e-5f;
        }
        check(lsame, "EB-T3 a straight pan lane is the same at every block size");
        check(ref[200] != 0.0f, "EB-T3 the test song is not silent");
    }
    {  // EB-T4: declick on fades play, stop and a locate; export (declick off) is the song exactly.
        std::vector<float> dc(kLen, 0.5f), dc2(kLen, -0.5f);
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources.push_back({dc.data(), kLen, 1});
        s.sources.push_back({dc2.data(), kLen, 1});
        daw::ClipPlay a, b;
        a.length = 10000; a.source = 0;
        b.start = 10000; b.length = 10000; b.source = 1;
        s.clips = {a, b};
        s.prepare();
        const float step = 0.5f / float(daw::Player::kDeclick);
        {
            Rig g;
            g.p.declick = true;
            g.play(2000);
            g.run(s, 512, 128);
            float worst = std::fabs(g.L[0]);
            for (std::size_t i = 1; i < g.L.size(); ++i) worst = std::max(worst, std::fabs(g.L[i] - g.L[i - 1]));
            check(g.L[0] > 0.0f && g.L[0] <= step * 1.01f && worst <= step * 1.01f,
                  "EB-T4 play fades in: no step larger than the fade's slope");
            check(g.L[daw::Player::kDeclick] == 0.5f && g.L[511] == 0.5f, "EB-T4 the fade-in is over after kDeclick frames");
            g.t.playing = false;
            g.L.clear();
            g.run(s, 256, 128);
            float prev = 0.5f, w = 0.0f;
            bool mono = true;
            for (float v : g.L) { w = std::max(w, std::fabs(v - prev)); mono = mono && v <= prev + 1e-7f; prev = v; }
            check(w <= step * 1.01f && mono && g.L[daw::Player::kDeclick - 1] < 1e-6f && g.L[200] == 0.0f,
                  "EB-T4 stop fades out over kDeclick frames, then silence");
            // Locate while playing, from +0.5 to -0.5 (a full swing of 1.0).
            Rig h;
            h.p.declick = true;
            h.play(2000);
            h.run(s, 512, 128);
            h.t.position = 15000;
            h.L.clear();
            h.run(s, 512, 128);
            float jump = 0.0f;
            for (std::size_t i = 200; i < h.L.size(); ++i) jump = std::max(jump, std::fabs(h.L[i] - h.L[i - 1]));
            check(jump <= 1.0f / float(daw::Player::kDeclick) * 1.01f && h.L[0] > 0.4f && h.L[daw::Player::kDeclick] == -0.5f,
                  "EB-T4 a locate while playing crossfades over kDeclick instead of stepping");
        }
        const auto ex = clean(s, 2000, 256, 128);
        check(ex[0] == 0.5f && ex[255] == 0.5f, "EB-T4 export (declick off) starts at full level: the song exactly");
    }
    {  // EB-T5: stop leaves the position exactly after the last heard sample.
        for (int blk : {128, 37}) {
            Rig g;
            g.play(1000);
            g.run(song.s, 300, blk);
            check(g.t.position == 1300, "EB-T5 after 300 frames the position is exactly 1300, not a block or beat edge");
            g.t.playing = false;
            std::vector<float> l(128), r(128);
            float m = 0;
            RT(g.p.process(song.s, g.t, l.data(), r.data(), 128, g.peaks.data(), m));
            check(g.t.position == 1300, "EB-T5 stopped, the position stays where the last sample was heard");
            g.t.playing = true;
            g.L.clear();
            g.run(song.s, 4, 4);
            check(g.L[0] == at(1300), "EB-T5 playing again continues with the very next frame");
        }
        Rig d;  // with declick, the stop's fade tail does not move the position either
        d.p.declick = true;
        d.play(1000);
        d.run(song.s, 300, 128);
        d.t.playing = false;
        d.run(song.s, 256, 128);
        check(d.t.position == 1300, "EB-T5 with declick on, the stop's fade tail keeps the position");
    }
    {  // EB-T6: stopped is silence, zero meters, and no clip is read.
        const long pg = 4096;
        void* mem = mmap(nullptr, std::size_t(pg), PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        check(mem != MAP_FAILED, "EB-T6 setup: a no-access page");
        if (mem != MAP_FAILED) {
            daw::Snapshot s;
            s.tracks.push_back({});
            s.sources.push_back({static_cast<const float*>(mem), 1000, 1});
            daw::ClipPlay c;
            c.length = 1000;
            c.source = 0;
            s.clips.push_back(c);
            s.prepare();
            for (bool dk : {false, true}) {
                Rig g;
                g.p.declick = dk;
                g.t.playing = false;
                g.t.position = 100;
                g.peaks.assign(8, 1.0f);
                g.master = 1.0f;
                g.run(s, 256, 128);  // a read of the page would fault
                float mx = 0;
                for (float v : g.L) mx = std::max(mx, std::fabs(v));
                for (float v : g.R) mx = std::max(mx, std::fabs(v));
                check(mx == 0.0f && g.master == 0.0f && g.peaks[0] == 0.0f && g.t.position == 100,
                      "EB-T6 stopped: silence, zero meters, the position kept, and no clip read");
            }
            munmap(mem, std::size_t(pg));
        }
    }
    {  // EB-T7: a locate while playing jumps on the next block.
        Rig g;
        g.play(0);
        g.run(song.s, 256, 128);
        g.t.position = 5000;
        g.L.clear();
        g.run(song.s, 128, 128);
        check(g.L[0] == at(5000) && g.L[127] == at(5127), "EB-T7 the block after a locate is the song at the new frame");
        Rig d;
        d.p.declick = true;
        d.play(0);
        d.run(song.s, 256, 128);
        d.t.position = 5000;
        d.L.clear();
        d.run(song.s, 384, 128);
        check(d.L[daw::Player::kDeclick] == at(5000 + daw::Player::kDeclick) && d.L[383] == at(5383),
              "EB-T7 with declick on, the audio after the crossfade is the song at the new frame");
    }
    {  // EB-T8: an edit while playing crossfades over kDeclick, only where the audio under the playhead changed.
        daw::Snapshot a = song.s, b = song.s, far = song.s;
        b.clips[0].gain = 0.5f;
        b.prepare();
        // An unrelated clip far ahead changes: nothing under the playhead (and its next block + fade) does.
        daw::ClipPlay extra;
        extra.start = 15000; extra.length = 100; extra.source = 0; extra.gain = 0.0f;
        far.clips.push_back(extra);
        far.prepare();
        auto trial = [&](const daw::Snapshot& next, bool swap) {
            Rig g;
            g.p.declick = true;
            g.play(1000);
            g.run(a, 256, 128);
            const daw::Snapshot* cur = &a;
            if (swap) {
                RT(g.p.swapped(a, next));
                cur = &next;
            }
            g.L.clear();
            g.run(*cur, 384, 128);
            RT(g.p.swapped(nullptr));
            return g.L;
        };
        const auto ref = trial(a, false);
        const auto ed = trial(b, true);
        const float x0 = 1.0f / float(daw::Player::kDeclick);
        const float v0 = at(1256);
        check(near(ed[0], 0.5f * v0 * x0 + v0 * (1.0f - x0), 1e-2f) && ed[0] > 0.5f * v0 && ed[0] < v0,
              "EB-T8 an edit under the playhead starts from the old audio, not a step");
        check(ed[daw::Player::kDeclick] == 0.5f * at(1256 + daw::Player::kDeclick) && ed[383] == 0.5f * at(1256 + 383),
              "EB-T8 after kDeclick frames the new song is heard exactly");
        bool smooth = true;
        for (int i = 0; i < daw::Player::kDeclick; ++i) {
            const float x = float(i + 1) / float(daw::Player::kDeclick), v = at(1256 + i);
            smooth = smooth && near(ed[std::size_t(i)], v * (0.5f * x + (1.0f - x)), 1e-3f * v);
        }
        check(smooth, "EB-T8 the crossfade runs from the old song to the new over kDeclick frames");
        const auto fr = trial(far, true);
        check(fr == ref, "EB-T8 an edit that changes nothing under the playhead is not crossfaded");
    }

    // ---- Loop ----
    {  // EB-L1: the wrap is in the same block, no gap or repeat, end mid-block, at any block size.
        const int64_t ls = 100, le = 1000;
        for (int blk : {128, 64, 37, 1}) {
            Rig g;
            g.play(900);
            g.t.loop = true;
            g.t.loopStart = ls;
            g.t.loopEnd = le;
            g.run(song.s, 700, blk);
            bool ok = true;
            for (int k = 0; k < 700; ++k) ok = ok && g.L[std::size_t(k)] == at(loopFrame(900, ls, le, k));
            check(ok, "EB-L1 playback reaches the loop end and continues at the start with no gap, repeat or skip");
        }
        Rig g;  // the end falls 100 frames into a 128 block: the block holds both sides of the wrap
        g.play(900);
        g.t.loop = true;
        g.t.loopStart = ls;
        g.t.loopEnd = le;
        g.run(song.s, 128, 128);
        check(g.L[99] == at(999) && g.L[100] == at(100) && g.t.position == ls + 28,
              "EB-L1 the wrap happens inside the block that reaches the loop end");
    }
    {  // EB-L2: loops of any length, shorter than a block or not a multiple of it, play exactly.
        for (int64_t len : {1, 2, 50, 127, 128, 129, 130, 300}) {
            const int64_t ls = 77;
            for (int blk : {128, 37}) {
                const auto out = clean(song.s, ls, 1000, blk, true, ls, ls + len);
                bool ok = true;
                for (int64_t k = 0; k < 1000; ++k) ok = ok && out[std::size_t(k)] == at(ls + k % len);
                check(ok, "EB-L2 a loop of any length plays start+k after the wrap");
            }
        }
    }
    {  // EB-L3: before the loop start plays through into it; past the end plays on with no wrap.
        const int64_t ls = 500, le = 700;
        const auto in = clean(song.s, 0, 900, 128, true, ls, le);
        bool ok = true;
        for (int64_t k = 0; k < 900; ++k) ok = ok && in[std::size_t(k)] == at(loopFrame(0, ls, le, k));
        check(ok && in[699] == at(699) && in[700] == at(500), "EB-L3 a playhead before the loop plays through into the loop, then wraps");
        const auto past = clean(song.s, 800, 400, 128, true, ls, le);
        ok = true;
        for (int64_t k = 0; k < 400; ++k) ok = ok && past[std::size_t(k)] == at(800 + k);
        check(ok, "EB-L3 a playhead past the loop end plays on and does not wrap");
        const auto atEnd = clean(song.s, le, 100, 37, true, ls, le);
        check(atEnd[0] == at(le) && atEnd[99] == at(le + 99), "EB-L3 a playhead exactly at the loop end is outside the loop");
        const auto atStart = clean(song.s, ls, 300, 128, true, ls, le);
        check(atStart[199] == at(le - 1) && atStart[200] == at(ls), "EB-L3 a playhead at the loop start is inside it");
    }
    {  // EB-L4: at the wrap what follows the loop end fades out under the start; the downbeat is at full level.
        std::vector<float> x(kLen, 0.5f), y(kLen, -0.25f);
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources.push_back({x.data(), kLen, 1});
        s.sources.push_back({y.data(), kLen, 1});
        daw::ClipPlay cx, cy;
        cx.start = 1000; cx.length = 500; cx.source = 0;   // exactly the loop: nothing sounds across its start
        cy.start = 1500; cy.length = 5000; cy.source = 1;  // what follows the end
        s.clips = {cx, cy};
        s.prepare();
        Rig g;
        g.p.declick = true;
        g.play(1200);
        g.t.loop = true;
        g.t.loopStart = 1000;
        g.t.loopEnd = 1500;
        g.run(s, 600, 128);
        const int w = 300;  // output index of the first frame after the wrap
        bool ok = near(g.L[std::size_t(w - 1)], 0.5f, 1e-6f);
        for (int k = 0; k < daw::Player::kDeclick; ++k)
            ok = ok && near(g.L[std::size_t(w + k)], 0.5f - 0.25f * (1.0f - float(k + 1) / float(daw::Player::kDeclick)), 1e-5f);
        check(ok, "EB-L4 at the wrap the loop start plays at full level and what follows the end fades out under it");
        check(near(g.L[std::size_t(w + daw::Player::kDeclick)], 0.5f, 1e-6f), "EB-L4 after kDeclick frames only the loop is heard");
        // A clip that crosses the loop start (cut there) fades in: the old side fades out over it instead.
        std::vector<float> z(kLen, 0.5f);
        daw::Snapshot s2;
        s2.tracks.push_back({});
        s2.sources.push_back({z.data(), kLen, 1});
        daw::ClipPlay big;
        big.length = 3000; big.source = 0;
        s2.clips = {big};
        s2.prepare();
        Rig h;
        h.p.declick = true;
        h.play(1200);
        h.t.loop = true;
        h.t.loopStart = 1000;
        h.t.loopEnd = 1500;
        h.run(s2, 600, 128);
        float jump = 0.0f;
        for (std::size_t i = 200; i < h.L.size(); ++i) jump = std::max(jump, std::fabs(h.L[i] - h.L[i - 1]));
        check(jump < 1e-6f, "EB-L4 a clip that continues across the wrap stays level (no click)");
    }
    {  // EB-L5: loop off while playing goes on past the end; new bounds act at the next wrap.
        Rig g;
        g.play(900);
        g.t.loop = true;
        g.t.loopStart = 100;
        g.t.loopEnd = 1000;
        g.run(song.s, 64, 64);
        g.t.loop = false;
        g.run(song.s, 300, 128);
        bool ok = true;
        for (int k = 0; k < 364; ++k) ok = ok && g.L[std::size_t(k)] == at(900 + k);
        check(ok && g.t.position == 1264, "EB-L5 turning the loop off continues past the old end without a jump");
        Rig h;
        h.play(900);
        h.t.loop = true;
        h.t.loopStart = 100;
        h.t.loopEnd = 1000;
        h.run(song.s, 64, 64);  // at 964, the old end still ahead
        h.t.loopStart = 300;
        h.t.loopEnd = 1100;
        h.run(song.s, 400, 128);
        ok = true;
        for (int k = 0; k < 64; ++k) ok = ok && h.L[std::size_t(k)] == at(900 + k);
        for (int k = 0; k < 400; ++k) ok = ok && h.L[std::size_t(64 + k)] == at(loopFrame(964, 300, 1100, k));
        check(ok && h.L[64 + 135] == at(1099) && h.L[64 + 136] == at(300),
              "EB-L5 new loop bounds take effect at the next wrap");
    }
    {  // EB-L6: N loops give N identical copies, whatever the block size.
        const int64_t ls = 200, len = 300;
        const auto ref = clean(song.s, ls, int(5 * len), 128, true, ls, ls + len);
        bool copies = true;
        for (int n = 1; n < 5; ++n)
            for (int64_t k = 0; k < len; ++k) copies = copies && ref[std::size_t(n * len + k)] == ref[std::size_t(k)];
        check(copies && ref[0] == at(ls), "EB-L6 five passes of a loop are five identical copies");
        bool same = true;
        for (int blk : {64, 37, 1}) same = same && clean(song.s, ls, int(5 * len), blk, true, ls, ls + len) == ref;
        check(same, "EB-L6 the looped render is the same at every block size");
    }

    check(rt::allocs == 0, "EB-T1 the audio path (process, swapped) allocates nothing");
    if (failures || knownBugs) std::fprintf(stderr, "%d failed, %d known bugs\n", failures, knownBugs);
    else std::puts("transport_loop_test: all passed");
    return failures ? 1 : 0;
}
