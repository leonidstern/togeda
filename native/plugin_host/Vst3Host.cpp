#include "Vst3Host.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <map>
#include <mutex>
#include <set>

#include <nlohmann/json.hpp>

#include "Scan.h"
#include "daw/sanitize.h"
#include "Util.h"
#include "pluginterfaces/base/funknownimpl.h"
#include "pluginterfaces/gui/iplugview.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivstcomponent.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstmessage.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include "pluginterfaces/vst/ivstunits.h"
#include "pluginterfaces/vst/vsttypes.h"
#include "public.sdk/source/common/memorystream.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/moduleinfo/moduleinfoparser.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/common/commonstringconvert.h"

namespace bridge {

using namespace Steinberg;
using namespace Steinberg::Vst;
using json = nlohmann::json;

namespace {

constexpr const char* kPrefix = "VST3:";

// The host object plug-ins see (IHostApplication). One for the process.
HostApplication& hostApp() {
    static HostApplication* app = new HostApplication();  // never destroyed: plug-ins may hold it
    return *app;
}

std::string utf8(const TChar* s) { return StringConvert::convert(s); }

// Blob layout for the project: "DBV3", u32 size + component state, u32 size +
// controller state (empty when the plug-in has one object for both).
std::vector<uint8_t> packState(MemoryStream& comp, MemoryStream& ctrl) {
    std::vector<uint8_t> out = {'D', 'B', 'V', '3'};
    for (MemoryStream* m : {&comp, &ctrl}) {
        const auto n = uint32_t(m->getSize());
        for (int i = 0; i < 4; ++i) out.push_back(uint8_t(n >> (8 * i)));
        out.insert(out.end(), m->getData(), m->getData() + n);
    }
    return out;
}
bool unpackState(const std::vector<uint8_t>& in, std::vector<uint8_t>& comp, std::vector<uint8_t>& ctrl) {
    if (in.size() < 12 || std::memcmp(in.data(), "DBV3", 4) != 0) return false;
    size_t at = 4;
    for (auto* v : {&comp, &ctrl}) {
        if (at + 4 > in.size()) return false;
        uint32_t n = 0;
        for (int i = 0; i < 4; ++i) n |= uint32_t(in[at + size_t(i)]) << (8 * i);
        at += 4;
        if (at + n > in.size()) return false;
        v->assign(in.begin() + long(at), in.begin() + long(at + n));
        at += n;
    }
    return true;
}

// A .vstpreset file's component and controller states ("Comp" and "Cont"
// chunks): "VST3", version, 32-character class id, the chunk list's offset;
// the list is "List", a count, then id, offset and size of each chunk.
bool readVstPreset(const std::string& file, std::vector<uint8_t>& comp, std::vector<uint8_t>& ctrl) {
    const auto* b = reinterpret_cast<const uint8_t*>(file.data());
    const size_t n = file.size();
    const auto u64 = [&](size_t at) {
        uint64_t v = 0;
        for (int i = 0; i < 8; ++i) v |= uint64_t(b[at + size_t(i)]) << (8 * i);
        return v;
    };
    if (n < 48 || std::memcmp(b, "VST3", 4) != 0) return false;
    const uint64_t list = u64(40);
    if (list > n || n - list < 8 || std::memcmp(b + list, "List", 4) != 0) return false;
    uint32_t count = 0;
    for (int i = 0; i < 4; ++i) count |= uint32_t(b[list + 4 + size_t(i)]) << (8 * i);
    comp.clear();
    ctrl.clear();
    for (uint32_t i = 0; i < count && i < 64; ++i) {
        const size_t e = size_t(list) + 8 + size_t(i) * 20;
        if (e + 20 > n) return false;
        const uint64_t at = u64(e + 4), size = u64(e + 12);
        if (at > n || size > n - at) return false;
        auto* to = std::memcmp(b + e, "Comp", 4) == 0 ? &comp : std::memcmp(b + e, "Cont", 4) == 0 ? &ctrl : nullptr;
        if (to) to->assign(b + at, b + at + size);
    }
    return !comp.empty();
}

// Parameter changes for one block, in storage made once: the SDK's ParameterChanges allocates when a queue gets
// its first point and when a block names more ids than it has queues, and process() must not allocate. Past its
// room a queue keeps the newest value (a parameter's latest edit is what counts) and a block drops new ids.
class FixedQueue final : public U::ImplementsNonDestroyable<U::Directly<IParamValueQueue>> {
public:
    static constexpr int kPoints = 8;
    ParamID PLUGIN_API getParameterId() override { return id_; }
    int32 PLUGIN_API getPointCount() override { return n_; }
    tresult PLUGIN_API getPoint(int32 index, int32& sampleOffset, ParamValue& value) override {
        if (index < 0 || index >= n_) return kResultFalse;
        sampleOffset = offset_[index];
        value = value_[index];
        return kResultTrue;
    }
    tresult PLUGIN_API addPoint(int32 sampleOffset, ParamValue value, int32& index) override {
        int32 at = n_;
        if (n_ == kPoints) at = kPoints - 1;  // full: the newest replaces the last
        else ++n_;
        offset_[at] = sampleOffset;
        value_[at] = value;
        index = at;
        return kResultTrue;
    }
    void start(ParamID id) {
        id_ = id;
        n_ = 0;
    }

private:
    ParamID id_ = 0;
    int32 n_ = 0;
    int32 offset_[kPoints] = {};
    ParamValue value_[kPoints] = {};
};

class FixedChanges final : public U::ImplementsNonDestroyable<U::Directly<IParameterChanges>> {
public:
    explicit FixedChanges(int maxIds) : max_(maxIds), queues_(new FixedQueue[std::size_t(maxIds)]) {}
    int32 PLUGIN_API getParameterCount() override { return used_; }
    IParamValueQueue* PLUGIN_API getParameterData(int32 index) override {
        return index >= 0 && index < used_ ? &queues_[index] : nullptr;
    }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID& id, int32& index) override {
        for (int32 i = 0; i < used_; ++i)
            if (queues_[i].getParameterId() == id) {
                index = i;
                return &queues_[i];
            }
        if (used_ >= max_) return nullptr;
        queues_[used_].start(id);
        index = used_;
        return &queues_[used_++];
    }
    void clearQueue() { used_ = 0; }
    int capacity() const { return max_; }

private:
    int32 max_;
    int32 used_ = 0;
    std::unique_ptr<FixedQueue[]> queues_;
};

class Vst3Plugin;

// What the plug-in calls back into: edits from its own window, and restarts
// (latency changes). Owned by the plug-in object, so not reference counted.
class Handler : public U::ImplementsNonDestroyable<U::Directly<IComponentHandler>> {
public:
    explicit Handler(Vst3Plugin* p) : p_(p) {}
    tresult PLUGIN_API beginEdit(ParamID) override { return kResultOk; }
    tresult PLUGIN_API performEdit(ParamID id, ParamValue v) override;
    tresult PLUGIN_API endEdit(ParamID) override { return kResultOk; }
    tresult PLUGIN_API restartComponent(int32 flags) override;

private:
    Vst3Plugin* p_;
};

class Vst3Plugin final : public Plugin {
public:
    Vst3Plugin(VST3::Hosting::Module::Ptr module, double rate, std::string vendor, std::string name)
        : module_(std::move(module)), rate_(rate), vendor_(std::move(vendor)), name_(std::move(name)) {}

