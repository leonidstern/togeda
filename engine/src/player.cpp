#include "daw/player.h"

#include <algorithm>
#include <cmath>

namespace daw {

namespace {

float shape(FadeShape s, float x) {
    return s == FadeShape::EqualPower ? std::sin(x * 1.57079633f) : x;
}

// Envelope at clip-relative frame k (0 <= k < length).
float envelope(const ClipPlay& c, int64_t k) {
    float e = 1.0f;
    if (c.fadeIn > 0 && k < c.fadeIn) e *= shape(c.inShape, float(k) / float(c.fadeIn));
    const int64_t rem = c.length - k;  // 1 at the last frame
    if (c.fadeOut > 0 && rem <= c.fadeOut)
        e *= shape(c.outShape, float(rem - 1) / float(c.fadeOut));
    return e;
}

}  // namespace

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
                b.offset == a.offset + a.length && b.gain == a.gain) {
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
}

namespace {

// Clips of track t from clip index ci (the track's first) into tl/tr.
void renderClips(const Snapshot& s, int t, std::size_t ci, int64_t pos, int frames, float* tl, float* tr) {
    bool covered[Player::kMaxBlock];
    std::fill(tl, tl + frames, 0.0f);
    std::fill(tr, tr + frames, 0.0f);
    std::fill(covered, covered + frames, false);
    const int64_t blockEnd = pos + frames;
    for (; ci < s.clips.size() && s.clips[ci].track == t; ++ci) {
        const ClipPlay& c = s.clips[ci];
        const int64_t lo = std::max(pos, c.start);
        const int64_t hi = std::min(blockEnd, c.start + c.length);
        if (lo >= hi) continue;
        const Source* src = c.source >= 0 && c.source < int(s.sources.size())
                                ? &s.sources[std::size_t(c.source)]
                                : nullptr;
        for (int64_t f = lo; f < hi; ++f) {
            const int i = int(f - pos);
            if (covered[i]) continue;
            covered[i] = true;  // a clip without audio still hides what is under it
            if (!src || !src->data) continue;
            const int64_t k = f - c.start;
            const int64_t sf = c.offset + k;
            if (sf < 0 || sf >= src->frames) continue;
            const float g = c.gain * envelope(c, k);
            float l, r;
            if (c.channel >= 0 && c.channel < src->channels) {
                l = r = src->data[c.channel * src->frames + sf];
            } else if (src->channels == 1) {
                l = r = src->data[sf];
            } else {
                l = src->data[sf];
                r = src->data[src->frames + sf];
            }
            tl[i] = l * g;
            tr[i] = r * g;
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

struct Solo {
    bool tracks = false;   // an audio track is soloed
    bool returns = false;  // a return is soloed
};

Solo soloOf(const Snapshot& s) {
    Solo so;
    for (const TrackPlay& t : s.tracks)
        if (t.solo) (t.ret >= 0 ? so.returns : so.tracks) = true;
    return so;
}

// An audio track's own output reaches the master.
bool directOn(const TrackPlay& t, Solo so) { return !t.mute && (!(so.tracks || so.returns) || t.solo); }
// An audio track's sends feed the returns.
bool sendsOn(const TrackPlay& t, Solo so) { return !t.mute && (!so.tracks || t.solo); }
// A return reaches the master.
bool returnOn(const TrackPlay& t, Solo so) { return !t.mute && (!so.returns || t.solo); }

bool isReturn(const TrackPlay& t) { return t.ret >= 0; }
bool validReturn(const TrackPlay& t) { return t.ret >= 0 && t.ret < kMaxReturns; }

// Balance law: unity on both sides at centre.
void panGains(const TrackPlay& t, float& gl, float& gr) {
    const float pan = std::clamp(t.pan, -1.0f, 1.0f);
    gl = t.gain * (pan > 0.0f ? 1.0f - pan : 1.0f);
    gr = t.gain * (pan < 0.0f ? 1.0f + pan : 1.0f);
}

// Adds track t's send to return r: pre-fader from tl/tr, post-fader with gl/gr.
void addSend(const TrackPlay& t, int r, const float* tl, const float* tr, float gl, float gr, int frames,
             float* busL, float* busR) {
    const float g = t.send[r];
    if (!(g > 0.0f)) return;
    const float sl = t.sendPre[r] ? g : g * gl;
    const float sr = t.sendPre[r] ? g : g * gr;
    for (int i = 0; i < frames; ++i) {
        busL[i] += tl[i] * sl;
        busR[i] += tr[i] * sr;
    }
}

// Track t's audio for the span: the bridge's processed audio, or its clips.
void trackAudio(const Snapshot& s, int t, std::size_t ci, int64_t pos, int frames, const float* const* ext,
                int extOffset, float* tl, float* tr) {
    const float* e = ext ? ext[t] : nullptr;
    if (e) {
        std::copy(e + extOffset, e + extOffset + frames, tl);
        std::copy(e + Player::kMaxBlock + extOffset, e + Player::kMaxBlock + extOffset + frames, tr);
    } else {
        renderClips(s, t, ci, pos, frames, tl, tr);
    }
}

}  // namespace

void Player::renderSends(const Snapshot& s, int ret, int64_t pos, float* outL, float* outR, int frames,
                         const float* const* ext) {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    if (ret < 0 || ret >= kMaxReturns) return;
    float tl[kMaxBlock];
    float tr[kMaxBlock];
    const Solo so = soloOf(s);
    std::size_t ci = 0;
    for (int t = 0; t < int(s.tracks.size()); ++t) {
        while (ci < s.clips.size() && s.clips[ci].track < t) ++ci;
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        if (isReturn(tp) || !(tp.send[ret] > 0.0f) || !sendsOn(tp, so)) continue;
        trackAudio(s, t, ci, pos, frames, ext, 0, tl, tr);
        float gl, gr;
        panGains(tp, gl, gr);
        addSend(tp, ret, tl, tr, gl, gr, frames, outL, outR);
    }
}

void Player::renderSpan(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames,
                        float* trackPeaks, const float* const* ext, int extOffset) {
    float tl[kMaxBlock];
    float tr[kMaxBlock];
    float bus[kMaxReturns][2][kMaxBlock];
    bool hasReturn[kMaxReturns] = {};
    for (const TrackPlay& tp : s.tracks)
        if (validReturn(tp) && !hasReturn[tp.ret]) {
            hasReturn[tp.ret] = true;
            std::fill(bus[tp.ret][0], bus[tp.ret][0] + frames, 0.0f);
            std::fill(bus[tp.ret][1], bus[tp.ret][1] + frames, 0.0f);
        }
    const Solo so = soloOf(s);
    std::size_t ci = 0;
    const int trackCount = int(s.tracks.size());

    // Audio tracks: their own output, and their sends into the return buses.
    for (int t = 0; t < trackCount; ++t) {
        while (ci < s.clips.size() && s.clips[ci].track < t) ++ci;
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        if (isReturn(tp)) continue;
        const bool direct = directOn(tp, so);
        bool sends = false;
        if (sendsOn(tp, so))
            for (int r = 0; r < kMaxReturns; ++r) sends = sends || (hasReturn[r] && tp.send[r] > 0.0f);
        if (!direct && !sends) continue;
        trackAudio(s, t, ci, pos, frames, ext, extOffset, tl, tr);

        float gl, gr;
        panGains(tp, gl, gr);
        if (sends)
            for (int r = 0; r < kMaxReturns; ++r)
                if (hasReturn[r]) addSend(tp, r, tl, tr, gl, gr, frames, bus[r][0], bus[r][1]);
        if (!direct) continue;
        float peak = trackPeaks[t];
        for (int i = 0; i < frames; ++i) {
            const float l = tl[i] * gl;
            const float r = tr[i] * gr;
            outL[i] += l;
            outR[i] += r;
            peak = std::max(peak, std::max(std::fabs(l), std::fabs(r)));
        }
        trackPeaks[t] = peak;
    }

    // Returns, after every track is summed (ENG-24): the bridge's processed
    // return, or the sends straight through.
    for (int t = 0; t < trackCount; ++t) {
        const TrackPlay& tp = s.tracks[std::size_t(t)];
        if (!validReturn(tp) || !returnOn(tp, so)) continue;
        const float* e = ext ? ext[t] : nullptr;
        const float* inL = e ? e + extOffset : bus[tp.ret][0];
        const float* inR = e ? e + kMaxBlock + extOffset : bus[tp.ret][1];
        float gl, gr;
        panGains(tp, gl, gr);
        float peak = trackPeaks[t];
        for (int i = 0; i < frames; ++i) {
            const float l = inL[i] * gl;
            const float r = inR[i] * gr;
            outL[i] += l;
            outR[i] += r;
            peak = std::max(peak, std::max(std::fabs(l), std::fabs(r)));
        }
        trackPeaks[t] = peak;
    }

    if (s.master != 1.0f)
        for (int i = 0; i < frames; ++i) {
            outL[i] *= s.master;
            outR[i] *= s.master;
        }
}

void Player::process(const Snapshot& s, Transport& t, float* outL, float* outR, int frames,
                     float* trackPeaks, float& masterPeak, const float* const* ext) {
    frames = std::clamp(frames, 0, kMaxBlock);
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);
    std::fill(trackPeaks, trackPeaks + s.tracks.size(), 0.0f);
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
        renderSpan(s, t.position, outL + done, outR + done, n, trackPeaks, ext, done);
        t.position += n;
        done += n;
        if (inside && t.position == t.loopEnd) t.position = t.loopStart;
    }
    for (int i = 0; i < frames; ++i)
        masterPeak = std::max(masterPeak, std::max(std::fabs(outL[i]), std::fabs(outR[i])));
}

}  // namespace daw
