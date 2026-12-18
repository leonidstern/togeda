#include "daw/player.h"
#include "daw/simd.h"

#include <algorithm>

#include "daw/stream.h"
#include "daw/words.h"
#include <cmath>
#include <limits>

namespace daw {

void prepareRouting(Snapshot& s);

namespace {

// A fade's gain over n frames into g (multiplied in): frame j is `first + step * j` of `length` fade frames along
// (step 1 a fade in, -1 a fade out; both within 0..length, so 32 bits hold them). The same values as
// gain = shape(x) frame by frame, with the straight fade a plain loop the compiler vectorizes and a curved
// fade's power worked out once instead of every frame.
void fadeGains(FadeShape s, float curve, int32_t first, int32_t step, int32_t length, int n, float* g) {
    float x[Player::kMaxBlock];
    for (int j = 0; j < n; ++j) x[j] = float(first + step * j) / float(length);
    if (s == FadeShape::EqualPower) {
        for (int j = 0; j < n; ++j) g[j] *= std::sin(x[j] * 1.57079633f);
    } else if (curve == 0.0f) {
        for (int j = 0; j < n; ++j) g[j] *= x[j];
    } else {
        const float power = std::exp2(-2.0f * curve);
        for (int j = 0; j < n; ++j) g[j] *= std::pow(x[j], power);
    }
}

}  // namespace

int noteEvents(const Snapshot& s, int t, int64_t pos, int frames, NoteEvent* out, int max, bool chase) DAW_NONBLOCKING {
    if ((s.notes.empty() && s.ctrls.empty()) || max <= 0) return 0;
    const int64_t end = pos + frames;
    int n = 0;
    if (!s.ctrls.empty()) {
        const auto c0 = std::lower_bound(s.ctrls.begin(), s.ctrls.end(), t, [](const CtrlPlay& c, int track) { return c.track < track; });
        auto c1 = c0;
        for (; c1 != s.ctrls.end() && c1->track == t; ++c1) {}
        if (chase && c0 != c1) {  // each controller's value at pos (key: status kind and CC number)
            int32_t last[130];
            std::fill(std::begin(last), std::end(last), -1);
            auto key = [](const CtrlPlay& c) { const int k = c.status & 0xF0; return k == 0xB0 ? c.data1 & 0x7F : k == 0xD0 ? 128 : 129; };
            for (auto c = c0; c != c1; ++c) {
                const int k = key(*c);
                if (c->frame < pos || last[k] < 0) last[k] = int32_t(c - c0);
            }
            for (int k = 0; k < 130 && n < max; ++k)
                if (last[k] >= 0) {
                    const CtrlPlay& c = c0[last[k]];
                    if (c.frame >= pos && c.frame < end) continue;  // it comes in this block anyway
                    out[n++] = {0, c.status, c.data1, c.data2, 0};
                }
        }
        auto c = std::lower_bound(c0, c1, pos, [](const CtrlPlay& x, int64_t f) { return x.frame < f; });
        for (; c != c1 && c->frame < end && n < max; ++c) out[n++] = {int32_t(c->frame - pos), c->status, c->data1, c->data2, 0};
    }
    if (s.notes.empty()) return n;
    auto it = std::lower_bound(s.notes.begin(), s.notes.end(), t, [](const NotePlay& n, int track) { return n.track < track; });
    if (s.noteEndMax.size() == s.notes.size()) {  // past the notes that all ended before this block (renderNotes)
        const auto last = std::upper_bound(it, s.notes.end(), t, [](int track, const NotePlay& n) { return track < n.track; });
        const auto e0 = s.noteEndMax.begin() + (it - s.notes.begin()), e1 = s.noteEndMax.begin() + (last - s.notes.begin());
        it = s.notes.begin() + (std::upper_bound(e0, e1, pos - 1) - s.noteEndMax.begin());
    }
    for (; it != s.notes.end() && it->track == t && it->start < end && n < max; ++it) {
        if (!it->out) continue;
        const int64_t off = it->start + it->length;
        if (off >= pos && off < end && n < max) out[n++] = {int32_t(off - pos), uint8_t(0x80), it->pitch, uint8_t(0), 0};
        if (it->start >= pos && n < max) out[n++] = {int32_t(it->start - pos), uint8_t(0x90), it->pitch, std::max<uint8_t>(1, it->velocity), 0};
        // A jump chases the notes sounding there too (Leo 2026-11-29, as Live, Logic and Pro Tools): a pad that
        // started a bar earlier plays from the middle instead of waiting for its next hit.
        else if (chase && off > pos && n < max) out[n++] = {0, uint8_t(0x90), it->pitch, std::max<uint8_t>(1, it->velocity), 0};
    }
    // In time order; at one frame offs, then controllers, then ons, so a repeated note sounds again and a note
    // starts with its bend and controllers already set.
    auto rank = [](uint8_t st) { const int k = st & 0xF0; return k == 0x80 ? 0 : k == 0x90 ? 2 : 1; };
    // An insertion sort: stable, nearly sorted already, and std::stable_sort asks for a buffer (no allocating
    // on the audio thread).
    const auto before = [&](const NoteEvent& a, const NoteEvent& b) {
        return a.frame != b.frame ? a.frame < b.frame : rank(a.status) < rank(b.status);
    };
    for (int i = 1; i < n; ++i) {
        const NoteEvent e = out[i];
        int j = i;
        for (; j > 0 && before(e, out[j - 1]); --j) out[j] = out[j - 1];
        out[j] = e;
    }
    return n;
}


void soundingPitches(const Snapshot& s, int t, int64_t pos, uint64_t bits[2]) DAW_NONBLOCKING {
    bits[0] = bits[1] = 0;
    if (s.notes.empty()) return;
    auto it = std::lower_bound(s.notes.begin(), s.notes.end(), t, [](const NotePlay& n, int track) { return n.track < track; });
    if (s.noteEndMax.size() == s.notes.size()) {
        const auto last = std::upper_bound(it, s.notes.end(), t, [](int track, const NotePlay& n) { return track < n.track; });
        const auto e0 = s.noteEndMax.begin() + (it - s.notes.begin()), e1 = s.noteEndMax.begin() + (last - s.notes.begin());
        it = s.notes.begin() + (std::upper_bound(e0, e1, pos - 1) - s.noteEndMax.begin());
    }
    for (; it != s.notes.end() && it->track == t && it->start < pos; ++it)
        if (it->out && it->start + it->length >= pos) bits[it->pitch >> 6 & 1] |= uint64_t(1) << (it->pitch & 63);
}

int coveringNotes(const Snapshot& s, int t, int64_t pos, const uint64_t skip[2], NoteEvent* out, int max, uint64_t* bits) DAW_NONBLOCKING {
    uint64_t seen[2] = {skip[0], skip[1]}, got[2] = {0, 0};
    int n = 0;
    if (!s.notes.empty()) {
        auto it = std::lower_bound(s.notes.begin(), s.notes.end(), t, [](const NotePlay& x, int track) { return x.track < track; });
        if (s.noteEndMax.size() == s.notes.size()) {
            const auto last = std::upper_bound(it, s.notes.end(), t, [](int track, const NotePlay& x) { return track < x.track; });
            const auto e0 = s.noteEndMax.begin() + (it - s.notes.begin()), e1 = s.noteEndMax.begin() + (last - s.notes.begin());
            it = s.notes.begin() + (std::upper_bound(e0, e1, pos) - s.noteEndMax.begin());
        }
        for (; it != s.notes.end() && it->track == t && it->start < pos; ++it) {
            if (!it->out || it->start + it->length <= pos) continue;
            const int p = it->pitch & 0x7F;
            const uint64_t bit = uint64_t(1) << (p & 63);
            got[p >> 6] |= bit;
            if (seen[p >> 6] & bit) continue;
            seen[p >> 6] |= bit;
            if (n < max) out[n++] = {0, uint8_t(0x90), uint8_t(p), std::max<uint8_t>(1, it->velocity), 0};
        }
    }
    if (bits) bits[0] = got[0], bits[1] = got[1];
    return n;
}

float GainEnv::dbAt(int64_t f) const {
    if (at.empty()) return 0.0f;
    const auto it = std::upper_bound(at.begin(), at.end(), f);
    if (it == at.begin()) return db.front();
    if (it == at.end()) return db.back();
    const std::size_t i = std::size_t(it - at.begin());
    const double u = double(f - at[i - 1]) / double(at[i] - at[i - 1]);
    return float(db[i - 1] + (db[i] - db[i - 1]) * u);
}

float AutoLane::valueAt(int64_t f) const {
    if (at.empty()) return 0.0f;
    const auto it = std::upper_bound(at.begin(), at.end(), f);
    if (it == at.begin()) return v.front();
    if (it == at.end()) return v.back();
    const std::size_t i = std::size_t(it - at.begin());
    const double u = double(f - at[i - 1]) / double(at[i] - at[i - 1]);
    return float(v[i - 1] + (v[i] - v[i - 1]) * u);
}

float faderGain(float pos) {
    if (pos <= 0.001f) return 0.0f;
    const float db = pos >= 0.8f ? (pos - 0.8f) / 0.2f * 6.0f : (pos / 0.8f - 1.0f) * 60.0f;
    return std::pow(10.0f, db / 20.0f);
}

void Snapshot::prepare() {
    std::sort(clips.begin(), clips.end(), [](const ClipPlay& a, const ClipPlay& b) {
        if (a.track != b.track) return a.track < b.track;
        if (a.start != b.start) return a.start < b.start;
        return a.order > b.order;
    });
    // Seamless neighbours: same source and channel, the next clip starts where
    // this one ends, and its source offset continues. No fade on that edge.
    for (std::size_t i = 0; i < clips.size(); ++i) {
        ClipPlay& a = clips[i];
        const int64_t end = a.start + a.length;
        for (std::size_t j = i + 1; j < clips.size(); ++j) {
            ClipPlay& b = clips[j];
            if (b.track != a.track || b.start > end) break;
            if (b.start == end && b.source == a.source && b.channel == a.channel &&
                b.offset == a.offset + a.length && b.gain == a.gain && b.env == a.env) {
                a.fadeOut = 0;
                b.fadeIn = 0;
            }
        }
    }
    // Render order: per track, top clip first (CD-28).
    std::stable_sort(clips.begin(), clips.end(), [](const ClipPlay& a, const ClipPlay& b) {
        if (a.track != b.track) return a.track < b.track;
        return a.order > b.order;
    });
    std::sort(notes.begin(), notes.end(), [](const NotePlay& a, const NotePlay& b) {
        return a.track != b.track ? a.track < b.track : a.start < b.start;
    });
    std::stable_sort(ctrls.begin(), ctrls.end(), [](const CtrlPlay& a, const CtrlPlay& b) {
        return a.track != b.track ? a.track < b.track : a.frame < b.frame;
    });
    // The clips by time (renderClips).
    clipFirst.resize(tracks.size() + 1);
    for (std::size_t t = 0; t <= tracks.size(); ++t)
        clipFirst[t] = uint32_t(std::lower_bound(clips.begin(), clips.end(), int(t), [](const ClipPlay& c, int track) { return c.track < track; }) - clips.begin());
    clipByStart.resize(clips.size());
    for (std::size_t k = 0; k < clips.size(); ++k) clipByStart[k] = uint32_t(k);
    std::stable_sort(clipByStart.begin(), clipByStart.end(), [&](uint32_t a, uint32_t b) {
        return clips[a].track != clips[b].track ? clips[a].track < clips[b].track : clips[a].start < clips[b].start;
    });
    clipStart.resize(clips.size());
    clipEndMax.resize(clips.size());
    for (std::size_t k = 0; k < clips.size(); ++k) {
        const ClipPlay& c = clips[clipByStart[k]];
        const int64_t end = c.start + c.length;
        clipStart[k] = c.start;
        clipEndMax[k] = k > 0 && clips[clipByStart[k - 1]].track == c.track ? std::max(clipEndMax[k - 1], end) : end;
    }
    noteEndMax.resize(notes.size());
    for (std::size_t k = 0; k < notes.size(); ++k) {
        const int64_t end = notes[k].start + notes[k].length;
        noteEndMax[k] = k > 0 && notes[k - 1].track == notes[k].track ? std::max(noteEndMax[k - 1], end) : end;
    }
    prepareRouting(*this);
}

namespace {

std::atomic<uint32_t> gDiskMisses{0};

// `m` frames of a streamed file from source frame f into l/r, a page at a
// time: a page that isn't in yet plays silent and counts as a miss. With
// fades (playback), the frames before a page that isn't in fade out and the
// frames where audio comes back fade in (kPageFade).
void readPages(const Source& src, int64_t f, int m, int channel, float* l, float* r, bool fades) {
    const int st = src.channels >= 2 ? 2 : 1;  // floats per frame in a page
    const bool pick = channel >= 0 && channel < src.channels;
    int64_t* marks = fades ? src.fades : nullptr;
    uint32_t missed = 0;
    for (int j = 0; j < m;) {
        const int64_t at = f + j;
        const int64_t page = at >> kPageShift;
        const int in = int(at & (kPageFrames - 1));
        const int run = std::min(m - j, kPageFrames - in);
        const uint32_t slot = loadAcquire(&src.pages[page]);
        float* la = l + j;
        float* ra = r + j;
        if (!slot) {
            std::fill(la, la + run, 0.0f);
            std::fill(ra, ra + run, 0.0f);
            missed += uint32_t(run);
            // Audio comes back after this, faded in.
            if (marks) storeRelaxed(&marks[1], int64_t(at + run));
            j += run;
            continue;
        }
        const float* d = src.pool + std::size_t(slot - 1) * kPageFrames * kPageChannels + std::size_t(in) * st;
        if (st == 1) {
            for (int k = 0; k < run; ++k) la[k] = ra[k] = d[k];
        } else if (pick) {
            for (int k = 0; k < run; ++k) la[k] = ra[k] = d[2 * k + channel];
        } else {
            for (int k = 0; k < run; ++k) { la[k] = d[2 * k]; ra[k] = d[2 * k + 1]; }
        }
        if (marks) {
            // Where this run reaches the last kPageFade frames of its page,
            // decide whether the clip fades out there: only when the next page
            // isn't in. A run that starts inside them goes on with what was
            // decided (a page that lands mid-fade can't step the level).
            const int64_t end = (page + 1) << kPageShift;
            const int64_t from = end - kPageFade;
            if (end < src.frames && at <= from && at + run > from) {
                if (!loadAcquire(&src.pages[page + 1])) {
                    storeRelaxed(&marks[0], int64_t(end));
                    storeRelaxed(&marks[1], int64_t(end));
                } else {
                    if (loadRelaxed(&marks[0]) == end) storeRelaxed(&marks[0], int64_t(INT64_MIN));
                    if (loadRelaxed(&marks[1]) == end) storeRelaxed(&marks[1], int64_t(INT64_MIN));
                }
            }
            const int64_t out = loadRelaxed(&marks[0]);
            if (out != INT64_MIN && out > at && out - kPageFade < at + run) {
                const int k0 = int(std::max<int64_t>(0, out - kPageFade - at)), k1 = int(std::min<int64_t>(run, out - at));
                for (int k = k0; k < k1; ++k) {
                    const float g = float(out - (at + k)) / float(kPageFade + 1);
                    la[k] *= g;
                    ra[k] *= g;
                }
            }
            const int64_t back = loadRelaxed(&marks[1]);
            if (back != INT64_MIN && back < at + run && back + kPageFade > at) {
                const int k0 = int(std::max<int64_t>(0, back - at)), k1 = int(std::min<int64_t>(run, back + kPageFade - at));
                for (int k = k0; k < k1; ++k) {
                    const float g = float(at + k - back + 1) / float(kPageFade + 1);
                    la[k] *= g;
                    ra[k] *= g;
                }
                if (back + kPageFade <= at + run) storeRelaxed(&marks[1], int64_t(INT64_MIN));  // faded in
            }
        }
        j += run;
    }
    if (missed) gDiskMisses.fetch_add(missed, std::memory_order_relaxed);
}

// The test tone of track t's MIDI notes heard in this block, added to tl/tr.
void renderNotes(const Snapshot& s, int t, int64_t pos, int frames, float* tl, float* tr) {
    if (s.notes.empty()) return;
    constexpr int64_t kIn = 144, kOut = 480;  // 3 ms, 10 ms at 48 kHz
    const int64_t blockEnd = pos + frames;
    auto it = std::lower_bound(s.notes.begin(), s.notes.end(), t,
                               [](const NotePlay& n, int track) { return n.track < track; });
    // Past the notes that all ended before this block (their latest end only grows along the track): a walk from
    // the track's first note each block made 32,000 notes bounce in 4.25 s, 0.63 s with this (speed rec 5, 2026-11-28).
    if (s.noteEndMax.size() == s.notes.size()) {
        const auto last = std::upper_bound(it, s.notes.end(), t, [](int track, const NotePlay& n) { return track < n.track; });
        const auto e0 = s.noteEndMax.begin() + (it - s.notes.begin()), e1 = s.noteEndMax.begin() + (last - s.notes.begin());
        it = s.notes.begin() + (std::upper_bound(e0, e1, pos) - s.noteEndMax.begin());
    }
    for (; it != s.notes.end() && it->track == t && it->start < blockEnd; ++it) {
        const NotePlay& n = *it;
        if (n.out) continue;  // the track's instrument plays it (noteEvents)
        const int64_t lo = std::max(pos, n.start), hi = std::min(blockEnd, n.start + n.length);
        if (lo >= hi) continue;
        const int64_t in = std::min(kIn, n.length / 2), out = std::min(kOut, n.length / 2);
        for (int64_t f = lo; f < hi; ++f) {
            const int64_t k = f - n.start, rem = n.length - k;
            float g = n.gain;
            if (k < in) g *= float(k) / float(in);
            if (rem < out) g *= float(rem) / float(out);
            const double ph = std::fmod(n.inc * double(k), 1.0) * 6.283185307179586;
            const float v = g * (float(std::sin(ph)) + 0.25f * float(std::sin(2.0 * ph)));
            tl[f - pos] += v;
            tr[f - pos] += v;
        }
    }
}

// Clips of track t into tl/tr.
//
// Each clip works in passes over its frames in the block, each a straight
// loop the compiler can vectorize (Wasm SIMD, -msimd128): its gain per frame
// (fades and the gain line only where they are), which frames it is heard at
// (clips above hide it), its samples, then one multiply-add. The per-sample
// version branched on all of these for every frame (Ardour comparison
// 2026-10-29: 5.5x a plain mix loop).
void renderClips(const Snapshot& s, int t, int64_t pos, int frames, float* tl, float* tr) DAW_NONBLOCKING {
    constexpr int N = Player::kMaxBlock;
    uint8_t covered[N];  // 1: a clip above hides this frame
    uint8_t crossed[N];  // crossfade edges heard at this frame so far
    std::fill(tl, tl + frames, 0.0f);
    std::fill(tr, tr + frames, 0.0f);
    std::fill(covered, covered + frames, uint8_t(0));
    std::fill(crossed, crossed + frames, uint8_t(0));
    int open = frames;  // frames no clip hides yet
    const int64_t blockEnd = pos + frames;
    // The clips that play in this block, top first (their order in s.clips): from the index by time (Snapshot
    // clipFirst and on), else, when prepare() hasn't made it or more than kHits play here, every clip of the track.
    constexpr int kHits = 64;
    uint32_t hits[kHits];
    int nHits = -1;
    std::size_t c0 = 0, c1 = 0;
    if (t >= 0 && std::size_t(t) + 1 < s.clipFirst.size() && s.clipByStart.size() == s.clips.size()) {
        c0 = s.clipFirst[std::size_t(t)], c1 = s.clipFirst[std::size_t(t) + 1];
        const int64_t* st = s.clipStart.data();
        const int64_t* em = s.clipEndMax.data();
        const std::size_t b = std::size_t(std::lower_bound(st + c0, st + c1, blockEnd) - st);  // starts before the block ends
        std::size_t a = std::size_t(std::upper_bound(em + c0, em + b, pos) - em);  // a clip up to here ends after the block starts
        nHits = 0;
        for (; a < b; ++a) {
            const uint32_t k = s.clipByStart[a];
            if (s.clips[k].start + s.clips[k].length <= pos) continue;
            if (nHits == kHits) { nHits = -1; break; }
            int j = nHits++;
            for (; j > 0 && hits[j - 1] > k; --j) hits[j] = hits[j - 1];
            hits[j] = k;
        }
    } else {
        c0 = std::size_t(std::lower_bound(s.clips.begin(), s.clips.end(), t, [](const ClipPlay& c, int track) { return c.track < track; }) - s.clips.begin());
        for (c1 = c0; c1 < s.clips.size() && s.clips[c1].track == t; ++c1) {}
    }
    for (std::size_t k = 0; open > 0; ++k) {
        if (k >= (nHits >= 0 ? std::size_t(nHits) : c1 - c0)) break;
        const ClipPlay& c = s.clips[nHits >= 0 ? hits[k] : c0 + k];
        const int64_t lo = std::max(pos, c.start);
        const int64_t hi = std::min(blockEnd, c.start + c.length);
        if (lo >= hi) continue;
        const int i0 = int(lo - pos), n = int(hi - lo);
        const int64_t k0 = lo - c.start;  // clip frame of lo
        // Gain per frame: its fades where they are, the clip's gain, the gain
        // line (in this order, so it adds up exactly as frame by frame did).
        float g[N];
        std::fill(g, g + n, 1.0f);
        if (c.fadeIn > 0 && k0 < c.fadeIn) {
            const int m = int(std::min<int64_t>(n, c.fadeIn - k0));
            fadeGains(c.inShape, c.inCurve, int32_t(k0), 1, c.fadeIn, m, g);
        }
        if (c.fadeOut > 0) {
            // rem = length - k, 1 at the last frame; the fade is where rem <= fadeOut.
            const int j0 = int(std::max<int64_t>(0, c.length - c.fadeOut - k0));
            if (j0 < n) fadeGains(c.outShape, c.outCurve, int32_t(c.length - (k0 + j0) - 1), -1, c.fadeOut, n - j0, g + j0);
        }
        for (int j = 0; j < n; ++j) g[j] = c.gain * g[j];
        if (c.env >= 0 && std::size_t(c.env) < s.envs.size()) {
            // A gain line is looked up once per straight piece in the block and
            // stepped by a constant ratio within it (straight in dB is geometric
            // in gain): a lookup and exp2 per sample made such clips cost 2.3x.
            const GainEnv& env = s.envs[std::size_t(c.env)];
            constexpr float kDbToLog2 = 0.16609640474f;  // log2(10) / 20
            for (int64_t f = lo; f < hi;) {
                const auto it = std::upper_bound(env.at.begin(), env.at.end(), f);
                const int64_t until = it == env.at.end() ? hi : std::min(hi, *it);
                const float d0 = env.dbAt(f);
                float eg = std::exp2(d0 * kDbToLog2);
                const float er = until > f + 1 ? std::exp2((env.dbAt(until) - d0) * kDbToLog2 / float(until - f)) : 1.0f;
                for (; f < until; ++f) { g[f - lo] *= eg; eg *= er; }
            }
        }
        // Where it's heard. A clip without audio still hides what is under
        // it. A crossfade edge lets its partner through, the other side of
        // the same crossfade, and nothing below the two of them.
        const bool edges = (c.xfadeIn && k0 < c.fadeIn) || (c.xfadeOut && c.length - (k0 + n - 1) <= c.fadeOut);
        if (open < frames)  // something above it in this block
            for (int j = 0; j < n; ++j) if (covered[i0 + j]) g[j] = 0.0f;
        if (!edges) {
            // No crossfade edge in this block (nearly every clip, every block): it hides all its frames, counted
            // and set in two straight passes instead of a branch a frame.
            int were = 0;
            if (open < frames)
                for (int j = 0; j < n; ++j) were += covered[i0 + j];
            std::fill(covered + i0, covered + i0 + n, uint8_t(1));
            open -= n - were;
        } else {
            for (int j = 0; j < n; ++j) {
                const int i = i0 + j;
                if (covered[i]) continue;
                const int64_t k = k0 + j;
                if (!((c.xfadeIn && k < c.fadeIn) || (c.xfadeOut && c.length - k <= c.fadeOut)) || ++crossed[i] == 2) {
                    covered[i] = 1;
                    --open;
                }
            }
        }
        // Its samples.
        float l[N], r[N];
        const Source* src = c.source >= 0 && c.source < int(s.sources.size()) ? &s.sources[std::size_t(c.source)] : nullptr;
        const int64_t sf0 = c.offset + k0;
        int a = 0, b = 0;  // frames [a, b) have source samples
        if (src && src->playable()) {
            a = int(std::clamp<int64_t>(-sf0, 0, n));
            b = int(std::clamp<int64_t>(src->frames - sf0, a, n));
        }
        std::fill(l, l + a, 0.0f);
        std::fill(r, r + a, 0.0f);
        if (b > a && src->pages) {
            readPages(*src, sf0 + a, b - a, c.channel, l + a, r + a, s.pageFades);
        } else if (b > a) {
            const float* d = src->data + sf0 + a;  // frame a
            const int m = b - a;
            float* la = l + a;
            float* ra = r + a;
            if (c.channel >= 0 && c.channel < src->channels) {
                const float* dc = d + c.channel * src->frames;
                for (int j = 0; j < m; ++j) la[j] = ra[j] = dc[j];
            } else if (src->channels == 1) {
                for (int j = 0; j < m; ++j) la[j] = ra[j] = d[j];
            } else {
                const float* dr = d + src->frames;
                for (int j = 0; j < m; ++j) { la[j] = d[j]; ra[j] = dr[j]; }
            }
        }
        std::fill(l + b, l + n, 0.0f);
        std::fill(r + b, r + n, 0.0f);
        // A live warp stream where it has audio, faded in from the source
        // over its first frames (daw/stream.h).
        if (c.stream >= 0 && s.streams) {
            float sl[N], sr[N];
            int sFirst = 0, sCount = 0;
            int64_t fadeFrom = 0;
            const int64_t r0 = c.streamAt + k0;
            sCount = s.streams->fetch(c.stream, r0, n, sl, sr, sFirst, fadeFrom);
            for (int j = sFirst; j < sFirst + sCount; ++j) {
                const int64_t into = r0 + j - fadeFrom;
                const float x = into >= WarpStreams::kFade ? 1.0f : float(std::max<int64_t>(into, 0)) / WarpStreams::kFade;
                l[j] += (sl[j] - l[j]) * x;
                r[j] += (sr[j] - r[j]) * x;
            }
        }
        float* L = tl + i0;
        float* R = tr + i0;
        for (int j = 0; j < n; ++j) {
            L[j] += l[j] * g[j];
            R[j] += r[j] * g[j];
        }
    }
    renderNotes(s, t, pos, frames, tl, tr);
}

}  // namespace

uint32_t Player::takeDiskMisses() { return gDiskMisses.exchange(0, std::memory_order_relaxed); }

void Player::renderDry(const Snapshot& s, int track, int64_t pos, float* outL, float* outR, int frames) DAW_NONBLOCKING {
    frames = std::clamp(frames, 0, kMaxBlock);
    renderClips(s, track, pos, frames, outL, outR);
}

namespace {

// What each track's gates are, given the solo state (see daw/player.h).
bool anySolo(const Snapshot& s) { return s.soloTracks || s.soloReturns; }
bool onPath(const Snapshot& s, int t) { return std::size_t(t) < s.soloPath.size() && s.soloPath[std::size_t(t)]; }
// An audio track's own output reaches the master or the track it plays into.
bool directOn(const Snapshot& s, int t) {
    const bool feeder = std::size_t(t) < s.soloFeed.size() && s.soloFeed[std::size_t(t)];
    return !s.tracks[std::size_t(t)].mute && (!anySolo(s) || onPath(s, t) || feeder);
}
// An audio track's sends feed the returns.
bool sendsOn(const Snapshot& s, int t) {
    return !s.tracks[std::size_t(t)].mute && (!s.soloTracks || onPath(s, t));
}
// A return reaches the master.
bool returnOn(const Snapshot& s, int t) {
    return !s.tracks[std::size_t(t)].mute && (!s.soloReturns || onPath(s, t));
}

bool isReturn(const TrackPlay& t) { return t.ret >= 0; }

const AutoLane* laneOf(const Snapshot& s, int i) {
    return i >= 0 && std::size_t(i) < s.lanes.size() && !s.lanes[std::size_t(i)].at.empty() ? &s.lanes[std::size_t(i)] : nullptr;
}

// Balance law: unity on both sides at centre.
void balance(float gain, float pan, float& gl, float& gr) {
    pan = std::clamp(pan, -1.0f, 1.0f);
    gl = gain * (pan > 0.0f ? 1.0f - pan : 1.0f);
    gr = gain * (pan < 0.0f ? 1.0f + pan : 1.0f);
}

// A track's fader and pan for one block: gain at frame i is l + dl * i.
// Automation is read at the block's ends and ramps between (2.7 ms).
struct Gains {
    float l = 1.0f, r = 1.0f, dl = 0.0f, dr = 0.0f;
    float left(int i) const { return l + dl * float(i); }
    float right(int i) const { return r + dr * float(i); }
};
// A live drag's value for track ti over this snapshot, or `v`.
float liveOr(const Snapshot& s, const LiveControls* lv, const std::atomic<float>& x, int ti, float v) {
    if (!lv || ti < 0 || lv->seq[ti].load(std::memory_order_acquire) != s.seq) return v;
    const float o = x.load(std::memory_order_relaxed);
    return std::isnan(o) ? v : o;
}

Gains trackGains(const Snapshot& s, const TrackPlay& t, int64_t pos, int frames, int ti = -1,
                 const LiveControls* lv = nullptr) {
    Gains g;
    const AutoLane* vol = laneOf(s, t.volLane);
    const AutoLane* pan = laneOf(s, t.panLane);
    const AutoLane* vca = laneOf(s, t.vcaLane);
    const float gain = lv && ti >= 0 ? liveOr(s, lv, lv->gain[ti], ti, t.gain) : t.gain;
    const float pn = lv && ti >= 0 ? liveOr(s, lv, lv->pan[ti], ti, t.pan) : t.pan;
    auto at = [&](int64_t f, float& l, float& r) {
        balance((vol ? faderGain(vol->valueAt(f)) : gain) * (vca ? faderGain(vca->valueAt(f)) : t.vca),
                pan ? pan->valueAt(f) : pn, l, r);
    };
    at(pos, g.l, g.r);
    if ((vol || pan || vca) && frames > 0) {
        float l1, r1;
        at(pos + frames, l1, r1);
        g.dl = (l1 - g.l) / float(frames);
        g.dr = (r1 - g.r) / float(frames);
    }
    return g;
}

// Adds track t's send to return r: pre-fader from tl/tr, post-fader with g.
// The level ramps from lvl by dl a frame (smoothed playback), else is flat.
void addSend(const TrackPlay& t, int r, const float* tl, const float* tr, const Gains& g, int frames,
             float* busL, float* busR, float lvl, float dl = 0.0f) {
    if (!(lvl > 0.0f) && !(dl > 0.0f) && !(lvl + dl * float(frames) > 0.0f)) return;
    for (int i = 0; i < frames; ++i) {
        const float v = lvl + dl * float(i);
        busL[i] += tl[i] * (t.sendPre[r] ? v : v * g.left(i));
        busR[i] += tr[i] * (t.sendPre[r] ? v : v * g.right(i));
    }
}

// Smoothing: a static value (or one dragged live) is approached with a 5 ms
// time constant; automation is followed as written. Gates (mute, solo) fade
// linearly over kGate frames.
constexpr float kSmoothFrames = 240.0f;  // 5 ms at 48 kHz
constexpr float kGate = 256.0f;          // 5.3 ms
float approach(float cur, float want, float alpha) {
    const float d = want - cur;
    return std::fabs(d) < 1e-5f ? want : cur + d * alpha;
}
float gateTo(float cur, float want, int frames) {
    const float step = float(frames) / kGate;
    return want > cur ? std::min(want, cur + step) : std::max(want, cur - step);
}
// Turns the block's target gains into a ramp from what was heard (sm).
void smoothGains(Gains& g, TrackSmooth& sm, bool automated, float alpha, int frames) {
    const float l1 = g.l + g.dl * float(frames), r1 = g.r + g.dr * float(frames);
    if (!sm.set) { sm.l = g.l; sm.r = g.r; }
    const float el = automated ? l1 : approach(sm.l, g.l, alpha);
    const float er = automated ? r1 : approach(sm.r, g.r, alpha);
    g.l = sm.l;
    g.r = sm.r;
    g.dl = (el - sm.l) / float(frames);
    g.dr = (er - sm.r) / float(frames);
    sm.l = el;
    sm.r = er;
}

void set(TrackSet& set, int t) { set[std::size_t(t) / 64] |= uint64_t(1) << (t % 64); }

const float kSilence[Player::kMaxBlock] = {};

// The larger of |l[i]| and |r[i]| over the block, with `peak` (simd.h: NEON on a Mac, NaNs passed over as before).
float peakOf(float peak, const float* l, const float* r, int n) { return simd::peakStereo(peak, l, r, std::size_t(n)); }

// A track's output after fader and pan (l, r) into outL/outR through its gate (g0 rising by dg a frame). Returns
// the peak of what it added, with `peak`. Straight passes the compiler vectorizes; the same sums as frame by frame.
float addGated(const float* l, const float* r, float g0, float dg, int frames, float* outL, float* outR, float peak) {
    float a[Player::kMaxBlock], b[Player::kMaxBlock];
    for (int i = 0; i < frames; ++i) {
        const float k = g0 + dg * float(i);
        a[i] = l[i] * k;
        b[i] = r[i] * k;
    }
    for (int i = 0; i < frames; ++i) {
        outL[i] += a[i];
        outR[i] += b[i];
    }
    return peakOf(peak, a, b, frames);
}

}  // namespace

// Routing (Audio To, sends): drops routes that are out of range, start at a
// return, or close a loop with the routes kept so far, in track order; then
// orders tracks so each renders before every track it feeds.
void prepareRouting(Snapshot& s) {
    static_assert(Player::kMaxBlock == 128, "RouteBuffers holds 128-frame blocks");
    const int n = std::min(int(s.tracks.size()), kMaxTracks);
    for (int& r : s.retTrack) r = -1;
    s.soloTracks = s.soloReturns = false;
    for (int t = 0; t < n; ++t) {
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        if (tp.ret >= 0 && tp.ret < kMaxReturns && s.retTrack[tp.ret] < 0) s.retTrack[tp.ret] = t;
        if (tp.solo) (tp.ret >= 0 ? s.soloReturns : s.soloTracks) = true;
    }
    s.anyCue = false;
    for (int t = 0; t < n; ++t) s.anyCue = s.anyCue || s.tracks[std::size_t(t)].cue || s.tracks[std::size_t(t)].cueOnly;
    std::vector<int> want(std::size_t(n), -1);
    for (int t = 0; t < n; ++t) {
        TrackPlay& tp = s.tracks[std::size_t(t)];
        if (tp.ret < 0 && tp.out >= 0 && tp.out < n && tp.out != t) want[std::size_t(t)] = tp.out;
        tp.out = -1;
    }
    for (std::size_t t = n; t < s.tracks.size(); ++t) s.tracks[t].out = -1;
    for (int t = 0; t < n; ++t) {
        const int o = want[std::size_t(t)];
        bool loop = false;
        for (int x = o, k = 0; x >= 0 && k <= n; x = s.tracks[std::size_t(x)].out, ++k)
            if (x == t) loop = true;
        if (o >= 0 && !loop) s.tracks[std::size_t(t)].out = o;
    }

    // Edges: Audio To, and sends into existing returns.
    std::vector<std::vector<int>> to(static_cast<std::size_t>(n));
    std::vector<int> indegree(std::size_t(n), 0);
    s.receives.assign(std::size_t(n), 0);
    s.liveRecv.assign(std::size_t(n), 0);
    // Sends at zero in this snapshot can still be raised by a live drag, or
    // be fading out after a snapshot took them to zero: such a send is no
    // edge of the graph (upstream, receives) but must still render before its
    // return and reach its buffer, so the return can take it (liveOrder).
    std::vector<std::vector<int>> liveOrder(static_cast<std::size_t>(n));
    for (int t = 0; t < n; ++t) {
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        auto edge = [&](int d) {
            to[std::size_t(t)].push_back(d);
            ++indegree[std::size_t(d)];
            s.receives[std::size_t(d)] = 1;
        };
        if (tp.out >= 0) edge(tp.out);
        if (tp.ret < 0)
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                if (rt < 0 || rt == tp.out) continue;
                if (tp.send[r] > 0.0f) {
                    edge(rt);
                } else {
                    liveOrder[std::size_t(t)].push_back(rt);
                    ++indegree[std::size_t(rt)];
                    s.liveRecv[std::size_t(rt)] = 1;
                }
            }
    }
    // Lowest index first among the tracks that are ready, so plain projects
    // keep track order.
    s.order.clear();
    std::vector<uint8_t> done(std::size_t(n), 0);
    for (int k = 0; k < n; ++k) {
        int next = -1;
        for (int t = 0; t < n && next < 0; ++t)
            if (!done[std::size_t(t)] && indegree[std::size_t(t)] == 0) next = t;
        if (next < 0) break;  // cannot happen: routes are loop-free and sends end at returns
        done[std::size_t(next)] = 1;
        s.order.push_back(next);
        for (int d : to[std::size_t(next)]) --indegree[std::size_t(d)];
        for (int d : liveOrder[std::size_t(next)]) --indegree[std::size_t(d)];
    }
    s.upstream.assign(std::size_t(n), TrackSet{});
    for (int t : s.order)
        for (int d : to[std::size_t(t)]) {
            TrackSet& u = s.upstream[std::size_t(d)];
            for (std::size_t w = 0; w < u.size(); ++w) u[w] |= s.upstream[std::size_t(t)][w];
            set(u, t);
        }
    s.liveUpstream = s.upstream;
    for (int t : s.order)
        for (const auto* edges : {&to[std::size_t(t)], &liveOrder[std::size_t(t)]})
            for (int d : *edges) {
                TrackSet& u = s.liveUpstream[std::size_t(d)];
                for (std::size_t w = 0; w < u.size(); ++w) u[w] |= s.liveUpstream[std::size_t(t)][w];
                set(u, t);
            }