    ~Vst3Plugin() override {
        closeEditor();
        if (processor_) processor_->setProcessing(false);
        if (component_) component_->setActive(false);
        if (controller_) controller_->setComponentHandler(nullptr);
        if (compPoint_ && ctrlPoint_) {
            compPoint_->disconnect(ctrlPoint_);
            ctrlPoint_->disconnect(compPoint_);
        }
        data_.unprepare();
        if (separateController_ && controller_) controller_->terminate();
        if (component_) component_->terminate();
    }

    bool setup(const VST3::UID& uid, int maxFrames, std::string& error) {
        const auto& factory = module_->getFactory();
        factory.setHostContext(&hostApp());
        component_ = factory.createInstance<IComponent>(uid);
        if (!component_ || component_->initialize(&hostApp()) != kResultOk) {
            error = "could not create the plug-in";
            return false;
        }
        processor_ = U::cast<IAudioProcessor>(component_);
        if (!processor_) {
            error = "not an audio effect";
            return false;
        }
        // One object for both halves, or a separate edit controller.
        controller_ = U::cast<IEditController>(component_);
        if (!controller_) {
            TUID cid;
            if (component_->getControllerClassId(cid) == kResultOk) {
                controller_ = factory.createInstance<IEditController>(VST3::UID::fromTUID(cid));
                if (controller_ && controller_->initialize(&hostApp()) == kResultOk) separateController_ = true;
                else controller_ = nullptr;
            }
        }
        // No edit controller is allowed (the SDK lets a processor stand alone): it plays, with no
        // parameters, programs or window of its own here.
        if (separateController_) {
            compPoint_ = U::cast<IConnectionPoint>(component_);
            ctrlPoint_ = U::cast<IConnectionPoint>(controller_);
            if (compPoint_ && ctrlPoint_) {
                compPoint_->connect(ctrlPoint_);
                ctrlPoint_->connect(compPoint_);
            }
            MemoryStream s;
            if (component_->getState(&s) == kResultOk) {
                s.seek(0, IBStream::kIBSeekSet, nullptr);
                controller_->setComponentState(&s);
            }
        }
        if (controller_) controller_->setComponentHandler(&handler_);
        readMidiMapping();

        // Stereo in, stereo out on the main buses; everything else off (no sidechains yet).
        const int32 ins = component_->getBusCount(kAudio, kInput), outs = component_->getBusCount(kAudio, kOutput);
        // An instrument: notes in (an event input), sound out, no audio input (Leo 2026-11-28).
        instrument_ = ins < 1 && component_->getBusCount(kEvent, kInput) > 0;
        if ((ins < 1 && !instrument_) || outs < 1) {
            error = "not an effect with an audio input";
            return false;
        }
        std::vector<SpeakerArrangement> inArr(static_cast<size_t>(ins)), outArr(static_cast<size_t>(outs));
        for (int32 i = 0; i < ins; ++i) processor_->getBusArrangement(kInput, i, inArr[size_t(i)]);
        for (int32 i = 0; i < outs; ++i) processor_->getBusArrangement(kOutput, i, outArr[size_t(i)]);
        if (ins > 0) inArr[0] = SpeakerArr::kStereo;
        outArr[0] = SpeakerArr::kStereo;
        processor_->setBusArrangements(inArr.data(), ins, outArr.data(), outs);
        SpeakerArrangement in0 = 0, out0 = 0;
        if (ins > 0) processor_->getBusArrangement(kInput, 0, in0);
        else in0 = SpeakerArr::kStereo;
        processor_->getBusArrangement(kOutput, 0, out0);
        if (in0 != SpeakerArr::kStereo || out0 != SpeakerArr::kStereo) {
            error = "this plug-in does not take stereo audio";
            return false;
        }
        for (int32 i = 0; i < ins; ++i) component_->activateBus(kAudio, kInput, i, i == 0);
        for (int32 i = 0; i < outs; ++i) component_->activateBus(kAudio, kOutput, i, i == 0);
        for (int32 i = 0; i < component_->getBusCount(kEvent, kInput); ++i) component_->activateBus(kEvent, kInput, i, instrument_ && i == 0);
        for (int32 i = 0; i < component_->getBusCount(kEvent, kOutput); ++i) component_->activateBus(kEvent, kOutput, i, false);

        if (processor_->canProcessSampleSize(kSample32) != kResultTrue) {
            error = "the plug-in does not process 32-bit audio";
            return false;
        }
        ProcessSetup setup{kRealtime, kSample32, maxFrames, rate_};
        if (processor_->setupProcessing(setup) != kResultOk) {
            error = "the plug-in refused " + std::to_string(int(rate_)) + " Hz";
            return false;
        }
        if (component_->setActive(true) != kResultOk) {
            error = "could not start the plug-in";
            return false;
        }
        data_.prepare(*component_, maxFrames, kSample32);
        data_.inputParameterChanges = &inChanges_;
        if (instrument_) data_.inputEvents = &inEvents_;
        data_.outputParameterChanges = &outChanges_;
        data_.processContext = &context_;
        processor_->setProcessing(true);
        readParams();
        return true;
    }

