// daw-media: the media-jobs side of the media library (CD-79, CD-81).
//
//   daw-media derive <input> <peaks-out> <proxy-out>
//   daw-media check-proxy <input>
//
// Decodes the input once, writes peaks-v1 and opus-v1, and prints one JSON
// line: {"format","rate","channels","frames","bits","float","bwf"}. An output
// given as "-" is not made: a solo project's upload gets its peaks only, and
// its proxy later, once the project is shared (media-jobs). An input
// that is not valid audio prints {"error": "..."} and exits with 2; other
// failures exit with 1.
//
// check-proxy: a quick copy a Mac made (opus-v1, cloud upload pick 5) must
// decode whole; prints {"format":"opus-v1","rate":48000,"channels","frames"},
// or {"error"} and exits with 2.
#include <cstdio>
#include <memory>
#include <string>
#include <vector>

#include "daw/media.h"

using namespace daw::media;

namespace {

class FileReader : public Reader {
public:
    explicit FileReader(FILE* f) : f_(f) {}
    size_t read(void* dst, size_t n) override { return std::fread(dst, 1, n, f_); }
    bool seek(int64_t off, int origin) override {
        return fseeko(f_, off, origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END) == 0;
    }
    int64_t tell() override { return ftello(f_); }

private:
    FILE* f_;
};

bool writeFile(const char* path, const std::vector<uint8_t>& data) {
    FILE* f = std::fopen(path, "wb");
    if (!f) return false;
    bool ok = std::fwrite(data.data(), 1, data.size(), f) == data.size();
    return std::fclose(f) == 0 && ok;
}

int invalid(const std::string& why) {
    std::printf("{\"error\":\"%s\"}\n", why.c_str());
    return 2;
}


int checkProxy(const char* path) {
    FILE* f = std::fopen(path, "rb");
    if (!f) {
        std::perror(path);
        return 1;
    }
    std::vector<uint8_t> data;
    uint8_t buf[1 << 16];
    for (size_t n; (n = std::fread(buf, 1, sizeof buf, f)) > 0;) {
        data.insert(data.end(), buf, buf + n);
        if (data.size() > (size_t(512) << 20)) {
            std::fclose(f);
            return invalid("larger than 512 MB");
        }
    }
    std::fclose(f);
    uint32_t channels = 0;
    std::vector<float> pcm;
    if (!decodeProxy(data.data(), data.size(), channels, pcm) || channels == 0 || pcm.empty()) return invalid("not an opus-v1 file");
    std::printf("{\"format\":\"opus-v1\",\"rate\":48000,\"channels\":%u,\"frames\":%llu}\n", channels,
                (unsigned long long)(pcm.size() / channels));
    return 0;
}

}  // namespace

int main(int argc, char** argv) {
    if (argc == 3 && std::string(argv[1]) == "check-proxy") return checkProxy(argv[2]);
    if (argc != 5 || std::string(argv[1]) != "derive") {
        std::fprintf(stderr, "usage: daw-media derive <input> <peaks-out> <proxy-out>\n");
        return 1;
    }
    FILE* f = std::fopen(argv[2], "rb");
    if (!f) {
        std::perror(argv[2]);
        return 1;
    }
    FileReader reader(f);
    reader.seek(0, 2);
    if (uint64_t(reader.tell()) > kMaxFileBytes) return invalid("larger than 2 GB");
    reader.seek(0, 0);

    std::string error;
    auto dec = Decoder::open(reader, error);
    if (!dec) return invalid(error);
    const AudioInfo info = dec->info();

    const bool wantPeaks = std::string(argv[3]) != "-", wantProxy = std::string(argv[4]) != "-";
    PeakBuilder peaks(info.channels);
    std::unique_ptr<ProxyEncoder> proxy;
    if (wantProxy) {
        proxy = std::make_unique<ProxyEncoder>(info.rate, info.channels);
        if (!proxy->ok()) return invalid("proxy encoder failed");
    }
    std::vector<float> buf(size_t(16384) * info.channels);
    uint64_t frames = 0;
    for (size_t n; (n = dec->read(buf.data(), 16384)) > 0;) {
        if (wantPeaks) peaks.add(buf.data(), n);
        if (proxy) proxy->add(buf.data(), n);
        frames += n;
    }
    std::fclose(f);
    if (frames == 0) return invalid("no audio");

    std::vector<uint8_t> proxyBytes;
    if (proxy) {
        proxyBytes = proxy->finish();
        if (proxyBytes.empty()) return invalid("proxy encoder failed");
    }
    if ((wantPeaks && !writeFile(argv[3], peaks.finish(info.rate))) ||
        (wantProxy && !writeFile(argv[4], proxyBytes))) {
        std::perror("write");
        return 1;
    }
    std::printf(
        "{\"format\":\"%s\",\"rate\":%u,\"channels\":%u,\"frames\":%llu,\"bits\":%u,"
        "\"float\":%s,\"bwf\":%lld}\n",
        formatName(info.format), info.rate, info.channels, (unsigned long long)frames, info.bits,
        info.floatSamples ? "true" : "false", (long long)info.bwfTimeRef);
    return 0;
}
