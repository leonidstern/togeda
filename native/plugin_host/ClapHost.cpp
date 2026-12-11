#include "ClapHost.h"

#include <clap/clap.h>
#include <dlfcn.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <mutex>
#include <set>
#include <thread>

#include <nlohmann/json.hpp>

#include "Scan.h"
#include "daw/sanitize.h"
#include "Util.h"

#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#endif
#ifdef DAW_BRIDGE_X11
#include "RunLoopLinux.h"
#endif

namespace bridge {

using json = nlohmann::json;
using PostMain = std::function<void(std::function<void()>)>;

#ifdef __APPLE__
constexpr const char* kWindowApi = CLAP_WINDOW_API_COCOA;
#else
constexpr const char* kWindowApi = CLAP_WINDOW_API_X11;  // Linux: ClapEditorX11.cpp
#endif

namespace {

constexpr const char* kPrefix = "CLAP:";

std::thread::id gMainThread;
thread_local bool tAudioThread = false;

// What the plug-in's thread-check says about the calling thread: "audio" only while the host is inside one
// of the plug-in's audio-thread calls (process, reset, start and stop processing, a flush while active).
struct AudioScope {
    bool was;
    AudioScope() : was(tAudioThread) { tAudioThread = true; }
    ~AudioScope() { tAudioThread = was; }
};

constexpr uint32_t kMaxPortChannels = 32;

// One loaded .clap file or bundle. Never unloaded: plug-ins and their
// threads may outlive any one instance.
struct Module {
    const clap_plugin_entry_t* entry = nullptr;
    const clap_plugin_factory_t* factory = nullptr;
};

std::shared_ptr<Module> loadModule(const std::string& path, std::string& error) {
    auto m = std::make_shared<Module>();
#ifdef __APPLE__
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path.c_str()),
                                                           CFIndex(path.size()), true);
    CFBundleRef bundle = url ? CFBundleCreate(nullptr, url) : nullptr;
    if (url) CFRelease(url);
    if (!bundle || !CFBundleLoadExecutable(bundle)) {
        if (bundle) CFRelease(bundle);
        error = "could not load the plug-in";
        return nullptr;
    }
    m->entry = static_cast<const clap_plugin_entry_t*>(CFBundleGetDataPointerForName(bundle, CFSTR("clap_entry")));
#else
    void* lib = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        error = dlerror();
        return nullptr;
    }
    m->entry = static_cast<const clap_plugin_entry_t*>(dlsym(lib, "clap_entry"));
#endif
    if (!m->entry || !clap_version_is_compatible(m->entry->clap_version) || !m->entry->init(path.c_str())) {
        error = "not a CLAP plug-in this bridge can use";
        return nullptr;
    }
    m->factory = static_cast<const clap_plugin_factory_t*>(m->entry->get_factory(CLAP_PLUGIN_FACTORY_ID));
    if (!m->factory) {
        error = "the plug-in has no plug-in factory";
        return nullptr;
    }
    return m;
}

bool hasFeature(const char* const* features, const char* f) {
    for (auto p = features; p && *p; ++p)
        if (std::strcmp(*p, f) == 0) return true;
    return false;
}

/** A descriptor's features, "|" between, for the page to tell an EQ from a reverb. */
std::string features(const char* const* fs) {
    std::string out;
    for (auto p = fs; p && *p; ++p) out += (out.empty() ? "" : "|") + std::string(*p);
    return out;
}

// ---------- One plug-in instance ----------

class ClapPlugin final : public Plugin {
public:
    ClapPlugin(std::shared_ptr<Module> module, double rate, PostMain post)
        : module_(std::move(module)), rate_(rate), post_(std::move(post)) {
        host_.clap_version = CLAP_VERSION;
        host_.host_data = this;
        host_.name = "Togeda";
        host_.vendor = "Togeda";
        host_.url = "";
        host_.version = DAW_BRIDGE_VERSION;
        host_.get_extension = hostExtension;
        // (not while a restart is under way: a plug-in that asks again from activate() would restart for ever)
        host_.request_restart = [](const clap_host_t* h) {
            if (!self(h)->restarting_) self(h)->onMain([](ClapPlugin* p) { p->restarted(); });
        };
        host_.request_process = [](const clap_host_t*) {};
        host_.request_callback = [](const clap_host_t* h) {
            self(h)->onMain([](ClapPlugin* p) { p->plugin_->on_main_thread(p->plugin_); });
        };
    }

    ~ClapPlugin() override {
        *alive_ = false;
        closeEditor();
        if (!plugin_) return;
        // The chain has stopped calling process() by now.
        {
            std::lock_guard<std::mutex> audio(audioMutex_);
            if (processing_) {
                AudioScope scope;  // stop_processing is an audio-thread call, whichever thread tears down
                plugin_->stop_processing(plugin_);
            }
        }
        if (active_) plugin_->deactivate(plugin_);
        plugin_->destroy(plugin_);
#ifdef DAW_BRIDGE_X11
        clearLoop();  // what the plug-in left registered
#endif
    }