    int latency() override { return processor_ ? int(processor_->getLatencySamples()) : 0; }
    double tailSeconds() override {
        const uint32 t = processor_ ? processor_->getTailSamples() : 0;
        return t == kInfiniteTail ? 10.0 : double(t) / rate_;
    }

    // Light reset: VST3 asks plug-ins to clear delay lines and reverbs here.
    void reset() override {
        processor_->setProcessing(false);
        processor_->setProcessing(true);
        sampleTime_ = 0;
    }

    bool instrument() const override { return instrument_; }
    // Note on and off as VST3 events; control changes, channel pressure and pitch bend as changes of the
    // parameters the plug-in's IMidiMapping names for them (VST3 has no MIDI controllers of its own).
    void midi(const MidiEvent* e, int n) override {
        inEvents_.clear();
        nCc_ = 0;
        for (int i = 0; i < n; ++i) {
            const int kind = e[i].status & 0xF0, ch = e[i].status & 0x0F;
            if (kind == 0xB0 || kind == 0xD0 || kind == 0xE0) {
                const int cc = kind == 0xB0 ? (e[i].data1 & 0x7F) : kind == 0xD0 ? int(kAfterTouch) : int(kPitchBend);
                const ParamID id = ccParam_[cc].load(std::memory_order_relaxed);
                if (id == kNoParamId || nCc_ >= kMaxCc) continue;
                const double v = kind == 0xE0 ? double((e[i].data2 & 0x7F) << 7 | (e[i].data1 & 0x7F)) / 16383.0
                                 : double((kind == 0xD0 ? e[i].data1 : e[i].data2) & 0x7F) / 127.0;
                cc_[nCc_++] = {id, e[i].frame, v};
                continue;
            }
            Event ev{};
            ev.busIndex = 0;
            ev.sampleOffset = e[i].frame;
            if (kind == 0x90 && e[i].data2 > 0) {
                ev.type = Event::kNoteOnEvent;
                ev.noteOn = {int16(ch), int16(e[i].data1), 0.0f, float(e[i].data2) / 127.0f, 0, -1};
            } else if (kind == 0x80 || kind == 0x90) {
                ev.type = Event::kNoteOffEvent;
                ev.noteOff = {int16(ch), int16(e[i].data1), float(e[i].data2) / 127.0f, -1, 0.0f};
            } else {
                continue;
            }
            inEvents_.addEvent(ev);
        }
    }

    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        if ((!instrument_ && (data_.numInputs < 1 || data_.inputs[0].numChannels < 2)) || data_.numOutputs < 1 ||
            data_.outputs[0].numChannels < 2)
            return true;  // no stereo bus: it plays the dry audio, as it always has
        if (!instrument_) {
            std::memcpy(data_.inputs[0].channelBuffers32[0], left, size_t(frames) * sizeof(float));
            std::memcpy(data_.inputs[0].channelBuffers32[1], right, size_t(frames) * sizeof(float));
            data_.inputs[0].silenceFlags = 0;
        }

