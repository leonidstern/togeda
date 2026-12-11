// Togeda's own declarations of PipeWire's structs and values (io/PipeWireLib.h) against PipeWire's headers (MIT),
// where they're installed: every layout and number Togeda passes across the dlopen'd library. A mismatch fails to
// compile (static_assert); the run checks the pod writers against spa's parsers.
//
//   pipewire-abi-test
#include <pipewire/extensions/metadata.h>
#include <pipewire/filter.h>
#include <pipewire/pipewire.h>
#include <spa/control/control.h>
#include <spa/node/io.h>
#include <spa/param/audio/format-utils.h>
#include <spa/param/audio/raw.h>
#include <spa/param/format.h>
#include <spa/pod/iter.h>

#include <cstddef>
#include <cstdio>

#include "PipeWireLib.h"

namespace t = bridge::pw;
using L = t::Lib;

#define SAME(a, b) static_assert(sizeof(a) == sizeof(b), #a " is " #b "'s size")
#define AT(a, fa, b, fb) static_assert(offsetof(a, fa) == offsetof(b, fb), #a "." #fa " sits where " #b "." #fb " does")

SAME(t::SpaHook, struct spa_hook);
SAME(t::SpaInterface, struct spa_interface);
SAME(t::SpaDict, struct spa_dict);
SAME(t::SpaDictItem, struct spa_dict_item);
SAME(t::SpaChunk, struct spa_chunk);
SAME(t::SpaData, struct spa_data);
AT(t::SpaData, data, struct spa_data, data);
AT(t::SpaData, chunk, struct spa_data, chunk);
AT(t::SpaData, maxsize, struct spa_data, maxsize);
SAME(t::SpaBuffer, struct spa_buffer);
AT(t::PwBuffer, size, struct pw_buffer, size);
AT(t::PwBuffer, requested, struct pw_buffer, requested);
SAME(t::PwTime, struct pw_time);
AT(t::PwTime, delay, struct pw_time, delay);
AT(t::PwTime, rate, struct pw_time, rate);
AT(t::SpaIoClock, nsec, struct spa_io_clock, nsec);
AT(t::SpaIoClock, rate, struct spa_io_clock, rate);
AT(t::SpaIoClock, duration, struct spa_io_clock, duration);
static_assert(offsetof(struct spa_io_position, clock) == 0, "spa_io_position starts with its clock");
SAME(t::StreamEvents, struct pw_stream_events);
AT(t::StreamEvents, process, struct pw_stream_events, process);
AT(t::StreamEvents, state_changed, struct pw_stream_events, state_changed);
SAME(t::FilterEvents, struct pw_filter_events);
AT(t::FilterEvents, process, struct pw_filter_events, process);
SAME(t::CoreEvents, struct pw_core_events);
AT(t::CoreEvents, done, struct pw_core_events, done);
AT(t::CoreMethods, sync, struct pw_core_methods, sync);
AT(t::CoreMethods, get_registry, struct pw_core_methods, get_registry);
AT(t::CoreMethods, create_object, struct pw_core_methods, create_object);
AT(t::CoreMethods, add_listener, struct pw_core_methods, add_listener);
SAME(t::RegistryEvents, struct pw_registry_events);
AT(t::RegistryMethods, bind, struct pw_registry_methods, bind);
SAME(t::MetadataEvents, struct pw_metadata_events);
AT(t::MetadataMethods, add_listener, struct pw_metadata_methods, add_listener);

static_assert(L::kDirInput == PW_DIRECTION_INPUT && L::kDirOutput == PW_DIRECTION_OUTPUT, "directions");
static_assert(L::kIdAny == PW_ID_ANY, "PW_ID_ANY");
static_assert(L::kStreamAutoconnect == PW_STREAM_FLAG_AUTOCONNECT && L::kStreamMapBuffers == PW_STREAM_FLAG_MAP_BUFFERS &&
                  L::kStreamRtProcess == PW_STREAM_FLAG_RT_PROCESS && L::kStreamTrigger == PW_STREAM_FLAG_TRIGGER &&
                  L::kStreamAsync == PW_STREAM_FLAG_ASYNC,
              "stream flags");
static_assert(L::kFilterRtProcess == PW_FILTER_FLAG_RT_PROCESS && L::kFilterPortMapBuffers == PW_FILTER_PORT_FLAG_MAP_BUFFERS,
              "filter flags");
