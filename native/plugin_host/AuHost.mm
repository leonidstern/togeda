// Audio Unit hosting with Apple's own APIs (AVAudioUnit / AUAudioUnit), AUv2
// and AUv3 effects. Each unit is loaded out of process when macOS can do it
// (kAudioComponentInstantiation_LoadOutOfProcess): a crashing plug-in then
// takes down Apple's AU hosting service, not the bridge, and Intel-only AUv2
// still load on Apple silicon (the service runs them under Rosetta). Units
// that refuse are loaded in process.
//
// Plug-in ids: "AU:<type>:<subtype>:<manufacturer>" (four-char codes), the
// same on every Mac.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <AudioToolbox/AudioToolbox.h>
#import <AudioUnit/AUCocoaUIView.h>
#import <CoreAudioKit/CoreAudioKit.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <map>
#include <mutex>
#include <set>

#include "Front.h"
#include "Host.h"
#include "RemoteHost.h"
#include "daw/sanitize.h"
#include "Util.h"

namespace bridge {
class AuPlugin;
}

@interface DawLatencyObserver : NSObject
@property(nonatomic, copy) void (^onChange)(void);
@end
@implementation DawLatencyObserver
- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary*)change
                       context:(void*)context {
    if (self.onChange) self.onChange();
}
@end

@interface DawEditorWindowDelegate : NSObject <NSWindowDelegate>
@property(nonatomic, copy) void (^onClose)(void);
@end
@implementation DawEditorWindowDelegate
- (void)windowWillClose:(NSNotification*)n {
    if (self.onClose) self.onClose();
}
@end

namespace bridge {

namespace {

std::string fourcc(OSType t) {
    char c[5] = {char(t >> 24), char(t >> 16), char(t >> 8), char(t), 0};
    for (int i = 0; i < 4; ++i)
        if (c[i] == 0) c[i] = ' ';
    return c;
}
OSType fromFourcc(const std::string& s, size_t at) {
    return (OSType(uint8_t(s[at])) << 24) | (OSType(uint8_t(s[at + 1])) << 16) | (OSType(uint8_t(s[at + 2])) << 8) |
           OSType(uint8_t(s[at + 3]));
}
// "AU:aufx:dely:appl"
bool parseId(const std::string& id, AudioComponentDescription& d) {
    if (id.size() != 17 || id.compare(0, 3, "AU:") != 0 || id[7] != ':' || id[12] != ':') return false;
    d = {};
    d.componentType = fromFourcc(id, 3);
    d.componentSubType = fromFourcc(id, 8);
    d.componentManufacturer = fromFourcc(id, 13);
    return true;
}
std::string idOf(const AudioComponentDescription& d) {
    return "AU:" + fourcc(d.componentType) + ":" + fourcc(d.componentSubType) + ":" + fourcc(d.componentManufacturer);
}
std::string utf8(NSString* s) { return s ? std::string(s.UTF8String) : std::string(); }

/** Version 2 units give a unit kind and leave the name to the host. */
std::string unitName(AudioUnitParameterUnit u) {
    switch (u) {
        case kAudioUnitParameterUnit_Hertz: return "Hz";
        case kAudioUnitParameterUnit_Decibels: return "dB";
        case kAudioUnitParameterUnit_Seconds: return "s";
        case kAudioUnitParameterUnit_Milliseconds: return "ms";
        case kAudioUnitParameterUnit_Percent: return "%";
        case kAudioUnitParameterUnit_Cents: return "cents";
        case kAudioUnitParameterUnit_Degrees: return "°";
        case kAudioUnitParameterUnit_BPM: return "BPM";
        case kAudioUnitParameterUnit_Beats: return "beats";
        case kAudioUnitParameterUnit_Octaves: return "oct";
        case kAudioUnitParameterUnit_Ratio: return ":1";
        default: return "";
    }
}

}  // namespace

class AuPlugin final : public Plugin {
public:
    AuPlugin(AVAudioUnit* unit, double rate, int maxFrames) : unit_(unit), au_(unit.AUAudioUnit), rate_(rate) {
        for (auto& b : out_) b.assign(size_t(maxFrames), 0.0f);
        abl_ = static_cast<AudioBufferList*>(calloc(1, sizeof(AudioBufferList) + sizeof(AudioBuffer)));
    }
    ~AuPlugin() override {
        alive_->store(false);  // an editor request still pending must not reach this object
        closeEditor();
        if (token_) [au_.parameterTree removeParameterObserver:token_];
        if (latencyObserver_) [au_ removeObserver:latencyObserver_ forKeyPath:@"latency"];
        if (initialized_) AudioUnitUninitialize(unit_.audioUnit);
        free(abl_);
    }

