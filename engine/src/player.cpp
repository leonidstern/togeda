#include "daw/player.h"

#include <algorithm>

#include "daw/stream.h"
#include <cmath>

namespace daw {

void prepareRouting(Snapshot& s);

namespace {

float shape(FadeShape s, float curve, float x) {
    if (s == FadeShape::EqualPower) return std::sin(x * 1.57079633f);
    return curve == 0.0f ? x : std::pow(x, std::exp2(-2.0f * curve));
}

// Envelope at clip-relative frame k (0 <= k < length).
float envelope(const ClipPlay& c, int64_t k) {
    float e = 1.0f;
    if (c.fadeIn > 0 && k < c.fadeIn) e *= shape(c.inShape, c.inCurve, float(k) / float(c.fadeIn));
    const int64_t rem = c.length - k;  // 1 at the last frame
    if (c.fadeOut > 0 && rem <= c.fadeOut)
        e *= shape(c.outShape, c.outCurve, float(rem - 1) / float(c.fadeOut));
    return e;
}

}  // namespace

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
    prepareRouting(*this);
}

namespace {

// Clips of track t from clip index ci (the track's first) into tl/tr.
void renderClips(const Snapshot& s, int t, std::size_t ci, int64_t pos, int frames, float* tl, float* tr) {
    bool covered[Player::kMaxBlock];
    uint8_t crossed[Player::kMaxBlock];  // crossfade edges heard at this frame so far
    std::fill(tl, tl + frames, 0.0f);
    std::fill(tr, tr + frames, 0.0f);
    std::fill(covered, covered + frames, false);
    std::fill(crossed, crossed + frames, uint8_t(0));
    const int64_t blockEnd = pos + frames;
    for (; ci < s.clips.size() && s.clips[ci].track == t; ++ci) {
        const ClipPlay& c = s.clips[ci];
        const int64_t lo = std::max(pos, c.start);
        const int64_t hi = std::min(blockEnd, c.start + c.length);
        if (lo >= hi) continue;
        const Source* src = c.source >= 0 && c.source < int(s.sources.size())
                                ? &s.sources[std::size_t(c.source)]
                                : nullptr;
        // A live warp stream where it has audio, faded in from the source
        // over its first frames (daw/stream.h).
        float sl[Player::kMaxBlock], sr[Player::kMaxBlock];
        int sFirst = 0, sCount = 0;
        int64_t fadeFrom = 0;
        const int64_t r0 = c.streamAt + (lo - c.start);
        if (c.stream >= 0 && s.streams) sCount = s.streams->fetch(c.stream, r0, int(hi - lo), sl, sr, sFirst, fadeFrom);
        const GainEnv* env = c.env >= 0 && std::size_t(c.env) < s.envs.size() ? &s.envs[std::size_t(c.env)] : nullptr;
        for (int64_t f = lo; f < hi; ++f) {
            const int i = int(f - pos);
            if (covered[i]) continue;
            const int64_t k = f - c.start;
            // A clip without audio still hides what is under it. A crossfade
            // edge lets its partner through, the other side of the same
            // crossfade, and nothing below the two of them.
            if (!((c.xfadeIn && k < c.fadeIn) || (c.xfadeOut && c.length - k <= c.fadeOut)) || ++crossed[i] == 2) covered[i] = true;
            const int64_t sf = c.offset + k;
            float l = 0.0f, r = 0.0f;
            if (src && src->data && sf >= 0 && sf < src->frames) {
                if (c.channel >= 0 && c.channel < src->channels) {
                    l = r = src->data[c.channel * src->frames + sf];
                } else if (src->channels == 1) {
                    l = r = src->data[sf];
                } else {
                    l = src->data[sf];
                    r = src->data[src->frames + sf];
                }
            }
            const int j = int(f - lo);
            if (j >= sFirst && j < sFirst + sCount) {
                const int64_t into = r0 + j - fadeFrom;
                const float x = into >= WarpStreams::kFade ? 1.0f : float(std::max<int64_t>(into, 0)) / WarpStreams::kFade;
                l += (sl[j] - l) * x;
                r += (sr[j] - r) * x;
            }
            float g = c.gain * envelope(c, k);
            if (env) g *= std::exp2(env->dbAt(f) * 0.16609640474f);  // log2(10) / 20
            tl[i] += l * g;
            tr[i] += r * g;
        }
    }
}

}  // namespace

void Player::renderDry(const Snapshot& s, int track, int64_t pos, float* outL, float* outR, int frames) {
    frames = std::clamp(frames, 0, kMaxBlock);
    const auto first = std::lower_bound(s.clips.begin(), s.clips.end(), track,
                                        [](const ClipPlay& c, int t) { return c.track < t; });
    renderClips(s, track, std::size_t(first - s.clips.begin()), pos, frames, outL, outR);
}