    bool setup(const std::string& clapId, int maxFrames, std::string& error) {
        plugin_ = module_->factory->create_plugin(module_->factory, &host_, clapId.c_str());
        if (!plugin_ || !plugin_->init(plugin_)) {
            if (plugin_) plugin_->destroy(plugin_);
            plugin_ = nullptr;
            error = "could not create the plug-in";
            return false;
        }
        params_ = ext<clap_plugin_params_t>(CLAP_EXT_PARAMS);
        state_ = ext<clap_plugin_state_t>(CLAP_EXT_STATE);
        latency_ = ext<clap_plugin_latency_t>(CLAP_EXT_LATENCY);
        tail_ = ext<clap_plugin_tail_t>(CLAP_EXT_TAIL);
        gui_ = ext<clap_plugin_gui_t>(CLAP_EXT_GUI);
        auto* ports = ext<clap_plugin_audio_ports_t>(CLAP_EXT_AUDIO_PORTS);
        // An instrument (Leo 2026-11-28): a note input, no audio input; its notes come from the chain (midi()).
        auto* notePorts = ext<clap_plugin_note_ports_t>(CLAP_EXT_NOTE_PORTS);
        // An extension with a function missing counts as none (Leo 2026-12-03: Pro-Q 3's CLAP gives a tail with no
        // get, and calling it crashed the plug-in's process right after it loaded, "the plug-in's process ended").
        if (params_ && !(params_->count && params_->get_info && params_->get_value && params_->value_to_text)) params_ = nullptr;
        if (state_ && !(state_->save && state_->load)) state_ = nullptr;
        if (latency_ && !latency_->get) latency_ = nullptr;
        if (tail_ && !tail_->get) tail_ = nullptr;
        if (gui_ && !(gui_->is_api_supported && gui_->create && gui_->destroy && gui_->get_size && gui_->can_resize &&
                      gui_->set_parent && gui_->show && gui_->hide))
            gui_ = nullptr;
        if (ports && !(ports->count && ports->get)) ports = nullptr;
        if (notePorts && !(notePorts->count && notePorts->get)) notePorts = nullptr;

        clap_note_port_info_t np{};
        if (ports && ports->count(plugin_, true) < 1 && notePorts && notePorts->count(plugin_, true) > 0 && notePorts->get(plugin_, 0, true, &np)) {
            instrument_ = true;
            midiDialect_ = !(np.supported_dialects & CLAP_NOTE_DIALECT_CLAP) && (np.supported_dialects & CLAP_NOTE_DIALECT_MIDI);
            takesMidi_ = (np.supported_dialects & CLAP_NOTE_DIALECT_MIDI) != 0;  // control changes and pitch bend go as MIDI
        }
        // Stereo in (none for an instrument), stereo out on the main ports; other ports (sidechains, extra outputs)
        // are fed silence and their output is thrown away, each with the channel count the plug-in declares for it.
        if (!ports || (!instrument_ && ports->count(plugin_, true) < 1) || ports->count(plugin_, false) < 1) {
            error = "not an effect with an audio input";
            return false;
        }
        std::vector<uint32_t> inCh, outCh;
        for (const bool input : {true, false}) {
            auto& ch = input ? inCh : outCh;
            for (uint32_t i = 0, n = ports->count(plugin_, input); i < n; ++i) {
                clap_audio_port_info_t info{};
                if (!ports->get(plugin_, i, input, &info)) {
                    error = "not an effect with an audio input";
                    return false;
                }
                if (info.channel_count > kMaxPortChannels) {
                    error = "this plug-in has more audio channels than the bridge takes";
                    return false;
                }
                ch.push_back(info.channel_count);
            }
        }
        if ((!instrument_ && inCh[0] != 2) || outCh[0] != 2) {
            error = "this plug-in does not take stereo audio";
            return false;
        }
        readParams();
        if (!plugin_->activate(plugin_, rate_, 1, uint32_t(maxFrames))) {
            error = "the plug-in refused " + std::to_string(int(rate_)) + " Hz";
            return false;
        }
        active_ = true;
        maxFrames_ = maxFrames;
        for (auto& b : in_) b.assign(size_t(maxFrames), 0.0f);
        for (auto& b : out_) b.assign(size_t(maxFrames), 0.0f);
        // Silence for the other inputs (never written), a buffer of their own for each other output channel.
        silence_.assign(size_t(maxFrames), 0.0f);
        discard_.clear();
        for (size_t p = 1; p < outCh.size(); ++p)
            for (uint32_t k = 0; k < outCh[p]; ++k) discard_.emplace_back(size_t(maxFrames), 0.0f);
        inPtrs_.assign(inCh.size(), {});
        outPtrs_.assign(outCh.size(), {});
        inBufs_.assign(inCh.size(), clap_audio_buffer_t{nullptr, nullptr, 0, 0, 0});
        outBufs_.assign(outCh.size(), clap_audio_buffer_t{nullptr, nullptr, 0, 0, 0});
        for (size_t p = 0; p < inCh.size(); ++p) {
            inPtrs_[p] = p == 0 ? std::vector<float*>{in_[0].data(), in_[1].data()}
                                : std::vector<float*>(inCh[p], silence_.data());
            inBufs_[p] = clap_audio_buffer_t{inPtrs_[p].data(), nullptr, inCh[p], 0, 0};
        }
        size_t next = 0;
        for (size_t p = 0; p < outCh.size(); ++p) {
            if (p == 0) {
                outPtrs_[p] = {out_[0].data(), out_[1].data()};
            } else {
                for (uint32_t k = 0; k < outCh[p]; ++k) outPtrs_[p].push_back(discard_[next++].data());
            }
            outBufs_[p] = clap_audio_buffer_t{outPtrs_[p].data(), nullptr, outCh[p], 0, 0};
        }
        return true;
    }

    int latency() override { return latency_ && active_ ? int(latency_->get(plugin_)) : 0; }
    double tailSeconds() override {
        const uint32_t t = tail_ && active_ ? tail_->get(plugin_) : 0;  // as latency: asked only while active
        return t == UINT32_MAX ? 10.0 : double(t) / rate_;
    }

    // Asked from the chain's thread: done by the next block, inside its audio-thread call.
    void reset() override { resetPending_ = true; }