    // Solo paths: a soloed track, the tracks it plays into, and the tracks that play into it.
    s.soloPath.assign(std::size_t(n), 0);
    for (int t = 0; t < n; ++t) {
        if (!s.tracks[std::size_t(t)].solo) continue;
        s.soloPath[std::size_t(t)] = 1;
        for (int x = s.tracks[std::size_t(t)].out; x >= 0; x = s.tracks[std::size_t(x)].out) s.soloPath[std::size_t(x)] = 1;
        for (int u = 0; u < n; ++u)
            for (int x = s.tracks[std::size_t(u)].out; x >= 0; x = s.tracks[std::size_t(x)].out)
                if (x == t) s.soloPath[std::size_t(u)] = 1;
    }

    // A soloed return keeps its sends, and so what plays (Audio To) into the
    // tracks that send to it: those routes are internal, the senders' own
    // outputs to Main stay closed (they are not on the path).
    s.soloFeed.assign(std::size_t(n), 0);
    if (s.soloReturns) {
        std::vector<uint8_t> sender(std::size_t(n), 0);
        for (int t = 0; t < n; ++t) {
            const TrackPlay& tp = s.tracks[std::size_t(t)];
            if (tp.ret >= 0) continue;
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                if (rt >= 0 && rt != tp.out && tp.send[r] > 0.0f && s.tracks[std::size_t(rt)].solo) sender[std::size_t(t)] = 1;
            }
        }
        for (int u = 0; u < n; ++u)
            for (int x = s.tracks[std::size_t(u)].out; x >= 0; x = s.tracks[std::size_t(x)].out)
                if (sender[std::size_t(x)]) {
                    s.soloFeed[std::size_t(u)] = 1;
                    break;
                }
    }
}