        inChanges_.clearQueue();
        outChanges_.clearQueue();
        {
            std::unique_lock<std::mutex> lock(pendingMutex_, std::try_to_lock);  // never wait here
            if (lock.owns_lock()) {
                // One point per parameter, its latest value (in storage made at construction). Edits for ids past the
                // room of one block wait in pending_ for the next; no allocation either way.
                std::size_t kept = 0;
                for (std::size_t i = 0; i < pending_.size(); ++i) {
                    int32 index = 0;
                    IParamValueQueue* q = inChanges_.addParameterData(pending_[i].first, index);
                    if (!q) {
                        pending_[kept++] = pending_[i];
                        continue;
                    }
                    if (q->getPointCount() > 0) static_cast<FixedQueue*>(q)->start(pending_[i].first);  // a later edit of the same id this block
                    q->addPoint(0, pending_[i].second, index);
                }
                pending_.resize(kept);
            }
        }
        for (int i = 0; i < nCc_; ++i) {  // the instrument's controllers, at their frames
            int32 index = 0;
            if (IParamValueQueue* q = inChanges_.addParameterData(cc_[i].id, index)) q->addPoint(std::clamp(cc_[i].frame, 0, frames - 1), cc_[i].value, index);
        }
        nCc_ = 0;

        const double quarters = quartersOf(t);
        context_ = {};
        context_.state = ProcessContext::kTempoValid | ProcessContext::kTimeSigValid |
                         ProcessContext::kProjectTimeMusicValid | ProcessContext::kBarPositionValid |
                         ProcessContext::kContTimeValid;
        if (t.playing) context_.state |= ProcessContext::kPlaying;
        if (t.looping) context_.state |= ProcessContext::kCycleActive;
        context_.sampleRate = rate_;
        context_.projectTimeSamples = TSamples(t.sample);
        context_.continousTimeSamples = TSamples(sampleTime_);
        context_.projectTimeMusic = quarters;
        context_.barPositionMusic = barOf(t, quarters);
        context_.tempo = t.bpm;
        context_.timeSigNumerator = t.sigNum;
        context_.timeSigDenominator = t.sigDen;

