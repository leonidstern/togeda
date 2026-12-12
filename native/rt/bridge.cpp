#include "daw/bridge.h"

#include <bit>

#include <algorithm>
#include <climits>
#include <cmath>
#include <cstddef>

namespace daw {

static_assert(offsetof(BridgeLink, resetReq) == 44, "worker.ts offsets");
static_assert(offsetof(BridgeLink, ret) == 48, "worker.ts offsets");
static_assert(offsetof(BridgeLink, cue) == 56, "worker.ts offsets");
static_assert(offsetof(BridgeLink, send) == 64, "worker.ts offsets");
static_assert(sizeof(BridgeSendSlot) == 64 + 16 * kBridgeBlock + 8 * kBridgeEvents, "worker.ts offsets");

double TempoMap::quarterAt(double frame) const DAW_NONBLOCKING {
    if (segs.empty()) return 0;
    if (frame <= 0) return frame * segs[0].b0 / (60.0 * rate);
    std::size_t lo = 0, hi = segs.size() - 1;
    while (lo < hi) {
        const std::size_t m = (lo + hi + 1) / 2;
        if (segs[m].frame <= frame) lo = m;
        else hi = m - 1;
    }
    const Seg& g = segs[lo];
    const double df = frame - g.frame;
    const double lin = g.q0 + df * g.b0 / (60.0 * rate);
    const double k = std::isfinite(g.q1) && g.q1 > g.q0 ? (g.b1 - g.b0) / (g.q1 - g.q0) : 0.0;
    if (!std::isfinite(k) || std::fabs(k) < 1e-12) return lin;
    const double q = g.q0 + g.b0 * (std::exp(df * k / (60.0 * rate)) - 1.0) / k;  // a ramp (tempo.rs tick_at)
    return std::isfinite(q) ? q : lin;
}

double TempoMap::bpmAt(double quarter) const DAW_NONBLOCKING {
    if (segs.empty()) return 120;
    if (quarter <= 0) return segs[0].b0;
    std::size_t lo = 0, hi = segs.size() - 1;
    while (lo < hi) {
        const std::size_t m = (lo + hi + 1) / 2;
        if (segs[m].q0 <= quarter) lo = m;
        else hi = m - 1;
    }
    const Seg& g = segs[lo];
    if (g.b0 == g.b1 || !std::isfinite(g.q1) || g.q1 <= g.q0) return g.b0;
    return g.b0 + (g.b1 - g.b0) * (quarter - g.q0) / (g.q1 - g.q0);
}

void TempoMap::barAt(double quarter, int& num, int& den, double& barStart) const DAW_NONBLOCKING {
    if (sigs.empty()) {
        barStart = 0;
        return;
    }
    std::size_t at = 0;
    while (at + 1 < sigs.size() && sigs[at + 1].q <= quarter + 1e-9) ++at;
    const Sig& g = sigs[at];
    num = std::max(1, g.num);
    den = std::max(1, g.den);
    const double len = 4.0 * num / den;
    barStart = g.q + std::floor((quarter - g.q) / len + 1e-9) * len;
}

namespace {
int evRank(const NoteEvent& e) {  // 0 note off, 1 note on, 2 anything else (controllers, bend, pressure)
    const int k = e.status & 0xF0;
    if (k == 0x80 || (k == 0x90 && e.data2 == 0)) return 0;
    return k == 0x90 ? 1 : 2;
}
int ctrlKey(const NoteEvent& e) {  // one per controller: CC number, then pressure, bend, the rest
    const int k = e.status & 0xF0;
    return k == 0xB0 ? (e.data1 & 0x7F) : k == 0xD0 ? 128 : k == 0xE0 ? 129 : 130;
}
}  // namespace

int fitEvents(const NoteEvent* in, int n, NoteEvent* out, int room, int& dropped, int reserve) DAW_NONBLOCKING {
    dropped = 0;
    room = std::max(room, 0);
    n = std::min(n, int(kBridgeEvScratch));
    if (n <= room - reserve) {
        std::copy(in, in + n, out);
        return n;
    }
    bool keep[kBridgeEvScratch] = {};
    int left = room;
    for (int e = 0; e < n && left > 0; ++e)
        if (evRank(in[e]) == 0) keep[e] = true, --left;
    left = std::max(0, left - reserve);  // the rest leaves `reserve` for later note offs
    for (int e = 0; e < n && left > 0; ++e)
        if (evRank(in[e]) == 1) keep[e] = true, --left;
    bool seen[131] = {};
    for (int e = n - 1; e >= 0 && left > 0; --e)  // each controller's latest value
        if (evRank(in[e]) == 2 && !seen[ctrlKey(in[e])]) seen[ctrlKey(in[e])] = true, keep[e] = true, --left;
    for (int e = 0; e < n && left > 0; ++e)
        if (!keep[e]) keep[e] = true, --left;
    int w = 0;
    for (int e = 0; e < n; ++e)
        if (keep[e]) out[w++] = in[e];
    dropped = n - w;
    return w;
}

void BridgeStreams::start(int k, const Transport& t, int mode) {
    Lane& L = lanes_[k];
    BridgeLink& B = links_[k];
    // While playing the plug-ins keep what they have (a reverb's tail is its warm-up), so a block is enough and
    // the processed audio is back soon. Outboard gear (a cue) keeps its whole pre-roll, which its chain counts on.
    if (B.cue.load(std::memory_order_relaxed) > 0) mode = 0;
    int64_t pre = mode ? kBridgeBlock : kPreroll;
    // Starting after the loop's end: the pre-roll must not cross back into it.
    if (t.loop && t.loopEnd > t.loopStart && t.position >= t.loopEnd)
        pre = std::min<int64_t>(pre, t.position - t.loopEnd);
    // A soft start keeps the notes the instrument holds: the open block is never sent, so what its notes did to
    // `held` is undone (a note off in it must still go out after the restart).
    // Blocks sent but not read yet belong to the old epoch and are skipped: their note offs must go out again
    // (an off twice does nothing; their note ons stay counted as held, so they get an off too).
    const bool had = L.active || (mode == 1 && L.was);
    L.was = false;
    if (mode && had && L.part > 0) {
        const BridgeSendSlot& open = B.send[uint32_t(B.sendW.load(std::memory_order_relaxed)) % kBridgeSlots];
        for (int e = std::min(open.events, kBridgeEvents) - 1; e >= 0; --e) {
            const int kind = open.event[e].status & 0xF0, p = open.event[e].data1 & 0x7F;
            const uint64_t bit = uint64_t(1) << (p & 63);
            if (kind == 0x90 && open.event[e].data2 > 0) L.held[p >> 6] &= ~bit;
            else if (kind == 0x80 || kind == 0x90) L.held[p >> 6] |= bit;
        }
    }
    if (mode && had)
        for (int32_t r = B.sendR.load(std::memory_order_acquire), w = B.sendW.load(std::memory_order_relaxed); r < w; ++r) {
            const BridgeSendSlot& sent = B.send[uint32_t(r) % kBridgeSlots];
            if (sent.epoch != L.epoch) continue;
            for (int e = 0; e < std::min(sent.events, kBridgeEvents); ++e) {
                const int kind = sent.event[e].status & 0xF0, p = sent.event[e].data1 & 0x7F;
                if (kind == 0x80 || (kind == 0x90 && sent.event[e].data2 == 0)) L.held[p >> 6] |= uint64_t(1) << (p & 63);
            }
        }
    L.active = true;
    ++starts_;
    L.epoch = B.epoch.load(std::memory_order_relaxed) + 1;
    L.render = t;
    L.render.playing = true;
    L.render.position = t.position - pre;
    L.loop = t.loop;
    L.loopStart = t.loopStart;
    L.loopEnd = t.loopEnd;
    L.returned = false;
    L.dry = false;
    L.part = 0;
    L.base = int32_t(pre);
    for (TrackSmooth& m : L.smooth) m.set = false;  // jump to the targets, as a play start does
    L.soft = mode != 0;
    L.follow = mode == 2;
    if (!L.soft) L.held[0] = L.held[1] = 0;  // the chain resets its plug-ins at a new epoch; a soft one keeps them
    L.evNext = -1;  // so the first piece chases what sounds there
    L.chaseAt = mode == 2 ? INT64_MIN : t.position;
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

int BridgeStreams::cost(const Snapshot& s, int track, bool input) {
    if (track < 0) return std::max(1, std::min(int(s.tracks.size()), kMaxTracks));
    if (!input || std::size_t(track) >= s.upstream.size()) return 1;
    int n = 1;
    for (const uint64_t w : s.upstream[std::size_t(track)]) n += std::popcount(w);
    return n;
}

void BridgeStreams::fill(int k, const Snapshot& s, int track, const BridgeTempo& tempo, bool urgent) DAW_NONBLOCKING {
    Lane& L = lanes_[k];
    BridgeLink& B = links_[k];
    const bool master = track < 0;
    // A return a live send can reach takes its input too (a send dragged up from zero is heard in it).
    const bool input = master || (std::size_t(track) < s.receives.size() && s.receives[std::size_t(track)]) ||
                       (smooth && std::size_t(track) < s.liveRecv.size() && s.liveRecv[std::size_t(track)]);
    const int latency = std::max(0, B.latency.load(std::memory_order_relaxed));
    const int horizon = std::clamp(std::max(B.horizon.load(std::memory_order_relaxed), latency + 2 * kBridgeBlock),
                                   2 * kBridgeBlock, kBridgeRet - 4 * kBridgeBlock);
    // Short of time below `need`: what is short comes first, from the shared
    // budget. Then up to the horizon: two quanta's worth (about one quantum's
    // worth every quantum, so it never falls behind), plus what the budget has
    // left. While cueing the transport is silent and doesn't move, so the cue
    // spreads over as many quanta as the budget needs.
    const int need = latency + 2 * kBridgeBlock;
    const int32_t ahead = B.sendPos.load(std::memory_order_relaxed) + L.part - B.playPos.load(std::memory_order_relaxed);
    const int target = urgent ? need : horizon;
    if (ahead >= target) return;
    const int c = cost(s, track, input);
    const int free = urgent ? 0 : 2 * Player::kMaxBlock;
    const int budget0 = int(std::min<int64_t>(target - ahead, int64_t(free) + spare_ / c));
    int budget = budget0;
    int32_t w = B.sendW.load(std::memory_order_relaxed);
    while (budget > 0) {
        const int32_t sendPos = B.sendPos.load(std::memory_order_relaxed);
        const int32_t playPos = B.playPos.load(std::memory_order_relaxed);
        BridgeSendSlot& slot = B.send[uint32_t(w) % kBridgeSlots];
        if (L.part == 0) {  // a new block
            if (sendPos >= playPos + target) break;
            if (w - B.sendR.load(std::memory_order_acquire) >= kBridgeSlots) break;  // worker behind
            // A track that others play or send into waits for their processed
            // audio while there is time.
            if (input && !gather(k, s, track, sendPos, cueing_ || sendPos - playPos > latency + 2 * kBridgeBlock))
                break;
            slot.epoch = L.epoch;
            slot.pos = sendPos;
            slot.frames = kBridgeBlock;
            slot.flags = 1 | (L.loop ? 2 : 0) | (L.soft ? 4 : 0);
            slot.sigNum = tempo.sigNum;
            slot.sigDen = tempo.sigDen;
            slot.timeline = double(L.render.position);
            slot.bpm = tempo.bpm;
            slot.beat = slot.bar = 0;
            // The tempo map where the block starts: plug-ins' beat position, tempo and bar follow its steps, ramps
            // and signature changes (an arpeggiator or a synced delay after a tempo change).
            if (tempo.map && !tempo.map->empty()) {
                const double q = tempo.map->quarterAt(slot.timeline);
                slot.beat = q;
                slot.bpm = tempo.map->bpmAt(q);
                tempo.map->barAt(q, slot.sigNum, slot.sigDen, slot.bar);
                slot.flags |= kBridgeHasBeat;
            }
            slot.events = 0;
            // A sidechain (user devices): another track's audio before its plug-ins, at the same moment.
            const int side = master || std::size_t(track) >= s.tracks.size() ? -1 : s.tracks[std::size_t(track)].side;
            slot.side = side >= 0 && side != track && std::size_t(side) < s.tracks.size() ? 1 : 0;
        }
        // Same loop rule as Player::process, so the stream is what playback hears.
        Transport& r = L.render;
        const bool looping = r.loop && r.loopEnd > r.loopStart;
        while (L.part < kBridgeBlock && budget > 0) {
            const int done = L.part;
            const bool inside = looping && r.position < r.loopEnd;
            int n = std::min({kBridgeBlock - done, int(Player::kMaxBlock), budget});
            if (inside) n = int(std::min<int64_t>(n, r.loopEnd - r.position));
            // The pre-roll's last piece ends at the play position, where its notes are struck (#894).
            if (!master && r.position < L.chaseAt) n = int(std::min<int64_t>(n, L.chaseAt - r.position));
            if (master) {  // one piece per quantum of playback, so its peaks are that quantum's
                const int32_t at = slot.pos + done;
                if (at < L.base) n = std::min<int>(n, L.base - at);
                else n = std::min<int>(n, Player::kMaxBlock - (at - L.base) % Player::kMaxBlock);
            }
            // An instrument's notes in this piece (the chain's first plug-in plays them; Player skips their tone).
            if (!master) {
                NoteEvent* ev = slot.event + slot.events;
                const int room = kBridgeEvents - slot.events;
                const bool chase = r.position != L.evNext;
                int k = 0;
                // Let go of what the song doesn't sound here any more: all of it at a jump (the notes sounding
                // there come again with the chase), else what an edit took away.
                // After a loop change (follow) the notes still sounding here hold on: not let go and played again.
                const bool follow = chase && L.follow;
                L.follow = false;
                if (L.held[0] | L.held[1]) {
                    uint64_t keep[2] = {0, 0};
                    if (!chase || follow) soundingPitches(s, track, r.position, keep);
                    for (int h = 0; h < 2; ++h)
                        for (uint64_t go = L.held[h] & ~keep[h]; go && k < room; go &= go - 1) {
                            const int p = h * 64 + std::countr_zero(go);
                            ev[k++] = {0, uint8_t(0x80), uint8_t(p), uint8_t(0), 0};
                            L.held[h] &= ~(uint64_t(1) << (p & 63));
                        }
                }
                const uint64_t still[2] = {follow ? L.held[0] : 0, follow ? L.held[1] : 0};
                // The piece's own events go to scratch first, then into the block as far as it has room (fitEvents).
                NoteEvent* const tmp = evTmp_;
                int m = noteEvents(s, track, r.position, n, tmp, kBridgeEvScratch, chase);
                // The pre-roll (#894): the notes still sounding where playback starts are left out here (their
                // ons and offs); they're struck at the play position, so a slow attack isn't over by then.
                if (r.position < L.chaseAt) {
                    uint64_t hide[2] = {0, 0}, none[2] = {0, 0};
                    NoteEvent scratch[1];
                    coveringNotes(s, track, L.chaseAt, none, scratch, 0, hide);
                    if (hide[0] | hide[1]) {
                        int w = 0;
                        for (int e = 0; e < m; ++e) {
                            const int kind = tmp[e].status & 0xF0, p = tmp[e].data1 & 0x7F;
                            if ((kind == 0x90 || kind == 0x80) && (hide[p >> 6] >> (p & 63) & 1)) continue;
                            tmp[w++] = tmp[e];
                        }
                        m = w;
                    }
                } else {
                    // The notes sounding here that the instrument doesn't hold start now (a chase does that itself):
                    // at the play position after the pre-roll left them out (#894), and a note an edit put under
                    // the playhead, such as an Undo of a deleted note or a paste (#895).
                    if (!chase) {
                        NoteEvent on[128];
                        const int no = coveringNotes(s, track, r.position, L.held, on, 128);
                        // After the frame's offs and controllers, before its ons (noteEvents' order).
                        int at = 0;
                        while (at < m && tmp[at].frame == 0 && (tmp[at].status & 0xF0) != 0x90) ++at;
                        const int fit = std::min(no, int(kBridgeEvScratch) - m);
                        if (fit > 0) {
                            std::move_backward(tmp + at, tmp + m, tmp + m + fit);
                            std::copy(on, on + fit, tmp + at);
                            m += fit;
                        }
                    }
                    L.chaseAt = INT64_MIN;
                }
                if (still[0] | still[1]) {  // the chase's note ons for notes held on: dropped (a note starting here stays)
                    uint64_t starts[2] = {0, 0};
                    NoteEvent here[kBridgeEvents];
                    const int nh = noteEvents(s, track, r.position, 1, here, kBridgeEvents, false);
                    for (int e = 0; e < nh; ++e)
                        if ((here[e].status & 0xF0) == 0x90 && here[e].data2 > 0)
                            starts[(here[e].data1 & 0x7F) >> 6] |= uint64_t(1) << (here[e].data1 & 63);
                    int w = 0;
                    for (int e = 0; e < m; ++e) {
                        const int p = tmp[e].data1 & 0x7F;
                        const bool again = tmp[e].frame == 0 && (tmp[e].status & 0xF0) == 0x90 &&
                                           (still[p >> 6] >> (p & 63) & 1) && !(starts[p >> 6] >> (p & 63) & 1);
                        if (!again) tmp[w++] = tmp[e];
                    }
                    m = w;
                }
                // Note offs may take all the room left; the rest takes the piece's share of it by its frames, so the
                // block's later pieces still have room for their notes (a dense lane early on can't crowd them out).
                int dropped = 0;
                const int free = room - k, share = int(int64_t(free) * n / std::max(1, kBridgeBlock - done));
                k += fitEvents(tmp, m, ev + k, free, dropped, free - share);
                if (dropped) B.eventDrops.fetch_add(dropped, std::memory_order_relaxed);
                L.evNext = r.position + n;
                for (int e = 0; e < k; ++e) {
                    const int kind = ev[e].status & 0xF0, p = ev[e].data1 & 0x7F;
                    const uint64_t bit = uint64_t(1) << (p & 63);
                    if (kind == 0x90 && ev[e].data2 > 0) L.held[p >> 6] |= bit;
                    else if (kind == 0x80 || kind == 0x90) L.held[p >> 6] &= ~bit;
                    ev[e].frame += done;
                }
                slot.events += k;
            }
            if (slot.side)
                Player::renderDry(s, s.tracks[std::size_t(track)].side, r.position, slot.sideLeft + done, slot.sideRight + done, n);
            if (!input) {
                Player::renderDry(s, track, r.position, slot.left + done, slot.right + done, n);
            } else {
                bind(k, s, track, done, n);
                if (master) {
                    float peaks[kMaxTracks];
                    Player::renderMix(s, r.position, slot.left + done, slot.right + done, n, rb_, extTmp_, peaks,
                                      smooth ? L.smooth : nullptr, live);
                    keepPeaks(L, slot.pos + done, n, peaks, int(s.tracks.size()));
                } else
                    Player::renderInput(s, track, r.position, slot.left + done, slot.right + done, n, rb_, extTmp_,
                                        smooth ? L.smooth : nullptr, live);
                std::fill(extTmp_, extTmp_ + kMaxTracks, nullptr);
            }
            r.position += n;
            L.part += n;
            budget -= n;
            if (inside && r.position == r.loopEnd) r.position = r.loopStart;
        }
        if (L.part < kBridgeBlock) break;  // the rest next quantum
        L.part = 0;
        B.sendPos.store(sendPos + kBridgeBlock, std::memory_order_relaxed);
        B.sendW.store(++w, std::memory_order_release);
    }
    spare_ = std::max(0, spare_ - std::max(0, budget0 - budget - free) * c);
}

void BridgeStreams::keepPeaks(const Lane& L, int32_t at, int n, const float* peaks, int tracks) {
    if (at < L.base) {  // the pre-roll isn't played
        n -= L.base - at;
        at = L.base;
    }
    tracks = std::min(tracks, kMaxTracks);
    for (int32_t c = (at - L.base) / Player::kMaxBlock; n > 0 && c <= (at + n - 1 - L.base) / Player::kMaxBlock; ++c) {
        const int64_t tag = (int64_t(L.epoch) << 32) | uint32_t(c);
        float* p = chunkPeaks_[uint32_t(c) % kPeakChunks];
        int64_t& was = chunkTag_[uint32_t(c) % kPeakChunks];
        if (was != tag) {
            std::fill(p, p + tracks, 0.0f);
            was = tag;
        }
        for (int t = 0; t < tracks; ++t) p[t] = std::max(p[t], peaks[t]);
    }
}

bool BridgeStreams::takePeaks(const Lane& L, int32_t at, int n, int tracks) {
    tracks = std::min(tracks, kMaxTracks);
    std::fill(masterPeaks_, masterPeaks_ + tracks, 0.0f);
    if (at < L.base) return false;
    for (int32_t c = (at - L.base) / Player::kMaxBlock; c <= (at + n - 1 - L.base) / Player::kMaxBlock; ++c) {
        if (chunkTag_[uint32_t(c) % kPeakChunks] != ((int64_t(L.epoch) << 32) | uint32_t(c))) return false;
        const float* p = chunkPeaks_[uint32_t(c) % kPeakChunks];
        for (int t = 0; t < tracks; ++t) masterPeaks_[t] = std::max(masterPeaks_[t], p[t]);
    }
    return true;
}

int64_t BridgeStreams::returned(int k) const {
    const int64_t r = links_[k].ret.load(std::memory_order_acquire);
    return int32_t(r >> 32) == lanes_[k].epoch ? int64_t(uint32_t(r)) : -1;
}

bool BridgeStreams::gather(int k, const Snapshot& s, int target, int32_t sendPos, bool mayWait) {
    int32_t* srcAt = lanes_[k].srcAt;
    std::fill(srcAt, srcAt + kBridgeLinks, -1);
    const int32_t playPos = links_[k].playPos.load(std::memory_order_relaxed);
    const int n = std::min(int(s.tracks.size()), kMaxTracks);
    for (int ti = 0; ti < n; ++ti) {
        const TrackPlay& tp = s.tracks[std::size_t(ti)];
        const int j = tp.link;
        if ((target >= 0 && !s.feeds(ti, target)) || j < 0 || j >= kBridgeLinks || j == k || !lanes_[j].active) continue;
        if (srcAt[j] >= 0) continue;  // two tracks on one link: same audio
        // The same moment in lane j's stream.
        const int64_t at = int64_t(sendPos) + links_[j].playPos.load(std::memory_order_relaxed) - playPos;
        const int64_t back = returned(j);
        if (at < 0 || back < 0) continue;  // before that lane started: dry, as it played
        if (at + kBridgeBlock > back) {
            if (mayWait) {
                std::fill(srcAt, srcAt + kBridgeLinks, -1);
                return false;
            }
            continue;  // out of time: dry, as that track plays when it is late
        }
        // Already overwritten, or would be before the block is rendered (it
        // takes up to 8 quanta).
        if (back - at > kBridgeRet - 2 * kBridgeBlock) continue;
        srcAt[j] = int32_t(at);
    }
    return true;
}

void BridgeStreams::bind(int k, const Snapshot& s, int target, int done, int n) {
    const int32_t* srcAt = lanes_[k].srcAt;
    for (int j = 0; j < kBridgeLinks; ++j) {
        if (srcAt[j] < 0) continue;
        for (int i = 0; i < n; ++i) {
            const uint32_t at = uint32_t(srcAt[j] + done + i) % kBridgeRet;
            tmp_[j][i] = links_[j].retLeft[at];
            tmp_[j][Player::kMaxBlock + i] = links_[j].retRight[at];
        }
    }
    const int m = std::min(int(s.tracks.size()), kMaxTracks);
    for (int ti = 0; ti < m; ++ti) {
        const int j = s.tracks[std::size_t(ti)].link;
        if (j >= 0 && j < kBridgeLinks && j != k && srcAt[j] >= 0 && (target < 0 || s.feeds(ti, target)))
            extTmp_[ti] = tmp_[j];
    }
}

bool BridgeStreams::ready(int k, int frames) const {
    const BridgeLink& B = links_[k];
    const int64_t r = B.ret.load(std::memory_order_acquire);
    return int32_t(r >> 32) == lanes_[k].epoch &&
           int64_t(uint32_t(r)) >= int64_t(B.playPos.load(std::memory_order_relaxed)) + frames;
}

int BridgeStreams::cueOf(int k) const {
    const int cue = links_[k].cue.load(std::memory_order_relaxed);
    if (cue <= 0) return 0;
    // A lane that takes this one's audio (a return, a track it plays into,
    // Main) waits for it while it is more than its latency and two blocks
    // ahead of playback, then plays it dry: so the gear's audio must be back
    // that far ahead of playback, plus a block for it to be read.
    int downstream = 0;
    for (int j = 0; j < kBridgeLinks; ++j)
        if (j != k && lanes_[j].active)
            downstream = std::max(downstream, std::max(0, links_[j].latency.load(std::memory_order_relaxed)) + 3 * kBridgeBlock);
    return std::min(cue + downstream, kBridgeRet / 2);
}

bool BridgeStreams::loopRestarts(int k, const Transport& t) const {
    const Lane& L = lanes_[k];
    const BridgeLink& B = links_[k];
    const bool was = L.loop && L.loopEnd > L.loopStart, now = t.loop && t.loopEnd > t.loopStart;
    if (!was && !now) return false;  // bounds moved while the loop is off
    // The stream has the timeline from the play position p to the render
    // position e, one frame after another unless it wrapped at the old end.
    const int64_t ahead = int64_t(B.sendPos.load(std::memory_order_relaxed)) + L.part -
                          B.playPos.load(std::memory_order_relaxed);
    const int64_t p = t.position, e = L.render.position;
    if (e - p != ahead) return true;  // wrapped: playback won't wrap there any more, or elsewhere
    if (!now) return false;
    // Playback wraps at the new end: the stream can follow unless it already
    // went past it (from the pre-roll too, which starts behind p).
    return t.loopEnd > std::min(p, e) && t.loopEnd <= std::max(p, e);
}

void BridgeStreams::keep(int k, const Transport& t, bool restart, bool jump) {
    Lane& L = lanes_[k];
    const bool changed = L.loop != t.loop || L.loopStart != t.loopStart || L.loopEnd != t.loopEnd;
    const int32_t req = links_[k].resetReq.load(std::memory_order_relaxed);
    const bool reset = req == 1, chase = req == 2 && L.active && !restart;
    if (!L.active || reset || chase || (changed && loopRestarts(k, t))) {
        // A play starts the plug-ins fresh; a jump or a loop change while playing keeps them (live edits 6, 9); a
        // chain that dropped blocks (2) keeps them and gets its notes chased again from here, as at a jump.
        start(k, t, restart ? (jump ? 1 : 0) : chase ? 1 : (L.active && !reset ? 2 : 0));
        if (restart) cueing_ = true;
        return;
    }
    if (!changed) return;
    // The audio already sent stays right: the stream follows the new loop from here.
    L.loop = L.render.loop = t.loop;
    L.loopStart = L.render.loopStart = t.loopStart;
    L.loopEnd = L.render.loopEnd = t.loopEnd;
}

bool BridgeStreams::prepare(const Snapshot& s, const Transport& t, bool restart, int frames,
                            const BridgeTempo& tempo, const float** ext, int extSize) DAW_NONBLOCKING {
    const int n = std::min(int(s.tracks.size()), extSize);
    std::fill(ext, ext + n, nullptr);
    bool seen[kBridgeLinks] = {};
    master_ = nullptr;
    peaksOk_ = false;
    const int mk = s.masterLink;
    const bool masterOn = mk >= 0 && mk < kBridgeLinks && links_[mk].on.load(std::memory_order_relaxed);
    bool masterLane = false;
    if (t.playing && !playing_) {
        ++plays_;
        starts_ = 0;
    }
    const bool jump = restart && t.playing && playing_;  // a locate while playing, not a play
    const bool stopping = !t.playing && playing_;
    playing_ = t.playing;
    if (restart) {
        for (auto& L : lanes_) {
            L.was = L.active;
            L.active = false;
        }
        cueing_ = false;
        cued_ = 0;
    }
    if (t.playing) {
        // In routing order: a track before the tracks that take its processed
        // audio; the master last, its input is everything above.
        int order[kBridgeLinks + 1], track[kBridgeLinks + 1], lanes = 0;
        for (const int ti : s.order) {
            if (ti >= n) continue;
            const TrackPlay& tp = s.tracks[std::size_t(ti)];
            const int k = tp.link;
            if (k < 0 || k >= kBridgeLinks || seen[k] || !links_[k].on.load(std::memory_order_relaxed)) continue;
            seen[k] = true;
            keep(k, t, restart, jump);
            order[lanes] = k;
            track[lanes++] = ti;
        }
        if (masterOn && !seen[mk]) {
            seen[mk] = true;
            masterLane = true;
            keep(mk, t, restart, jump);
            order[lanes] = mk;
            track[lanes++] = -1;
        }
        // A jump plays the tracks without plug-ins from the new place at once (live edits 6): the plug-in tracks
        // play dry until their audio is back, then cross into it. With a plug-in on Main everything goes through
        // it, so the output still waits for it.
        if (jump && !masterLane) cueing_ = false;
        spare_ = kCatchUp;
        for (int i = 0; i < lanes; ++i) fill(order[i], s, track[i], tempo, true);
        for (int i = 0; i < lanes; ++i) fill(order[i], s, track[i], tempo, false);
    }
    // Stop (#899): the processed audio that would have played next is still in the return rings; the player fades
    // it out (Player::hold) instead of cutting the plug-ins' sound to the dry clips, which clicked.
    if (stopping) {
        auto back = [&](Lane& L, const BridgeLink& B) {
            const int32_t pos = B.playPos.load(std::memory_order_relaxed);
            for (int i = 0; i < frames; ++i) {
                const uint32_t at = uint32_t(pos + i) % kBridgeRet;
                L.buf[i] = B.retLeft[at];
                L.buf[Player::kMaxBlock + i] = B.retRight[at];
            }
        };
        for (int ti = 0; ti < n; ++ti) {
            const int k = s.tracks[std::size_t(ti)].link;
            if (k < 0 || k >= kBridgeLinks || !lanes_[k].active || lanes_[k].dry || !ready(k, frames)) continue;
            back(lanes_[k], links_[k]);
            ext[ti] = lanes_[k].buf;
        }
        if (mk >= 0 && mk < kBridgeLinks && lanes_[mk].active && !lanes_[mk].dry && ready(mk, frames)) {
            back(lanes_[mk], links_[mk]);
            master_ = lanes_[mk].buf;
        }
    }
    for (int k = 0; k < kBridgeLinks; ++k)
        if (!seen[k]) lanes_[k].active = false;
    if (!t.playing) return true;

    if (cueing_) {
        bool all = true;
        int most = 0;  // the longest real-time cue: the wait may last that much longer
        for (int k = 0; k < kBridgeLinks; ++k) {
            if (!lanes_[k].active) continue;
            const int cue = cueOf(k);
            most = std::max(most, cue);
            if (!ready(k, std::max(kBridgeBlock, cue))) all = false;
        }
        cued_ += frames;
        if (!all && cued_ < kCueMax + most) return false;
        cueing_ = false;
    }

    // Where a lane switches between processed and dry (or silent) audio,
    // the switch is smoothed over this quantum instead of cut (Ardour
    // comparison 2026-10-29): into dry, the step from the last sample heard
    // is ramped away; back to processed, dry crossfades into it. Not across
    // a loop wrap, where the dry render would need the loop.
    const bool smooth = !(t.loop && t.loopEnd > t.loopStart && t.position < t.loopEnd && t.position + frames > t.loopEnd);
    auto heard = [&](Lane& L) { L.lastL = L.buf[frames - 1]; L.lastR = L.buf[Player::kMaxBlock + frames - 1]; };
    auto rampFrom = [&](Lane& L) {  // buf starts at the last sample heard and eases into its own audio
        const float dl = L.lastL - L.buf[0], dr = L.lastR - L.buf[Player::kMaxBlock];
        for (int i = 0; i < frames; ++i) {
            const float w = 1.0f - float(i + 1) / float(frames);
            L.buf[i] += dl * w;
            L.buf[Player::kMaxBlock + i] += dr * w;
        }
    };
    auto crossFrom = [&](Lane& L, const float* dry) {  // dry (or silence) into the processed audio in buf
        for (int i = 0; i < frames; ++i) {
            const float x = float(i + 1) / float(frames);
            L.buf[i] = L.buf[i] * x + (dry ? dry[i] * (1.0f - x) : 0.0f);
            L.buf[Player::kMaxBlock + i] = L.buf[Player::kMaxBlock + i] * x + (dry ? dry[Player::kMaxBlock + i] * (1.0f - x) : 0.0f);
        }
    };
    auto readBack = [&](Lane& L, BridgeLink& B) {
        const int32_t pos = B.playPos.load(std::memory_order_relaxed);
        for (int i = 0; i < frames; ++i) {
            const uint32_t at = uint32_t(pos + i) % kBridgeRet;
            L.buf[i] = B.retLeft[at];
            L.buf[Player::kMaxBlock + i] = B.retRight[at];
        }
        const int32_t ahead = int32_t(uint32_t(B.ret.load(std::memory_order_relaxed))) - pos - frames;
        if (ahead < B.minAhead.load(std::memory_order_relaxed)) B.minAhead.store(ahead, std::memory_order_relaxed);
    };
    float dry[2 * Player::kMaxBlock];

    for (int ti = 0; ti < n; ++ti) {
        const int k = s.tracks[std::size_t(ti)].link;
        if (k < 0 || k >= kBridgeLinks || !lanes_[k].active) continue;
        Lane& L = lanes_[k];
        BridgeLink& B = links_[k];
        const bool isReturn = s.tracks[std::size_t(ti)].ret >= 0;
        if (!ready(k, frames)) {
            const bool wasProcessed = L.returned && !L.dry;
            // One gap counts once, however many quanta it lasts.
            if (!L.dry) (L.returned ? B.dropouts : B.warmup).fetch_add(1, std::memory_order_relaxed);
            L.dry = true;
            if (wasProcessed && smooth) {
                if (isReturn) std::fill(L.buf, L.buf + 2 * Player::kMaxBlock, 0.0f);
                else Player::renderInput(s, ti, t.position, L.buf, L.buf + Player::kMaxBlock, frames, rb_);
                rampFrom(L);
                ext[ti] = L.buf;
                continue;
            }
            if (isReturn) ext[ti] = zero_;  // a return: silence
            continue;  // a track: play the dry clips this quantum
        }
        readBack(L, B);
        if (L.dry && smooth) {  // back from dry (or the first audio of a start)
            if (isReturn) {
                crossFrom(L, nullptr);
            } else {
                Player::renderInput(s, ti, t.position, dry, dry + Player::kMaxBlock, frames, rb_);
                crossFrom(L, dry);
            }
        }
        heard(L);
        ext[ti] = L.buf;
        L.returned = true;
        L.dry = false;
    }
    if (masterLane) {
        Lane& L = lanes_[mk];
        BridgeLink& B = links_[mk];
        if (!ready(mk, frames)) {
            const bool wasProcessed = L.returned && !L.dry;
            if (!L.dry) (L.returned ? B.dropouts : B.warmup).fetch_add(1, std::memory_order_relaxed);  // the mix as it is
            L.dry = true;
            if (wasProcessed && smooth) {
                Player::renderMix(s, t.position, L.buf, L.buf + Player::kMaxBlock, frames, rb_, ext);
                rampFrom(L);
                master_ = L.buf;
                peaksOk_ = takePeaks(L, B.playPos.load(std::memory_order_relaxed), frames, int(s.tracks.size()));
            }
        } else {
            readBack(L, B);
            if (L.dry && smooth) {
                Player::renderMix(s, t.position, dry, dry + Player::kMaxBlock, frames, rb_, ext);
                crossFrom(L, dry);
            }
            heard(L);
            master_ = L.buf;
            peaksOk_ = takePeaks(L, B.playPos.load(std::memory_order_relaxed), frames, int(s.tracks.size()));
            L.returned = true;
            L.dry = false;
        }
    }
    return true;
}

void BridgeStreams::advance(int frames) DAW_NONBLOCKING {
    for (int k = 0; k < kBridgeLinks; ++k)
        if (lanes_[k].active) links_[k].playPos.fetch_add(frames, std::memory_order_relaxed);
}

}  // namespace daw