    // Formats, maximum block, input callback and host timing on the unit itself, then
    // initialise. Rendering goes through the C API (AudioUnitRender with our own input
    // callback): AUAudioUnit's renderBlock on a version 2 unit wrapped by AVAudioUnit
    // returns kAudioUnitErr_NoConnection, because the wrapper leaves its input unconnected.
    bool setup(int maxFrames, std::string& error) {
        AudioUnit u = unit_.audioUnit;
        if (!u) {
            error = "no Audio Unit instance";
            return false;
        }
        // An instrument (a music device, or no audio input): notes in, sound out.
        instrument_ = au_.componentDescription.componentType == kAudioUnitType_MusicDevice || au_.inputBusses.count < 1;
        if ((!instrument_ && au_.inputBusses.count < 1) || au_.outputBusses.count < 1) {
            error = "not an effect with an audio input";
            return false;
        }
        AudioUnitUninitialize(u);
        AVAudioFormat* fmt = [[AVAudioFormat alloc] initStandardFormatWithSampleRate:rate_ channels:2];
        const AudioStreamBasicDescription asbd = *fmt.streamDescription;
        if ((!instrument_ && AudioUnitSetProperty(u, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &asbd, sizeof asbd)) ||
            AudioUnitSetProperty(u, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 0, &asbd, sizeof asbd)) {
            error = instrument_ ? "this instrument has no stereo output" : "this Audio Unit does not take stereo audio";
            return false;
        }
        const UInt32 maxSlice = UInt32(maxFrames);
        AudioUnitSetProperty(u, kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, &maxSlice,
                             sizeof maxSlice);
        AURenderCallbackStruct input = {&AuPlugin::pullInput, this};
        if (OSStatus st = instrument_ ? noErr : AudioUnitSetProperty(u, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0,
                                               &input, sizeof input)) {
            error = "could not connect the Audio Unit's input (" + std::to_string(int(st)) + ")";
            return false;
        }
        HostCallbackInfo host = {};
        host.hostUserData = this;
        host.beatAndTempoProc = &AuPlugin::beatAndTempo;
        host.musicalTimeLocationProc = &AuPlugin::musicalTime;
        host.transportStateProc2 = &AuPlugin::transport;
        AudioUnitSetProperty(u, kAudioUnitProperty_HostCallbacks, kAudioUnitScope_Global, 0, &host, sizeof host);
        if (OSStatus st = AudioUnitInitialize(u)) {
            error = "could not start the Audio Unit (" + std::to_string(int(st)) + ")";
            return false;
        }
        initialized_ = true;

        // Parameters, by index for the browser.
        AuPlugin* me = this;
        params_ = au_.parameterTree.allParameters ?: @[];
        for (NSUInteger i = 0; i < params_.count; ++i) index_[params_[i].address] = int(i);
        // The unit's own global parameter IDs: for these, address == ID (setParam).
        UInt32 size = 0;
        if (AudioUnitGetPropertyInfo(u, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, &size, nullptr) == noErr && size) {
            std::vector<AudioUnitParameterID> ids(size / sizeof(AudioUnitParameterID));
            if (AudioUnitGetProperty(u, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, ids.data(), &size) == noErr)
                for (auto id : ids) global_.insert(AUParameterAddress(id));
        }
        // A gain-reduction meter (Apple's Dynamics Processor: "Compression
        // Amount"), read on the unit we render, like every other value.
        for (AUParameter* p in params_) {
            const bool readOnly = (p.flags & kAudioUnitParameterFlag_MeterReadOnly) || !(p.flags & kAudioUnitParameterFlag_IsWritable);
            if (readOnly && global_.count(p.address) && isReductionMeter(utf8(p.displayName))) {
                meter_ = p;
                meterId_ = AudioUnitParameterID(p.address);
                break;
            }
        }
        token_ = [au_.parameterTree tokenByAddingParameterObserver:^(AUParameterAddress address, AUValue) {
          auto it = me->index_.find(address);
          if (it != me->index_.end() && me->onParamChanged) me->onParamChanged(it->second);
        }];
        latencyObserver_ = [DawLatencyObserver new];
        latencyObserver_.onChange = ^{
          if (me->onLatencyChanged) me->onLatencyChanged();
        };
        [au_ addObserver:latencyObserver_ forKeyPath:@"latency" options:0 context:nullptr];
        return true;
    }

    int latency() override { return int(std::lround(au_.latency * rate_)); }
    double tailSeconds() override { return au_.tailTime; }
    void reset() override {
        AudioUnitReset(unit_.audioUnit, kAudioUnitScope_Global, 0);
        sampleTime_ = 0;
    }

    bool instrument() const override { return instrument_; }
    void midi(const MidiEvent* e, int n) override { pending_ = e, nPending_ = n; }

    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        time_ = t;
        // An instrument's notes for this block, at their frames (MusicDevice's offset into the next render).
        for (int i = 0; i < nPending_; ++i)
            MusicDeviceMIDIEvent(unit_.audioUnit, pending_[i].status, pending_[i].data1, pending_[i].data2,
                                 UInt32(std::clamp(pending_[i].frame, 0, frames - 1)));
        nPending_ = 0;
        in_[0] = left;
        in_[1] = right;
        abl_->mNumberBuffers = 2;
        for (int c = 0; c < 2; ++c) {
            abl_->mBuffers[c].mNumberChannels = 1;
            abl_->mBuffers[c].mDataByteSize = UInt32(frames) * sizeof(float);
            abl_->mBuffers[c].mData = out_[c].data();
            // What it doesn't write comes back as silence, not the last block's output (daw/sanitize.h, recs 22).
            daw::markUnwritten(out_[c].data(), size_t(frames));
        }
        AudioTimeStamp ts = {};
        ts.mSampleTime = sampleTime_;
        ts.mFlags = kAudioTimeStampSampleTimeValid;
        AudioUnitRenderActionFlags flags = 0;
        const OSStatus st = AudioUnitRender(unit_.audioUnit, &flags, &ts, 0, UInt32(frames), abl_);
        sampleTime_ += frames;
        if (st != noErr) {
            if (!renderFailed_.exchange(true)) std::fprintf(stderr, "AU render failed: %d\n", int(st));
            std::snprintf(failure_, sizeof failure_, "error %d from its render", int(st));
            return false;
        }
        float* dst[2] = {left, right};
        for (int c = 0; c < 2; ++c)
            if (abl_->mBuffers[c].mData != dst[c]) memcpy(dst[c], abl_->mBuffers[c].mData, size_t(frames) * sizeof(float));
        return true;
    }