void Player::route(const Snapshot& s, int64_t pos, int frames, const float* const* ext, int extOffset,
                   int target, RouteBuffers& rb, float* outL, float* outR, float* trackPeaks, int tap,
                   float* tapL, float* tapR, TrackSmooth* sm, const LiveControls* lv, float* cueL,
                   float* cueR) DAW_NONBLOCKING {
    const bool mix = target < 0;
    // Cue (pre-listen): a cued track's audio before its fader, whatever its mute, solo or fader say.
    const bool cueing = mix && cueL && cueR && s.anyCue;
    auto cued = [&](const TrackPlay& tp) { return cueing && (tp.cue || tp.cueOnly); };
    auto addCue = [&](const float* l, const float* r) {
        for (int i = 0; i < frames; ++i) {
            cueL[i] += l[i];
            cueR[i] += r[i];
        }
    };
    const float alpha = 1.0f - std::exp(-float(frames) / kSmoothFrames);
    const int n = std::min(int(s.tracks.size()), int(s.receives.size()));  // 0 before prepare()
    // With smoothing or live drags, a send at zero in the snapshot can still be heard (dragged up, or fading out):
    // its track feeds a return's input too (renderInput for the return's plug-ins).
    const bool liveSends = sm || lv;
    auto wanted = [&](int t) { return mix || t == target || (liveSends ? s.feedsLive(t, target) : s.feeds(t, target)); };
    // Tracks with a buffer to play into: receivers, and returns a live send could reach.
    auto buffered = [&](int t) {
        return s.receives[std::size_t(t)] || (std::size_t(t) < s.liveRecv.size() && s.liveRecv[std::size_t(t)]);
    };
    for (int t = 0; t < n; ++t)
        if (buffered(t) && wanted(t)) {
            std::fill(rb.left(t), rb.left(t) + frames, 0.0f);
            std::fill(rb.right(t), rb.right(t) + frames, 0.0f);
        }
    float tl[kMaxBlock];
    float tr[kMaxBlock];
    for (const int t : s.order) {
        if (t == target) break;  // everything that feeds it comes first
        if (t >= n || !wanted(t)) continue;
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        const float* e = ext ? ext[t] : nullptr;
        const bool isTap = mix && t == tap && tapL;
        // Unsmoothed and silent (muted or off the solo path): nothing below writes state, skip the gains.
        // A track heard only on the cue (cueOnly while there is a cue) has no Main and no sends.
        const bool away = cueing && tp.cueOnly;
        if (!sm && !isTap && !cued(tp) && (away || (isReturn(tp) ? !(mix && returnOn(s, t)) : !(directOn(s, t) || sendsOn(s, t))))) continue;
        Gains g = trackGains(s, tp, pos, frames, t, lv);
        TrackSmooth* ts = sm ? &sm[t] : nullptr;
        if (ts) smoothGains(g, *ts, laneOf(s, tp.volLane) || laneOf(s, tp.panLane) || laneOf(s, tp.vcaLane), alpha, frames);
        // Own output's gate: on/off as the snapshot says, or a fade from what
        // was heard (smoothed playback).
        auto gate = [&](float& cur, bool want, float& d) {
            const float g0 = ts && ts->set ? cur : (want ? 1.0f : 0.0f);
            const float g1 = ts ? gateTo(g0, want ? 1.0f : 0.0f, frames) : g0;
            d = (g1 - g0) / float(frames);
            cur = g1;
            return g0;
        };

        if (isReturn(tp)) {  // returns feed only the master
            float dummy = 0, dg = 0;
            const float g0 = gate(ts ? ts->direct : dummy, mix && returnOn(s, t) && !away, dg);
            const bool on = mix && (g0 > 0.0f || dg > 0.0f);
            if (ts) ts->set = true;
            if (!on && !isTap && !cued(tp)) continue;
            const float* inL = e ? e + extOffset : buffered(t) ? rb.left(t) : kSilence;
            const float* inR = e ? e + kMaxBlock + extOffset : buffered(t) ? rb.right(t) : kSilence;
            if (cued(tp)) addCue(inL, inR);
            if (!on && !isTap) continue;
            float fl[kMaxBlock], fr[kMaxBlock];  // after fader and pan
            for (int i = 0; i < frames; ++i) {
                fl[i] = inL[i] * g.left(i);
                fr[i] = inR[i] * g.right(i);
            }
            if (on) trackPeaks[t] = addGated(fl, fr, g0, dg, frames, outL, outR, trackPeaks[t]);
            if (isTap) {
                std::copy(tp.mute ? kSilence : fl, (tp.mute ? kSilence : fl) + frames, tapL);
                std::copy(tp.mute ? kSilence : fr, (tp.mute ? kSilence : fr) + frames, tapR);
            }
            continue;
        }

        // Send levels this block: flat, or (smoothed) a ramp from what was heard.
        float lvl[kMaxReturns], dlvl[kMaxReturns] = {};
        for (int r = 0; r < kMaxReturns; ++r) {
            const float want = lv ? liveOr(s, lv, lv->send[t][r], t, tp.send[r]) : tp.send[r];
            lvl[r] = want;  // unsmoothed: the live drag's level as it is
            if (!ts) continue;
            if (!ts->set) ts->send[r] = want;
            const float end = approach(ts->send[r], want, alpha);
            lvl[r] = ts->send[r];
            dlvl[r] = (end - ts->send[r]) / float(frames);
            ts->send[r] = end;
        }
        float dummyS = 0, dummyD = 0, dsg = 0, ddg = 0;
        const float sg0 = gate(ts ? ts->sends : dummyS, sendsOn(s, t) && !away, dsg);
        const float dg0 = gate(ts ? ts->direct : dummyD, directOn(s, t) && !away, ddg);
        if (ts) ts->set = true;
        bool sends = false;
        if (sg0 > 0.0f || dsg > 0.0f)
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                sends = sends || (rt >= 0 && (lvl[r] > 0.0f || dlvl[r] != 0.0f) && rt != tp.out && (mix || rt == target));
            }
        const bool direct = (dg0 > 0.0f || ddg > 0.0f) && (tp.out >= 0 ? wanted(tp.out) : mix);
        if (!direct && !sends && !isTap && !cued(tp)) continue;

        if (e) {
            std::copy(e + extOffset, e + extOffset + frames, tl);
            std::copy(e + kMaxBlock + extOffset, e + kMaxBlock + extOffset + frames, tr);
        } else {
            renderClips(s, t, pos, frames, tl, tr);
            if (s.receives[std::size_t(t)])
                for (int i = 0; i < frames; ++i) {
                    tl[i] += rb.left(t)[i];
                    tr[i] += rb.right(t)[i];
                }
        }
        if (cued(tp)) addCue(tl, tr);
        if (sends)
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                if (rt < 0 || rt == tp.out || !(mix || rt == target)) continue;
                // The sends' gate rides on the level ramp.
                const float a = lvl[r] * sg0, b = (lvl[r] + dlvl[r] * float(frames)) * (sg0 + dsg * float(frames));
                addSend(tp, r, tl, tr, g, frames, rb.left(rt), rb.right(rt), a, (b - a) / float(frames));
            }
        float* dl = tp.out >= 0 ? rb.left(tp.out) : outL;
        float* dr = tp.out >= 0 ? rb.right(tp.out) : outR;
        float fl[kMaxBlock], fr[kMaxBlock];  // after fader and pan
        for (int i = 0; i < frames; ++i) {
            fl[i] = tl[i] * g.left(i);
            fr[i] = tr[i] * g.right(i);
        }
        if (direct) {
            const float peak = addGated(fl, fr, dg0, ddg, frames, dl, dr, mix ? trackPeaks[t] : 0.0f);
            if (mix) trackPeaks[t] = peak;
        }
        if (isTap) {
            std::copy(tp.mute ? kSilence : fl, (tp.mute ? kSilence : fl) + frames, tapL);
            std::copy(tp.mute ? kSilence : fr, (tp.mute ? kSilence : fr) + frames, tapR);
        }
    }

    if (mix) return;
    // The target's input: an audio track's clips and what plays into it; a
    // return's sends and what plays into it.
    if (target >= n) {
        std::fill(outL, outL + frames, 0.0f);
        std::fill(outR, outR + frames, 0.0f);
        return;
    }
    if (isReturn(s.tracks[std::size_t(target)])) {
        std::fill(outL, outL + frames, 0.0f);
        std::fill(outR, outR + frames, 0.0f);
    } else {
        renderClips(s, target, pos, frames, outL, outR);
    }
    if (buffered(target))  // a return a send dragged up from zero reaches it too (live)
        for (int i = 0; i < frames; ++i) {
            outL[i] += rb.left(target)[i];
            outR[i] += rb.right(target)[i];
        }
}

