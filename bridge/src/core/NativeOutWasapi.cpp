// Native playback's output on Windows (W2 of the Windows spec, Leo
// 2026-11-10, pick 4d): WASAPI, never ASIO. Shared with every other app by
// default; Low Latency (Exclusive) is the person's own switch in the Audio
// menu, and when the output can't do it (another app holds it, Windows'
// Sound settings forbid it, no 48 kHz) the output plays shared and says why.
//
// One thread owns the device: it opens the default output, runs it on
// WASAPI's event, and opens it again when the Buffer Size or the mode
// changes, when another output becomes the default in Windows' Sound
// settings, or when the device goes away. It runs in MMCSS "Pro Audio", the
// class Windows' own audio engine uses for real-time work.
//
// Shared: on Windows 10 and 11 the low-latency shared stream
// (IAudioClient3) when the output runs at 48 kHz, so Buffer Size can go below
// the 10 ms Windows mixes in by default (multiples of the device's step);
// otherwise the classic shared stream, which converts the engine's 48 kHz to
// the device's rate. Exclusive: the device runs at 48 kHz in the first sample
// format it takes, with the buffer asked for (within its minimum period).
#ifdef _WIN32

#include <windows.h>

#include <audioclient.h>
#include <avrt.h>
#include <mmdeviceapi.h>
#include <mmreg.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstring>
#include <future>
#include <mutex>
#include <thread>
#include <vector>

#include "AudioPriority.h"
#include "NativeEngine.h"
#include "NativeOut.h"
#include "Util.h"