    // The unit pulls the block being processed.
    static OSStatus pullInput(void* ref, AudioUnitRenderActionFlags*, const AudioTimeStamp*, UInt32, UInt32 n,
                              AudioBufferList* io) {
        auto* me = static_cast<AuPlugin*>(ref);
        for (UInt32 c = 0; c < io->mNumberBuffers && c < 2; ++c) {
            if (!io->mBuffers[c].mData) io->mBuffers[c].mData = const_cast<float*>(me->in_[c]);
            else memcpy(io->mBuffers[c].mData, me->in_[c], n * sizeof(float));
            io->mBuffers[c].mDataByteSize = n * sizeof(float);
        }
        return noErr;
    }
    // The host's beat is a quarter note whatever the signature (as Logic and JUCE's AU wrapper read it; a beat of
    // the signature's own denominator ran 6/8 songs at twice the place).
    double beats() const { return quartersOf(time_); }
    static OSStatus beatAndTempo(void* ref, Float64* beat, Float64* tempo) {
        auto* me = static_cast<AuPlugin*>(ref);
        if (beat) *beat = me->beats();
        if (tempo) *tempo = me->time_.bpm;
        return noErr;
    }
    static OSStatus musicalTime(void* ref, UInt32* toNextBeat, Float32* num, UInt32* den, Float64* downbeat) {
        auto* me = static_cast<AuPlugin*>(ref);
        const BlockTime& t = me->time_;
        const double b = me->beats();
        if (toNextBeat) {
            const double frac = b - std::floor(b);
            *toNextBeat = frac == 0 ? 0 : UInt32((1.0 - frac) * 60.0 / t.bpm * t.rate);
        }
        if (num) *num = Float32(t.sigNum);
        if (den) *den = UInt32(t.sigDen);
        if (downbeat) *downbeat = barOf(t, b);
        return noErr;
    }
    static OSStatus transport(void* ref, Boolean* playing, Boolean* recording, Boolean* changed, Float64* sample,
                              Boolean* cycling, Float64* cycleStart, Float64* cycleEnd) {
        auto* me = static_cast<AuPlugin*>(ref);
        const BlockTime& t = me->time_;
        if (playing) *playing = t.playing;
        if (recording) *recording = false;
        if (changed) *changed = false;
        if (sample) *sample = t.sample;
        if (cycling) *cycling = t.looping;
        if (cycleStart) *cycleStart = 0;
        if (cycleEnd) *cycleEnd = 0;
        return noErr;
    }