void Player::renderInput(const Snapshot& s, int track, int64_t pos, float* outL, float* outR, int frames,
                         RouteBuffers& rb, const float* const* ext, TrackSmooth* sm, const LiveControls* lv) DAW_NONBLOCKING {
    frames = std::clamp(frames, 0, kMaxBlock);
    route(s, pos, frames, ext, 0, std::max(0, track), rb, outL, outR, nullptr, -1, nullptr, nullptr, sm, lv);
}

void Player::renderMix(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames, RouteBuffers& rb,
                       const float* const* ext, float* trackPeaks, TrackSmooth* sm, const LiveControls* lv) DAW_NONBLOCKING {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    float peaks[kMaxTracks];
    float* pk = trackPeaks ? trackPeaks : peaks;
    std::fill(pk, pk + std::min(s.tracks.size(), std::size_t(kMaxTracks)), 0.0f);
    route(s, pos, frames, ext, 0, -1, rb, outL, outR, pk, -1, nullptr, nullptr, sm, lv);
}

LiveControls::LiveControls() {
    constexpr float kNone = std::numeric_limits<float>::quiet_NaN();
    for (auto& x : gain) x.store(kNone, std::memory_order_relaxed);
    for (auto& x : pan) x.store(kNone, std::memory_order_relaxed);
    for (auto& t : send)
        for (auto& x : t) x.store(kNone, std::memory_order_relaxed);
}