namespace bridge {

namespace {

// Written out: functiondiscoverykeys_devpkey.h's needs INITGUID in one file.
const PROPERTYKEY kFriendlyName = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 14};
const GUID kSubFloat = {0x00000003, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
const GUID kSubPcm = {0x00000001, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};

template <typename T>
struct Com {  // just enough of a COM pointer
    T* p = nullptr;
    Com() = default;
    Com(const Com&) = delete;
    Com& operator=(const Com&) = delete;
    ~Com() { reset(); }
    void reset() {
        if (p) p->Release();
        p = nullptr;
    }
    T** put() {
        reset();
        return &p;
    }
    T* operator->() const { return p; }
    explicit operator bool() const { return p != nullptr; }
};

constexpr REFERENCE_TIME hnsFor(int frames, double rate) { return REFERENCE_TIME(1e7 * frames / rate + 0.5); }
int framesFor(REFERENCE_TIME hns, double rate) { return int(std::lround(double(hns) * rate / 1e7)); }

// What the device's buffer holds, and how to write it.
enum class Sample { Float32, Int16, Int24, Int32 };
struct Format {
    WAVEFORMATEXTENSIBLE wf{};
    Sample sample = Sample::Float32;
    int channels = 2;
    int bytes = 4;  // per sample
    double rate = NativeEngine::kRate;
};

Format makeFormat(double rate, int channels, Sample s) {
    Format f;
    f.sample = s;
    f.channels = channels;
    f.rate = rate;
    f.bytes = s == Sample::Int16 ? 2 : s == Sample::Int24 ? 3 : 4;
    WAVEFORMATEXTENSIBLE& w = f.wf;
    w.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    w.Format.nChannels = WORD(channels);
    w.Format.nSamplesPerSec = DWORD(rate);
    w.Format.wBitsPerSample = WORD(8 * f.bytes);
    w.Format.nBlockAlign = WORD(channels * f.bytes);
    w.Format.nAvgBytesPerSec = w.Format.nSamplesPerSec * w.Format.nBlockAlign;
    w.Format.cbSize = sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
    w.Samples.wValidBitsPerSample = WORD(s == Sample::Int32 ? 24 : 8 * f.bytes);
    w.dwChannelMask = channels == 1 ? SPEAKER_FRONT_CENTER : channels == 2 ? (SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT) : 0;
    w.SubFormat = s == Sample::Float32 ? kSubFloat : kSubPcm;
    return f;
}

// The mix format Windows hands out, read as one of ours (shared mode: float almost always).
bool readFormat(const WAVEFORMATEX* w, Format& out) {
    const WORD bits = w->wBitsPerSample;
    bool isFloat = w->wFormatTag == WAVE_FORMAT_IEEE_FLOAT;
    int valid = bits;
    if (w->wFormatTag == WAVE_FORMAT_EXTENSIBLE && w->cbSize >= 22) {
        const auto* x = reinterpret_cast<const WAVEFORMATEXTENSIBLE*>(w);
        isFloat = IsEqualGUID(x->SubFormat, kSubFloat) != 0;
        if (!isFloat && !IsEqualGUID(x->SubFormat, kSubPcm)) return false;
        valid = x->Samples.wValidBitsPerSample ? x->Samples.wValidBitsPerSample : bits;
    } else if (w->wFormatTag != WAVE_FORMAT_PCM && !isFloat) {
        return false;
    }
    Sample s;
    if (isFloat && bits == 32) s = Sample::Float32;
    else if (!isFloat && bits == 16) s = Sample::Int16;
    else if (!isFloat && bits == 24) s = Sample::Int24;
    else if (!isFloat && bits == 32) s = Sample::Int32;
    else return false;
    (void)valid;
    out = makeFormat(w->nSamplesPerSec, w->nChannels, s);
    std::memcpy(&out.wf, w, std::min<size_t>(sizeof out.wf, sizeof(WAVEFORMATEX) + w->cbSize));
    return true;
}

// Left and right into the device's frames: other channels silent, a mono output gets both.
void writeFrames(const Format& f, const float* l, const float* r, int n, BYTE* dst) {
    const int ch = f.channels;
    for (int i = 0; i < n; ++i) {
        const float a = ch == 1 ? 0.5f * (l[i] + r[i]) : l[i];
        const float b = r[i];
        for (int c = 0; c < ch; ++c) {
            const float v = c == 0 ? a : c == 1 ? b : 0.0f;
            BYTE* out = dst + (size_t(i) * ch + c) * f.bytes;
            const float x = std::clamp(v, -1.0f, 1.0f);
            switch (f.sample) {
                case Sample::Float32: std::memcpy(out, &v, 4); break;
                case Sample::Int16: {
                    const int16_t s = int16_t(std::lrint(x * 32767.0f));
                    std::memcpy(out, &s, 2);
                    break;
                }
                case Sample::Int24: {
                    const int32_t s = int32_t(std::lrint(double(x) * 8388607.0));
                    out[0] = BYTE(s), out[1] = BYTE(s >> 8), out[2] = BYTE(s >> 16);
                    break;
                }
                case Sample::Int32: {
                    const int32_t s = int32_t(std::lrint(double(x) * 2147483392.0));  // 24 valid bits, left-justified
                    std::memcpy(out, &s, 4);
                    break;
                }
            }
        }
    }
}

class WasapiOut;

// Tells the output thread when Windows' default output changes or the device goes.
class Watcher final : public IMMNotificationClient {
public:
    explicit Watcher(std::function<void()> changed) : changed_(std::move(changed)) {}
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
    ULONG STDMETHODCALLTYPE Release() override { return --refs_; }  // owned by WasapiOut's thread
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** out) override {
        if (riid == __uuidof(IUnknown) || riid == __uuidof(IMMNotificationClient)) {
            *out = static_cast<IMMNotificationClient*>(this);
            AddRef();
            return S_OK;
        }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    HRESULT STDMETHODCALLTYPE OnDefaultDeviceChanged(EDataFlow flow, ERole role, LPCWSTR) override {
        if (flow == eRender && role == eConsole) changed_();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnDeviceStateChanged(LPCWSTR, DWORD) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnDeviceAdded(LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnDeviceRemoved(LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnPropertyValueChanged(LPCWSTR, const PROPERTYKEY) override { return S_OK; }

private:
    std::function<void()> changed_;
    std::atomic<ULONG> refs_{1};
};

class WasapiOut final : public NativeOut {
public:
    WasapiOut() { wake_ = CreateEventW(nullptr, FALSE, FALSE, nullptr); }
    ~WasapiOut() override {
        stop();
        CloseHandle(wake_);
    }

    bool start(Render render, std::string& error) override {
        stop();
        if (!wake_) {  // no event to wait on or wake the thread with: it would spin
            error = "Windows couldn't make the output's wake-up event";
            return false;
        }
        render_ = std::move(render);
        overloads_ = 0;
        run_ = true;
        std::promise<std::string> first;
        auto opened = first.get_future();
        thread_ = std::thread([this, p = std::move(first)]() mutable { loop(p); });
        error = opened.get();
        if (error.empty()) return true;
        stop();
        return false;
    }
    void stop() override {
        run_ = false;
        SetEvent(wake_);
        if (thread_.joinable()) thread_.join();
    }
    void setBuffer(int frames) override {
        {
            std::lock_guard<std::mutex> l(mutex_);
            want_ = std::clamp(frames, 16, kMax);
        }
        reopen();
    }
    void setExclusive(bool on) override {
        {
            std::lock_guard<std::mutex> l(mutex_);
            if (wantExclusive_ == on) return;
            wantExclusive_ = on;
        }
        reopen();
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return info_;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return version_.load(std::memory_order_relaxed); }
    double hostRate() const override { return qpcRate_; }  // QueryPerformanceCounter ticks per second

private:
    static constexpr int kMax = 4096;  // frames the engine renders at once

    // Out quietly, then the thread opens the device again (and fades back in).
    void reopen() {
        if (!run_ || !thread_.joinable()) return;
        target_ = 0.0f;
        for (int i = 0; i < 100 && gain_.load() > 0.0f && streaming_.load(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        reopen_ = true;
        SetEvent(wake_);
    }

    struct Stream {
        Com<IMMDevice> device;
        Com<IAudioClient> client;
        Com<IAudioRenderClient> renderClient;
        HANDLE event = nullptr;
        Format format;
        bool exclusive = false;
        UINT32 bufferFrames = 0;
        int period = 0;  // frames per event
        bool classic = false;  // the classic shared stream: what plays ahead is the whole buffer
        // Lets go of the audio client and its event (the device stays), to open another way.
        void reset() {
            renderClient.reset();
            client.reset();
            if (event) CloseHandle(event);
            event = nullptr;
            format = Format{};
            exclusive = false;
            bufferFrames = 0;
            period = 0;
            classic = false;
        }
        ~Stream() {
            if (event) CloseHandle(event);
        }
    };

    void loop(std::promise<std::string>& first) {
        const bool com = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        DWORD task = 0;
        HANDLE mmcss = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
        if (mmcss) AvSetMmThreadPriority(mmcss, AVRT_PRIORITY_CRITICAL);
        Com<IMMDeviceEnumerator> devices;
        Watcher watcher([this] {
            reopen_ = true;  // from Windows' notification thread: no fade, the device already changed
            SetEvent(wake_);
        });
        bool told = false;
        const auto tell = [&](const std::string& e) {
            if (!told) first.set_value(e);
            told = true;
        };
        if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, __uuidof(IMMDeviceEnumerator),
                                    reinterpret_cast<void**>(devices.put())))) {
            tell("Windows' audio service didn't answer");
        } else {
            devices->RegisterEndpointNotificationCallback(&watcher);
            while (run_) {
                reopen_ = false;
                Stream s;
                std::string error;
                if (!open(devices.p, s, error)) {
                    if (!told) {
                        tell(error);
                        break;
                    }
                    // Unplugged, or nothing to play to: try again soon.
                    WaitForSingleObject(wake_, 500);
                    continue;
                }
                tell({});
                play(s);
                streaming_ = false;
                audio_priority::clearDevice();
                s.client->Stop();
            }
            devices->UnregisterEndpointNotificationCallback(&watcher);
        }
        tell("the output stopped");  // only if never told
        devices.reset();
        if (mmcss) AvRevertMmThreadCharacteristics(mmcss);
        if (com) CoUninitialize();
    }

    bool open(IMMDeviceEnumerator* devices, Stream& s, std::string& error) {
        int want;
        bool exclusive;
        {
            std::lock_guard<std::mutex> l(mutex_);
            want = want_;
            exclusive = wantExclusive_;
        }
        if (FAILED(devices->GetDefaultAudioEndpoint(eRender, eConsole, s.device.put()))) {
            error = "there's no sound output (Windows' Sound settings)";
            return false;
        }
        const std::string name = deviceName(s.device.p);
        const auto freshInfo = [&] {
            Info f;
            f.device = name;
            f.canExclusive = true;
            return f;
        };
        Info i = freshInfo();
        std::string note;
        bool started = false;
        // Low Latency counts as started only when the whole startup worked (the format, the event, the buffer and
        // Start); any step failing plays shared instead, with the reason in the note.
        if (exclusive) {
            if (openExclusive(s, want, i, note)) {
                s.exclusive = true;
                std::string why;
                if (finish(s, i, why)) {
                    started = true;
                } else {
                    note = "the output didn't start on its own";
                }
            }
            if (!started) {
                s.reset();  // the failed stream goes before shared opens
                i = freshInfo();
            }
        }
        if (!started) {
            exclusive = false;
            s.exclusive = false;
            if (!openShared(s, want, i, error)) return false;
            if (!finish(s, i, error)) return false;
        }
        i.exclusive = exclusive && started;
        i.note = note;
        {
            std::lock_guard<std::mutex> l(mutex_);
            info_ = i;
        }
        version_.fetch_add(1, std::memory_order_relaxed);
        audio_priority::setDevice(nullptr, double(s.period) / s.format.rate);
        return true;
    }

    // The rest of a stream's startup, once it is initialized: the event, the buffer, silence to start with, Start.
    bool finish(Stream& s, Info& i, std::string& error) {
        REFERENCE_TIME latency = 0;
        if (SUCCEEDED(s.client->GetStreamLatency(&latency))) i.deviceMs = double(latency) / 1e4;
        s.event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (!s.event || FAILED(s.client->SetEventHandle(s.event)) || FAILED(s.client->GetBufferSize(&s.bufferFrames)) ||
            FAILED(s.client->GetService(__uuidof(IAudioRenderClient), reinterpret_cast<void**>(s.renderClient.put())))) {
            error = "the output didn't start";
            return false;
        }
        if (s.exclusive) s.period = int(s.bufferFrames);
        // In the device's frames (the classic shared stream converts from 48 kHz).
        i.buffer = int(std::lround((s.classic ? int(s.bufferFrames) : s.period) * i.rate / s.format.rate));
        // Silence first, so the first events have something to play.
        BYTE* data = nullptr;
        if (SUCCEEDED(s.renderClient->GetBuffer(s.bufferFrames, &data)))
            s.renderClient->ReleaseBuffer(s.bufferFrames, AUDCLNT_BUFFERFLAGS_SILENT);
        if (FAILED(s.client->Start())) {
            error = "the output didn't start";
            return false;
        }
        return true;
    }

    bool activate(Stream& s) {
        return SUCCEEDED(s.device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, reinterpret_cast<void**>(s.client.put())));
    }

    // Low Latency: the device at 48 kHz to Togeda alone. False with `note` (why) to play shared instead.
    bool openExclusive(Stream& s, int want, Info& i, std::string& note) {
        if (!activate(s)) return note = "the output didn't open", false;
        WAVEFORMATEX* mix = nullptr;
        int channels = 2;
        if (SUCCEEDED(s.client->GetMixFormat(&mix)) && mix) {
            channels = std::max<int>(1, mix->nChannels);
            CoTaskMemFree(mix);
        }
        bool found = false;
        for (int ch : {2, channels}) {
            for (Sample t : {Sample::Float32, Sample::Int32, Sample::Int24, Sample::Int16}) {
                Format f = makeFormat(NativeEngine::kRate, ch, t);
                if (s.client->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.wf.Format, nullptr) == S_OK) {
                    s.format = f;
                    found = true;
                    break;
                }
            }
            if (found) break;
        }
        if (!found) return note = "the output can't run at 48 kHz on its own", false;
        REFERENCE_TIME def = 0, minimum = 0;
        s.client->GetDevicePeriod(&def, &minimum);
        const int minFrames = std::max(16, framesFor(minimum, s.format.rate));
        REFERENCE_TIME period = std::max(minimum, hnsFor(std::max(want, minFrames), s.format.rate));
        HRESULT hr = s.client->Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, period,
                                          &s.format.wf.Format, nullptr);
        if (hr == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) {
            // The device's own step: ask again for the size it can do.
            UINT32 aligned = 0;
            s.client->GetBufferSize(&aligned);
            period = hnsFor(int(aligned), s.format.rate);
            if (!activate(s)) return note = "the output didn't open", false;
            hr = s.client->Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, period,
                                      &s.format.wf.Format, nullptr);
        }
        if (FAILED(hr)) {
            note = hr == AUDCLNT_E_DEVICE_IN_USE ? "another app is using the output on its own"
                   : hr == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED
                       ? "Windows' Sound settings don't let apps take this output on their own (Advanced, Exclusive Mode)"
                       : "the output refused it";
            s.client.reset();
            return false;
        }
        i.min = minFrames;
        i.max = kMax;
        i.rate = s.format.rate;
        return true;
    }