    // Omnisphere's host automation names (Leo 2026-11-28, "1-2" on its FX control): its AU calls them "Param n";
    // its saved state says what each one is (<ML ID="n" Ch="-1" Kind="16" PID="p0_gpfltc">), so they're named here
    // ("Part 1 Filter Cutoff"), and Togeda's lanes and knobs show those names.
    std::map<long long, std::string> omniNames() {
        std::map<long long, std::string> out;
        if (au_.componentDescription.componentManufacturer != 'GOSW') return out;
        NSDictionary* ci = classInfo() ?: au_.fullState;
        NSData* d = [ci[@"data0"] isKindOfClass:NSData.class] ? ci[@"data0"] : nil;
        if (!d) return out;
        NSString* xml = [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding];
        if (!xml) return out;
        static NSDictionary* words = @{ @"vbr": @"Vibrato Rate", @"vbd": @"Vibrato Depth", @"fltc": @"Filter Cutoff", @"fltr": @"Filter Resonance", @"flte": @"Filter Envelope Depth",
            @"und": @"Unison Detune", @"una": @"Unison Amount", @"aea": @"Amp Attack", @"aed": @"Amp Decay", @"aes": @"Amp Sustain", @"aer": @"Amp Release", @"aev": @"Amp Velocity",
            @"fea": @"Filter Env Attack", @"fed": @"Filter Env Decay", @"fes": @"Filter Env Sustain", @"fer": @"Filter Env Release", @"fev": @"Filter Env Velocity",
            @"amba": @"Ambience Amount", @"ambl": @"Ambience Level", @"tnlo": @"Tone Low", @"tnmid": @"Tone Mid", @"tnhi": @"Tone High", @"lmtr": @"Limiter" };
        NSRegularExpression* re = [NSRegularExpression regularExpressionWithPattern:@"<ML ID=\"(\\d+)\"\\s+Ch=\"-1\"\\s+Kind=\"16\"\\s+PID=\"([^\"]+)\"" options:0 error:nil];
        for (NSTextCheckingResult* m in [re matchesInString:xml options:0 range:NSMakeRange(0, xml.length)]) {
            const long long id = [[xml substringWithRange:[m rangeAtIndex:1]] longLongValue];
            NSString* pid = [xml substringWithRange:[m rangeAtIndex:2]];
            NSString* name = pid;
            if ([pid hasPrefix:@"pLevel"]) name = [NSString stringWithFormat:@"Part %d Level", [[pid substringFromIndex:6] intValue] + 1];
            else if ([pid hasPrefix:@"pPan"]) name = [NSString stringWithFormat:@"Part %d Pan", [[pid substringFromIndex:4] intValue] + 1];
            else if (NSTextCheckingResult* mx = [[NSRegularExpression regularExpressionWithPattern:@"^FX_MSTR0_(\\d+)_P(\\d+)$" options:0 error:nil] firstMatchInString:pid options:0 range:NSMakeRange(0, pid.length)]) {
                // The Master rack's unit (FX-Omnisphere's one rack; Leo's knob 2026-11-28: PID="FX_MSTR0_0_P6"), slot from 0.
                const int unit = [[pid substringWithRange:[mx rangeAtIndex:1]] intValue];
                NSString* pn = [NSString stringWithFormat:@"P%@", [pid substringWithRange:[mx rangeAtIndex:2]]];
                NSString* type = omniMasterType(xml, unit + 1);
                NSString* nice = type ? omniSettingName(type, pn) : nil;
                name = [NSString stringWithFormat:@"Master %@ %@", type ?: [NSString stringWithFormat:@"FX %d", unit + 1], nice ?: pn];
            }
            else if (NSTextCheckingResult* fx = [[NSRegularExpression regularExpressionWithPattern:@"^p(\\d)_E(\\d)_P(\\d+)$" options:0 error:nil] firstMatchInString:pid options:0 range:NSMakeRange(0, pid.length)]) {
                // A part's FX unit setting: "Part 1 Super Verb Mix", the unit's type from the part's rack and the
                // setting's name from Togeda's measured names (~/.togeda/libraries/omni-units), else P13.
                const int part = [[pid substringWithRange:[fx rangeAtIndex:1]] intValue], unit = [[pid substringWithRange:[fx rangeAtIndex:2]] intValue];
                NSString* pn = [NSString stringWithFormat:@"P%@", [pid substringWithRange:[fx rangeAtIndex:3]]];
                NSString* type = omniUnitType(xml, part, unit);
                NSString* nice = type ? omniSettingName(type, pn) : nil;
                name = [NSString stringWithFormat:@"Part %d %@ %@", part + 1, type ?: [NSString stringWithFormat:@"FX %d", unit], nice ?: pn];
            }
            else if (pid.length > 5 && [pid characterAtIndex:0] == 'p' && [[pid substringWithRange:NSMakeRange(2, 3)] isEqualToString:@"_gp"]) {
                NSString* w = words[[pid substringFromIndex:5]];
                name = [NSString stringWithFormat:@"Part %d %@", [[pid substringWithRange:NSMakeRange(1, 1)] intValue] + 1, w ?: [pid substringFromIndex:5]];
            }
            out[id] = utf8(name);
        }
        return out;
    }