void LiveControls::set(int t, int what, float v, uint64_t snapshotSeq) {
    if (t < 0 || t > kMaster || (t == kMaster && what != 0) || what < 0 || what >= 2 + kMaxReturns) return;
    constexpr float kNone = std::numeric_limits<float>::quiet_NaN();
    if (seq[t].load(std::memory_order_relaxed) != snapshotSeq) {
        gain[t].store(kNone, std::memory_order_relaxed);
        if (t < kMaster) {
            pan[t].store(kNone, std::memory_order_relaxed);
            for (auto& x : send[t]) x.store(kNone, std::memory_order_relaxed);
        }
    }
    (what == 0 ? gain[t] : what == 1 ? pan[t] : send[t][what - 2]).store(v, std::memory_order_relaxed);
    seq[t].store(snapshotSeq, std::memory_order_release);
}

Player::MixGains Player::gainsAt(const Snapshot& s, int t, int64_t pos, const LiveControls* lv) DAW_NONBLOCKING {
    MixGains m;
    const int n = std::min(int(s.tracks.size()), int(s.receives.size()));  // 0 before prepare()
    if (t < 0 || t >= n || t >= kMaxTracks) return m;
    const TrackPlay& tp = s.tracks[std::size_t(t)];
    const Gains g = trackGains(s, tp, pos, 0, t, lv);
    m.l = g.l, m.r = g.r;
    if (isReturn(tp)) {
        m.direct = returnOn(s, t) ? 1.0f : 0.0f;
        return m;
    }
    m.direct = directOn(s, t) ? 1.0f : 0.0f;
    m.sends = sendsOn(s, t) ? 1.0f : 0.0f;
    for (int r = 0; r < kMaxReturns; ++r) m.send[r] = lv ? liveOr(s, lv, lv->send[t][r], t, tp.send[r]) : tp.send[r];
    return m;
}