        data_.numSamples = frames;
        // What it doesn't write comes back as silence, not the last block's output (daw/sanitize.h, recs 22).
        daw::markUnwritten(data_.outputs[0].channelBuffers32[0], size_t(frames));
        daw::markUnwritten(data_.outputs[0].channelBuffers32[1], size_t(frames));
        const tresult r = processor_->process(data_);
        inEvents_.clear();
        sampleTime_ += frames;
        if (r != kResultOk) {
            std::snprintf(failure_, sizeof failure_, "error %d from its process call", int(r));
            return false;
        }
        if (hasMeter_) {  // the meter's last value in this block, when it moved
            for (int32 i = 0, n = outChanges_.getParameterCount(); i < n; ++i) {
                IParamValueQueue* q = outChanges_.getParameterData(i);
                int32 at = 0;
                ParamValue v = 0;
                if (q && q->getParameterId() == meterId_ && q->getPointCount() > 0 &&
                    q->getPoint(q->getPointCount() - 1, at, v) == kResultOk)
                    meterRaw_ = float(v);
            }
        }
        std::memcpy(left, data_.outputs[0].channelBuffers32[0], size_t(frames) * sizeof(float));
        std::memcpy(right, data_.outputs[0].channelBuffers32[1], size_t(frames) * sizeof(float));
        return true;
    }

    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        for (size_t i = 0; i < ids_.size(); ++i) {
            ParameterInfo info{};
            if (controller_->getParameterInfo(int32(indexIn_[i]), info) != kResultOk) continue;
            ParamInfo p;
            p.index = int(i);
            p.id = std::to_string(info.id);
            p.name = utf8(info.title);
            p.unit = utf8(info.units);
            p.steps = info.stepCount > 0 ? int(info.stepCount) + 1 : 0;
            p.def = float(info.defaultNormalizedValue);
            paramValue(int(i), p.value, p.text);
            out.push_back(p);
        }
        return out;
    }
    void setParam(int index, float v) override {
        if (index < 0 || size_t(index) >= ids_.size()) return;
        controller_->setParamNormalized(ids_[size_t(index)], v);
        queue(ids_[size_t(index)], v);
        if (onParamChanged) onParamChanged(index);
    }
    // Automation: to the processor only (the controller is the main thread's).
    void automate(int index, float v) override {
        if (index >= 0 && size_t(index) < ids_.size()) queue(ids_[size_t(index)], v);
    }
    bool meter(float& raw) override {
        if (!hasMeter_) return false;
        raw = meterRaw_;
        return true;
    }
    float meterDb(float raw) override {
        String128 s{};
        if (!hasMeter_ || controller_->getParamStringByValue(meterId_, raw, s) != kResultOk) return NAN;
        const float db = dbFromText(utf8(s));
        if (!std::isnan(db)) return db;
        // No unit in the text: the parameter's own unit says whether it's dB.
        ParameterInfo info{};
        for (int32 i = 0, n = controller_->getParameterCount(); i < n; ++i)
            if (controller_->getParameterInfo(i, info) == kResultOk && info.id == meterId_)
                return dbFromText(utf8(s) + " " + utf8(info.units));
        return NAN;
    }
    bool paramValue(int index, float& v, std::string& text) override {
        if (index < 0 || size_t(index) >= ids_.size()) return false;
        const ParamID id = ids_[size_t(index)];
        const ParamValue n = controller_->getParamNormalized(id);
        v = float(n);
        String128 s{};
        text = controller_->getParamStringByValue(id, n, s) == kResultOk ? utf8(s) : std::string();
        return true;
    }

    std::vector<uint8_t> state() override {
        MemoryStream comp, ctrl;
        component_->getState(&comp);
        if (separateController_) controller_->getState(&ctrl);
        return packState(comp, ctrl);
    }
    bool setState(const std::vector<uint8_t>& data) override {
        std::vector<uint8_t> c, k;
        if (!unpackState(data, c, k)) return false;
        // The state the plug-in holds now, so a controller that refuses the new one can be put back with it.
        const std::vector<uint8_t> prior = state();
        if (applyState(c, k)) return true;
        std::vector<uint8_t> pc, pk;
        if (unpackState(prior, pc, pk)) applyState(pc, pk);  // best effort: the failure is reported either way
        return false;
    }
    // Component state, then (a separate controller) the same state for the controller and its own. Only the
    // component's refusal fails the restore: many plug-ins answer kResultFalse from the controller for a state that
    // loaded fine (Leo 2026-11-28, "do recs"), so a controller refusal is logged and the plug-in keeps its sound.
    bool applyState(const std::vector<uint8_t>& c, const std::vector<uint8_t>& k) {
        MemoryStream comp(const_cast<uint8_t*>(c.data()), TSize(c.size()));
        if (component_->setState(&comp) != kResultOk) return false;
        if (separateController_) {
            const auto fine = [](tresult r) { return r == kResultOk || r == kNotImplemented; };
            comp.seek(0, IBStream::kIBSeekSet, nullptr);
            if (const tresult r = controller_->setComponentState(&comp); !fine(r))
                std::fprintf(stderr, "[vst3] controller refused the component state (%d), kept the component's\n", int(r));
            if (!k.empty()) {
                MemoryStream ctrl(const_cast<uint8_t*>(k.data()), TSize(k.size()));
                if (const tresult r = controller_->setState(&ctrl); !fine(r))
                    std::fprintf(stderr, "[vst3] controller refused its saved state (%d)\n", int(r));
            }
        }
        return true;
    }

    // The plug-in's own programs (its root unit's program list, chosen with
    // its program-change parameter), then .vstpreset files for it in the
    // standard folders (Leo 2026-10-29: factory presets in the preset menu).
    std::vector<PresetInfo> presets() override {
        programs_.clear();
        programParam_ = kNoParamId;
        std::vector<PresetInfo> out;
        if (IPtr<IUnitInfo> units = controller_ ? U::cast<IUnitInfo>(controller_) : IPtr<IUnitInfo>()) {
            ProgramListID list = kNoProgramListId;
            for (int32 i = 0, n = units->getUnitCount(); i < n; ++i) {
                UnitInfo u{};
                if (units->getUnitInfo(i, u) == kResultOk && u.id == kRootUnitId) list = u.programListId;
            }
            int32 count = 0;
            for (int32 i = 0, n = units->getProgramListCount(); i < n; ++i) {
                ProgramListInfo pl{};
                if (units->getProgramListInfo(i, pl) != kResultOk) continue;
                if (list == kNoProgramListId) list = pl.id;
                if (pl.id == list) count = pl.programCount;
            }
            for (int32 i = 0, n = controller_->getParameterCount(); i < n; ++i) {
                ParameterInfo info{};
                if (controller_->getParameterInfo(i, info) == kResultOk && (info.flags & ParameterInfo::kIsProgramChange) &&
                    (programParam_ == kNoParamId || info.unitId == kRootUnitId))
                    programParam_ = info.id;
            }
            if (programParam_ != kNoParamId)
                for (int32 i = 0; i < std::min(count, int32(1000)); ++i) {
                    String128 name{};
                    if (units->getProgramName(list, i, name) != kResultOk) continue;
                    programs_.push_back(i);
                    out.push_back({utf8(name), "", false});
                }
            programCount_ = count;
        }
        files_ = presetFiles(vst3PresetRoots(), vendor_, name_, ".vstpreset");
        for (const auto& f : files_) out.push_back({f.name, f.folder, true});
        return out;
    }
    bool loadPreset(int index) override {
        if (index < 0) return false;
        if (size_t(index) < programs_.size()) {
            const int32 n = programCount_;
            const ParamValue v = n > 1 ? double(programs_[size_t(index)]) / double(n - 1) : 0.0;
            controller_->setParamNormalized(programParam_, v);
            queue(programParam_, v);
            restarted(kParamValuesChanged);
            return true;
        }
        const size_t f = size_t(index) - programs_.size();
        if (f >= files_.size()) return false;
        std::vector<uint8_t> comp, ctrl;
        if (!readVstPreset(readFile(files_[f].path), comp, ctrl)) return false;
        MemoryStream c(comp.data(), TSize(comp.size())), k(ctrl.data(), TSize(ctrl.size()));
        if (!setState(packState(c, k))) return false;
        restarted(kParamValuesChanged);
        return true;
    }

    bool hasEditor() override {
        if (!controller_ || !vst3WindowsSupported()) return false;
        if (hasEditor_ < 0) {
            IPtr<IPlugView> v = owned(controller_->createView(ViewType::kEditor));
            hasEditor_ = v ? 1 : 0;
        }
        return hasEditor_ == 1;
    }
    void openEditor(const std::string& title) override {
        if (window_) return vst3FocusWindow(window_);
        if (!controller_) return;
        view_ = owned(controller_->createView(ViewType::kEditor));
        if (!view_) return;
        window_ = vst3OpenWindow(view_, title, [this] {
            window_ = nullptr;
            view_ = nullptr;
            if (onEditorClosed) onEditorClosed();
        });
        if (!window_) view_ = nullptr;
    }
    void closeEditor() override {
        if (!window_) return;
        Vst3Window* w = window_;
        window_ = nullptr;
        vst3CloseWindow(w);
        view_ = nullptr;
    }

    // From the plug-in (its window, or a restart).
    void edited(ParamID id, ParamValue v) {
        queue(id, v);
        auto it = indexOf_.find(id);
        if (it != indexOf_.end() && onParamChanged) onParamChanged(it->second);
    }
    // Which parameter each MIDI controller moves (channel 1; 128 is channel pressure, 129 pitch bend), read
    // when the plug-in loads and when it says its assignments changed, never on the audio thread.
    void readMidiMapping() {
        IPtr<IMidiMapping> mm = U::cast<IMidiMapping>(controller_);
        for (int cc = 0; cc < kCcCount; ++cc) {
            ParamID id = kNoParamId;
            if (!mm || mm->getMidiControllerAssignment(0, 0, CtrlNumber(cc), id) != kResultTrue) id = kNoParamId;
            ccParam_[cc].store(id, std::memory_order_relaxed);
        }
    }
    void restarted(int32 flags) {
        if (flags & kMidiCCAssignmentChanged) readMidiMapping();
        if ((flags & kLatencyChanged) && onLatencyChanged) onLatencyChanged();
        if (flags & (kParamValuesChanged | kParamTitlesChanged)) {
            readParams();
            if (onParamChanged)
                for (size_t i = 0; i < ids_.size(); ++i) onParamChanged(int(i));
        }
    }