    // The type of unit n (1-4) in part p's own rack (the rack after its layers).
    static NSString* omniUnitType(NSString* xml, int part, int unit) {
        NSRange r = NSMakeRange(0, xml.length);
        for (int k = 0; k <= part; ++k) { r = [xml rangeOfString:@"<SynthEngine" options:0 range:r]; if (r.location == NSNotFound) return nil; r = NSMakeRange(r.location + 1, xml.length - r.location - 1); }
        const NSUInteger at = r.location - 1;
        const NSRange end = [xml rangeOfString:@"</SynthEngine>" options:0 range:NSMakeRange(at, xml.length - at)];
        if (end.location == NSNotFound) return nil;
        const NSRange lastVoice = [xml rangeOfString:@"</VOICE>" options:NSBackwardsSearch range:NSMakeRange(at, end.location - at)];
        if (lastVoice.location == NSNotFound) return nil;
        NSString* rack = [xml substringWithRange:NSMakeRange(lastVoice.location, end.location - lastVoice.location)];
        NSArray* ms = [[NSRegularExpression regularExpressionWithPattern:@"<EFFMODULE Type=\"([^\"]*)\"" options:0 error:nil] matchesInString:rack options:0 range:NSMakeRange(0, rack.length)];
        if (unit < 1 || unit > (int)ms.count) return nil;
        return [rack substringWithRange:[ms[NSUInteger(unit - 1)] rangeAtIndex:1]];
    }
    // The type of unit n (1-4) in the Master rack.
    static NSString* omniMasterType(NSString* xml, int unit) {
        const NSRange a = [xml rangeOfString:@"<MEffRack"];
        if (a.location == NSNotFound) return nil;
        const NSRange z = [xml rangeOfString:@"</MEffRack>" options:0 range:NSMakeRange(a.location, xml.length - a.location)];
        if (z.location == NSNotFound) return nil;
        NSString* rack = [xml substringWithRange:NSMakeRange(a.location, z.location - a.location)];
        NSArray* ms = [[NSRegularExpression regularExpressionWithPattern:@"<EFFMODULE Type=\"([^\"]*)\"" options:0 error:nil] matchesInString:rack options:0 range:NSMakeRange(0, rack.length)];
        if (unit < 1 || unit > (int)ms.count) return nil;
        return [rack substringWithRange:[ms[NSUInteger(unit - 1)] rangeAtIndex:1]];
    }
    static NSString* omniSettingName(NSString* type, NSString* pn) {
        NSString* safe = [[type componentsSeparatedByCharactersInSet:[[NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .+-"] invertedSet]] componentsJoinedByString:@"_"];
        NSString* f = [NSString stringWithFormat:@"%@/.togeda/libraries/omni-units/%@.json", NSHomeDirectory(), safe];
        NSData* d = [NSData dataWithContentsOfFile:f];
        NSDictionary* j = d ? [NSJSONSerialization JSONObjectWithData:d options:0 error:nil] : nil;
        // A name confirmed by a knob assigned in Omnisphere (truth.json, or the unit's own "truth") as it is; a measured one
        // is a guess: "Level?".
        NSData* td = [NSData dataWithContentsOfFile:[NSString stringWithFormat:@"%@/.togeda/libraries/omni-units/truth.json", NSHomeDirectory()]];
        NSDictionary* truth = td ? [NSJSONSerialization JSONObjectWithData:td options:0 error:nil] : nil;
        NSString* sure = [truth[type] isKindOfClass:NSDictionary.class] ? truth[type][pn] : nil;
        if (sure) return sure;
        NSString* n = [j[@"names"] isKindOfClass:NSDictionary.class] ? j[@"names"][pn] : nil;
        if (!n || [n isEqualToString:pn]) return nil;
        NSString* base = [n stringByReplacingOccurrencesOfString:@"\\s\\d+$" withString:@"" options:NSRegularExpressionSearch range:NSMakeRange(0, n.length)];
        return [NSString stringWithFormat:@"%@?", base];
    }

    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        const auto named = omniNames();
        for (NSUInteger i = 0; i < params_.count; ++i) {
            AUParameter* p = params_[i];
            ParamInfo pi;
            pi.index = int(i);
            pi.id = std::to_string(p.address);
            pi.name = utf8(p.displayName);
            if (auto it = named.find((long long)p.address); it != named.end()) pi.name = it->second;
            pi.unit = p.unitName.length ? utf8(p.unitName) : unitName(p.unit);
            paramValue(int(i), pi.value, pi.text);
            // Version 3 parameters don't carry a default; version 2 units say it here.
            AudioUnitParameterInfo info = {};
            UInt32 size = sizeof info;
            const double range = p.maxValue - p.minValue;
            if (range > 0 && AudioUnitGetProperty(unit_.audioUnit, kAudioUnitProperty_ParameterInfo, kAudioUnitScope_Global,
                                                  AudioUnitElement(p.address), &info, &size) == noErr)
                pi.def = float(std::clamp((double(info.defaultValue) - p.minValue) / range, 0.0, 1.0));
            if (p.valueStrings.count) pi.steps = int(p.valueStrings.count);
            else if (p.unit == kAudioUnitParameterUnit_Boolean) pi.steps = 2;
            else if (p.unit == kAudioUnitParameterUnit_Indexed) pi.steps = int(p.maxValue - p.minValue) + 1;
            out.push_back(pi);
        }
        return out;
    }
    // A version 2 unit's parameters go straight to the unit (Leo 2026-10-27: a
    // ValhallaRoom knob changed nothing until its window was open). Through
    // AUParameter, AVAudioUnit's wrapper queues the change for its own render
    // block, which we don't use (see setup); its window then listens for the
    // notification.
    void setParam(int index, float v) override {
        if (index < 0 || NSUInteger(index) >= params_.count) return;
        AUParameter* p = params_[NSUInteger(index)];
        const AUValue value = AUValue(p.minValue + v * (p.maxValue - p.minValue));
        if (global_.count(p.address)) {
            const AudioUnitParameterID id = AudioUnitParameterID(p.address);
            AudioUnitSetParameter(unit_.audioUnit, id, kAudioUnitScope_Global, 0, value, 0);
            AudioUnitParameter ref = {unit_.audioUnit, id, kAudioUnitScope_Global, 0};
            AUParameterListenerNotify(nullptr, nullptr, &ref);
        } else {
            p.value = value;
        }
    }
    bool meter(float& raw) override {
        AudioUnitParameterValue v = 0;
        if (meterId_ == kNoMeter || AudioUnitGetParameter(unit_.audioUnit, meterId_, kAudioUnitScope_Global, 0, &v) != noErr)
            return false;
        raw = v;
        return true;
    }
    float meterDb(float raw) override {
        if (!meter_) return NAN;
        if (meter_.unit == kAudioUnitParameterUnit_Decibels) return raw;
        AUValue v = raw;
        return dbFromText(utf8([meter_ stringFromValue:&v]) + " " + (meter_.unitName.length ? utf8(meter_.unitName) : unitName(meter_.unit)));
    }
    AUValue current(AUParameter* p) {
        AudioUnitParameterValue v = 0;
        if (global_.count(p.address) &&
            AudioUnitGetParameter(unit_.audioUnit, AudioUnitParameterID(p.address), kAudioUnitScope_Global, 0, &v) == noErr)
            return v;
        return p.value;
    }
    bool paramValue(int index, float& v, std::string& text) override {
        if (index < 0 || NSUInteger(index) >= params_.count) return false;
        AUParameter* p = params_[NSUInteger(index)];
        const double range = p.maxValue - p.minValue;
        AUValue now = current(p);
        v = range > 0 ? float((now - p.minValue) / range) : 0.0f;
        text = utf8([p stringFromValue:&now]);
        if (text.empty()) {  // version 2 units often leave it to the host
            char buf[64];
            std::snprintf(buf, sizeof buf, "%.3g", double(now));
            text = buf;
            if (const std::string u = p.unitName.length ? utf8(p.unitName) : unitName(p.unit); !u.empty()) text += " " + u;
        }
        return true;
    }

    // In a plug-in helper the unit is in this process, and AUAudioUnit's fullState hands a version 2 unit's
    // state to the main queue and waits up to a second for it: from the main queue (where the helper runs a
    // chain's messages) that wait always timed out, a second a plug-in (plugin-torture-test, 2026-11-28). The
    // unit's own ClassInfo property does it here, at once.
    NSDictionary* classInfo() {
        if (!inPluginHelper() || !unit_.audioUnit) return nil;
        CFPropertyListRef plist = nullptr;
        UInt32 size = sizeof plist;
        if (AudioUnitGetProperty(unit_.audioUnit, kAudioUnitProperty_ClassInfo, kAudioUnitScope_Global, 0, &plist, &size) != noErr || !plist) return nil;
        return CFBridgingRelease(plist);
    }
    std::vector<uint8_t> state() override {
        NSDictionary* s = classInfo() ?: au_.fullState;
        if (!s) return {};
        NSData* d = [NSPropertyListSerialization dataWithPropertyList:s
                                                               format:NSPropertyListBinaryFormat_v1_0
                                                              options:0
                                                                error:nil];
        if (!d) return {};
        const auto* b = static_cast<const uint8_t*>(d.bytes);
        return std::vector<uint8_t>(b, b + d.length);
    }
    bool setState(const std::vector<uint8_t>& data) override {
        NSData* d = [NSData dataWithBytes:data.data() length:data.size()];
        id plist = [NSPropertyListSerialization propertyListWithData:d options:0 format:nil error:nil];
        if (![plist isKindOfClass:[NSDictionary class]]) return false;
        if (inPluginHelper() && unit_.audioUnit) {
            CFPropertyListRef ref = (__bridge CFPropertyListRef)plist;
            if (AudioUnitSetProperty(unit_.audioUnit, kAudioUnitProperty_ClassInfo, kAudioUnitScope_Global, 0, &ref, sizeof ref) == noErr) {
                // As fullState's setter does: whoever shows the parameters reads them again.
                AudioUnitParameter all = {unit_.audioUnit, kAUParameterListener_AnyParameter, kAudioUnitScope_Global, 0};
                AUParameterListenerNotify(nullptr, nullptr, &all);
                return true;
            }
        }
        au_.fullState = plist;
        return true;
    }

    // The unit's own presets (factoryPresets), then .aupreset files for it in
    // ~/Library and /Library Audio/Presets/<maker>/<name>, where Logic saves
    // them (Leo 2026-10-29: factory presets in the preset menu).
    std::vector<PresetInfo> presets() override {
        std::vector<PresetInfo> out;
        factory_ = au_.factoryPresets ?: @[];
        for (AUAudioUnitPreset* p in factory_) out.push_back({utf8(p.name), "", false});
        std::vector<fs::path> roots;
        if (const char* home = getenv("HOME")) roots.push_back(fs::path(home) / "Library/Audio/Presets");
        roots.push_back("/Library/Audio/Presets");
        files_ = presetFiles(roots, utf8(unit_.manufacturerName), utf8(unit_.name), ".aupreset");
        for (const auto& f : files_) out.push_back({f.name, f.folder, true});
        return out;
    }
    bool loadPreset(int index) override {
        if (index < 0) return false;
        if (NSUInteger(index) < factory_.count) {
            au_.currentPreset = factory_[NSUInteger(index)];
        } else {
            const size_t f = size_t(index) - factory_.count;
            if (f >= files_.size()) return false;
            const std::string data = readFile(files_[f].path);
            if (data.empty() || !setState(std::vector<uint8_t>(data.begin(), data.end()))) return false;
        }
        // Its window and the page read the new values.
        AudioUnitParameter any = {unit_.audioUnit, kAUParameterListener_AnyParameter, kAudioUnitScope_Global, 0};
        AUParameterListenerNotify(nullptr, nullptr, &any);
        if (onParamChanged)
            for (NSUInteger i = 0; i < params_.count; ++i) onParamChanged(int(i));
        return true;
    }

    bool hasEditor() override { return true; }  // a generic panel when the unit has no view

    // Some instruments start their sound engine only once their editor's view exists (Spectrasonics: Omnisphere
    // played nothing, peak 0, until its view was made; with it, sound at once, 2026-11-28). For those the view is
    // made and kept, never put in a window: nothing shows. `then` runs once it's there (or at once for others).
    static bool needsView(const AudioComponentDescription& d) { return d.componentManufacturer == 'GOSW'; }
    void wakeView(std::function<void()> then) {
        if (!needsView(au_.componentDescription)) return then();
        auto done = std::make_shared<std::function<void()>>(std::move(then));
        AuPlugin* me = this;
        const std::shared_ptr<std::atomic<bool>> alive = alive_;
        // On the main thread, with AppKit up (the headless host's helper has no app of its own: one with no Dock
        // icon): the unit makes windows of its own while it builds its view, and AppKit allows that only there.
        dispatch_async(dispatch_get_main_queue(), ^{
          if (!NSApp) { [NSApplication sharedApplication]; NSApp.activationPolicy = NSApplicationActivationPolicyProhibited; }
          [me->au_ requestViewControllerWithCompletionHandler:^(AUViewControllerBase* vc) {
            void (^keep)(void) = ^{
              if (alive->load() && vc) { me->hiddenView_ = vc; (void)vc.view; }
              (*done)();
            };
            if ([NSThread isMainThread]) keep(); else dispatch_async(dispatch_get_main_queue(), keep);
          }];
        });
    }

    void openEditor(const std::string& title) override {
        if (window_) return bringToFront(window_);
        AuPlugin* me = this;
        const std::shared_ptr<std::atomic<bool>> alive = alive_;
        NSString* t = [NSString stringWithUTF8String:title.c_str()];
        [au_ requestViewControllerWithCompletionHandler:^(AUViewControllerBase* vc) {
          dispatch_async(dispatch_get_main_queue(), ^{
            if (!alive->load()) return;  // the unit was removed before its editor arrived
            if (me->window_) return;     // opened by an earlier request meanwhile
            NSView* view = vc ? vc.view : me->cocoaView();
            if (!view) view = [[AUGenericView alloc] initWithAudioUnit:me->unit_.audioUnit];
            me->showWindow(view, vc, t);
          });
        }];
    }
    void closeEditor() override {
        if (!window_) return;
        NSWindow* w = window_;
        window_ = nil;
        delegate_.onClose = nil;
        [w close];
        if (onEditorClosed) onEditorClosed();
    }

private:
    // AUv2 Cocoa view (kAudioUnitProperty_CocoaUI), for units whose view
    // isn't offered through requestViewController.
    NSView* cocoaView() {
        AudioUnit unit = unit_.audioUnit;
        UInt32 size = 0;
        Boolean writable = false;
        if (AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_CocoaUI, kAudioUnitScope_Global, 0, &size, &writable) !=
                noErr ||
            size < sizeof(AudioUnitCocoaViewInfo))
            return nil;
        std::vector<uint8_t> buf(size);
        auto* info = reinterpret_cast<AudioUnitCocoaViewInfo*>(buf.data());
        if (AudioUnitGetProperty(unit, kAudioUnitProperty_CocoaUI, kAudioUnitScope_Global, 0, info, &size) != noErr)
            return nil;
        NSURL* url = (__bridge_transfer NSURL*)info->mCocoaAUViewBundleLocation;
        NSString* cls = (__bridge_transfer NSString*)info->mCocoaAUViewClass[0];
        NSBundle* bundle = url ? [NSBundle bundleWithURL:url] : nil;
        Class c = bundle ? [bundle classNamed:cls] : nil;
        if (!c || ![c conformsToProtocol:@protocol(AUCocoaUIBase)]) return nil;
        id<AUCocoaUIBase> factory = [c new];
        return [factory uiViewForAudioUnit:unit withSize:NSMakeSize(0, 0)];
    }

    void showWindow(NSView* view, AUViewControllerBase* vc, NSString* title) {
        NSSize size = vc && vc.preferredContentSize.width > 0 ? vc.preferredContentSize : view.frame.size;
        if (size.width < 200) size.width = 400;
        if (size.height < 100) size.height = 300;
        NSWindow* w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, size.width, size.height)
                                                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                            NSWindowStyleMaskMiniaturizable
                                                    backing:NSBackingStoreBuffered
                                                      defer:NO];
        w.releasedWhenClosed = NO;
        w.title = title;
        if (vc) w.contentViewController = vc;
        else w.contentView = view;
        vc_ = vc;
        delegate_ = [DawEditorWindowDelegate new];
        AuPlugin* me = this;
        delegate_.onClose = ^{
          me->window_ = nil;
          me->vc_ = nil;
          if (me->onEditorClosed) me->onEditorClosed();
        };
        w.delegate = delegate_;
        placePluginWindow(w, title.UTF8String ?: "");
        window_ = w;
        bringToFront(w);
    }