float Player::mainAt(const Snapshot& s, int64_t pos, const LiveControls* lv) DAW_NONBLOCKING {
    if (const AutoLane* m = laneOf(s, s.masterLane)) return faderGain(m->valueAt(pos));
    return lv ? liveOr(s, lv, lv->gain[LiveControls::kMaster], LiveControls::kMaster, s.master) : s.master;
}

// The master volume for a block from pos: m0 rising by dm a frame.
float Player::masterGain(const Snapshot& s, int64_t pos, int frames, float& dm) {
    if (const AutoLane* m = laneOf(s, s.masterLane)) {
        const float m0 = faderGain(m->valueAt(pos)), m1 = faderGain(m->valueAt(pos + frames));
        dm = (m1 - m0) / float(frames);
        if (declick && masterSet_ && std::fabs(master_ - m0) > 1e-5f) {  // the lane just came back
            dm = (m1 - master_) / float(frames);
            const float from = master_;
            master_ = m1;
            return from;
        }
        master_ = m1;
        masterSet_ = true;
        return m0;
    }
    float want = s.master;
    if (live) want = liveOr(s, live, live->gain[LiveControls::kMaster], LiveControls::kMaster, want);
    if (!declick) { dm = 0.0f; return want; }
    if (!masterSet_) { master_ = want; masterSet_ = true; }
    const float from = master_;
    master_ = approach(from, want, 1.0f - std::exp(-float(frames) / kSmoothFrames));
    dm = (master_ - from) / float(frames);
    return from;
}

