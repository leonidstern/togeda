// M4a.h: ExtAudioFile reads the WAV as floats and writes AAC through its own converter.
#include "M4a.h"

#include <AudioToolbox/AudioToolbox.h>
#include <CoreFoundation/CoreFoundation.h>

#include <cstdio>
#include <vector>

namespace bridge {

namespace {
constexpr UInt32 kBitRate = 256000;  // web/src/arrange/m4a.ts (deleted with the web editor) M4A_KBPS

CFURLRef url(const std::string& path) {
    return CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path.data()), CFIndex(path.size()), false);
}
std::string why(const char* what, OSStatus s) {
    char line[96];
    std::snprintf(line, sizeof line, "%s (%d)", what, int(s));
    return line;
}
}  // namespace

std::string macM4a(const std::string& wav, const std::string& m4a) {
    CFURLRef from = url(wav), to = url(m4a);
    ExtAudioFileRef in = nullptr, out = nullptr;
    std::string error;
    const auto done = [&](std::string e) {
        if (in) ExtAudioFileDispose(in);
        if (out) ExtAudioFileDispose(out);
        if (!e.empty()) std::remove(m4a.c_str());
        if (from) CFRelease(from);
        if (to) CFRelease(to);
        return e;
    };
    if (!from || !to) return done("bad file name");
    OSStatus s = ExtAudioFileOpenURL(from, &in);
    if (s) return done(why("can't read the mix", s));
    AudioStreamBasicDescription file{};
    UInt32 size = sizeof file;
    if ((s = ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileDataFormat, &size, &file))) return done(why("can't read the mix", s));
    const UInt32 channels = file.mChannelsPerFrame == 1 ? 1 : 2;
    AudioStreamBasicDescription pcm{};
    pcm.mSampleRate = file.mSampleRate;
    pcm.mFormatID = kAudioFormatLinearPCM;
    pcm.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    pcm.mChannelsPerFrame = channels;
    pcm.mBitsPerChannel = 32;
    pcm.mBytesPerFrame = pcm.mBytesPerPacket = 4 * channels;
    pcm.mFramesPerPacket = 1;
    if ((s = ExtAudioFileSetProperty(in, kExtAudioFileProperty_ClientDataFormat, sizeof pcm, &pcm))) return done(why("can't read the mix", s));

    AudioStreamBasicDescription aac{};
    aac.mSampleRate = file.mSampleRate;
    aac.mFormatID = kAudioFormatMPEG4AAC;
    aac.mChannelsPerFrame = channels;
    if ((s = ExtAudioFileCreateWithURL(to, kAudioFileM4AType, &aac, nullptr, kAudioFileFlags_EraseFile, &out))) return done(why("can't make the M4A", s));
    if ((s = ExtAudioFileSetProperty(out, kExtAudioFileProperty_ClientDataFormat, sizeof pcm, &pcm))) return done(why("can't make the M4A", s));
    // The bit rate on the file's own converter, then the file takes the converter's new settings.
    AudioConverterRef conv = nullptr;
    size = sizeof conv;
    if (!ExtAudioFileGetProperty(out, kExtAudioFileProperty_AudioConverter, &size, &conv) && conv) {
        UInt32 rate = kBitRate;
        AudioConverterSetProperty(conv, kAudioConverterEncodeBitRate, sizeof rate, &rate);
        CFArrayRef config = nullptr;
        ExtAudioFileSetProperty(out, kExtAudioFileProperty_ConverterConfig, sizeof config, &config);
    }
    constexpr UInt32 kFrames = 8192;
    std::vector<float> buf(size_t(kFrames) * channels);
    for (;;) {
        AudioBufferList list{};
        list.mNumberBuffers = 1;
        list.mBuffers[0].mNumberChannels = channels;
        list.mBuffers[0].mDataByteSize = UInt32(buf.size() * sizeof(float));
        list.mBuffers[0].mData = buf.data();
        UInt32 n = kFrames;
        if ((s = ExtAudioFileRead(in, &n, &list))) return done(why("can't read the mix", s));
        if (n == 0) break;
        if ((s = ExtAudioFileWrite(out, n, &list))) return done(why("can't write the M4A", s));
    }
    // Disposing writes the rest and the file's header; a failure there is a file that isn't whole.
    s = ExtAudioFileDispose(out);
    out = nullptr;
    if (s) return done(why("can't finish the M4A", s));
    return done("");
}

}  // namespace bridge