    bool instrument() const override { return instrument_; }
    void midi(const MidiEvent* e, int n) override { pendingMidi_ = e, nPendingMidi_ = n; }

    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        // Never wait here. While the main thread restarts or flushes the plug-in, the block goes through as it came.
        std::unique_lock<std::mutex> audio(audioMutex_, std::try_to_lock);
        if (!audio.owns_lock()) return true;
        if (!active_) {
            std::snprintf(failure_, sizeof failure_, "it wouldn't start again after a restart");
            return false;
        }
        AudioScope scope;
        lastProcessMs_ = nowMs();
        if (resetPending_.exchange(false) && processing_) plugin_->reset(plugin_);
        if (!processing_) {
            processing_ = plugin_->start_processing(plugin_);
            if (!processing_) {
                std::snprintf(failure_, sizeof failure_, "it wouldn't start processing");
                return false;
            }
        }
        if (!instrument_) {
            std::memcpy(in_[0].data(), left, size_t(frames) * sizeof(float));
            std::memcpy(in_[1].data(), right, size_t(frames) * sizeof(float));
        }

        events_.clear();
        {
            std::unique_lock<std::mutex> lock(pendingMutex_, std::try_to_lock);  // never wait here
            if (lock.owns_lock()) {
                for (const auto& [id, v] : pending_) events_.push_back(paramEvent(id, v));
                pending_.clear();
            }
        }
        // An instrument's notes, after the parameter changes (all at 0), in time order.
        notes_.clear();
        for (int i = 0; i < nPendingMidi_; ++i) {
            const MidiEvent& m = pendingMidi_[i];
            const int kind = m.status & 0xF0;
            NoteOrMidi x{};
            const uint32_t at = uint32_t(std::clamp(m.frame, 0, frames - 1));
            const bool asMidi = midiDialect_ || (takesMidi_ && kind != 0x90 && kind != 0x80);
            x.isMidi = asMidi;
            if (asMidi) {
                x.midi.header = {sizeof x.midi, at, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, 0};
                x.midi.port_index = 0;
                x.midi.data[0] = m.status, x.midi.data[1] = m.data1, x.midi.data[2] = m.data2;
            } else if (kind == 0x90 || kind == 0x80) {
                const bool on = kind == 0x90 && m.data2 > 0;
                x.note.header = {sizeof x.note, at, CLAP_CORE_EVENT_SPACE_ID, uint16_t(on ? CLAP_EVENT_NOTE_ON : CLAP_EVENT_NOTE_OFF), 0};
                x.note.note_id = -1;
                x.note.port_index = 0;
                x.note.channel = int16_t(m.status & 0x0F);
                x.note.key = int16_t(m.data1);
                x.note.velocity = double(m.data2) / 127.0;
            } else {
                continue;
            }
            notes_.push_back(x);
        }
        nPendingMidi_ = 0;
        order_.clear();
        for (auto& e : events_) order_.push_back(&e.header);
        for (auto& x : notes_) order_.push_back(x.isMidi ? &x.midi.header : &x.note.header);