void Player::renderOld(const Snapshot& s, int64_t pos, int frames, float* oldL, float* oldR) {
    std::fill(oldL, oldL + frames, 0.0f);
    std::fill(oldR, oldR + frames, 0.0f);
    float peaks[kMaxTracks] = {};
    if (oldMaster_) {  // Stop with a plug-in on Main: its processed mix fades out
        std::copy(oldMaster_, oldMaster_ + frames, oldL);
        std::copy(oldMaster_ + kMaxBlock, oldMaster_ + kMaxBlock + frames, oldR);
    } else
        route(s, pos, frames, oldExt_, 0, -1, rb_, oldL, oldR, peaks, -1, nullptr, nullptr);
    if (const AutoLane* m = laneOf(s, s.masterLane)) {
        const float m0 = faderGain(m->valueAt(pos));
        for (int i = 0; i < frames; ++i) { oldL[i] *= m0; oldR[i] *= m0; }
    } else {
        for (int i = 0; i < frames; ++i) { oldL[i] *= master_; oldR[i] *= master_; }
    }
}

namespace {
// The clips that play in [lo, hi) are the same in both songs (in the same order: prepare sorts them).
bool sameUnder(const Snapshot& a, const Snapshot& b, int64_t lo, int64_t hi) {
    std::size_t i = 0, j = 0;
    const auto next = [&](const Snapshot& s, std::size_t& k) -> const ClipPlay* {
        for (; k < s.clips.size(); ++k)
            if (s.clips[k].start < hi && s.clips[k].start + s.clips[k].length > lo) return &s.clips[k++];
        return nullptr;
    };
    const auto sameEnv = [&](int x, int y) {  // a clip gain line's points, not only whether there is one
        const bool hx = x >= 0 && std::size_t(x) < a.envs.size(), hy = y >= 0 && std::size_t(y) < b.envs.size();
        if (!hx || !hy) return hx == hy;
        return a.envs[std::size_t(x)].at == b.envs[std::size_t(y)].at && a.envs[std::size_t(x)].db == b.envs[std::size_t(y)].db;
    };
    for (int seen = 0; seen < 256; ++seen) {
        const ClipPlay* x = next(a, i);
        const ClipPlay* y = next(b, j);
        if (!x || !y) return !x && !y;
        if (x->track != y->track || x->start != y->start || x->length != y->length || x->source != y->source ||
            x->offset != y->offset || x->channel != y->channel || x->gain != y->gain || x->fadeIn != y->fadeIn ||
            x->fadeOut != y->fadeOut || x->inShape != y->inShape || x->outShape != y->outShape ||
            x->inCurve != y->inCurve || x->outCurve != y->outCurve || x->order != y->order ||
            x->xfadeIn != y->xfadeIn || x->xfadeOut != y->xfadeOut || x->stream != y->stream ||
            x->streamAt != y->streamAt || !sameEnv(x->env, y->env))
            return false;
    }
    return false;  // too many to tell: crossfade
}
}  // namespace

void Player::swapped(const Snapshot& old, const Snapshot& now) DAW_NONBLOCKING {
    xfSnap_ = nullptr;
    if (!declick || !was_ || old.tracks.size() != now.tracks.size()) return;  // other tracks: other plug-in audio
    for (std::size_t i = 0; i < now.tracks.size(); ++i)
        if (old.tracks[i].link != now.tracks[i].link || old.tracks[i].ret != now.tracks[i].ret) return;
    if (sameUnder(old, now, next_, next_ + kMaxBlock + kDeclick)) return;
    xfSnap_ = &old;
    xfLeft_ = kDeclick;
}