    AVAudioUnit* unit_;
    AUAudioUnit* au_;
    double rate_;
    bool initialized_ = false;
    AudioBufferList* abl_ = nullptr;
    std::vector<float> out_[2];
    const float* in_[2] = {nullptr, nullptr};
    bool instrument_ = false;
    const MidiEvent* pending_ = nullptr;
    int nPending_ = 0;
    BlockTime time_;
    double sampleTime_ = 0;
    NSArray<AUParameter*>* params_ = @[];
    NSArray<AUAudioUnitPreset*>* factory_ = @[];  // presets(): the unit's own, then files_
    std::vector<PresetFile> files_;
    std::atomic<bool> renderFailed_{false};
    std::shared_ptr<std::atomic<bool>> alive_ = std::make_shared<std::atomic<bool>>(true);
    std::map<AUParameterAddress, int> index_;
    std::set<AUParameterAddress> global_;
    // A gain-reduction meter (Plugin::meter): the parameter for the main
    // thread, its ID for the chain thread.
    static constexpr AudioUnitParameterID kNoMeter = 0xFFFFFFFF;
    AUParameter* meter_ = nil;
    AudioUnitParameterID meterId_ = kNoMeter;
    AUParameterObserverToken token_ = nullptr;
    DawLatencyObserver* latencyObserver_ = nil;
    NSWindow* window_ = nil;
    NSViewController* hiddenView_ = nil;  // wakeView: made, never shown
    AUViewControllerBase* vc_ = nil;
    DawEditorWindowDelegate* delegate_ = nil;
};