        const double seconds = t.sample / t.rate, beats = quartersOf(t);
        const double barBeats = t.sigNum * 4.0 / std::max(1, t.sigDen), barStart = barOf(t, beats);
        clap_event_transport_t tr{};
        tr.header = {sizeof tr, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
        tr.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE |
                   CLAP_TRANSPORT_HAS_TIME_SIGNATURE;
        if (t.playing) tr.flags |= CLAP_TRANSPORT_IS_PLAYING;
        if (t.looping) tr.flags |= CLAP_TRANSPORT_IS_LOOP_ACTIVE;
        tr.song_pos_beats = clap_beattime(std::llround(beats * double(CLAP_BEATTIME_FACTOR)));
        tr.song_pos_seconds = clap_sectime(std::llround(seconds * double(CLAP_SECTIME_FACTOR)));
        tr.tempo = t.bpm;
        // Bars counted at this signature from the song's start: right while the song keeps one signature; the
        // bar's start is the tempo map's either way.
        tr.bar_number = int32_t(std::floor(barStart / barBeats + 1e-9));
        tr.bar_start = clap_beattime(std::llround(barStart * double(CLAP_BEATTIME_FACTOR)));
        tr.tsig_num = uint16_t(t.sigNum);
        tr.tsig_denom = uint16_t(t.sigDen);

        std::vector<clap_audio_buffer_t>& ins = inBufs_;
        std::vector<clap_audio_buffer_t>& outs = outBufs_;
        clap_input_events_t inEvents{this, [](const clap_input_events_t* l) {
                                         return uint32_t(static_cast<ClapPlugin*>(l->ctx)->order_.size());
                                     },
                                     [](const clap_input_events_t* l, uint32_t i) -> const clap_event_header_t* {
                                         auto& ev = static_cast<ClapPlugin*>(l->ctx)->order_;
                                         return i < ev.size() ? ev[i] : nullptr;
                                     }};
        clap_output_events_t outEvents = outputEvents();
        clap_process_t p{};
        p.steady_time = steady_;
        p.frames_count = uint32_t(frames);
        p.transport = &tr;
        p.audio_inputs = ins.empty() ? nullptr : ins.data();
        p.audio_outputs = outs.data();
        p.audio_inputs_count = uint32_t(ins.size());
        p.audio_outputs_count = uint32_t(outs.size());
        p.in_events = &inEvents;
        p.out_events = &outEvents;
        // What it doesn't write comes back as silence, not the last block's output (daw/sanitize.h, recs 22).
        daw::markUnwritten(out_[0].data(), size_t(frames));
        daw::markUnwritten(out_[1].data(), size_t(frames));
        const clap_process_status r = plugin_->process(plugin_, &p);
        steady_ += frames;
        if (r == CLAP_PROCESS_ERROR) {
            std::snprintf(failure_, sizeof failure_, "an error from its process call");
            return false;
        }
        std::memcpy(left, out_[0].data(), size_t(frames) * sizeof(float));
        std::memcpy(right, out_[1].data(), size_t(frames) * sizeof(float));
        return true;
    }

    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        for (size_t i = 0; i < infos_.size(); ++i) {
            const auto& info = infos_[i];
            ParamInfo p;
            p.index = int(i);
            p.id = std::to_string(info.id);
            p.name = info.name;
            p.steps = (info.flags & CLAP_PARAM_IS_STEPPED) ? int(info.max_value - info.min_value) + 1 : 0;
            const double range = info.max_value - info.min_value;
            if (range > 0) p.def = float(std::clamp((info.default_value - info.min_value) / range, 0.0, 1.0));
            paramValue(int(i), p.value, p.text);
            out.push_back(p);
        }
        return out;
    }
    void setParam(int index, float n) override {
        if (index < 0 || size_t(index) >= infos_.size()) return;
        const auto& info = infos_[size_t(index)];
        double v = info.min_value + double(n) * (info.max_value - info.min_value);
        if (info.flags & CLAP_PARAM_IS_STEPPED) v = std::round(v);
        values_[size_t(index)] = v;
        {
            std::lock_guard<std::mutex> lock(pendingMutex_);
            pending_.emplace_back(info.id, v);
        }
        if (onParamChanged) onParamChanged(index);
    }
    // Automation: the same, without telling the page.
    void automate(int index, float n) override {
        if (index < 0 || size_t(index) >= infos_.size()) return;
        const auto& info = infos_[size_t(index)];
        double v = info.min_value + double(n) * (info.max_value - info.min_value);
        if (info.flags & CLAP_PARAM_IS_STEPPED) v = std::round(v);
        values_[size_t(index)] = v;
        std::lock_guard<std::mutex> lock(pendingMutex_);
        pending_.emplace_back(info.id, v);
    }
    bool meter(float& raw) override {
        if (!hasMeter_) return false;
        raw = meterRaw_;
        return true;
    }
    float meterDb(float raw) override {
        char buf[256] = {};
        if (!hasMeter_ || !params_->value_to_text(plugin_, meterId_, raw, buf, sizeof buf)) return raw;
        return dbFromText(buf);
    }
    bool paramValue(int index, float& n, std::string& text) override {
        if (index < 0 || size_t(index) >= infos_.size()) return false;
        const auto& info = infos_[size_t(index)];
        const double v = values_[size_t(index)];
        const double range = info.max_value - info.min_value;
        n = range > 0 ? float((v - info.min_value) / range) : 0.0f;
        char buf[256] = {};
        if (params_->value_to_text(plugin_, info.id, v, buf, sizeof buf)) text = buf;
        else {
            std::snprintf(buf, sizeof buf, "%.3g", v);
            text = buf;
        }
        return true;
    }

    std::vector<uint8_t> state() override {
        std::vector<uint8_t> out;
        if (!state_) return out;
        clap_ostream_t s{&out, [](const clap_ostream_t* st, const void* data, uint64_t size) -> int64_t {
                             auto* v = static_cast<std::vector<uint8_t>*>(st->ctx);
                             const auto* b = static_cast<const uint8_t*>(data);
                             v->insert(v->end(), b, b + size);
                             return int64_t(size);
                         }};
        if (!state_->save(plugin_, &s)) out.clear();
        return out;
    }
    bool setState(const std::vector<uint8_t>& data) override {
        if (!state_) return false;
        struct Reader {
            const std::vector<uint8_t>* data;
            size_t at;
        } r{&data, 0};
        clap_istream_t s{&r, [](const clap_istream_t* st, void* buf, uint64_t size) -> int64_t {
                             auto* rd = static_cast<Reader*>(st->ctx);
                             const size_t n = std::min<size_t>(size_t(size), rd->data->size() - rd->at);
                             std::memcpy(buf, rd->data->data() + rd->at, n);
                             rd->at += n;
                             return int64_t(n);
                         }};
        // The restore and the event handoff are one step: edits queued before it are older than the
        // restored values and are dropped; edits made after it queue as usual.
        std::lock_guard<std::mutex> lock(pendingMutex_);
        if (!state_->load(plugin_, &s)) return false;
        pending_.clear();
        readValues();
        return true;
    }

    bool hasEditor() override {
        return clapWindowsSupported() && gui_ && gui_->is_api_supported(plugin_, kWindowApi, false);
    }
    void openEditor(const std::string& title) override {
        if (window_) return clapFocusWindow(window_);
        if (!hasEditor() || !gui_->create(plugin_, kWindowApi, false)) return;
        uint32_t w = 0, h = 0;
        if (!gui_->get_size(plugin_, &w, &h) || !w || !h) w = 400, h = 300;
        window_ = clapOpenWindow(
            title, int(w), int(h), gui_->can_resize(plugin_),
            [this](void* view) {
                clap_window_t win{};
                win.api = kWindowApi;
#ifdef __APPLE__
                win.ptr = view;  // an NSView
#else
                win.x11 = clap_xwnd(reinterpret_cast<uintptr_t>(view));  // the X window's id (ClapEditorX11.cpp)
#endif
                return gui_->set_parent(plugin_, &win) && gui_->show(plugin_);
            },
            [this] {
                window_ = nullptr;
                gui_->destroy(plugin_);
                if (onEditorClosed) onEditorClosed();
            },
            [this](int& width, int& height) {  // the user resized the frame: the plug-in has its say
                if (!window_ || !gui_ || !gui_->set_size || width <= 0 || height <= 0) return;  // not open yet, or not sizable
                uint32_t uw = uint32_t(width), uh = uint32_t(height);
                if (gui_->adjust_size) gui_->adjust_size(plugin_, &uw, &uh);
                if (gui_->set_size(plugin_, uw, uh)) width = int(uw), height = int(uh);
                else if (gui_->get_size(plugin_, &uw, &uh)) width = int(uw), height = int(uh);  // refused: back to its own size
            });
        if (!window_) gui_->destroy(plugin_);
    }
    void closeEditor() override {
        if (!window_) return;
        ClapWindow* w = window_;
        window_ = nullptr;
        gui_->hide(plugin_);
#ifdef __APPLE__
        clapCloseWindow(w);
        gui_->destroy(plugin_);
#else
        gui_->destroy(plugin_);  // its X window goes before the one it lives in
        clapCloseWindow(w);
#endif
    }

