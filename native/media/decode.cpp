// Decoders for ENG-54's R1 list: WAV (incl. RF64, extensible, float), AIFF
// and AIFC (uncompressed), FLAC, MP3. dr_libs does the format work; this file
// sniffs the format, applies the ENG-57 limits and reads BWF time (ENG-55).
#include <cmath>
#include <algorithm>
#include <cstring>
#include <vector>

#define DR_WAV_IMPLEMENTATION
#define DR_WAV_NO_STDIO
#define DR_FLAC_IMPLEMENTATION
#define DR_FLAC_NO_STDIO
#define DR_FLAC_NO_OGG
#define DR_MP3_IMPLEMENTATION
#define DR_MP3_NO_STDIO
#include "dr_flac.h"
#include "dr_mp3.h"
#include "dr_wav.h"

#include "daw/media.h"

namespace daw::media {

const char* formatName(Format f) {
    switch (f) {
        case Format::Wav: return "wav";
        case Format::Aiff: return "aiff";
        case Format::Flac: return "flac";
        case Format::Mp3: return "mp3";
        default: return "unknown";
    }
}

size_t MemoryReader::read(void* dst, size_t size) {
    size_t n = std::min(size, size_ - pos_);
    std::memcpy(dst, data_ + pos_, n);
    pos_ += n;
    return n;
}

bool MemoryReader::seek(int64_t offset, int origin) {
    int64_t base = origin == 0 ? 0 : origin == 1 ? int64_t(pos_) : int64_t(size_);
    int64_t p = base + offset;
    if (p < 0 || p > int64_t(size_)) return false;
    pos_ = size_t(p);
    return true;
}

namespace {

// dr_libs callbacks; all three libraries use the same shapes and seek order.
size_t onRead(void* r, void* dst, size_t n) { return static_cast<Reader*>(r)->read(dst, n); }
template <typename Origin>
unsigned onSeek(void* r, int offset, Origin origin) {
    return static_cast<Reader*>(r)->seek(offset, int(origin)) ? 1 : 0;
}
template <typename I64>
unsigned onTell(void* r, I64* cursor) {
    *cursor = static_cast<Reader*>(r)->tell();
    return *cursor >= 0;
}

class WavDecoder : public Decoder {
public:
    ~WavDecoder() override {
        if (open_) drwav_uninit(&wav_);
    }
    bool open(Reader& r) {
        // RF64 past 4 GB (deeper recs 11): dr_wav, reading metadata, skips the data chunk by its 32-bit size
        // (0xFFFFFFFF), lands inside the samples and reads them as chunks until it gives up. While it opens, a
        // forward seek of 2 GB or more (only ever that skip) fails here, so it stops at the data chunk as it does
        // for a smaller file; RF64's own chunks (ds64, fmt, bext) come before the data.
        uint8_t head[4] = {};
        const size_t got = r.read(head, 4);
        if (!r.seek(0, 0)) return false;
        guard_.inner = &r;
        guard_.on = got == 4 && (!std::memcmp(head, "RF64", 4) || !std::memcmp(head, "BW64", 4));
        const bool ok = drwav_init_with_metadata(&wav_, onRead, onSeek<drwav_seek_origin>, onTell<drwav_int64>, &guard_, 0, nullptr);
        guard_.on = false;
        if (!ok) return false;
        open_ = true;
        info_.format = wav_.container == drwav_container_aiff ? Format::Aiff : Format::Wav;
        info_.rate = wav_.sampleRate;
        info_.channels = wav_.channels;
        info_.frames = wav_.totalPCMFrameCount;
        info_.bits = wav_.bitsPerSample;
        info_.floatSamples = wav_.translatedFormatTag == DR_WAVE_FORMAT_IEEE_FLOAT;
        for (drwav_uint32 i = 0; i < wav_.metadataCount; ++i)
            if (wav_.pMetadata[i].type == drwav_metadata_type_bext)
                info_.bwfTimeRef = int64_t(wav_.pMetadata[i].data.bext.timeReference);
        return true;
    }
    size_t read(float* out, size_t frames) override {
        const size_t n = size_t(drwav_read_pcm_frames_f32(&wav_, frames, out));
        // A damaged float file can hold NaN or infinity, which would silence or blow up everything mixed with it
        // (media-corpus-test): those samples play as silence. Finite values stay exactly as they are.
        if (info_.floatSamples)
            for (size_t i = 0, k = n * info_.channels; i < k; ++i)
                if (!std::isfinite(out[i])) out[i] = 0.0f;
        return n;
    }
    bool seekFrame(uint64_t frame) override { return drwav_seek_to_pcm_frame(&wav_, frame) == DRWAV_TRUE; }

private:
    // The reader dr_wav reads through (it keeps a pointer to it): `on` only while it opens.
    struct Guard : Reader {
        Reader* inner = nullptr;
        bool on = false;
        size_t read(void* dst, size_t n) override { return inner->read(dst, n); }
        bool seek(int64_t offset, int origin) override { return !(on && origin == 1 && offset >= 0x7FFFFFFF) && inner->seek(offset, origin); }
        int64_t tell() override { return inner->tell(); }
    };
    Guard guard_;
    drwav wav_{};
    bool open_ = false;
};

class FlacDecoder : public Decoder {
public:
    ~FlacDecoder() override {
        if (flac_) drflac_close(flac_);
    }
    bool open(Reader& r) {
        flac_ = drflac_open(onRead, onSeek<drflac_seek_origin>, onTell<drflac_int64>, &r, nullptr);
        if (!flac_) return false;
        info_.format = Format::Flac;
        info_.rate = flac_->sampleRate;
        info_.channels = flac_->channels;
        info_.frames = flac_->totalPCMFrameCount;
        info_.bits = flac_->bitsPerSample;
        return true;
    }
    size_t read(float* out, size_t frames) override {
        return size_t(drflac_read_pcm_frames_f32(flac_, frames, out));
    }
    bool seekFrame(uint64_t frame) override { return drflac_seek_to_pcm_frame(flac_, frame) == DRFLAC_TRUE; }

private:
    drflac* flac_ = nullptr;
};

class Mp3Decoder : public Decoder {
public:
    ~Mp3Decoder() override {
        if (open_) drmp3_uninit(&mp3_);
    }
    bool open(Reader& r) {
        if (!drmp3_init(&mp3_, onRead, onSeek<drmp3_seek_origin>, onTell<drmp3_int64>, nullptr, &r,
                        nullptr))
            return false;
        open_ = true;
        info_.format = Format::Mp3;
        info_.rate = mp3_.sampleRate;
        info_.channels = mp3_.channels;
        // Scans every frame header, then rewinds.
        info_.frames = drmp3_get_pcm_frame_count(&mp3_);
        return info_.frames > 0;
    }
    size_t read(float* out, size_t frames) override {
        return size_t(drmp3_read_pcm_frames_f32(&mp3_, frames, out));
    }
    // dr_mp3 alone seeks by decoding every frame before the target (a 2-hour file's 15% mark took seconds). A seek
    // table first, from the frame headers only (no decoding, about a point every 5 s), so a seek decodes a few frames.
    bool seekFrame(uint64_t frame) override {
        if (!tabled_) {
            tabled_ = true;
            drmp3_uint32 n = drmp3_uint32(std::clamp<uint64_t>(info_.frames / (uint64_t(info_.rate) * 5), 1, 4096));
            seek_.resize(n);
            if (drmp3_calculate_seek_points(&mp3_, &n, seek_.data()) && n > 0) seek_.resize(n), drmp3_bind_seek_table(&mp3_, n, seek_.data());
            else seek_.clear();
        }
        return drmp3_seek_to_pcm_frame(&mp3_, frame) == DRMP3_TRUE;
    }

private:
    drmp3 mp3_{};
    bool open_ = false;
    bool tabled_ = false;
    std::vector<drmp3_seek_point> seek_;  // bound to mp3_: lives as long as it
};

Format sniff(const uint8_t* h, size_t n) {
    if (n >= 12 && (!std::memcmp(h, "RIFF", 4) || !std::memcmp(h, "RF64", 4) ||
                    !std::memcmp(h, "BW64", 4)) && !std::memcmp(h + 8, "WAVE", 4))
        return Format::Wav;
    if (n >= 12 && !std::memcmp(h, "FORM", 4) &&
        (!std::memcmp(h + 8, "AIFF", 4) || !std::memcmp(h + 8, "AIFC", 4)))
        return Format::Aiff;
    if (n >= 4 && !std::memcmp(h, "fLaC", 4)) return Format::Flac;
    if (n >= 3 && !std::memcmp(h, "ID3", 3)) return Format::Mp3;
    if (n >= 2 && h[0] == 0xFF && (h[1] & 0xE0) == 0xE0) return Format::Mp3;
    return Format::Unknown;
}

}  // namespace

std::unique_ptr<Decoder> Decoder::open(Reader& reader, std::string& error) {
    uint8_t head[12] = {};
    size_t n = reader.read(head, sizeof head);
    if (!reader.seek(0, 0)) {
        error = "unreadable";
        return nullptr;
    }
    std::unique_ptr<Decoder> dec;
    bool ok = false;
    switch (sniff(head, n)) {
        case Format::Wav:
        case Format::Aiff: {
            auto d = std::make_unique<WavDecoder>();
            ok = d->open(reader);
            dec = std::move(d);
            break;
        }
        case Format::Flac: {
            auto d = std::make_unique<FlacDecoder>();
            ok = d->open(reader);
            dec = std::move(d);
            break;
        }
        case Format::Mp3: {
            auto d = std::make_unique<Mp3Decoder>();
            ok = d->open(reader);
            dec = std::move(d);
            break;
        }
        default:
            error = "unsupported format";
            return nullptr;
    }
    if (!ok) {
        error = "corrupt or unsupported encoding";
        return nullptr;
    }
    const AudioInfo& i = dec->info();
    if (i.rate < 8000 || i.rate > 384000 || i.channels == 0 || i.channels > 32) {
        error = "unsupported rate or channel count";
        return nullptr;
    }
    if (double(i.frames) / i.rate > kMaxSeconds) {
        error = "longer than 3 hours";
        return nullptr;
    }
    return dec;
}

}  // namespace daw::media