static_assert(L::kStateError == PW_STREAM_STATE_ERROR && L::kStateStreaming == PW_STREAM_STATE_STREAMING, "states");
static_assert(L::kParamEnumFormat == SPA_PARAM_EnumFormat && L::kTypeObjectFormat == SPA_TYPE_OBJECT_Format, "format object");
static_assert(L::kFormatMediaType == SPA_FORMAT_mediaType && L::kFormatMediaSubtype == SPA_FORMAT_mediaSubtype &&
                  L::kFormatAudioFormat == SPA_FORMAT_AUDIO_format && L::kFormatAudioRate == SPA_FORMAT_AUDIO_rate &&
                  L::kFormatAudioChannels == SPA_FORMAT_AUDIO_channels &&
                  L::kFormatAudioPosition == SPA_FORMAT_AUDIO_position,
              "format keys");
static_assert(L::kMediaAudio == SPA_MEDIA_TYPE_audio && L::kSubtypeRaw == SPA_MEDIA_SUBTYPE_raw &&
                  L::kAudioF32P == SPA_AUDIO_FORMAT_F32P,
              "audio values");
static_assert(L::kChannelFL == SPA_AUDIO_CHANNEL_FL && L::kChannelFR == SPA_AUDIO_CHANNEL_FR &&
                  L::kChannelAux0 == SPA_AUDIO_CHANNEL_AUX0,
              "channels");
static_assert(L::kPodId == SPA_TYPE_Id && L::kPodInt == SPA_TYPE_Int && L::kPodBytes == SPA_TYPE_Bytes &&
                  L::kPodArray == SPA_TYPE_Array && L::kPodObject == SPA_TYPE_Object &&
                  L::kPodSequence == SPA_TYPE_Sequence && L::kControlMidi == SPA_CONTROL_Midi,
              "pod types");

int main() {
    int bad = 0;
    // The format Togeda writes, read by spa's own parser.
    uint8_t buf[256];
    const auto* pod = static_cast<const struct spa_pod*>(t::audioFormat(buf, sizeof buf, 44100, 4));
    struct spa_audio_info_raw info = {};
    const int r = spa_format_audio_raw_parse(pod, &info);
    const bool fmt = r >= 0 && info.format == SPA_AUDIO_FORMAT_F32P && info.rate == 44100 && info.channels == 4 &&
                     info.position[0] == SPA_AUDIO_CHANNEL_FL && info.position[1] == SPA_AUDIO_CHANNEL_FR &&
                     info.position[2] == SPA_AUDIO_CHANNEL_AUX0 && info.position[3] == SPA_AUDIO_CHANNEL_AUX0 + 1;
    std::printf("%s the audio format pod parses: F32P, 44100 Hz, 4 channels, FL FR AUX0 AUX1\n", fmt ? "ok  " : "FAIL");
    bad += !fmt;
    // MIDI Togeda writes, walked by spa's sequence iterator.
    const uint8_t a[3] = {0x90, 60, 100}, b[2] = {0xc0, 5};
    const t::MidiEvent ev[] = {{3, a, 3}, {17, b, 2}};
    uint8_t seq[256];
    t::writeMidi(seq, sizeof seq, ev, 2);
    int n = 0;
    bool ok = true;
    struct spa_pod_control* c;
    SPA_POD_SEQUENCE_FOREACH(reinterpret_cast<struct spa_pod_sequence*>(seq), c) {
        ok = ok && c->type == SPA_CONTROL_Midi && c->offset == (n ? 17u : 3u) &&
             SPA_POD_BODY_SIZE(&c->value) == (n ? 2u : 3u);
        ++n;
    }
    ok = ok && n == 2;
    std::printf("%s MIDI pods walk as spa's: 2 controls at 3 and 17\n", ok ? "ok  " : "FAIL");
    bad += !ok;
    // And Togeda reads what it wrote.
    int back = 0;
    t::readMidi(seq, sizeof seq, [&](uint32_t off, const uint8_t* d, uint32_t len) {
        back += (off == 3 && len == 3 && d[1] == 60) || (off == 17 && len == 2 && d[1] == 5);
    });
    std::printf("%s readMidi reads them back\n", back == 2 ? "ok  " : "FAIL");
    bad += back != 2;
    return bad ? 1 : 0;
}
