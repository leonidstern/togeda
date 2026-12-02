// Recorded takes as 24-bit FLAC (ENG-80, CD-85). libFLAC's verify mode
// decodes every frame again and compares it with the input, which is the
// "FLAC decodes to the same 24-bit samples" check before the float take is
// deleted.
#include <FLAC/stream_encoder.h>

#include <algorithm>
#include <cmath>
#include <cstring>

#include "daw/media.h"
#include "daw/simd.h"

namespace daw::media {

int32_t toPcm24(float x) {
    if (std::isnan(x)) return 0;
    double v = std::nearbyint(double(x) * 8388608.0);
    return int32_t(std::clamp(v, -8388608.0, 8388607.0));
}

struct FlacCallbacks {
    static FLAC__StreamEncoderWriteStatus write(const FLAC__StreamEncoder*, const FLAC__byte buf[],
                                                size_t bytes, uint32_t, uint32_t, void* client) {
        auto* self = static_cast<FlacEncoder*>(client);
        auto& out = self->out_;
        if (self->pos_ + bytes > out.size()) out.resize(self->pos_ + bytes);
        std::memcpy(out.data() + self->pos_, buf, bytes);
        self->pos_ += bytes;
        return FLAC__STREAM_ENCODER_WRITE_STATUS_OK;
    }
    static FLAC__StreamEncoderSeekStatus seek(const FLAC__StreamEncoder*, FLAC__uint64 offset,
                                              void* client) {
        auto* self = static_cast<FlacEncoder*>(client);
        if (offset > self->out_.size()) return FLAC__STREAM_ENCODER_SEEK_STATUS_ERROR;
        self->pos_ = size_t(offset);
        return FLAC__STREAM_ENCODER_SEEK_STATUS_OK;
    }
    static FLAC__StreamEncoderTellStatus tell(const FLAC__StreamEncoder*, FLAC__uint64* offset,
                                              void* client) {
        *offset = static_cast<FlacEncoder*>(client)->pos_;
        return FLAC__STREAM_ENCODER_TELL_STATUS_OK;
    }
};

FlacEncoder::FlacEncoder(uint32_t rate, uint32_t channels) : channels_(channels) {
    auto* e = FLAC__stream_encoder_new();
    enc_ = e;
    if (!e) return;
    FLAC__stream_encoder_set_verify(e, true);
    FLAC__stream_encoder_set_compression_level(e, 5);
    FLAC__stream_encoder_set_channels(e, channels);
    FLAC__stream_encoder_set_bits_per_sample(e, 24);
    FLAC__stream_encoder_set_sample_rate(e, rate);
    ok_ = FLAC__stream_encoder_init_stream(e, FlacCallbacks::write, FlacCallbacks::seek,
                                           FlacCallbacks::tell, nullptr,
                                           this) == FLAC__STREAM_ENCODER_INIT_STATUS_OK;
}

FlacEncoder::~FlacEncoder() {
    if (enc_) FLAC__stream_encoder_delete(static_cast<FLAC__StreamEncoder*>(enc_));
}

bool FlacEncoder::add(const float* in, size_t frames) {
    if (!ok_) return false;
    // toPcm24 of each sample, NEON on a Mac (simd.h): a NaN as 0, then rounded and clamped four at a time.
    const size_t n = frames * channels_;
    scratch_.resize(n);
    float run[1024];
    for (size_t at = 0; at < n; at += 1024) {
        const size_t m = std::min<size_t>(1024, n - at);
        for (size_t i = 0; i < m; ++i) run[i] = std::isnan(in[at + i]) ? 0.0f : in[at + i];
        simd::toInt24(run, m, scratch_.data() + at);
    }
    ok_ = FLAC__stream_encoder_process_interleaved(static_cast<FLAC__StreamEncoder*>(enc_),
                                                   scratch_.data(), uint32_t(frames));
    return ok_;
}

std::vector<uint8_t> FlacEncoder::finish(std::string& error) {
    auto* e = static_cast<FLAC__StreamEncoder*>(enc_);
    if (!e) {
        error = "no encoder";
        return {};
    }
    bool done = FLAC__stream_encoder_finish(e);
    if (!ok_ || !done) {
        auto state = FLAC__stream_encoder_get_state(e);
        error = state == FLAC__STREAM_ENCODER_VERIFY_MISMATCH_IN_AUDIO_DATA
                    ? "verify mismatch"
                    : FLAC__StreamEncoderStateString[state];
        return {};
    }
    return std::move(out_);
}

}  // namespace daw::media