private:
    // Parameters the browser can show: not read-only, hidden, or the plug-in's
    // own bypass (tracks have their own on/off).
    void readParams() {
        ids_.clear();
        indexIn_.clear();
        indexOf_.clear();
        if (!controller_) return;
        const int32 n = controller_->getParameterCount();
        for (int32 i = 0; i < n; ++i) {
            ParameterInfo info{};
            if (controller_->getParameterInfo(i, info) != kResultOk) continue;
            if ((info.flags & ParameterInfo::kIsReadOnly) && !hasMeter_ && isReductionMeter(utf8(info.title))) {
                meterId_ = info.id;
                meterRaw_ = float(controller_->getParamNormalized(info.id));
                hasMeter_ = true;
            }
            if (info.flags & (ParameterInfo::kIsReadOnly | ParameterInfo::kIsHidden | ParameterInfo::kIsBypass)) continue;
            indexOf_[info.id] = int(ids_.size());
            ids_.push_back(info.id);
            indexIn_.push_back(i);
        }
    }
    void queue(ParamID id, ParamValue v) {
        std::lock_guard<std::mutex> lock(pendingMutex_);
        pending_.emplace_back(id, v);
    }

    VST3::Hosting::Module::Ptr module_;  // keeps the library loaded while the plug-in lives
    double rate_;
    std::string vendor_, name_;  // where its preset files are
    std::vector<int32> programs_;  // presets(): program numbers, then files_
    int32 programCount_ = 0;
    ParamID programParam_ = kNoParamId;
    std::vector<PresetFile> files_;
    IPtr<IComponent> component_;
    IPtr<IAudioProcessor> processor_;
    IPtr<IEditController> controller_;
    IPtr<IConnectionPoint> compPoint_, ctrlPoint_;
    bool separateController_ = false;
    Handler handler_{this};
    HostProcessData data_;
    FixedChanges inChanges_{256}, outChanges_{128};
    EventList inEvents_{kMaxEvents};
    static constexpr int kCcCount = 130, kMaxCc = 256;
    std::atomic<ParamID> ccParam_[kCcCount];
    struct CcPoint { ParamID id; int32 frame; double value; };
    CcPoint cc_[kMaxCc] = {};
    int nCc_ = 0;
    bool instrument_ = false;
    ProcessContext context_{};
    double sampleTime_ = 0;
    std::mutex pendingMutex_;
    std::vector<std::pair<ParamID, ParamValue>> pending_;
    std::vector<ParamID> ids_;
    std::vector<int32> indexIn_;
    std::map<ParamID, int> indexOf_;
    // A read-only gain-reduction parameter (see Plugin::meter): normalised, from the plug-in's output changes.
    std::atomic<bool> hasMeter_{false};
    std::atomic<ParamID> meterId_{0};
    std::atomic<float> meterRaw_{0};
    int hasEditor_ = -1;
    IPtr<IPlugView> view_;
    Vst3Window* window_ = nullptr;
};