class AuHost final : public Host {
public:
    std::string format() const override { return "AU"; }

    std::vector<PluginDesc> list(const std::atomic<bool>&) override {
        std::vector<PluginDesc> out;
        AVAudioUnitComponentManager* m = [AVAudioUnitComponentManager sharedAudioUnitComponentManager];
        // Instruments too (Leo 2026-11-28): the first plug-in of a MIDI track, its notes from the chain.
        for (OSType type : {kAudioUnitType_Effect, kAudioUnitType_MusicEffect, kAudioUnitType_MusicDevice}) {
            AudioComponentDescription d = {};
            d.componentType = type;
            for (AVAudioUnitComponent* c in [m componentsMatchingDescription:d]) {
                PluginDesc p;
                p.id = idOf(c.audioComponentDescription);
                p.format = "AU";
                p.name = utf8(c.name);
                p.vendor = utf8(c.manufacturerName);
                p.version = utf8(c.versionString);
                p.category = type == kAudioUnitType_Effect ? "Effect" : type == kAudioUnitType_MusicEffect ? "Music Effect" : "Instrument";
                for (NSString* tag in c.allTagNames) p.tags += (p.tags.empty() ? "" : "|") + utf8(tag);
                out.push_back(p);
            }
        }
        return out;
    }

    void create(const std::string& id, double rate, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        AudioComponentDescription d;
        if (!parseId(id, d)) return done(nullptr, "not an Audio Unit id");
        auto cb = std::make_shared<std::function<void(std::unique_ptr<Plugin>, std::string)>>(std::move(done));
        // In a plug-in helper (one process per plug-in, RemoteHost.h) the unit is already on its own: it loads
        // in this process (Leo 2026-11-28, speed rec 1: 132 AUs loaded in 11.7 s through Apple's extra
        // out-of-process service, 15 s → 4 s a bounce), and out of process only if that fails (Intel-only
        // units under Rosetta). In the app's or host's own process: out of process first, as before.
        if (inPluginHelper()) return instantiate(d, kAudioComponentInstantiation_LoadInProcess, rate, maxFrames, cb, false, true);
        instantiate(d, kAudioComponentInstantiation_LoadOutOfProcess, rate, maxFrames, cb, true);
    }

private:
    using Done = std::shared_ptr<std::function<void(std::unique_ptr<Plugin>, std::string)>>;
    void instantiate(AudioComponentDescription d, AudioComponentInstantiationOptions opts, double rate,
                     int maxFrames, Done done, bool retryInProcess, bool retryOutOfProcess = false) {
        [AVAudioUnit instantiateWithComponentDescription:d
                                                 options:opts
                                       completionHandler:^(AVAudioUnit* unit, NSError* err) {
          if (!unit) {
              if (retryInProcess) return instantiate(d, 0, rate, maxFrames, done, false);
              if (retryOutOfProcess) return instantiate(d, kAudioComponentInstantiation_LoadOutOfProcess, rate, maxFrames, done, false);
              return (*done)(nullptr, err ? utf8(err.localizedDescription) : "could not load");
          }
          auto p = std::make_unique<AuPlugin>(unit, rate, maxFrames);
          std::string error;
          if (!p->setup(maxFrames, error)) {
              if (retryInProcess) return instantiate(d, 0, rate, maxFrames, done, false);
              if (retryOutOfProcess) return instantiate(d, kAudioComponentInstantiation_LoadOutOfProcess, rate, maxFrames, done, false);
              return (*done)(nullptr, error);
          }
          AuPlugin* raw = p.release();
          raw->wakeView([raw, done] { (*done)(std::unique_ptr<Plugin>(raw), {}); });
        }];
    }
};

std::unique_ptr<Host> makeAuHost() { return std::make_unique<AuHost>(); }

}  // namespace bridge
