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

void Player::renderSpan(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames,
                        float* trackPeaks, const float* const* ext, int extOffset) {
    float tl[kMaxBlock];
    float tr[kMaxBlock];
    const bool anySolo = std::any_of(s.tracks.begin(), s.tracks.end(),
                                     [](const TrackPlay& t) { return t.solo; });
    std::size_t ci = 0;
    const int trackCount = int(s.tracks.size());

    for (int t = 0; t < trackCount; ++t) {
        while (ci < s.clips.size() && s.clips[ci].track < t) ++ci;
        const float* e = ext ? ext[t] : nullptr;
        if (e) {
            std::copy(e + extOffset, e + extOffset + frames, tl);
            std::copy(e + kMaxBlock + extOffset, e + kMaxBlock + extOffset + frames, tr);
        } else {
            renderClips(s, t, ci, pos, frames, tl, tr);
        }

        const TrackPlay& tp = s.tracks[std::size_t(t)];
        if (tp.mute || (anySolo && !tp.solo)) continue;
        const float pan = std::clamp(tp.pan, -1.0f, 1.0f);
        const float gl = tp.gain * (pan > 0.0f ? 1.0f - pan : 1.0f);
        const float gr = tp.gain * (pan < 0.0f ? 1.0f + pan : 1.0f);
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
