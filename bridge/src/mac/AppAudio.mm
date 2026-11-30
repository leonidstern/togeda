// AppAudio.h: ExtAudioFile for decoding, AVAudioRecorder for voice notes.
#include "AppAudio.h"

#import <AVFoundation/AVFoundation.h>
#include <AudioToolbox/AudioToolbox.h>

#include <algorithm>
#include <cmath>
#include <cstdio>

namespace bridge {

namespace {
constexpr int64_t kMostFloats = int64_t(1) << 30;  // 4 GB of floats: about 3 hours of stereo at 48 kHz
std::string why(const char* what, OSStatus s) {
    char line[96];
    std::snprintf(line, sizeof line, "%s (%d)", what, int(s));
    return line;
}
AVAudioRecorder* gRecorder = nil;  // the one voice note recording now (main thread only)
}  // namespace

std::string macDecodeAudio(const std::string& path, std::vector<float>& out, int& rate, int& channels) {
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path.data()), CFIndex(path.size()), false);
    if (!url) return "bad file name";
    ExtAudioFileRef in = nullptr;
    OSStatus s = ExtAudioFileOpenURL(url, &in);
    CFRelease(url);
    if (s) return why("not a sound file Core Audio reads", s);
    const auto done = [&](std::string e) {
        ExtAudioFileDispose(in);
        if (!e.empty()) out.clear();
        return e;
    };
    AudioStreamBasicDescription file{};
    UInt32 n = sizeof file;
    if ((s = ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileDataFormat, &n, &file))) return done(why("can't read its format", s));
    if (file.mChannelsPerFrame < 1 || file.mChannelsPerFrame > 8 || !(file.mSampleRate >= 8000 && file.mSampleRate <= 384000))
        return done("it has more channels than Togeda takes, or no sample rate");
    rate = int(std::lround(file.mSampleRate));
    channels = int(file.mChannelsPerFrame);
    AudioStreamBasicDescription client{};
    client.mSampleRate = file.mSampleRate;
    client.mFormatID = kAudioFormatLinearPCM;
    client.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    client.mChannelsPerFrame = file.mChannelsPerFrame;
    client.mBitsPerChannel = 32;
    client.mBytesPerFrame = client.mBytesPerPacket = 4 * file.mChannelsPerFrame;
    client.mFramesPerPacket = 1;
    if ((s = ExtAudioFileSetProperty(in, kExtAudioFileProperty_ClientDataFormat, sizeof client, &client))) return done(why("can't decode it", s));
    SInt64 frames = 0;
    n = sizeof frames;
    ExtAudioFileGetProperty(in, kExtAudioFileProperty_FileLengthFrames, &n, &frames);
    if (frames > 0 && frames * channels < kMostFloats) out.reserve(size_t(frames) * size_t(channels));
    std::vector<float> buf(size_t(8192) * size_t(channels));
    for (;;) {
        AudioBufferList list;
        list.mNumberBuffers = 1;
        list.mBuffers[0].mNumberChannels = UInt32(channels);
        list.mBuffers[0].mDataByteSize = UInt32(buf.size() * sizeof(float));
        list.mBuffers[0].mData = buf.data();
        UInt32 got = 8192;
        if ((s = ExtAudioFileRead(in, &got, &list))) return done(why("it stopped decoding part way", s));
        if (got == 0) break;
        if (int64_t(out.size()) + int64_t(got) * channels > kMostFloats) return done("it's too long");
        out.insert(out.end(), buf.begin(), buf.begin() + size_t(got) * size_t(channels));
    }
    return done(out.empty() ? "it has no sound" : "");
}

void macVoiceStart(const std::string& m4a, double most, std::function<void(std::string)> done) {
    auto go = [m4a, most, done] {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (gRecorder) [gRecorder stop];
            NSDictionary* settings = @{
                AVFormatIDKey : @(kAudioFormatMPEG4AAC),
                AVSampleRateKey : @48000,
                AVNumberOfChannelsKey : @1,
                AVEncoderBitRateKey : @32000,  // web/src/arrange/voice.ts KBPS
            };
            NSError* error = nil;
            NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:m4a.c_str()]];
            AVAudioRecorder* r = [[AVAudioRecorder alloc] initWithURL:url settings:settings error:&error];
            if (!r || error) {
                gRecorder = nil;
                done("Togeda couldn't start recording. Check that a microphone is connected.");
                return;
            }
            r.meteringEnabled = YES;
            if (![r recordForDuration:most]) {
                gRecorder = nil;
                done("Togeda couldn't start recording. Check that a microphone is connected.");
                return;
            }
            gRecorder = r;
            done("");
        });
    };
    // if, not switch: a case label can't jump into the lifetime of go's block captures.
    const AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (status == AVAuthorizationStatusAuthorized) return go();
    if (status == AVAuthorizationStatusNotDetermined) {
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL ok) {
            if (ok) go();
            else dispatch_async(dispatch_get_main_queue(), ^{ done("Togeda isn't allowed to use the microphone. Allow it in System Settings › Privacy & Security › Microphone."); });
        }];
        return;
    }
    done("Togeda isn't allowed to use the microphone. Allow it in System Settings › Privacy & Security › Microphone.");
}

std::pair<float, double> macVoiceLevel() {
    if (!gRecorder) return {0.0f, 0.0};
    [gRecorder updateMeters];
    // As the page's red line: the level a bit over RMS, 0..1 (voice.ts: rms * 4).
    const float db = [gRecorder averagePowerForChannel:0];
    const float level = std::min(1.0f, std::pow(10.0f, db / 20.0f) * 4.0f);
    return {level, gRecorder.isRecording ? gRecorder.currentTime : -1.0};
}

double macVoiceStop() {
    if (!gRecorder) return -1;
    const double secs = gRecorder.currentTime;  // 0 once a recordForDuration ended by itself
    AVAudioRecorder* r = gRecorder;
    gRecorder = nil;
    [r stop];
    if (secs > 0) return secs;
    // Ended by itself at the most: the file's own length.
    AVURLAsset* a = [AVURLAsset URLAssetWithURL:r.url options:nil];
    const double len = CMTimeGetSeconds(a.duration);
    return std::isfinite(len) && len > 0 ? len : -1;
}

}  // namespace bridge