tresult PLUGIN_API Handler::performEdit(ParamID id, ParamValue v) {
    p_->edited(id, v);
    return kResultOk;
}
tresult PLUGIN_API Handler::restartComponent(int32 flags) {
    p_->restarted(flags);
    // Latency and parameter changes are followed; anything else (kIoChanged: new buses, kReloadComponent)
    // would need the buses and buffers set up again, so the plug-in is told it wasn't done.
    constexpr int32 kFollowed = kLatencyChanged | kParamValuesChanged | kParamTitlesChanged | kMidiCCAssignmentChanged;
    return (flags & ~kFollowed) ? kNotImplemented : kResultOk;
}

// Bundles are read in helper processes (Scan.h) and cached by path and
// modification time.
class Vst3Host final : public Host {
public:
    Vst3Host(fs::path dataDir, std::vector<std::string> extraDirs)
        : dataDir_(std::move(dataDir)), extraDirs_(std::move(extraDirs)) {
        std::error_code ec;
        fs::remove(dataDir_ / "vst3-scanning", ec);  // the crash marker before helpers
    }

    std::string format() const override { return "VST3"; }

    std::vector<PluginDesc> list(const std::atomic<bool>& cancel) override {
        ScanSpec spec{"VST3", dataDir_ / "vst3-cache.json", "bundles", vst3ModuleInfo, retry_.exchange(false)};
        auto scan = scanInHelpers(spec, modulePaths(), cancel);
        skipped_ = fileNames(scan.skipped);
        hung_ = fileNames(scan.hung);
        const json& bundles = scan.entries;
        std::vector<PluginDesc> out;
        std::map<std::string, std::string> paths;
        std::map<std::string, std::pair<std::string, std::string>> names;
        for (const auto& [path, entry] : bundles.items()) {
            for (const auto& c : entry.value("classes", json::array())) {
                PluginDesc d;
                d.id = kPrefix + c.value("uid", "");
                d.format = "VST3";
                d.name = c.value("name", "");
                d.vendor = c.value("vendor", "");
                d.version = c.value("version", "");
                d.tags = c.value("sub", "");
                // "Instrument|Synth" and no "Fx…": an instrument (the picker offers it on MIDI tracks).
                d.category = (d.tags.find("Instrument") != std::string::npos && d.tags.find("Fx") == std::string::npos) ? "Instrument" : "Effect";
                paths[d.id] = path;
                names[d.id] = {d.vendor, d.name};
                out.push_back(d);
            }
        }
        std::lock_guard<std::mutex> lock(pathsMutex_);
        paths_ = std::move(paths);
        names_ = std::move(names);
        return out;
    }

    void create(const std::string& id, double rate, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        std::string bundle;
        std::pair<std::string, std::string> names;
        {
            std::lock_guard<std::mutex> lock(pathsMutex_);
            if (auto p = paths_.find(id); p != paths_.end()) bundle = p->second;
            if (auto n = names_.find(id); n != names_.end()) names = n->second;
        }
        if (bundle.empty() || id.size() <= std::strlen(kPrefix)) return done(nullptr, "plug-in not found");
        const auto uid = VST3::UID::fromString(id.substr(std::strlen(kPrefix)), false);
        if (!uid) return done(nullptr, "not a VST3 id");
        std::string error;
        auto module = load(bundle, error);
        if (!module) return done(nullptr, error.empty() ? "could not load the plug-in" : error);
        auto plugin = std::make_unique<Vst3Plugin>(module, rate, names.first, names.second);
        if (!plugin->setup(*uid, maxFrames, error)) return done(nullptr, error);
        done(std::move(plugin), {});
    }

    std::vector<std::string> skipped() const override { return skipped_; }
    std::vector<std::string> hung() const override { return hung_; }
    void retrySkipped() override { retry_ = true; }