private:
    static ClapPlugin* self(const clap_host_t* h) { return static_cast<ClapPlugin*>(h->host_data); }

    template <class T>
    const T* ext(const char* id) {
        return static_cast<const T*>(plugin_->get_extension(plugin_, id));
    }

    // Runs `fn` on the main thread unless the plug-in is gone by then.
    void onMain(void (*fn)(ClapPlugin*)) {
        std::weak_ptr<bool> alive = alive_;
        post_([this, alive, fn] {
            if (auto a = alive.lock(); a && *a && plugin_) fn(this);
        });
    }

    // Parameters the browser can show: not read-only, hidden, or the plug-in's
    // own bypass (tracks have their own on/off).
    void readParams() {
        infos_.clear();
        if (!params_) return;
        for (uint32_t i = 0, n = params_->count(plugin_); i < n; ++i) {
            clap_param_info_t info{};
            if (!params_->get_info(plugin_, i, &info)) continue;
            if ((info.flags & CLAP_PARAM_IS_READONLY) && !hasMeter_ && isReductionMeter(info.name)) {
                double v = info.default_value;
                params_->get_value(plugin_, info.id, &v);
                meterId_ = info.id;
                meterRaw_ = float(v);
                hasMeter_ = true;
            }
            if (info.flags & (CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_BYPASS)) continue;
            indexOf_[info.id] = int(infos_.size());
            infos_.push_back(info);
        }
        values_ = std::vector<std::atomic<double>>(infos_.size());
        readValues();
    }
    void readValues() {
        for (size_t i = 0; i < infos_.size(); ++i) {
            double v = infos_[i].default_value;
            params_->get_value(plugin_, infos_[i].id, &v);
            values_[i] = v;
        }
    }

    // Audio thread: what the plug-in reports (its own window moved a knob).
    void fromPlugin(const clap_event_header_t* h) {
        if (h->space_id != CLAP_CORE_EVENT_SPACE_ID || h->type != CLAP_EVENT_PARAM_VALUE) return;
        const auto* e = reinterpret_cast<const clap_event_param_value_t*>(h);
        if (hasMeter_ && e->param_id == meterId_) {
            meterRaw_ = float(e->value);
            return;
        }
        auto it = indexOf_.find(e->param_id);
        if (it == indexOf_.end()) return;
        values_[size_t(it->second)] = e->value;
        if (onParamChanged) onParamChanged(it->second);
    }

    // Main thread: the plug-in asked for a restart (a latency or port change that only takes hold when it
    // is activated again). Blocks that come meanwhile pass through unchanged; the chain hears the new
    // latency from the new activation.
    void restarted() {
        if (!plugin_ || !active_) return;
        {
            std::lock_guard<std::mutex> audio(audioMutex_);
            restarting_ = true;
            if (processing_) {
                AudioScope scope;
                plugin_->stop_processing(plugin_);
                processing_ = false;
            }
            plugin_->deactivate(plugin_);
            active_ = plugin_->activate(plugin_, rate_, 1, uint32_t(maxFrames_));
            resetPending_ = false;
            restarting_ = false;
        }
        if (onLatencyChanged) onLatencyChanged();
    }

    // Main thread: the plug-in wants its parameter events handled (its own window moved a knob) and no
    // block will carry them, because the chain is idle. Not while blocks run: they carry the events.
    void flushIdle() {
        if (!plugin_ || !params_ || !params_->flush) return;
        std::lock_guard<std::mutex> audio(audioMutex_);
        if (!active_ || nowMs() - lastProcessMs_ < 50) return;
        AudioScope scope;  // flush while active is an audio-thread call, and never beside process()
        if (processing_) {
            plugin_->stop_processing(plugin_);
            processing_ = false;
        }
        events_.clear();
        {
            std::lock_guard<std::mutex> lock(pendingMutex_);
            for (const auto& [id, v] : pending_) events_.push_back(paramEvent(id, v));
            pending_.clear();
        }
        const clap_input_events_t in = inputEvents();
        const clap_output_events_t out = outputEvents();
        params_->flush(plugin_, &in, &out);
    }

    static clap_event_param_value_t paramEvent(clap_id id, double v) {
        clap_event_param_value_t e{};
        e.header = {sizeof e, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
        e.param_id = id;
        e.note_id = -1;
        e.port_index = e.channel = e.key = -1;
        e.value = v;
        return e;
    }
    clap_input_events_t inputEvents() {
        return {this, [](const clap_input_events_t* l) { return uint32_t(static_cast<ClapPlugin*>(l->ctx)->events_.size()); },
                [](const clap_input_events_t* l, uint32_t i) -> const clap_event_header_t* {
                    auto& ev = static_cast<ClapPlugin*>(l->ctx)->events_;
                    return i < ev.size() ? &ev[i].header : nullptr;
                }};
    }
    clap_output_events_t outputEvents() {
        return {this, [](const clap_output_events_t* l, const clap_event_header_t* h) {
                    static_cast<ClapPlugin*>(l->ctx)->fromPlugin(h);
                    return true;
                }};
    }

    // ---------- What the plug-in asks of the host ----------

    static const void* hostExtension(const clap_host_t*, const char* id) {
        static const clap_host_log_t log = {[](const clap_host_t*, clap_log_severity s, const char* msg) {
            if (s >= CLAP_LOG_WARNING) std::fprintf(stderr, "[clap] %s\n", msg);
        }};
        static const clap_host_thread_check_t threads = {
            [](const clap_host_t*) { return std::this_thread::get_id() == gMainThread; },
            [](const clap_host_t*) { return tAudioThread; }};
        static const clap_host_params_t params = {
            [](const clap_host_t*, clap_param_rescan_flags) {},
            [](const clap_host_t*, clap_id, clap_param_clear_flags) {},
            // A block carries the changes; with none coming (the chain is idle) the main thread flushes.
            [](const clap_host_t* h) {
                if (!tAudioThread) self(h)->onMain([](ClapPlugin* p) { p->flushIdle(); });
            }};
        static const clap_host_latency_t latency = {
            // Only its latency to read again: a plug-in that needs to be activated again asks for a restart.
            [](const clap_host_t* h) {
                self(h)->onMain([](ClapPlugin* p) {
                    if (p->onLatencyChanged) p->onLatencyChanged();
                });
            }};
        static const clap_host_state_t state = {[](const clap_host_t* h) {
            // Saved settings changed: the bridge tells the page to save them soon.
            if (auto* p = self(h); p->onParamChanged) p->onParamChanged(-1);
        }};
        static const clap_host_gui_t gui = {
            [](const clap_host_t*) {},
            [](const clap_host_t* h, uint32_t w, uint32_t hgt) {
                ClapPlugin* p = self(h);
                std::weak_ptr<bool> alive = p->alive_;
                p->post_([p, alive, w, hgt] {
                    if (auto a = alive.lock(); a && *a && p->window_) clapResizeWindow(p->window_, int(w), int(hgt));
                });
                return true;
            },
            [](const clap_host_t*) { return false; },
            [](const clap_host_t*) { return false; },
            [](const clap_host_t* h, bool) { self(h)->onMain([](ClapPlugin* p) { p->closeEditor(); }); }};
        static const clap_host_audio_ports_t ports = {[](const clap_host_t*, uint32_t) { return false; },
                                                      [](const clap_host_t*, uint32_t) {}};
        if (!std::strcmp(id, CLAP_EXT_LOG)) return &log;
        if (!std::strcmp(id, CLAP_EXT_THREAD_CHECK)) return &threads;
        if (!std::strcmp(id, CLAP_EXT_PARAMS)) return &params;
        if (!std::strcmp(id, CLAP_EXT_LATENCY)) return &latency;
        if (!std::strcmp(id, CLAP_EXT_STATE)) return &state;
        if (!std::strcmp(id, CLAP_EXT_GUI)) return &gui;
        if (!std::strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &ports;
#ifdef DAW_BRIDGE_X11
        // A Linux editor's X connection and redraws run on the helper's run loop (RunLoopLinux.h), offered only
        // there: elsewhere nothing would call them.
        static const clap_host_timer_support_t timers = {
            [](const clap_host_t* h, uint32_t ms, clap_id* id) {
                ClapPlugin* p = self(h);
                if (!id || !runloop::onLoopThread()) return false;
                const clap_id t = p->nextTimer_++;
                p->timers_[t] = runloop::addTimer(int(ms), [p, t] {
                    if (auto* ts = p->ext<clap_plugin_timer_support_t>(CLAP_EXT_TIMER_SUPPORT); ts && ts->on_timer)
                        ts->on_timer(p->plugin_, t);
                });
                *id = t;
                return true;
            },
            [](const clap_host_t* h, clap_id id) {
                ClapPlugin* p = self(h);
                auto it = p->timers_.find(id);
                if (it == p->timers_.end() || !runloop::onLoopThread()) return false;
                runloop::removeTimer(it->second);
                p->timers_.erase(it);
                return true;
            }};
        static const clap_host_posix_fd_support_t fds = {
            [](const clap_host_t* h, int fd, clap_posix_fd_flags_t flags) {
                ClapPlugin* p = self(h);
                if (!runloop::onLoopThread() || p->fds_.count(fd)) return false;
                p->fds_[fd] = runloop::addFd(fd, [p, fd](int ready) {
                    clap_posix_fd_flags_t f = 0;
                    if (ready & runloop::kRead) f |= CLAP_POSIX_FD_READ;
                    if (ready & runloop::kWrite) f |= CLAP_POSIX_FD_WRITE;
                    if (ready & runloop::kError) f |= CLAP_POSIX_FD_ERROR;
                    if (auto* fs = p->ext<clap_plugin_posix_fd_support_t>(CLAP_EXT_POSIX_FD_SUPPORT); fs && fs->on_fd)
                        fs->on_fd(p->plugin_, fd, f);
                }, wantOf(flags));
                return true;
            },
            [](const clap_host_t* h, int fd, clap_posix_fd_flags_t flags) {
                ClapPlugin* p = self(h);
                auto it = p->fds_.find(fd);
                if (it == p->fds_.end() || !runloop::onLoopThread()) return false;
                runloop::changeFd(it->second, wantOf(flags));
                return true;
            },
            [](const clap_host_t* h, int fd) {
                ClapPlugin* p = self(h);
                auto it = p->fds_.find(fd);
                if (it == p->fds_.end() || !runloop::onLoopThread()) return false;
                runloop::removeFd(it->second);
                p->fds_.erase(it);
                return true;
            }};
        if (!std::strcmp(id, CLAP_EXT_TIMER_SUPPORT)) return &timers;
        if (!std::strcmp(id, CLAP_EXT_POSIX_FD_SUPPORT)) return &fds;
#endif
        return nullptr;
    }
#ifdef DAW_BRIDGE_X11
    static int wantOf(clap_posix_fd_flags_t flags) {
        return ((flags & CLAP_POSIX_FD_READ) ? runloop::kRead : 0) | ((flags & CLAP_POSIX_FD_WRITE) ? runloop::kWrite : 0);
    }
    void clearLoop() {
        for (const auto& [t, id] : timers_) runloop::removeTimer(id);
        for (const auto& [fd, id] : fds_) runloop::removeFd(id);
        timers_.clear();
        fds_.clear();
    }
    std::map<clap_id, int> timers_;  // the plug-in's timers and file descriptors: the run loop's ids, on its thread
    std::map<int, int> fds_;
    clap_id nextTimer_ = 1;
#endif

    std::shared_ptr<Module> module_;
    double rate_;
    PostMain post_;
    std::shared_ptr<bool> alive_ = std::make_shared<bool>(true);
    clap_host_t host_{};
    const clap_plugin_t* plugin_ = nullptr;
    const clap_plugin_params_t* params_ = nullptr;
    const clap_plugin_state_t* state_ = nullptr;
    const clap_plugin_latency_t* latency_ = nullptr;
    const clap_plugin_tail_t* tail_ = nullptr;
    const clap_plugin_gui_t* gui_ = nullptr;
    std::atomic<bool> active_{false};
    bool processing_ = false;  // under audioMutex_
    int maxFrames_ = 0;
    // One audio-thread call at a time (process, a restart, an idle flush); the audio thread never waits for it.
    std::mutex audioMutex_;
    std::atomic<bool> resetPending_{false}, restarting_{false};
    std::atomic<double> lastProcessMs_{0};
    std::vector<float> in_[2], out_[2], silence_;
    std::vector<std::vector<float>> discard_;  // the other outputs' channels, written by the plug-in and never read
    std::vector<std::vector<float*>> inPtrs_, outPtrs_;
    std::vector<clap_audio_buffer_t> inBufs_, outBufs_;
    std::vector<clap_event_param_value_t> events_;
    struct NoteOrMidi { union { clap_event_note_t note; clap_event_midi_t midi; }; bool isMidi; };
    std::vector<NoteOrMidi> notes_;
    std::vector<const clap_event_header_t*> order_;
    bool instrument_ = false, midiDialect_ = false, takesMidi_ = false;
    const MidiEvent* pendingMidi_ = nullptr;
    int nPendingMidi_ = 0;
    int64_t steady_ = 0;
    std::mutex pendingMutex_;
    std::vector<std::pair<clap_id, double>> pending_;
    std::vector<clap_param_info_t> infos_;
    std::vector<std::atomic<double>> values_;  // what the plug-in has, or will have from the next block
    std::map<clap_id, int> indexOf_;
    // A read-only gain-reduction parameter (see Plugin::meter), from the plug-in's output events.
    std::atomic<bool> hasMeter_{false};
    std::atomic<clap_id> meterId_{0};
    std::atomic<float> meterRaw_{0};
    ClapWindow* window_ = nullptr;
};

// ---------- Scanning ----------

// Plug-in files are read in helper processes (Scan.h) and cached by path and
// modification time.
class ClapHost final : public Host {
public:
    ClapHost(fs::path dataDir, std::vector<std::string> extraDirs, PostMain post)
        : dataDir_(std::move(dataDir)), extraDirs_(std::move(extraDirs)), post_(std::move(post)) {
        gMainThread = std::this_thread::get_id();
        std::error_code ec;
        fs::remove(dataDir_ / "clap-scanning", ec);  // the crash marker before helpers
    }

    std::string format() const override { return "CLAP"; }

    std::vector<PluginDesc> list(const std::atomic<bool>& cancel) override {
        ScanSpec spec{"CLAP", dataDir_ / "clap-cache.json", "files", nullptr, retry_.exchange(false)};
        auto scan = scanInHelpers(spec, pluginPaths(), cancel);
        skipped_ = fileNames(scan.skipped);
        hung_ = fileNames(scan.hung);
        const json& files = scan.entries;
        std::vector<PluginDesc> out;
        std::map<std::string, std::string> paths;
        for (const auto& [path, entry] : files.items()) {
            for (const auto& c : entry.value("plugins", json::array())) {
                PluginDesc d;
                d.id = kPrefix + c.value("id", "");
                d.format = "CLAP";
                d.name = c.value("name", "");
                d.vendor = c.value("vendor", "");
                d.version = c.value("version", "");
                d.tags = c.value("features", "");
                d.category = (("|" + d.tags + "|").find("|instrument|") != std::string::npos && ("|" + d.tags + "|").find("|audio-effect|") == std::string::npos) ? "Instrument" : "Effect";
                paths[d.id] = path;
                out.push_back(d);
            }
        }
        std::lock_guard<std::mutex> lock(pathsMutex_);
        paths_ = std::move(paths);
        return out;
    }

    void create(const std::string& id, double rate, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        std::string file;
        {
            std::lock_guard<std::mutex> lock(pathsMutex_);
            if (auto p = paths_.find(id); p != paths_.end()) file = p->second;
        }
        if (file.empty() || id.size() <= std::strlen(kPrefix)) return done(nullptr, "plug-in not found");
        std::string error;
        auto module = load(file, error);
        if (!module) return done(nullptr, error.empty() ? "could not load the plug-in" : error);
        auto plugin = std::make_unique<ClapPlugin>(module, rate, post_);
        if (!plugin->setup(id.substr(std::strlen(kPrefix)), maxFrames, error)) return done(nullptr, error);
        done(std::move(plugin), {});
    }

    std::vector<std::string> skipped() const override { return skipped_; }
    std::vector<std::string> hung() const override { return hung_; }
    void retrySkipped() override { retry_ = true; }

    // The plug-in's file (RemoteHost.h).
    std::string recipe(const std::string& id) override {
        std::lock_guard<std::mutex> lock(pathsMutex_);
        auto p = paths_.find(id);
        return p == paths_.end() ? std::string() : p->second;
    }
    void learn(const std::string& id, const std::string& recipe) override {
        if (recipe.empty()) return;
        std::lock_guard<std::mutex> lock(pathsMutex_);
        paths_[id] = recipe;
    }

private:
    // The standard folders (searched recursively), $CLAP_PATH, and the extra ones.
    std::vector<std::string> pluginPaths() {
        std::vector<fs::path> dirs;
        if (systemPluginFolders()) {
            const char* home = std::getenv("HOME");
#ifdef __APPLE__
            if (home) dirs.push_back(fs::path(home) / "Library/Audio/Plug-Ins/CLAP");
            dirs.push_back("/Library/Audio/Plug-Ins/CLAP");
#else
            if (home) dirs.push_back(fs::path(home) / ".clap");
            dirs.push_back("/usr/lib/clap");
            dirs.push_back("/usr/local/lib/clap");  // not in the CLAP spec, but where make install puts them
#endif
            if (const char* env = std::getenv("CLAP_PATH")) {
                std::string s = env;
                for (size_t at = 0; at <= s.size();) {
                    const size_t end = std::min(s.find(kPathListSeparator, at), s.size());
                    if (end > at) dirs.push_back(s.substr(at, end - at));
                    at = end + 1;
                }
            }
        }
        for (const auto& d : extraDirs_) dirs.push_back(d);

        std::vector<std::string> paths;
        for (const auto& dir : dirs) {
            std::error_code ec;
            for (auto it = fs::recursive_directory_iterator(dir, fs::directory_options::skip_permission_denied, ec);
                 !ec && it != fs::recursive_directory_iterator(); it.increment(ec)) {
                if (it->path().extension() != ".clap") continue;
                paths.push_back(it->path().string());
                if (it->is_directory(ec)) it.disable_recursion_pending();  // a macOS bundle
            }
        }
        std::sort(paths.begin(), paths.end());
        paths.erase(std::unique(paths.begin(), paths.end()), paths.end());
        return paths;
    }

    std::shared_ptr<Module> load(const std::string& path, std::string& error) {
        auto it = modules_.find(path);
        if (it != modules_.end()) return it->second;
        auto m = loadModule(path, error);
        if (m) modules_[path] = m;
        return m;
    }

    fs::path dataDir_;
    std::vector<std::string> extraDirs_;
    PostMain post_;
    std::mutex pathsMutex_;                                   // list() runs on the scan thread
    std::map<std::string, std::string> paths_;                // plug-in id -> file or bundle
    std::vector<std::string> skipped_, hung_;                 // scan thread
    std::atomic<bool> retry_{false};
    std::map<std::string, std::shared_ptr<Module>> modules_;  // stay loaded once used
};

}  // namespace