namespace {
// Whether a clip or a note's test tone sounds across frame `at` (began before it, goes on after it).
bool soundsAcross(const Snapshot& s, int64_t at) DAW_NONBLOCKING {
    for (const ClipPlay& c : s.clips)
        if (c.start < at && c.start + c.length > at) return true;
    for (const NotePlay& n : s.notes)
        if (!n.out && n.start < at && n.start + n.length > at) return true;
    return false;
}
}  // namespace

void Player::fade(const Snapshot& s, float* outL, float* outR, int frames) DAW_NONBLOCKING {
    const int n = std::min(frames, fadeLeft_);
    if (n <= 0) return;
    float oL[kMaxBlock], oR[kMaxBlock];
    if (fadeOld_) renderOld(s, oldPos_, n, oL, oR);
    if (fadeNewFull_ && fadeOld_) {
        for (int i = 0; i < n; ++i) {
            const float x = float(kDeclick - fadeLeft_ + i + 1) / float(kDeclick);
            outL[i] += oL[i] * (1.0f - x);
            outR[i] += oR[i] * (1.0f - x);
        }
    } else
        for (int i = 0; i < n; ++i) {
            const float x = float(kDeclick - fadeLeft_ + i + 1) / float(kDeclick);  // new audio, up to 1
            outL[i] = outL[i] * x + (fadeOld_ ? oL[i] * (1.0f - x) : 0.0f);
            outR[i] = outR[i] * x + (fadeOld_ ? oR[i] * (1.0f - x) : 0.0f);
        }
    fadeLeft_ -= n;
    oldPos_ += n;
}

void Player::hold(const Snapshot& s, float* outL, float* outR, int frames) DAW_NONBLOCKING {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    if (!declick) return;
    if (was_) {
        fadeLeft_ = kDeclick;
        fadeOld_ = true;
        fadeNewFull_ = false;
        oldPos_ = next_;
        was_ = false;
    }
    if (fadeOld_) fade(s, outL, outR, frames);
    if (fadeLeft_ <= 0) fadeOld_ = false;
}

void Player::process(const Snapshot& s, Transport& t, float* outL, float* outR, int frames,
                     float* trackPeaks, float& masterPeak, const float* const* ext, int tap, float* tapOut,
                     const float* masterExt, const float* masterPeaks) DAW_NONBLOCKING {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    std::fill(trackPeaks, trackPeaks + s.tracks.size(), 0.0f);
    if (tapOut) std::fill(tapOut, tapOut + 2 * kMaxBlock, 0.0f);
    const bool cue = cueL && cueR;
    if (cue) {
        std::fill(cueL, cueL + frames, 0.0f);
        std::fill(cueR, cueR + frames, 0.0f);
    }
    cuePeak = 0.0f;
    masterPeak = 0.0f;
    if (!t.playing) {
        // Stop: fade out where playback was instead of cutting to silence; plug-in tracks (and Main's plug-ins)
        // fade out their processed audio when the streams still had it (#899), not their dry clips.
        if (declick) {
            oldExt_ = ext;
            oldMaster_ = masterExt;
            hold(s, outL, outR, frames);
            oldExt_ = nullptr;
            oldMaster_ = nullptr;
            masterPeak = peakOf(masterPeak, outL, outR, frames);
        }
        return;
    }
    if (declick) {
        if (!was_) {  // play: fade in (fading out a stop's tail if it still runs)
            for (TrackSmooth& x : smooth_) x.set = false;
            masterSet_ = false;
            if (fadeLeft_ <= 0) fadeOld_ = false;
            fadeLeft_ = kDeclick;
            fadeNewFull_ = false;
        } else if (t.position != next_) {  // a locate while playing: crossfade
            fadeLeft_ = kDeclick;
            fadeOld_ = true;
            fadeNewFull_ = false;
            oldPos_ = next_;
        }
    }

    const bool looping = t.loop && t.loopEnd > t.loopStart;
    TrackSmooth* sm = declick ? smooth_ : nullptr;
    // The master's plug-ins play: the mix was made when it was sent to them,
    // and so were the meters (Ardour comparison 2026-10-29: mixing again only
    // for the meters doubled the cost of such songs).
    const bool mixed = masterExt && masterPeaks && tap < 0;
    if (mixed) {
        std::copy(masterPeaks, masterPeaks + std::min(s.tracks.size(), std::size_t(kMaxTracks)), trackPeaks);
        for (TrackSmooth& x : smooth_) x.set = false;  // the mix, if it comes back, starts where the snapshot is
    }
    int done = 0;
    while (done < frames) {
        // Wrap only when playback reaches the loop end from before it, so
        // playing after the loop region just plays on (as in Live).
        const bool inside = looping && t.position < t.loopEnd;
        int n = frames - done;
        if (inside) n = int(std::min<int64_t>(n, t.loopEnd - t.position));
        // The song before an edit fades out from the same fader ramps (a copy: the ramps advance once).
        const bool xf = xfSnap_ && xfLeft_ > 0 && !mixed;
        if (xf && sm) std::copy(smooth_, smooth_ + kMaxTracks, xfSmooth_);
        float* cl = cue && s.anyCue ? cueL + done : nullptr;
        float* cr = cue && s.anyCue ? cueR + done : nullptr;
        if (!mixed)
            route(s, t.position, n, ext, done, -1, rb_, outL + done, outR + done, trackPeaks, tap,
                  tapOut ? tapOut + done : nullptr, tapOut ? tapOut + kMaxBlock + done : nullptr, sm, live, cl, cr);
        else if (cl) {
            // Main's plug-ins made the mix elsewhere: route once more, only for the cue (its sums are thrown away).
            float sL[kMaxBlock] = {}, sR[kMaxBlock] = {}, pk[kMaxTracks] = {};
            route(s, t.position, n, ext, done, -1, rb_, sL, sR, pk, -1, nullptr, nullptr, nullptr, nullptr, cl, cr);
        }
        if (masterExt) {
            std::copy(masterExt + done, masterExt + done + n, outL + done);
            std::copy(masterExt + kMaxBlock + done, masterExt + kMaxBlock + done + n, outR + done);
        }
        float dm = 0.0f;
        const float m0 = masterGain(s, t.position, n, dm);
        if (m0 != 1.0f || dm != 0.0f)
            for (int i = 0; i < n; ++i) {
                outL[done + i] *= m0 + dm * float(i);
                outR[done + i] *= m0 + dm * float(i);
            }
        if (xf) {
            // An edit under the playhead: the song before it fades into this one (plug-in tracks' audio is the
            // same in both).
            const int m = std::min(n, xfLeft_);
            float oL[kMaxBlock] = {}, oR[kMaxBlock] = {}, pk[kMaxTracks] = {};
            route(*xfSnap_, t.position, m, ext, done, -1, rb_, oL, oR, pk, -1, nullptr, nullptr, sm ? xfSmooth_ : nullptr);
            for (int i = 0; i < m; ++i) {
                const float g = m0 + dm * float(i);
                const float x = float(kDeclick - xfLeft_ + i + 1) / float(kDeclick);
                outL[done + i] = outL[done + i] * x + oL[i] * g * (1.0f - x);
                outR[done + i] = outR[done + i] * x + oR[i] * g * (1.0f - x);
            }
            xfLeft_ -= m;
        }
        if (declick) fade(s, outL + done, outR + done, n);
        t.position += n;
        done += n;
        if (inside && t.position == t.loopEnd) {
            t.position = t.loopStart;
            // The loop wrap: what follows the loop's end fades out under its start.
            if (declick) {
                fadeLeft_ = kDeclick;
                fadeOld_ = true;
                // Only a clip or tone cut at the loop's start (sounding across it) needs the start faded in.
                fadeNewFull_ = !soundsAcross(s, t.loopStart);
                oldPos_ = t.loopEnd;
            }
        }
    }
    if (declick && fadeLeft_ <= 0) fadeOld_ = false;
    was_ = true;
    next_ = t.position;
    masterPeak = peakOf(masterPeak, outL, outR, frames);
    if (cue && s.anyCue) {  // the cue volume
        for (int i = 0; i < frames; ++i) {
            cueL[i] *= s.cueGain;
            cueR[i] *= s.cueGain;
        }
        cuePeak = peakOf(0.0f, cueL, cueR, frames);
    }
}

}  // namespace daw