    // bundle \x1f vendor \x1f name (RemoteHost.h).
    std::string recipe(const std::string& id) override {
        std::lock_guard<std::mutex> lock(pathsMutex_);
        auto p = paths_.find(id);
        if (p == paths_.end()) return {};
        auto n = names_.find(id);
        return p->second + '\x1f' + (n == names_.end() ? "" : n->second.first) + '\x1f' +
               (n == names_.end() ? "" : n->second.second);
    }
    void learn(const std::string& id, const std::string& recipe) override {
        const auto a = recipe.find('\x1f'), b = recipe.find('\x1f', a == std::string::npos ? a : a + 1);
        if (a == std::string::npos || b == std::string::npos) return;
        std::lock_guard<std::mutex> lock(pathsMutex_);
        paths_[id] = recipe.substr(0, a);
        names_[id] = {recipe.substr(a + 1, b - a - 1), recipe.substr(b + 1)};
    }

private:
    std::vector<std::string> modulePaths() {
        VST3::Hosting::Module::PathList paths;
        if (systemPluginFolders()) paths = VST3::Hosting::Module::getModulePaths();
        for (const auto& dir : extraDirs_) {
            std::error_code ec;
            for (const auto& e : fs::directory_iterator(dir, ec))
                if (e.path().extension() == ".vst3") paths.push_back(e.path().string());
        }
        std::sort(paths.begin(), paths.end());
        paths.erase(std::unique(paths.begin(), paths.end()), paths.end());
        return paths;
    }

    VST3::Hosting::Module::Ptr load(const std::string& path, std::string& error) {
        auto it = modules_.find(path);
        if (it != modules_.end()) return it->second;
        auto m = VST3::Hosting::Module::create(path, error);
        if (m) modules_[path] = m;
        return m;
    }

    fs::path dataDir_;
    std::vector<std::string> extraDirs_;
    std::mutex pathsMutex_;                                 // list() runs on the scan thread
    std::map<std::string, std::string> paths_;              // plug-in id -> bundle
    std::map<std::string, std::pair<std::string, std::string>> names_;  // plug-in id -> vendor, name
    std::vector<std::string> skipped_, hung_;               // scan thread
    std::atomic<bool> retry_{false};
    std::map<std::string, VST3::Hosting::Module::Ptr> modules_;  // stay loaded once used
};

}  // namespace

namespace {
// Effects and instruments (Leo 2026-11-28: an instrument is a MIDI track's first plug-in).
bool listedEffect(const std::string& category, const std::vector<std::string>& sub) {
    (void)sub;
    return category == kVstAudioEffectClass;
}

std::string joined(const std::vector<std::string>& sub) {
    std::string s;
    for (const auto& c : sub) s += (s.empty() ? "" : "|") + c;
    return s;
}
}  // namespace

json vst3ScanFile(const std::string& path) {
    json classes = json::array();
    std::string error;
    auto module = VST3::Hosting::Module::create(path, error);
    if (!module) return {{"classes", classes}, {"error", error}};
    const auto& factory = module->getFactory();
    const std::string vendor = factory.info().vendor();
    for (const auto& c : factory.classInfos()) {
        if (!listedEffect(c.category(), c.subCategories())) continue;
        classes.push_back({{"uid", c.ID().toString(false)},  // same id on every platform
                           {"name", c.name()},
                           {"vendor", c.vendor().empty() ? vendor : c.vendor()},
                           {"version", c.version()},
                           {"sub", c.subCategoriesString()}});
    }
    return {{"classes", classes}, {"tags", true}};
}

// The bundle's Contents/Resources/moduleinfo.json (VST3 SDK 3.7.5 and later),
// read without loading the plug-in: the way Steinberg asks hosts to scan. Its
// class ids are written in the platform's own format, as the factory's are.
json vst3ModuleInfo(const std::string& path) {
    const auto file = VST3::Hosting::Module::getModuleInfoPath(path);
    if (!file) return nullptr;
    const auto info = Steinberg::ModuleInfoLib::parseJson(readFile(*file), nullptr);
    if (!info) return nullptr;
    json classes = json::array();
    for (const auto& c : info->classes) {
        if (!listedEffect(c.category, c.subCategories)) continue;
        const auto uid = VST3::UID::fromString(c.cid);
        if (!uid) return nullptr;  // a helper reads it instead
        classes.push_back({{"uid", uid->toString(false)},
                           {"name", c.name},
                           {"vendor", c.vendor.empty() ? info->factoryInfo.vendor : c.vendor},
                           {"version", c.version},
                           {"sub", joined(c.subCategories)}});
    }
    return {{"classes", classes}, {"tags", true}, {"from", "moduleinfo"}};
}

std::unique_ptr<Host> makeVst3Host(fs::path dataDir, std::vector<std::string> extraDirs) {
    return std::make_unique<Vst3Host>(std::move(dataDir), std::move(extraDirs));
}

#if !defined(__APPLE__) && !defined(DAW_BRIDGE_X11)
bool vst3WindowsSupported() { return false; }
Vst3Window* vst3OpenWindow(IPlugView*, const std::string&, std::function<void()>) { return nullptr; }
void vst3CloseWindow(Vst3Window*) {}
void vst3FocusWindow(Vst3Window*) {}
#endif

}  // namespace bridge