// Audio effects and instruments (Leo 2026-11-28: instruments on MIDI tracks); note effects wait.
json clapScanFile(const std::string& path) {
    gMainThread = std::this_thread::get_id();  // the helper's main thread
    json plugins = json::array();
    std::string error;
    auto module = loadModule(path, error);
    if (!module) return {{"plugins", plugins}, {"error", error}};
    for (uint32_t i = 0, n = module->factory->get_plugin_count(module->factory); i < n; ++i) {
        const clap_plugin_descriptor_t* d = module->factory->get_plugin_descriptor(module->factory, i);
        if (!d || !d->id || !(hasFeature(d->features, CLAP_PLUGIN_FEATURE_AUDIO_EFFECT) || hasFeature(d->features, CLAP_PLUGIN_FEATURE_INSTRUMENT))) continue;
        plugins.push_back({{"id", d->id},
                           {"name", d->name ? d->name : d->id},
                           {"vendor", d->vendor ? d->vendor : ""},
                           {"version", d->version ? d->version : ""},
                           {"features", features(d->features)}});
    }
    return {{"plugins", plugins}, {"tags", true}};
}

std::unique_ptr<Host> makeClapHost(fs::path dataDir, std::vector<std::string> extraDirs, PostMain postMain) {
    return std::make_unique<ClapHost>(std::move(dataDir), std::move(extraDirs), std::move(postMain));
}

#if !defined(__APPLE__) && !defined(DAW_BRIDGE_X11)
bool clapWindowsSupported() { return false; }
ClapWindow* clapOpenWindow(const std::string&, int, int, bool, std::function<bool(void*)>, std::function<void()>,
                           std::function<void(int&, int&)>) {
    return nullptr;
}
void clapResizeWindow(ClapWindow*, int, int) {}
void clapCloseWindow(ClapWindow*) {}
void clapFocusWindow(ClapWindow*) {}
#endif

}  // namespace bridge