namespace {

// What each track's gates are, given the solo state (see daw/player.h).
bool anySolo(const Snapshot& s) { return s.soloTracks || s.soloReturns; }
bool onPath(const Snapshot& s, int t) { return std::size_t(t) < s.soloPath.size() && s.soloPath[std::size_t(t)]; }
// An audio track's own output reaches the master or the track it plays into.
bool directOn(const Snapshot& s, int t) {
    return !s.tracks[std::size_t(t)].mute && (!anySolo(s) || onPath(s, t));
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
Gains trackGains(const Snapshot& s, const TrackPlay& t, int64_t pos, int frames) {
    Gains g;
    const AutoLane* vol = laneOf(s, t.volLane);
    const AutoLane* pan = laneOf(s, t.panLane);
    const AutoLane* vca = laneOf(s, t.vcaLane);
    auto at = [&](int64_t f, float& l, float& r) {
        balance((vol ? faderGain(vol->valueAt(f)) : t.gain) * (vca ? faderGain(vca->valueAt(f)) : t.vca),
                pan ? pan->valueAt(f) : t.pan, l, r);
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
void addSend(const TrackPlay& t, int r, const float* tl, const float* tr, const Gains& g, int frames,
             float* busL, float* busR) {
    const float lvl = t.send[r];
    if (!(lvl > 0.0f)) return;
    for (int i = 0; i < frames; ++i) {
        busL[i] += tl[i] * (t.sendPre[r] ? lvl : lvl * g.left(i));
        busR[i] += tr[i] * (t.sendPre[r] ? lvl : lvl * g.right(i));
    }
}

std::size_t firstClip(const Snapshot& s, int track) {
    const auto first = std::lower_bound(s.clips.begin(), s.clips.end(), track,
                                        [](const ClipPlay& c, int t) { return c.track < t; });
    return std::size_t(first - s.clips.begin());
}

void set(TrackSet& set, int t) { set[std::size_t(t) / 64] |= uint64_t(1) << (t % 64); }

const float kSilence[Player::kMaxBlock] = {};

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
    for (int t = 0; t < n; ++t) {
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        auto edge = [&](int d) {
            to[std::size_t(t)].push_back(d);
            ++indegree[std::size_t(d)];
            s.receives[std::size_t(d)] = 1;
        };
        if (tp.out >= 0) edge(tp.out);
        if (tp.ret < 0)
            for (int r = 0; r < kMaxReturns; ++r)
                if (s.retTrack[r] >= 0 && s.retTrack[r] != tp.out && tp.send[r] > 0.0f) edge(s.retTrack[r]);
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
    }
    s.upstream.assign(std::size_t(n), TrackSet{});
    for (int t : s.order)
        for (int d : to[std::size_t(t)]) {
            TrackSet& u = s.upstream[std::size_t(d)];
            for (std::size_t w = 0; w < u.size(); ++w) u[w] |= s.upstream[std::size_t(t)][w];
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
}

void Player::route(const Snapshot& s, int64_t pos, int frames, const float* const* ext, int extOffset,
                   int target, RouteBuffers& rb, float* outL, float* outR, float* trackPeaks, int tap,
                   float* tapL, float* tapR) {
    const bool mix = target < 0;
    const int n = std::min(int(s.tracks.size()), int(s.receives.size()));  // 0 before prepare()
    auto wanted = [&](int t) { return mix || t == target || s.feeds(t, target); };
    for (int t = 0; t < n; ++t)
        if (s.receives[std::size_t(t)] && wanted(t)) {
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
        const Gains g = trackGains(s, tp, pos, frames);

        if (isReturn(tp)) {  // returns feed only the master
            const bool on = mix && returnOn(s, t);
            if (!on && !isTap) continue;
            const float* inL = e ? e + extOffset : s.receives[std::size_t(t)] ? rb.left(t) : kSilence;
            const float* inR = e ? e + kMaxBlock + extOffset : s.receives[std::size_t(t)] ? rb.right(t) : kSilence;
            float peak = trackPeaks[t];
            for (int i = 0; i < frames; ++i) {
                const float l = inL[i] * g.left(i);
                const float r = inR[i] * g.right(i);
                if (on) {
                    outL[i] += l;
                    outR[i] += r;
                    peak = std::max(peak, std::max(std::fabs(l), std::fabs(r)));
                }
                if (isTap) {
                    tapL[i] = tp.mute ? 0.0f : l;
                    tapR[i] = tp.mute ? 0.0f : r;
                }
            }
            if (on) trackPeaks[t] = peak;
            continue;
        }

        bool sends = false;
        if (sendsOn(s, t))
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                sends = sends || (rt >= 0 && tp.send[r] > 0.0f && rt != tp.out && (mix || rt == target));
            }
        const bool direct = directOn(s, t) && (tp.out >= 0 ? wanted(tp.out) : mix);
        if (!direct && !sends && !isTap) continue;

        if (e) {
            std::copy(e + extOffset, e + extOffset + frames, tl);
            std::copy(e + kMaxBlock + extOffset, e + kMaxBlock + extOffset + frames, tr);
        } else {
            renderClips(s, t, firstClip(s, t), pos, frames, tl, tr);
            if (s.receives[std::size_t(t)])
                for (int i = 0; i < frames; ++i) {
                    tl[i] += rb.left(t)[i];
                    tr[i] += rb.right(t)[i];
                }
        }
        if (sends)
            for (int r = 0; r < kMaxReturns; ++r) {
                const int rt = s.retTrack[r];
                if (rt >= 0 && rt != tp.out && (mix || rt == target))
                    addSend(tp, r, tl, tr, g, frames, rb.left(rt), rb.right(rt));
            }
        float* dl = tp.out >= 0 ? rb.left(tp.out) : outL;
        float* dr = tp.out >= 0 ? rb.right(tp.out) : outR;
        float peak = mix ? trackPeaks[t] : 0.0f;
        for (int i = 0; i < frames; ++i) {
            const float l = tl[i] * g.left(i);
            const float r = tr[i] * g.right(i);
            if (direct) {
                dl[i] += l;
                dr[i] += r;
                peak = std::max(peak, std::max(std::fabs(l), std::fabs(r)));
            }
            if (isTap) {
                tapL[i] = tp.mute ? 0.0f : l;
                tapR[i] = tp.mute ? 0.0f : r;
            }
        }
        if (mix && direct) trackPeaks[t] = peak;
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
        renderClips(s, target, firstClip(s, target), pos, frames, outL, outR);
    }
    if (s.receives[std::size_t(target)])
        for (int i = 0; i < frames; ++i) {
            outL[i] += rb.left(target)[i];
            outR[i] += rb.right(target)[i];
        }
}

void Player::renderInput(const Snapshot& s, int track, int64_t pos, float* outL, float* outR, int frames,
                         RouteBuffers& rb, const float* const* ext) {
    frames = std::clamp(frames, 0, kMaxBlock);
    route(s, pos, frames, ext, 0, std::max(0, track), rb, outL, outR, nullptr, -1, nullptr, nullptr);
}

void Player::renderMix(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames, RouteBuffers& rb,
                       const float* const* ext) {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    float peaks[kMaxTracks] = {};
    route(s, pos, frames, ext, 0, -1, rb, outL, outR, peaks, -1, nullptr, nullptr);
}

void Player::process(const Snapshot& s, Transport& t, float* outL, float* outR, int frames,
                     float* trackPeaks, float& masterPeak, const float* const* ext, int tap, float* tapOut,
                     const float* masterExt) {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    std::fill(trackPeaks, trackPeaks + s.tracks.size(), 0.0f);
    if (tapOut) std::fill(tapOut, tapOut + 2 * kMaxBlock, 0.0f);
    masterPeak = 0.0f;
    if (!t.playing) return;

    const bool looping = t.loop && t.loopEnd > t.loopStart;
    int done = 0;
    while (done < frames) {
        // Wrap only when playback reaches the loop end from before it, so
        // playing after the loop region just plays on (as in Live).
        const bool inside = looping && t.position < t.loopEnd;
        int n = frames - done;
        if (inside) n = int(std::min<int64_t>(n, t.loopEnd - t.position));
        route(s, t.position, n, ext, done, -1, rb_, outL + done, outR + done, trackPeaks, tap,
              tapOut ? tapOut + done : nullptr, tapOut ? tapOut + kMaxBlock + done : nullptr);
        if (masterExt) {
            std::copy(masterExt + done, masterExt + done + n, outL + done);
            std::copy(masterExt + kMaxBlock + done, masterExt + kMaxBlock + done + n, outR + done);
        }
        if (const AutoLane* m = laneOf(s, s.masterLane)) {
            const float m0 = faderGain(m->valueAt(t.position));
            const float dm = (faderGain(m->valueAt(t.position + n)) - m0) / float(n);
            for (int i = 0; i < n; ++i) {
                outL[done + i] *= m0 + dm * float(i);
                outR[done + i] *= m0 + dm * float(i);
            }
        } else if (s.master != 1.0f) {
            for (int i = done; i < done + n; ++i) {
                outL[i] *= s.master;
                outR[i] *= s.master;
            }
        }
        t.position += n;
        done += n;
        if (inside && t.position == t.loopEnd) t.position = t.loopStart;
    }
    for (int i = 0; i < frames; ++i)
        masterPeak = std::max(masterPeak, std::max(std::fabs(outL[i]), std::fabs(outR[i])));
}

}  // namespace daw
