// Opus proxies (opus-v1, layout in media.h): what cold open plays before the
// originals arrive (CD-84, ENG-128). Always 48 kHz, 20 ms frames, pre-skip
// stored so the decoded proxy lines up with the original to the frame.
#include <opus.h>

#include <cstring>

#include "daw/media.h"

namespace daw::media {

namespace {

constexpr uint32_t kRate = 48000;
constexpr int kFrame = 960;
constexpr int kBitsPerChannel = 80000;
constexpr size_t kHeader = 32;

void put(std::vector<uint8_t>& o, uint64_t v, int bytes) {
    for (int i = 0; i < bytes; ++i) o.push_back(uint8_t(v >> (8 * i)));
}
uint64_t get(const uint8_t* p, int bytes) {
    uint64_t v = 0;
    for (int i = 0; i < bytes; ++i) v |= uint64_t(p[i]) << (8 * i);
    return v;
}

uint32_t streamsFor(uint32_t channels) { return channels <= 2 ? 1 : channels; }

}  // namespace

ProxyEncoder::ProxyEncoder(uint32_t rate, uint32_t channels)
    : rate_(rate), channels_(channels), resampler_(rate, kRate, channels) {
    const uint32_t streams = streamsFor(channels);
    const int perStream = streams == 1 ? int(channels) : 1;
    ok_ = channels > 0;
    for (uint32_t s = 0; s < streams && ok_; ++s) {
        int err = 0;
        OpusEncoder* e = opus_encoder_create(kRate, perStream, OPUS_APPLICATION_AUDIO, &err);
        if (err != OPUS_OK) {
            ok_ = false;
            break;
        }
        opus_encoder_ctl(e, OPUS_SET_BITRATE(kBitsPerChannel * perStream));
        opus_encoder_ctl(e, OPUS_SET_COMPLEXITY(8));
        opus_int32 lookahead = 0;
        opus_encoder_ctl(e, OPUS_GET_LOOKAHEAD(&lookahead));
        preSkip_ = uint16_t(lookahead);
        encoders_.push_back(e);
    }
}

ProxyEncoder::~ProxyEncoder() {
    for (void* e : encoders_) opus_encoder_destroy(static_cast<OpusEncoder*>(e));
}

void ProxyEncoder::add(const float* in, size_t frames) {
    if (!ok_) return;
    frames_ += frames;
    resampler_.process(in, frames, pending_);
    encodePending(false);
}

void ProxyEncoder::encodePending(bool final) {
    const size_t ch = channels_;
    if (final) {
        // The encoder delays by its lookahead (the pre-skip): pad that much
        // silence so the last source frames come out too.
        size_t have = pending_.size() / ch + preSkip_;
        size_t padded = (have + kFrame - 1) / kFrame * kFrame;
        pending_.resize(padded * ch, 0.0f);
    }
    const size_t whole = pending_.size() / ch / kFrame;
    std::vector<float> mono(kFrame);
    uint8_t packet[4000];
    for (size_t f = 0; f < whole; ++f) {
        const float* pcm = &pending_[f * kFrame * ch];
        for (size_t s = 0; s < encoders_.size(); ++s) {
            auto* e = static_cast<OpusEncoder*>(encoders_[s]);
            opus_int32 n;
            if (encoders_.size() == 1) {
                n = opus_encode_float(e, pcm, kFrame, packet, sizeof packet);
            } else {
                for (int i = 0; i < kFrame; ++i) mono[i] = pcm[i * ch + s];
                n = opus_encode_float(e, mono.data(), kFrame, packet, sizeof packet);
            }
            if (n < 0) {
                ok_ = false;
                return;
            }
            put(out_, uint64_t(n), 2);
            out_.insert(out_.end(), packet, packet + n);
        }
    }
    pending_.erase(pending_.begin(), pending_.begin() + whole * kFrame * ch);
}

std::vector<uint8_t> ProxyEncoder::finish() {
    if (!ok_) return {};
    resampler_.flush(pending_);
    encodePending(true);
    if (!ok_) return {};
    std::vector<uint8_t> file;
    file.reserve(kHeader + out_.size());
    file.insert(file.end(), {'O', 'P', 'X', '1'});
    put(file, rate_, 4);
    put(file, frames_, 8);
    put(file, channels_, 2);
    put(file, encoders_.size(), 2);
    put(file, preSkip_, 2);
    put(file, kFrame, 2);
    put(file, Resampler::outputFrames(frames_, rate_, kRate), 8);
    file.insert(file.end(), out_.begin(), out_.end());
    return file;
}

bool decodeProxy(const uint8_t* data, size_t size, uint32_t& channels, std::vector<float>& out) {
    if (size < kHeader || std::memcmp(data, "OPX1", 4)) return false;
    channels = uint32_t(get(data + 16, 2));
    const uint32_t streams = uint32_t(get(data + 18, 2));
    const uint32_t preSkip = uint32_t(get(data + 20, 2));
    const int frame = int(get(data + 22, 2));
    const uint64_t frames = get(data + 24, 8);
    if (channels == 0 || channels > 64 || streams != streamsFor(channels) || frame != kFrame) return false;
    // A length the packets can't hold is a made-up header (a quick copy comes from a Mac, not from us).
    if (frames > (uint64_t(size - kHeader) / (2 * streams) + 1) * kFrame) return false;
    const int perStream = streams == 1 ? int(channels) : 1;

    std::vector<OpusDecoder*> decs;
    bool ok = true;
    for (uint32_t s = 0; s < streams; ++s) {
        int err = 0;
        decs.push_back(opus_decoder_create(kRate, perStream, &err));
        if (err != OPUS_OK) ok = false;
    }
    out.clear();
    out.reserve(size_t(frames + preSkip + kFrame) * channels);
    std::vector<float> pcm(size_t(kFrame) * channels), part(kFrame * 2);
    size_t pos = kHeader;
    uint64_t skip = preSkip;
    while (ok && pos < size) {
        for (uint32_t s = 0; s < streams && ok; ++s) {
            if (pos + 2 > size) {
                ok = false;
                break;
            }
            size_t len = size_t(get(data + pos, 2));
            pos += 2;
            if (pos + len > size) {
                ok = false;
                break;
            }
            float* dst = streams == 1 ? pcm.data() : part.data();
            int n = opus_decode_float(decs[s], data + pos, opus_int32(len), dst, kFrame, 0);
            pos += len;
            if (n != kFrame) {
                ok = false;
                break;
            }
            if (streams > 1)
                for (int i = 0; i < kFrame; ++i) pcm[size_t(i) * channels + s] = part[i];
        }
        if (!ok) break;
        uint64_t from = std::min<uint64_t>(skip, kFrame);
        skip -= from;
        out.insert(out.end(), pcm.begin() + from * channels, pcm.end());
    }
    for (auto* d : decs) opus_decoder_destroy(d);
    if (!ok || out.size() / channels < frames) return false;
    out.resize(size_t(frames) * channels);
    return true;
}

}  // namespace daw::media