    bool openShared(Stream& s, int want, Info& i, std::string& error) {
        if (!activate(s)) return error = "the output didn't open", false;
        WAVEFORMATEX* mix = nullptr;
        if (FAILED(s.client->GetMixFormat(&mix)) || !mix) return error = "the output has no format", false;
        Format mixFormat;
        const bool readable = readFormat(mix, mixFormat);
        // Windows 10 and 11 at 48 kHz: the low-latency shared stream, in the device's own steps.
        if (readable && mix->nSamplesPerSec == DWORD(NativeEngine::kRate)) {
            Com<IAudioClient3> c3;
            if (SUCCEEDED(s.client->QueryInterface(__uuidof(IAudioClient3), reinterpret_cast<void**>(c3.put())))) {
                UINT32 def = 0, step = 0, minimum = 0, maximum = 0;
                if (SUCCEEDED(c3->GetSharedModeEnginePeriod(mix, &def, &step, &minimum, &maximum)) && step) {
                    const UINT32 pick = std::clamp<UINT32>(UINT32(std::lround(double(want) / step)) * step, minimum, maximum);
                    if (SUCCEEDED(c3->InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, pick, mix, nullptr))) {
                        CoTaskMemFree(mix);
                        s.format = mixFormat;
                        s.period = int(pick);
                        i.min = int(minimum), i.max = int(std::min<UINT32>(maximum, kMax));
                        i.rate = s.format.rate;
                        return true;
                    }
                }
                if (!activate(s)) {
                    CoTaskMemFree(mix);
                    return error = "the output didn't open", false;
                }
            }
        }
        // The classic shared stream: Windows converts 48 kHz float stereo to the device and mixes every
        // device period (10 ms); the buffer holds at least two of those, so one late event doesn't drop out.
        const double rate = mix->nSamplesPerSec;
        CoTaskMemFree(mix);
        REFERENCE_TIME def = 0, minimum = 0;
        s.client->GetDevicePeriod(&def, &minimum);
        s.format = makeFormat(NativeEngine::kRate, 2, Sample::Float32);
        // A shared event-driven stream takes both durations as 0 (the engine picks its own buffer: two periods or more).
        (void)want;
        if (FAILED(s.client->Initialize(AUDCLNT_SHAREMODE_SHARED,
                                        AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
                                            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                                        0, 0, &s.format.wf.Format, nullptr)))
            return error = "the output refused 48 kHz", false;
        s.period = framesFor(def, NativeEngine::kRate);
        s.classic = true;
        i.min = framesFor(2 * def, rate);
        i.max = kMax;
        i.rate = rate;
        return true;
    }

    static std::string deviceName(IMMDevice* d) {
        Com<IPropertyStore> props;
        std::string name = "Sound output";
        if (FAILED(d->OpenPropertyStore(STGM_READ, props.put()))) return name;
        PROPVARIANT v;
        PropVariantInit(&v);
        if (SUCCEEDED(props->GetValue(kFriendlyName, &v)) && v.vt == VT_LPWSTR && v.pwszVal) name = toUtf8(v.pwszVal);
        PropVariantClear(&v);
        return name;
    }

    // Until something asks for the device to open again, it goes, or the output stops.
    void play(Stream& s) {
        std::vector<float> l(kMax), r(kMax);
        gain_ = 0.0f;  // in from silence, each time it opens
        target_ = 1.0f;
        streaming_ = true;
        const double periodSec = double(s.period) / s.format.rate;
        bool firstEvent = true;
        const HANDLE waits[2] = {s.event, wake_};
        while (run_ && !reopen_) {
            const DWORD w = WaitForMultipleObjects(2, waits, FALSE, 2000);
            if (w != WAIT_OBJECT_0) {
                if (w == WAIT_TIMEOUT) return;  // the device stopped asking: open it again
                if (w == WAIT_FAILED) {         // a handle went bad: open the device again, not in a spin
                    Sleep(100);
                    return;
                }
                continue;                       // woken: the loop's test decides
            }
            const auto t0 = std::chrono::steady_clock::now();
            audio_priority::beat();  // the hang watchdog's heartbeat
            UINT32 frames = s.bufferFrames;
            UINT32 padding = 0;  // frames still queued ahead of these
            if (!s.exclusive) {
                if (FAILED(s.client->GetCurrentPadding(&padding))) return;
                if (padding == 0 && !firstEvent) overloads_.fetch_add(1, std::memory_order_relaxed);  // it ran dry
                frames = s.bufferFrames - padding;
            }
            firstEvent = false;
            if (!frames) continue;
            BYTE* data = nullptr;
            if (FAILED(s.renderClient->GetBuffer(frames, &data))) return;  // gone: open again
            LARGE_INTEGER now{};
            QueryPerformanceCounter(&now);
            const double ticksPerFrame = qpcRate_ / double(s.format.wf.Format.nSamplesPerSec);
            for (UINT32 done = 0; done < frames;) {
                const int n = int(std::min<UINT32>(frames - done, kMax));
                // The host time (QueryPerformanceCounter) when the first of these frames goes out.
                render_(l.data(), r.data(), n, uint64_t(now.QuadPart) + uint64_t(double(padding + done) * ticksPerFrame));
                fade(l.data(), r.data(), n);
                writeFrames(s.format, l.data(), r.data(), n, data + size_t(done) * s.format.wf.Format.nBlockAlign);
                done += UINT32(n);
            }
            s.renderClient->ReleaseBuffer(frames, 0);
            if (std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count() > periodSec)
                overloads_.fetch_add(1, std::memory_order_relaxed);  // out of time this cycle
        }
    }

    // A change of buffer, mode or device fades out first and back in after (2.7 ms each way).
    void fade(float* l, float* r, int n) {
        float g = gain_.load(std::memory_order_relaxed);
        const float to = target_.load(std::memory_order_relaxed);
        if (g == 1.0f && to == 1.0f) return;
        const float step = 1.0f / 128.0f;
        for (int i = 0; i < n; ++i) {
            g = to > g ? std::min(to, g + step) : std::max(to, g - step);
            l[i] *= g;
            r[i] *= g;
        }
        gain_.store(g, std::memory_order_relaxed);
    }

    Render render_;
    const double qpcRate_ = [] { LARGE_INTEGER f{}; QueryPerformanceFrequency(&f); return double(f.QuadPart); }();
    std::thread thread_;
    HANDLE wake_ = nullptr;
    mutable std::mutex mutex_;
    int want_ = NativeOut::kDefaultBuffer;
    bool wantExclusive_ = false;
    Info info_;
    std::atomic<int> version_{0};
    std::atomic<long> overloads_{0};
    std::atomic<float> gain_{1.0f}, target_{1.0f};
    std::atomic<bool> run_{false}, reopen_{false}, streaming_{false};
};

}  // namespace

std::unique_ptr<NativeOut> makeWasapiOut() { return std::make_unique<WasapiOut>(); }

}  // namespace bridge

#endif  // _WIN32
