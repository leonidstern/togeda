#include "daw/bridge.h"

#include <algorithm>
#include <climits>
#include <cstddef>

namespace daw {

static_assert(offsetof(BridgeLink, resetReq) == 44, "worker.ts offsets");
static_assert(offsetof(BridgeLink, ret) == 48, "worker.ts offsets");
static_assert(offsetof(BridgeLink, send) == 64, "worker.ts offsets");
static_assert(sizeof(BridgeSendSlot) == 64 + 8 * kBridgeBlock, "worker.ts offsets");

void BridgeStreams::start(int k, const Transport& t) {
    Lane& L = lanes_[k];
    BridgeLink& B = links_[k];
    int64_t pre = kPreroll;
    // Starting after the loop's end: the pre-roll must not cross back into it.
    if (t.loop && t.loopEnd > t.loopStart && t.position >= t.loopEnd)
        pre = std::min<int64_t>(pre, t.position - t.loopEnd);
    L.active = true;
    L.epoch = B.epoch.load(std::memory_order_relaxed) + 1;
    L.render = t;
    L.render.playing = true;
    L.render.position = t.position - pre;
    L.loop = t.loop;
    L.loopStart = t.loopStart;
    L.loopEnd = t.loopEnd;
    L.returned = false;
    L.dry = false;
    // The counts are for this play (Leo 2026-10-28): a long session's old gaps don't stay on.
    if (L.play != plays_) {
        L.play = plays_;
        B.dropouts.store(0, std::memory_order_relaxed);
        B.warmup.store(0, std::memory_order_relaxed);
    }
    B.ret.store(int64_t(L.epoch) << 32, std::memory_order_release);
    B.sendPos.store(0, std::memory_order_relaxed);
    B.playPos.store(int32_t(pre), std::memory_order_relaxed);
    B.minAhead.store(INT_MAX, std::memory_order_relaxed);
    B.resetReq.store(0, std::memory_order_relaxed);
    B.epoch.store(L.epoch, std::memory_order_release);
}

void BridgeStreams::fill(int k, const Snapshot& s, int track, const BridgeTempo& tempo) {
    Lane& L = lanes_[k];
    BridgeLink& B = links_[k];
    const bool master = track < 0;
    const bool input = master || (std::size_t(track) < s.receives.size() && s.receives[std::size_t(track)]);
    const int latency = std::max(0, B.latency.load(std::memory_order_relaxed));
    const int horizon = std::clamp(std::max(B.horizon.load(std::memory_order_relaxed), latency + 2 * kBridgeBlock),
                                   2 * kBridgeBlock, kBridgeRet - 4 * kBridgeBlock);
    int budget = cueing_ ? kBridgeSlots : 4;  // blocks per quantum: a burst at the start, then steady
    int32_t w = B.sendW.load(std::memory_order_relaxed);
    while (budget-- > 0) {
        const int32_t sendPos = B.sendPos.load(std::memory_order_relaxed);
        const int32_t playPos = B.playPos.load(std::memory_order_relaxed);
        if (sendPos >= playPos + horizon) break;
        if (w - B.sendR.load(std::memory_order_acquire) >= kBridgeSlots) break;  // worker behind
        // A track that others play or send into waits for their processed
        // audio while there is time.
        if (input && !gather(k, s, track, sendPos, cueing_ || sendPos - playPos > latency + 2 * kBridgeBlock))
            break;
        BridgeSendSlot& slot = B.send[uint32_t(w) % kBridgeSlots];
        slot.epoch = L.epoch;
        slot.pos = sendPos;
        slot.frames = kBridgeBlock;
        slot.flags = 1 | (L.loop ? 2 : 0);
        slot.sigNum = tempo.sigNum;
        slot.sigDen = tempo.sigDen;
        slot.timeline = double(L.render.position);
        slot.bpm = tempo.bpm;
        // Same loop rule as Player::process, so the stream is what playback hears.
        Transport& r = L.render;
        const bool looping = r.loop && r.loopEnd > r.loopStart;
        for (int done = 0; done < kBridgeBlock;) {
            const bool inside = looping && r.position < r.loopEnd;
            int n = std::min(kBridgeBlock - done, Player::kMaxBlock);
            if (inside) n = int(std::min<int64_t>(n, r.loopEnd - r.position));
            if (!input) {
                Player::renderDry(s, track, r.position, slot.left + done, slot.right + done, n);
            } else {
                for (int j = 0; j < kBridgeLinks; ++j) {
                    if (srcAt_[j] < 0) continue;
                    for (int i = 0; i < n; ++i) {
                        const uint32_t at = uint32_t(srcAt_[j] + done + i) % kBridgeRet;
                        tmp_[j][i] = links_[j].retLeft[at];
                        tmp_[j][Player::kMaxBlock + i] = links_[j].retRight[at];
                    }
                }
                if (master)
                    Player::renderMix(s, r.position, slot.left + done, slot.right + done, n, rb_, extTmp_);
                else
                    Player::renderInput(s, track, r.position, slot.left + done, slot.right + done, n, rb_, extTmp_);
            }
            r.position += n;
            done += n;
            if (inside && r.position == r.loopEnd) r.position = r.loopStart;
        }
        if (input) std::fill(extTmp_, extTmp_ + kMaxTracks, nullptr);
        B.sendPos.store(sendPos + kBridgeBlock, std::memory_order_relaxed);
        B.sendW.store(++w, std::memory_order_release);
    }
}

int64_t BridgeStreams::returned(int k) const {
    const int64_t r = links_[k].ret.load(std::memory_order_acquire);
    return int32_t(r >> 32) == lanes_[k].epoch ? int64_t(uint32_t(r)) : -1;
}

bool BridgeStreams::gather(int k, const Snapshot& s, int target, int32_t sendPos, bool mayWait) {
    std::fill(srcAt_, srcAt_ + kBridgeLinks, -1);
    std::fill(extTmp_, extTmp_ + kMaxTracks, nullptr);
    const int32_t playPos = links_[k].playPos.load(std::memory_order_relaxed);
    const int n = std::min(int(s.tracks.size()), kMaxTracks);
    for (int ti = 0; ti < n; ++ti) {
        const TrackPlay& tp = s.tracks[std::size_t(ti)];
        const int j = tp.link;
        if ((target >= 0 && !s.feeds(ti, target)) || j < 0 || j >= kBridgeLinks || j == k || !lanes_[j].active) continue;
        if (srcAt_[j] >= 0) {  // two tracks on one link: same audio
            extTmp_[ti] = tmp_[j];
            continue;
        }
        // The same moment in lane j's stream.
        const int64_t at = int64_t(sendPos) + links_[j].playPos.load(std::memory_order_relaxed) - playPos;
        const int64_t back = returned(j);
        if (at < 0 || back < 0) continue;  // before that lane started: dry, as it played
        if (at + kBridgeBlock > back) {
            if (mayWait) return false;
            continue;  // out of time: dry, as that track plays when it is late
        }
        if (back - at > kBridgeRet - kBridgeBlock) continue;  // already overwritten
        srcAt_[j] = int32_t(at);
        extTmp_[ti] = tmp_[j];
    }
    return true;
}

bool BridgeStreams::ready(int k, int frames) const {
    const BridgeLink& B = links_[k];
    const int64_t r = B.ret.load(std::memory_order_acquire);
    return int32_t(r >> 32) == lanes_[k].epoch &&
           int64_t(uint32_t(r)) >= int64_t(B.playPos.load(std::memory_order_relaxed)) + frames;
}

bool BridgeStreams::prepare(const Snapshot& s, const Transport& t, bool restart, int frames,
                            const BridgeTempo& tempo, const float** ext, int extSize) {
    const int n = std::min(int(s.tracks.size()), extSize);
    std::fill(ext, ext + n, nullptr);
    bool seen[kBridgeLinks] = {};
    master_ = nullptr;
    const int mk = s.masterLink;
    const bool masterOn = mk >= 0 && mk < kBridgeLinks && links_[mk].on.load(std::memory_order_relaxed);
    bool masterLane = false;
    if (t.playing && !playing_) ++plays_;
    playing_ = t.playing;
    if (restart) {
        for (auto& L : lanes_) L.active = false;
        cueing_ = false;
        cued_ = 0;
    }
    if (t.playing) {
        // In routing order: a track before the tracks that take its processed audio.
        for (const int ti : s.order) {
            if (ti >= n) continue;
            const TrackPlay& tp = s.tracks[std::size_t(ti)];
            const int k = tp.link;
            if (k < 0 || k >= kBridgeLinks || seen[k] || !links_[k].on.load(std::memory_order_relaxed)) continue;
            seen[k] = true;
            Lane& L = lanes_[k];
            if (!L.active || links_[k].resetReq.load(std::memory_order_relaxed) || L.loop != t.loop ||
                L.loopStart != t.loopStart || L.loopEnd != t.loopEnd) {
                start(k, t);
                if (restart) cueing_ = true;
            }
            fill(k, s, ti, tempo);
        }
        // The master last: its input is everything above.
        if (masterOn && !seen[mk]) {
            seen[mk] = true;
            masterLane = true;
            Lane& L = lanes_[mk];
            if (!L.active || links_[mk].resetReq.load(std::memory_order_relaxed) || L.loop != t.loop ||
                L.loopStart != t.loopStart || L.loopEnd != t.loopEnd) {
                start(mk, t);
                if (restart) cueing_ = true;
            }
            fill(mk, s, -1, tempo);
        }
    }
    for (int k = 0; k < kBridgeLinks; ++k)
        if (!seen[k]) lanes_[k].active = false;
    if (!t.playing) return true;

    if (cueing_) {
        bool all = true;
        for (int k = 0; k < kBridgeLinks; ++k)
            if (lanes_[k].active && !ready(k, kBridgeBlock)) all = false;
        cued_ += frames;
        if (!all && cued_ < kCueMax) return false;
        cueing_ = false;
    }

    for (int ti = 0; ti < n; ++ti) {
        const int k = s.tracks[std::size_t(ti)].link;
        if (k < 0 || k >= kBridgeLinks || !lanes_[k].active) continue;
        Lane& L = lanes_[k];
        BridgeLink& B = links_[k];
        if (!ready(k, frames)) {
            // One gap counts once, however many quanta it lasts.
            if (!L.dry) (L.returned ? B.dropouts : B.warmup).fetch_add(1, std::memory_order_relaxed);
            L.dry = true;
            if (s.tracks[std::size_t(ti)].ret >= 0) ext[ti] = zero_;  // a return: silence
            continue;  // a track: play the dry clips this quantum
        }
        const int32_t pos = B.playPos.load(std::memory_order_relaxed);
        for (int i = 0; i < frames; ++i) {
            const uint32_t at = uint32_t(pos + i) % kBridgeRet;
            L.buf[i] = B.retLeft[at];
            L.buf[Player::kMaxBlock + i] = B.retRight[at];
        }
        ext[ti] = L.buf;
        L.returned = true;
        L.dry = false;
        const int32_t ahead = int32_t(uint32_t(B.ret.load(std::memory_order_relaxed))) - pos - frames;
        if (ahead < B.minAhead.load(std::memory_order_relaxed)) B.minAhead.store(ahead, std::memory_order_relaxed);
    }
    if (masterLane) {
        Lane& L = lanes_[mk];
        BridgeLink& B = links_[mk];
        if (!ready(mk, frames)) {
            if (!L.dry) (L.returned ? B.dropouts : B.warmup).fetch_add(1, std::memory_order_relaxed);  // the mix as it is
            L.dry = true;
        } else {
            const int32_t pos = B.playPos.load(std::memory_order_relaxed);
            for (int i = 0; i < frames; ++i) {
                const uint32_t at = uint32_t(pos + i) % kBridgeRet;
                L.buf[i] = B.retLeft[at];
                L.buf[Player::kMaxBlock + i] = B.retRight[at];
            }
            master_ = L.buf;
            L.returned = true;
            L.dry = false;
            const int32_t ahead = int32_t(uint32_t(B.ret.load(std::memory_order_relaxed))) - pos - frames;
            if (ahead < B.minAhead.load(std::memory_order_relaxed)) B.minAhead.store(ahead, std::memory_order_relaxed);
        }
    }
    return true;
}

void BridgeStreams::advance(int frames) {
    for (int k = 0; k < kBridgeLinks; ++k)
        if (lanes_[k].active) links_[k].playPos.fetch_add(frames, std::memory_order_relaxed);
}

}  // namespace daw
