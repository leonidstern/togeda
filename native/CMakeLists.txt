# native/: all of Togeda's C++ in one CMake tree (Leo 2026-12-01, option 4 of the native map; once engine/ and
# bridge/). Libraries, each a folder, each linking only the ones under it:
#
#   daw_core         rt/           the real-time core: mixer, player, export, plug-in lanes, warp streams
#   daw_media        media/        decode, peaks, proxies, FLAC, stretch, beats
#   daw_realtime     rt/           thread priorities, audio workgroups, the bell threads wait on
#   daw_base         base/         files, JSON helpers, processes
#   daw_wire         wire/         the local WebSocket server and the block protocol
#   daw_io           io/           MIDI and the sound output
#   daw_plugin_host  plugin_host/  AU, VST3 and CLAP hosting, chains, helpers' shared memory, scans, outboard gear
#   daw_bridge_core  services/     the project services behind the socket: Bridge, the native engine, exports,
#                                  media store, project folders, uploads, sign-in
#   togeda_engine    capi/         the one shared library the GPUI app links (include/togeda_engine.h)
#
# helpers/ are the plug-in processes, tools/ the command line programs, tests/ every test and bench.
# Audio Units hosted with Apple's own APIs (Leo 2026-10-26: no JUCE), VST3 through the Steinberg VST3 SDK (MIT
# since 3.8), CLAP through its C headers (MIT).
#
#   cmake -S native -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release
#   cmake --build build-bridge
#
# -DTOGEDA_ENGINE_ONLY=ON builds only daw_core, daw_media, their tests and daw-media (media-jobs' image, the
# engine job): nothing else is downloaded or configured.
# Mac and Linux (the CLI's tools and tests). The Windows app waits on the park/windows branch.
# Licences: Mbed TLS Apache-2.0, nlohmann/json MIT, VST3 SDK MIT, CLAP MIT, libopus and libFLAC BSD-3,
# dr_libs MIT-0 and Signalsmith Stretch MIT (third_party/).
cmake_minimum_required(VERSION 3.24)
# DAW_BRIDGE_BUILD is the CI run number: the version the app shows (0.1.<build>)
# and the bundle version Sparkle compares when it updates the Mac app.
set(DAW_BRIDGE_BUILD "0" CACHE STRING "Build number")
project(daw_bridge VERSION 0.1.${DAW_BRIDGE_BUILD} LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
if(APPLE)
  enable_language(OBJCXX)
endif()
option(TOGEDA_ENGINE_ONLY "Only the engine libraries, their tests and daw-media" OFF)
option(TOGEDA_TESTS "Build the tests and benches" ON)

# Sanitizer builds for the nightly (Leo 2026-12-04, recs 1 and 2 of the open-source DAW testing survey; Tracktion Engine
# and Zrythm run the same): -DTOGEDA_SANITIZE=address builds everything with Clang's AddressSanitizer and
# UndefinedBehaviorSanitizer, =thread with ThreadSanitizer, =realtime with RealtimeSanitizer (Clang 20+), which stops a
# test when code marked DAW_NONBLOCKING (daw/rt.h) really locks, allocates or makes a system call while it runs. No
# other tool: all three come with Clang. tooling/nightly/run.sh's `sanitize` step builds one a night.
set(TOGEDA_SANITIZE "" CACHE STRING "Sanitizer build: address, thread or realtime (empty: none)")
if(TOGEDA_SANITIZE)
  if(TOGEDA_SANITIZE STREQUAL "address")
    set(_san -fsanitize=address,undefined -fno-sanitize=function,vptr)
  elseif(TOGEDA_SANITIZE STREQUAL "thread")
    set(_san -fsanitize=thread)
  elseif(TOGEDA_SANITIZE STREQUAL "realtime")
    set(_san -fsanitize=realtime)
  else()
    message(FATAL_ERROR "TOGEDA_SANITIZE is address, thread or realtime, not ${TOGEDA_SANITIZE}")
  endif()
  include(CheckCXXSourceCompiles)
  set(CMAKE_REQUIRED_FLAGS "${_san}")
  set(CMAKE_REQUIRED_LINK_OPTIONS ${_san})
  string(REPLACE ";" " " CMAKE_REQUIRED_FLAGS "${CMAKE_REQUIRED_FLAGS}")
  check_cxx_source_compiles("int main() { return 0; }" TOGEDA_SANITIZE_WORKS_${TOGEDA_SANITIZE})
  unset(CMAKE_REQUIRED_FLAGS)
  unset(CMAKE_REQUIRED_LINK_OPTIONS)
  if(NOT TOGEDA_SANITIZE_WORKS_${TOGEDA_SANITIZE})
    message(FATAL_ERROR "This compiler can't build with ${_san}")
  endif()
  add_compile_options(${_san} -fno-omit-frame-pointer -g)
  add_link_options(${_san})
endif()

# The engine as a library for the GPUI app (include/togeda_engine.h, crates/engine): everything it links must be
# position independent.
option(DAW_BRIDGE_EMBED "Build libtogeda_engine, the engine for the GPUI app" OFF)
if(DAW_BRIDGE_EMBED)
  set(CMAKE_POSITION_INDEPENDENT_CODE ON)
endif()


# ---------- rt/: the real-time core (mixer, player, export, plug-in lanes, live warp streams, the snapshot) ----------
add_library(daw_core STATIC rt/mixer.cpp rt/player.cpp rt/export.cpp rt/bridge.cpp rt/stream.cpp rt/snapshot_io.cpp rt/metronome.cpp)
target_include_directories(daw_core PUBLIC include)
# Live warp streams (rt/stream.cpp) run Signalsmith Stretch: as in daw_media,
# optimised even in Debug, and the vendored header's warnings left out.
target_include_directories(daw_core SYSTEM PRIVATE third_party/signalsmith)
set_source_files_properties(rt/stream.cpp PROPERTIES COMPILE_OPTIONS -O2)
# On a Mac, Signalsmith's FFTs and vector maths run on Accelerate (vDSP) instead of its own code.
if(APPLE)
  target_compile_definitions(daw_core PRIVATE SIGNALSMITH_USE_ACCELERATE)
  target_link_libraries(daw_core PUBLIC "-framework Accelerate")
endif()
target_compile_options(daw_core PRIVATE -Wall -Wextra -Wpedantic)
# Real-time checks (daw/rt.h, Leo 2026-12-01, C++ upgrades pick 1): a lock, allocation or wait inside a function
# marked DAW_NONBLOCKING fails the build (Leo 2026-12-06, "yes" to an audio-thread check that fails; they were
# warnings, and 25 had piled up). Clang 20 and later; others don't know the flag.
include(CheckCXXCompilerFlag)
check_cxx_compiler_flag(-Wfunction-effects DAW_HAS_FUNCTION_EFFECTS)
set(DAW_RT_FLAGS -Wfunction-effects -Werror=function-effects -Wno-perf-constraint-implies-noexcept)
if(DAW_HAS_FUNCTION_EFFECTS)
  target_compile_options(daw_core PRIVATE ${DAW_RT_FLAGS})
endif()


# ---------- media/: the media library (decode, peaks, proxies, takes, calibration) ----------
# Codecs come as release tarballs pinned by hash. Licences: dr_libs MIT-0
# (vendored), Signalsmith Stretch MIT (vendored), libopus BSD-3, libFLAC BSD-3.
include(FetchContent)
set(BUILD_SHARED_LIBS OFF)
set(OPUS_BUILD_PROGRAMS OFF CACHE BOOL "" FORCE)
set(OPUS_BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_PKG_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_CMAKE_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
# Every arm64 has NEON: Opus's own NEON code then, not its plain C (it can't detect it at run time on a Mac, so
# without this the quick copies' encode ran all scalar: 563 ms for 2 minutes on an M5). The bytes of a quick copy
# change with it (still a valid Opus stream, checked by daw-media check-proxy).
if(CMAKE_OSX_ARCHITECTURES STREQUAL "arm64" OR (NOT CMAKE_OSX_ARCHITECTURES AND CMAKE_SYSTEM_PROCESSOR MATCHES "^(arm64|aarch64|ARM64)$"))
  # OPUS_MAY_HAVE_NEON stays on: Opus declares its NEON functions only with it (its "run-time detection needed"
  # message is harmless, the presumed calls need none).
  set(OPUS_PRESUME_NEON ON CACHE BOOL "" FORCE)
endif()
set(BUILD_CXXLIBS OFF CACHE BOOL "" FORCE)
set(BUILD_PROGRAMS OFF CACHE BOOL "" FORCE)
set(BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(BUILD_DOCS OFF CACHE BOOL "" FORCE)
set(WITH_OGG OFF CACHE BOOL "" FORCE)
set(INSTALL_MANPAGES OFF CACHE BOOL "" FORCE)
set(INSTALL_PKGCONFIG_MODULES OFF CACHE BOOL "" FORCE)
set(INSTALL_CMAKE_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
FetchContent_Declare(opus
  # xiph.org's copy when GitHub's release download fails (Windows runners got HTTP 618 twice on 2026-11-30).
  URL https://github.com/xiph/opus/releases/download/v1.5.2/opus-1.5.2.tar.gz
      https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz
  URL_HASH SHA256=65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_Declare(flac
  URL https://github.com/xiph/flac/releases/download/1.4.3/flac-1.4.3.tar.xz
  URL_HASH SHA256=6c58e69cd22348f441b861092b825e591d0b822e106de6eb0ee4d05d27205b70
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(opus flac)

add_library(daw_media STATIC
  media/sha256.cpp media/decode.cpp media/peaks.cpp media/resample.cpp
  media/proxy.cpp media/flac.cpp media/calibrate.cpp media/stretch.cpp media/beats.cpp media/hpss.cpp)
target_include_directories(daw_media PUBLIC include PRIVATE third_party/dr_libs third_party/signalsmith)
# Stretch is heavy number crunching: optimise it even in Debug builds.
set_source_files_properties(media/stretch.cpp media/beats.cpp media/hpss.cpp PROPERTIES COMPILE_OPTIONS -O2)
target_link_libraries(daw_media PRIVATE opus FLAC)
# The resampler gives the same samples however a file is cut into chunks (played from disk or from
# memory) only without fused multiply-adds, which clang makes on arm64 Macs.
set_source_files_properties(media/resample.cpp PROPERTIES COMPILE_OPTIONS -ffp-contract=off)
if(APPLE)
  target_link_libraries(daw_media PUBLIC "-framework Accelerate")  # daw/fft.h on a Mac is vDSP
  target_compile_definitions(daw_media PRIVATE SIGNALSMITH_USE_ACCELERATE)  # and Signalsmith Stretch's FFTs
endif()

# Native build: tests now; server renders and the v2 connector later.
# No fused multiply-adds (clang contracts them on arm64 Macs): the tests
# compare renders sample for sample.
target_compile_options(daw_core PRIVATE -ffp-contract=off)
add_compile_options(-ffp-contract=off)
enable_testing()
if(TOGEDA_TESTS)
add_executable(mixer_test tests/engine/mixer_test.cpp)
target_link_libraries(mixer_test PRIVATE daw_core)
add_test(NAME mixer_test COMMAND mixer_test)
add_executable(player_test tests/engine/player_test.cpp)
target_link_libraries(player_test PRIVATE daw_core)
add_test(NAME player_test COMMAND player_test)
add_executable(stream_test tests/engine/stream_test.cpp)
target_link_libraries(stream_test PRIVATE daw_core)
add_test(NAME stream_test COMMAND stream_test)
add_executable(bridge_test tests/engine/bridge_test.cpp)
target_link_libraries(bridge_test PRIVATE daw_core)
add_test(NAME bridge_test COMMAND bridge_test)
add_executable(export_test tests/engine/export_test.cpp)
target_link_libraries(export_test PRIVATE daw_core)
add_test(NAME export_test COMMAND export_test)
add_executable(media_test tests/engine/media_test.cpp)
target_link_libraries(media_test PRIVATE daw_media)
add_test(NAME media_test COMMAND media_test)
add_executable(snapshot_test tests/engine/snapshot_test.cpp)
target_link_libraries(snapshot_test PRIVATE daw_core)
add_test(NAME snapshot_test COMMAND snapshot_test ${CMAKE_CURRENT_SOURCE_DIR}/tests/engine/snapshot_v1.bin)
set_tests_properties(mixer_test player_test stream_test bridge_test export_test media_test snapshot_test PROPERTIES LABELS engine)
# The engine behavior spec's tests (docs/specs/engine-behavior.md, EB-*), one binary per area.
foreach(t transport_loop_test routing_test tempo_midi_test plugin_stream_test render_accuracy_test)
  add_executable(${t} tests/engine/${t}.cpp)
  target_link_libraries(${t} PRIVATE daw_core)
  add_test(NAME ${t} COMMAND ${t})
  set_tests_properties(${t} PROPERTIES LABELS engine)
endforeach()

# Golden renders (rec 4 of the DAW testing survey): today's mix, stems and notes against tests/engine/golden/*.flac.
add_executable(golden_render_test tests/engine/golden_render_test.cpp)
target_link_libraries(golden_render_test PRIVATE daw_core daw_media)
add_test(NAME golden_render_test COMMAND golden_render_test ${CMAKE_CURRENT_SOURCE_DIR}/tests/engine/golden)
set_tests_properties(golden_render_test PROPERTIES LABELS engine)

# Proof the sanitizer is armed: it must stop this program (tests/engine/sanitizer_canary.cpp).
if(TOGEDA_SANITIZE)
  add_executable(sanitizer_canary tests/engine/sanitizer_canary.cpp)
  target_link_libraries(sanitizer_canary PRIVATE daw_core)
  add_test(NAME sanitizer_canary COMMAND sanitizer_canary)
  # A trip must end the program with an exit code, not a signal: ctest's WILL_FAIL doesn't turn a crash into a pass,
  # and on a Mac RealtimeSanitizer and AddressSanitizer abort() by default.
  set_tests_properties(sanitizer_canary PROPERTIES LABELS engine WILL_FAIL TRUE
    ENVIRONMENT "RTSAN_OPTIONS=halt_on_error=1:abort_on_error=0;ASAN_OPTIONS=halt_on_error=1:abort_on_error=0;TSAN_OPTIONS=halt_on_error=1:abort_on_error=0")
endif()

endif()  # TOGEDA_TESTS

# Server tool for media-jobs (CD-79): probe, peaks and proxy in one pass.
add_executable(daw-media tools/daw_media.cpp)
target_link_libraries(daw-media PRIVATE daw_media)

if(TOGEDA_TESTS)
# Speed benches (not tests): a big song through the player and a bounce, block times and a hash of the samples.
add_executable(player_bench tests/engine/player_bench.cpp)
target_link_libraries(player_bench PRIVATE daw_core)
# Round 2 benches: snapshot parse and swap, stem passes, warp renders and live streams, decode, peaks, proxies, plug-in lanes.
add_executable(round2_bench tests/engine/round2_bench.cpp)
target_link_libraries(round2_bench PRIVATE daw_core daw_media)
# The spec's performance budgets (EB-B*): CPU per block, plug-in lanes, export speed, MIDI, latency; JSON lines.
add_executable(engine_bench tests/engine/engine_bench.cpp)
target_link_libraries(engine_bench PRIVATE daw_core)
endif()  # TOGEDA_TESTS

if(TOGEDA_ENGINE_ONLY)
  return()
endif()

set(ENABLE_PROGRAMS OFF CACHE BOOL "" FORCE)
set(ENABLE_TESTING OFF CACHE BOOL "" FORCE)
set(USE_SHARED_MBEDTLS_LIBRARY OFF CACHE BOOL "" FORCE)
set(MBEDTLS_FATAL_WARNINGS OFF CACHE BOOL "" FORCE)
FetchContent_Declare(mbedtls
  URL https://github.com/Mbed-TLS/mbedtls/releases/download/mbedtls-3.6.5/mbedtls-3.6.5.tar.bz2
  URL_HASH SHA256=4a11f1777bb95bf4ad96721cac945a26e04bf19f57d905f241fe77ebeddf46d8
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_Declare(json
  URL https://github.com/nlohmann/json/releases/download/v3.11.3/json.tar.xz
  URL_HASH SHA256=d6c65aca6b1ed68e7a182f4757257b107ae403032760ed6ef121c9d55e81757d
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(mbedtls json)

# VST3 SDK v3.8.1_build_84: only the hosting sources are compiled (SOURCE_SUBDIR
# points nowhere, so the SDK's own project, samples and VSTGUI stay out).
option(DAW_BRIDGE_VST3 "Host VST3 plug-ins" ON)
if(DAW_BRIDGE_VST3)
  FetchContent_Declare(vst3sdk
    GIT_REPOSITORY https://github.com/steinbergmedia/vst3sdk.git
    GIT_TAG 3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96
    GIT_SUBMODULES base pluginterfaces public.sdk
    SOURCE_SUBDIR no-cmake)
  FetchContent_MakeAvailable(vst3sdk)
  set(VST3 ${vst3sdk_SOURCE_DIR})
  add_library(vst3_hosting STATIC
    ${VST3}/base/source/baseiids.cpp
    ${VST3}/base/source/fbuffer.cpp
    ${VST3}/base/source/fdebug.cpp
    ${VST3}/base/source/fobject.cpp
    ${VST3}/base/source/fstreamer.cpp
    ${VST3}/base/source/fstring.cpp
    ${VST3}/base/source/updatehandler.cpp
    ${VST3}/base/thread/source/fcondition.cpp
    ${VST3}/base/thread/source/flock.cpp
    ${VST3}/pluginterfaces/base/conststringtable.cpp
    ${VST3}/pluginterfaces/base/coreiids.cpp
    ${VST3}/pluginterfaces/base/funknown.cpp
    ${VST3}/pluginterfaces/base/ustring.cpp
    ${VST3}/public.sdk/source/common/commoniids.cpp
    ${VST3}/public.sdk/source/common/commonstringconvert.cpp
    ${VST3}/public.sdk/source/common/memorystream.cpp
    ${VST3}/public.sdk/source/vst/hosting/eventlist.cpp
    ${VST3}/public.sdk/source/vst/hosting/hostclasses.cpp
    ${VST3}/public.sdk/source/vst/hosting/module.cpp
    ${VST3}/public.sdk/source/vst/hosting/parameterchanges.cpp
    ${VST3}/public.sdk/source/vst/hosting/pluginterfacesupport.cpp
    ${VST3}/public.sdk/source/vst/hosting/processdata.cpp
    ${VST3}/public.sdk/source/vst/moduleinfo/moduleinfoparser.cpp
    ${VST3}/public.sdk/source/vst/utility/stringconvert.cpp
    ${VST3}/public.sdk/source/vst/vstinitiids.cpp)
  if(APPLE)
    target_sources(vst3_hosting PRIVATE ${VST3}/public.sdk/source/vst/hosting/module_mac.mm)
    set_source_files_properties(${VST3}/public.sdk/source/vst/hosting/module_mac.mm PROPERTIES COMPILE_OPTIONS -fobjc-arc)
    target_link_libraries(vst3_hosting PUBLIC "-framework CoreFoundation" "-framework Cocoa")
  elseif(UNIX)
    target_sources(vst3_hosting PRIVATE ${VST3}/public.sdk/source/vst/hosting/module_linux.cpp)
    target_link_libraries(vst3_hosting PUBLIC ${CMAKE_DL_LIBS})
  endif()
  # The SDK is C++17.
  set_target_properties(vst3_hosting PROPERTIES CXX_STANDARD 17)
  target_include_directories(vst3_hosting PUBLIC ${VST3})
  target_compile_definitions(vst3_hosting PUBLIC RELEASE=1)
  target_compile_options(vst3_hosting PRIVATE -w)
endif()

# CLAP 1.2.9: headers only. Also builds the bridge's test plug-in,
# "Test CLAP Delay" (tests/clap-delay), into <build>/test-clap for the e2e test.
option(DAW_BRIDGE_CLAP "Host CLAP plug-ins" ON)
if(DAW_BRIDGE_CLAP)
  FetchContent_Declare(clap
    GIT_REPOSITORY https://github.com/free-audio/clap.git
    GIT_TAG cd94482ba5941ae410809b6fbaed3bc851044270  # 1.2.9
    SOURCE_SUBDIR no-cmake)
  FetchContent_MakeAvailable(clap)
  add_library(clap_headers INTERFACE)
  target_include_directories(clap_headers INTERFACE ${clap_SOURCE_DIR}/include)

  add_library(test-clap-delay MODULE tests/clap-delay/TestClapDelay.cpp)
  target_link_libraries(test-clap-delay PRIVATE clap_headers)
  set_target_properties(test-clap-delay PROPERTIES OUTPUT_NAME "Test CLAP Delay" PREFIX "" SUFFIX ".clap"
    CXX_VISIBILITY_PRESET hidden LIBRARY_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/test-clap)
  if(APPLE)
    set_target_properties(test-clap-delay PROPERTIES BUNDLE TRUE BUNDLE_EXTENSION clap SUFFIX ""
      MACOSX_BUNDLE_GUI_IDENTIFIER com.dawbridge.test-delay)
  endif()
endif()

# Every folder's headers, for every library here: sources include each other by bare name ("Chain.h").
add_library(daw_native_headers INTERFACE)
target_include_directories(daw_native_headers INTERFACE base wire rt media io plugin_host services include)
target_link_libraries(daw_native_headers INTERFACE daw_core nlohmann_json::nlohmann_json)
target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_NATIVE=1)
function(daw_native_library name)
  add_library(${name} STATIC ${ARGN})
  target_link_libraries(${name} PUBLIC daw_native_headers)
  target_compile_options(${name} PRIVATE -Wall -Wextra)
  if(DAW_HAS_FUNCTION_EFFECTS)  # checked above: the real-time checks of daw/rt.h
    target_compile_options(${name} PRIVATE ${DAW_RT_FLAGS})
  endif()
  # The headers nearly every file reads, parsed once (Leo 2026-12-01, C++ upgrades pick 4): 25% less compile CPU.
  # Left out of universal builds (two -arch flags), where a precompiled header can't be shared.
  list(LENGTH CMAKE_OSX_ARCHITECTURES daw_archs)
  if(daw_archs LESS_EQUAL 1)
    target_precompile_headers(${name} PRIVATE <algorithm> <atomic> <chrono> <filesystem> <functional> <map>
      <memory> <mutex> <sstream> <string> <thread> <vector> <nlohmann/json.hpp>)
  endif()
endfunction()

# rt/: priorities for threads that make sound (audio workgroups on a Mac) and the bell they wait on.
daw_native_library(daw_realtime rt/Realtime.cpp rt/AudioPriority.cpp rt/ShmWait.cpp)
# base/: files, processes, hashes.
daw_native_library(daw_base base/Util.cpp base/Random.cpp)
target_link_libraries(daw_base PUBLIC mbedcrypto daw_media)
# wire/: the local WebSocket server (Protocol.h is the block layout plug-in helpers share).
daw_native_library(daw_wire wire/Server.cpp)
target_link_libraries(daw_wire PUBLIC daw_base)
# io/: MIDI and the sound output (Core Audio on a Mac, ALSA on Linux, the null clock elsewhere).
daw_native_library(daw_io io/Midi.cpp io/NativeOut.cpp io/KeepAwake.cpp)
target_link_libraries(daw_io PUBLIC daw_realtime)
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  # Sound on Linux through PipeWire, JACK (PipeWire's own MIT libjack) or ALSA (io/LinuxAudio.h), each library opened
  # at run time: no build dependency. MIDI through the ALSA sequencer and PipeWire, the same way.
  target_sources(daw_io PRIVATE io/AlsaLib.cpp io/NativeOutAlsa.cpp io/MidiAlsa.cpp io/PipeWireLib.cpp
    io/NativeOutPipeWire.cpp io/JackLib.cpp io/NativeOutJack.cpp io/NativeOutLinux.cpp io/MidiPipeWire.cpp io/MidiLinux.cpp)
  target_link_libraries(daw_io PUBLIC ${CMAKE_DL_LIBS})
endif()
if(APPLE)
  target_link_libraries(daw_io PUBLIC "-framework IOKit" "-framework CoreFoundation")  # sleep and wake (NativeOut, recs 24)
endif()
# plug_host/: plug-ins, their chains, helpers' shared memory, scans and outboard gear.
daw_native_library(daw_plugin_host plugin_host/Chain.cpp plugin_host/Spectrum.cpp plugin_host/Hardware.cpp
  plugin_host/RemoteHost.cpp plugin_host/TestHost.cpp plugin_host/DeviceHost.cpp plugin_host/Scan.cpp plugin_host/CachePath.cpp plugin_host/VendorPresets.cpp
  plugin_host/Workgroup.cpp)
target_link_libraries(daw_plugin_host PUBLIC daw_base daw_realtime daw_io)
# services/: what the socket and the C interface offer. The native engine (NativeEngine.h) is Togeda's own C++
# engine and media code played through io/.
daw_native_library(daw_bridge_core
  services/Bridge.cpp services/Places.cpp services/Library.cpp services/SongFolders.cpp services/AppState.cpp
  services/SignIn.cpp services/PictureRead.cpp services/Uploads.cpp
  services/NativeEngine.cpp services/TakeFile.cpp services/NativeExport.cpp services/Analyze.cpp
  services/MediaStore.cpp)
target_link_libraries(daw_bridge_core PUBLIC daw_plugin_host daw_wire daw_io daw_base daw_realtime daw_core daw_media)
# Updates (Sparkle) are checked only by builds with the public key; CI derives it from the SPARKLE_PRIVATE_KEY
# secret.
set(DAW_BRIDGE_ED_KEY "" CACHE STRING "Update signing public key, base64 (Sparkle's SUPublicEDKey)")
target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_VERSION="${PROJECT_VERSION}"
  DAW_BRIDGE_BUILD_NUMBER=${DAW_BRIDGE_BUILD} DAW_BRIDGE_ED_KEY="${DAW_BRIDGE_ED_KEY}")

if(UNIX AND NOT APPLE)
  target_link_libraries(daw_plugin_host PUBLIC rt)  # shm_open (plug-ins in their own process, RemoteHost.cpp)
  # the microphone and audio interface (Hardware.h) through PipeWire, JACK or ALSA (HardwareLinux.cpp picks)
  target_sources(daw_plugin_host PRIVATE plugin_host/HardwareAlsa.cpp plugin_host/HardwarePipeWire.cpp
    plugin_host/HardwareJack.cpp plugin_host/HardwareLinux.cpp)
elseif(APPLE)
  # audio work intervals (rt/Realtime.cpp), the output device (io/NativeOut.cpp)
  target_link_libraries(daw_realtime PUBLIC "-framework AudioToolbox" "-framework CoreAudio" "-framework CoreFoundation")
  target_sources(daw_plugin_host PRIVATE plugin_host/HardwareMac.cpp)  # the audio interface for hardware plug-ins (Hardware.h)
  target_sources(daw_bridge_core PRIVATE services/M4a.cpp)  # an export's M4A copy, made in the app (NativeExport.h)
  target_link_libraries(daw_bridge_core PUBLIC "-framework AudioToolbox" "-framework CoreFoundation")
endif()
if(DAW_BRIDGE_VST3)
  target_sources(daw_plugin_host PRIVATE plugin_host/Vst3Host.cpp)
  target_link_libraries(daw_plugin_host PUBLIC vst3_hosting)
  target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_VST3=1)
endif()
if(DAW_BRIDGE_CLAP)
  target_sources(daw_plugin_host PRIVATE plugin_host/ClapHost.cpp)
  target_link_libraries(daw_plugin_host PUBLIC clap_headers ${CMAKE_DL_LIBS})
  target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_CLAP=1)
endif()
# Linux: plug-in windows. The plug-in helper's main thread is a run loop (plugin_host/RunLoopLinux.cpp) that VST3's
# IRunLoop and CLAP's timer and posix-fd support hang the editor's X connection on; the windows are X11 (XWayland under
# Wayland), libX11 opened at run time (plugin_host/WindowX11.cpp), so only its headers are needed to build: without
# them plug-ins have no window, as before.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  target_sources(daw_plugin_host PRIVATE plugin_host/RunLoopLinux.cpp)
  find_path(DAW_X11_INCLUDE X11/Xlib.h)
  if(DAW_X11_INCLUDE)
    target_sources(daw_plugin_host PRIVATE plugin_host/WindowX11.cpp)
    target_include_directories(daw_plugin_host PRIVATE ${DAW_X11_INCLUDE})
    target_link_libraries(daw_plugin_host PUBLIC ${CMAKE_DL_LIBS})
    target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_X11=1)
    if(DAW_BRIDGE_VST3)
      target_sources(daw_plugin_host PRIVATE plugin_host/Vst3EditorX11.cpp)
    endif()
    if(DAW_BRIDGE_CLAP)
      target_sources(daw_plugin_host PRIVATE plugin_host/ClapEditorX11.cpp)
    endif()
  else()
    message(STATUS "No X11 headers (libx11-dev): Linux plug-ins open without their windows")
  endif()
endif()

set(MAC_FRAMEWORKS "-framework Foundation" "-framework AudioToolbox" "-framework AVFoundation"
  "-framework CoreAudioKit" "-framework AppKit")
# A plug-in's window and the Audio Unit host: Objective-C++, compiled into each program that opens plug-ins.
set(MAC_PLUGIN_SOURCES plugin_host/AuHost.mm plugin_host/Vst3Editor.mm plugin_host/ClapEditor.mm)

# ---------- capi/: the engine inside the GPUI app ----------
# One shared library with a C interface (include/togeda_engine.h); crates/engine's build.rs builds it with
# -DDAW_BRIDGE_EMBED=ON.
if(DAW_BRIDGE_EMBED)
  add_library(togeda_engine SHARED capi/Engine.cpp)
  target_link_libraries(togeda_engine PRIVATE daw_bridge_core)
  target_include_directories(togeda_engine PUBLIC include)
  if(APPLE)
    target_sources(togeda_engine PRIVATE capi/EngineMac.mm services/Keychain.mm services/Http.mm services/ShareVideo.mm
      services/ReadPicture.mm services/CutRender.mm io/AppAudio.mm io/MidiMac.mm ${MAC_PLUGIN_SOURCES})
    target_compile_definitions(togeda_engine PRIVATE DAW_BRIDGE_AU=1)
    target_compile_options(togeda_engine PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
    target_link_libraries(togeda_engine PRIVATE ${MAC_FRAMEWORKS} "-framework CoreMIDI" "-framework SystemConfiguration" "-framework Security"
      "-framework UniformTypeIdentifiers" "-framework CoreText" "-framework CoreVideo" "-framework CoreMedia"
      "-framework VideoToolbox" "-framework QuartzCore" "-framework CoreImage" "-framework ImageIO" "-framework Metal")
    # Only the C interface leaves the library.
    target_link_options(togeda_engine PRIVATE "-Wl,-exported_symbol,_togeda_engine_*" -Wl,-dead_strip
      "-Wl,-install_name,@rpath/libtogeda_engine.dylib")
  elseif(UNIX)
    # Linux's shell services (EngineLinux.cpp): the network through libcurl (libcurl4-openssl-dev to build; without
    # it uploads only reach http:// stacks). The keyring is the app's (togeda_engine.h secret_read, crates/engine).
    # Picture and video run the person's own ffmpeg program (services/FfmpegLinux.h): nothing of FFmpeg is linked.
    target_sources(togeda_engine PRIVATE capi/EngineLinux.cpp services/FfmpegLinux.cpp)
    find_package(CURL)
    if(CURL_FOUND)
      target_sources(togeda_engine PRIVATE services/HttpCurl.cpp)
      target_link_libraries(togeda_engine PRIVATE CURL::libcurl)
      target_compile_definitions(togeda_engine PRIVATE TOGEDA_CURL=1)
    else()
      message(WARNING "libcurl not found: the Linux app's uploads and link downloads are left out")
    endif()
    target_link_options(togeda_engine PRIVATE "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/capi/exports.map" -Wl,--gc-sections)
  endif()
  install(TARGETS togeda_engine LIBRARY DESTINATION lib)
  install(FILES include/togeda_engine.h DESTINATION include)
endif()

# ---------- tools/ ----------
# togeda-render: a project's mix with no app (headless agents, `togeda bounce`). Only the engine and media.
add_executable(togeda-render tools/togeda-render.cpp plugin_host/DeviceHost.cpp)  # user devices: `device` (issue #631)
target_link_libraries(togeda-render PRIVATE daw_core daw_media)
target_include_directories(togeda-render PRIVATE media plugin_host wire)  # Decode.h, DeviceHost.h
# A device test's tempo out of range is refused at once (a huge one made a zero beat and hung).
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/render-device-bpm.tdv
  "TDV1\nname Ten\nversion 1\ntail 0\nnode delay 100\nin 0 i\nin 1 k10\nin 2 k0\noutput 0\nsource\n")
add_test(NAME render_device_bpm COMMAND togeda-render device ${CMAKE_CURRENT_BINARY_DIR}/render-device-bpm.tdv --bpm 3000000)
set_tests_properties(render_device_bpm PROPERTIES PASS_REGULAR_EXPRESSION "bpm must be 1 to 999" TIMEOUT 10 LABELS engine)
# A device that plays its sidechain: the test's kicks stop with the input, so nothing rings in the tail.
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/render-device-key.tdv
  "TDV1\nname Key\nversion 1\ntail 0\nnode delay 100\nin 0 s\nin 1 k0\nin 2 k0\noutput 0\nsource\n")
add_test(NAME render_device_side_tail COMMAND togeda-render device ${CMAKE_CURRENT_BINARY_DIR}/render-device-key.tdv --hears-side --bpm 123)
set_tests_properties(render_device_side_tail PROPERTIES PASS_REGULAR_EXPRESSION "\"ringsSeconds\":0\\.00,\"sounding\":false" TIMEOUT 30 LABELS engine)
# A given sidechain longer than the input plays out in full before the tail (12 s of it, then the 4 s tail).
add_test(NAME render_device_side_long COMMAND python3 ${CMAKE_CURRENT_SOURCE_DIR}/tests/device-side-long.py
  $<TARGET_FILE:togeda-render> ${CMAKE_CURRENT_BINARY_DIR}/render-device-key.tdv)
set_tests_properties(render_device_side_long PROPERTIES PASS_REGULAR_EXPRESSION "\"seconds\":16\\.00" TIMEOUT 60 LABELS engine)
# `music` hears drums only where there are drums: a dark pulsing pad gets no hats, a kick and hats are kept.
add_test(NAME render_music_drums COMMAND python3 ${CMAKE_CURRENT_SOURCE_DIR}/tests/music-drums.py $<TARGET_FILE:togeda-render>)
set_tests_properties(render_music_drums PROPERTIES PASS_REGULAR_EXPRESSION "PASS" TIMEOUT 120 LABELS engine)
# Small (rec 9): unused code left out at link time, symbols stripped; still -O3 (renders as fast as before).
if(APPLE)
  target_link_options(togeda-render PRIVATE -Wl,-dead_strip -Wl,-x -Wl,-S)
  target_link_libraries(togeda-render PRIVATE "-framework AudioToolbox" "-framework CoreFoundation")
else()
  target_link_options(togeda-render PRIVATE -Wl,--gc-sections -s)
  target_compile_options(togeda-render PRIVATE -ffunction-sections -fdata-sections)
endif()
if(APPLE)
  # togeda-picture: a video's size, rate, timecode, cuts and stills for agents (AVFoundation). Cuts and
  # fingerprints by the app's own code (services/PictureRead.cpp over ReadPicture.mm), so `togeda conform` and the
  # app's Conform see the same cuts. A cut list's picture too (services/CutRender.mm: stills, sheets, brightness,
  # proxies, the cached export).
  add_executable(togeda-picture tools/togeda-picture.mm services/PictureRead.cpp services/ReadPicture.mm
    services/CutRender.mm services/ShareVideo.mm)
  target_compile_options(togeda-picture PRIVATE -fobjc-arc)
  target_link_libraries(togeda-picture PRIVATE daw_base daw_media "-framework Foundation" "-framework AVFoundation"
    "-framework CoreMedia" "-framework CoreVideo" "-framework ImageIO" "-framework CoreGraphics" "-framework UniformTypeIdentifiers"
    "-framework CoreText" "-framework CoreImage" "-framework VideoToolbox" "-framework QuartzCore" "-framework Metal" "-framework AppKit")
  # togeda-listen: a song at a link (YouTube, SoundCloud, Bandcamp) heard in a hidden web view, this app's own
  # sound taken with ScreenCaptureKit, for taste profiles (macOS 13+; `togeda taste add <link>`). Nothing is
  # downloaded.
  add_executable(togeda-listen tools/togeda-listen.mm)
  target_compile_options(togeda-listen PRIVATE -fobjc-arc)
  target_link_libraries(togeda-listen PRIVATE "-framework Foundation" "-framework AppKit" "-framework WebKit" "-framework CoreMedia"
    "-framework AVFoundation" "-framework CoreAudio" "-weak_framework ScreenCaptureKit")
endif()
# daw-bridge-headless: the services with no window, set up by environment variables (the CLI's plug-in host, tests).
add_executable(daw-bridge-headless tools/daw-bridge-headless.cpp)
target_link_libraries(daw-bridge-headless PRIVATE daw_bridge_core)
# Small, as togeda-render (Leo 2026-11-28, "strip host too"): unused code left out, symbols stripped.
if(APPLE)
  target_link_options(daw-bridge-headless PRIVATE -Wl,-dead_strip -Wl,-x -Wl,-S)
  target_sources(daw-bridge-headless PRIVATE ${MAC_PLUGIN_SOURCES})
  target_compile_definitions(daw-bridge-headless PRIVATE DAW_BRIDGE_AU=1)
  target_compile_options(daw-bridge-headless PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
  target_link_libraries(daw-bridge-headless PRIVATE ${MAC_FRAMEWORKS})
else()
  target_link_options(daw-bridge-headless PRIVATE -Wl,--gc-sections -s)
endif()

# ---------- tests/ ----------
if(TOGEDA_TESTS)
  foreach(t uploads-test app-state-test sign-in-test library-test
      native-engine-test native-export-test take-file-test native-click-test wav-test
      native-out-test  # the real sound output; passes with none (CI)
      device-pick-test)  # the microphone skips Bluetooth inputs (rec 20)
    add_executable(${t} tests/${t}.cpp)
    target_link_libraries(${t} PRIVATE daw_bridge_core)
    add_test(NAME ${t} COMMAND ${t})
    set_tests_properties(${t} PROPERTIES LABELS bridge)
  endforeach()
  if(UNIX AND NOT APPLE)
    # Picture and video through the person's ffmpeg (services/FfmpegLinux.h): cut marks, To Share with the burn-in, M4A.
    # Skipped (77) where ffmpeg isn't installed.
    add_executable(ffmpeg-linux-test tests/ffmpeg-linux-test.cpp services/FfmpegLinux.cpp)
    target_link_libraries(ffmpeg-linux-test PRIVATE daw_bridge_core)
    add_test(NAME ffmpeg-linux-test COMMAND ffmpeg-linux-test)
    set_tests_properties(ffmpeg-linux-test PROPERTIES LABELS bridge TIMEOUT 120 SKIP_RETURN_CODE 77)
    # Linux's shell services (capi/EngineLinux.cpp): curl against a server on this computer.
    find_package(CURL)
    if(CURL_FOUND)
      add_executable(linux-shell-test tests/linux-shell-test.cpp services/HttpCurl.cpp)
      target_link_libraries(linux-shell-test PRIVATE daw_bridge_core CURL::libcurl)
      add_test(NAME linux-shell-test COMMAND linux-shell-test)
      set_tests_properties(linux-shell-test PROPERTIES LABELS bridge TIMEOUT 60)
    endif()
  endif()
  add_executable(remote-host-test tests/remote-host-test.cpp)
  target_link_libraries(remote-host-test PRIVATE daw_plugin_host)
  # A plug-in's output made safe (NaN, unwritten) and the slowest plug-in named (recs 19 and 22).
  add_executable(chain-safety-test tests/chain-safety-test.cpp)
  target_link_libraries(chain-safety-test PRIVATE daw_plugin_host)
  # User devices (issue #631): programs checked again, the delay's timing, settings, swaps, limits.
  add_executable(device-host-test tests/device-host-test.cpp)
  target_link_libraries(device-host-test PRIVATE daw_plugin_host)
  # A Hardware Instrument's MIDI Clock on the song's tempo map: steps, ramps, loops, block sizes, rates (MidiClock.h).
  add_executable(midi-clock-test tests/midi-clock-test.cpp)
  target_link_libraries(midi-clock-test PRIVATE daw_plugin_host daw_core)
  add_test(NAME midi-clock-test COMMAND midi-clock-test)
  set_tests_properties(midi-clock-test PROPERTIES LABELS bridge)
  # The nightly runs every registered test with ctest (docs/dev/nightly.md). Not registered: plugin-reopen-test
  # (opens every installed plug-in: iLok pop-ups) and the benches.
  add_test(NAME remote-host-test COMMAND remote-host-test)
  # Makers' own preset files (FabFilter, Valhalla, SSL, Eventide, UADx) found, read and loaded.
  add_executable(vendor-presets-test tests/vendor-presets-test.cpp)
  target_link_libraries(vendor-presets-test PRIVATE daw_plugin_host)
  add_test(NAME vendor-presets-test COMMAND vendor-presets-test)
  set_tests_properties(vendor-presets-test PROPERTIES LABELS bridge)
  if(TARGET test-clap-delay)
    # A CLAP whose extensions hold no functions (Pro-Q 3's tail) loads and plays; the host never calls them.
    add_executable(clap-host-test tests/clap-host-test.cpp)
    target_link_libraries(clap-host-test PRIVATE daw_plugin_host)
    add_dependencies(clap-host-test test-clap-delay)
    if(APPLE)  # the CLAP host opens windows (ClapEditor.mm)
      target_sources(clap-host-test PRIVATE ${MAC_PLUGIN_SOURCES})
      target_compile_definitions(clap-host-test PRIVATE DAW_BRIDGE_AU=1)
      target_compile_options(clap-host-test PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
      target_link_libraries(clap-host-test PRIVATE ${MAC_FRAMEWORKS})
    endif()
    add_test(NAME clap-host-test COMMAND clap-host-test ${CMAKE_BINARY_DIR}/test-clap)
    set_tests_properties(clap-host-test PROPERTIES LABELS bridge)
    # What a plug-in is told about the song's time: the engine's blocks into a chain with the test CLAP as a probe
    # (Leo 2026-12-04, rec 3 of the DAW testing survey).
    add_executable(transport-probe-test tests/transport-probe-test.cpp)
    target_link_libraries(transport-probe-test PRIVATE daw_bridge_core clap_headers)
    add_dependencies(transport-probe-test test-clap-delay)
    if(APPLE)
      target_sources(transport-probe-test PRIVATE ${MAC_PLUGIN_SOURCES})
      target_compile_definitions(transport-probe-test PRIVATE DAW_BRIDGE_AU=1)
      target_compile_options(transport-probe-test PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
      target_link_libraries(transport-probe-test PRIVATE ${MAC_FRAMEWORKS})
    endif()
    add_test(NAME transport-probe-test COMMAND transport-probe-test ${CMAKE_BINARY_DIR}/test-clap)
    set_tests_properties(transport-probe-test PROPERTIES LABELS bridge)
  endif()
  add_test(NAME chain-safety-test COMMAND chain-safety-test)
  add_test(NAME device-host-test COMMAND device-host-test)
  set_tests_properties(remote-host-test chain-safety-test device-host-test PROPERTIES LABELS bridge)
  # The MIDI byte parser under random streams (20,000 in half a second). -DTOGEDA_FUZZ=ON with a Clang that has
  # libFuzzer (Homebrew's llvm on a Mac) also builds midi-parser-fuzz, the coverage-guided one (docs/dev/nightly.md).
  add_executable(midi-parser-fuzz-test tests/midi-parser-fuzz-test.cpp)
  target_link_libraries(midi-parser-fuzz-test PRIVATE daw_io)
  add_test(NAME midi-parser-fuzz-test COMMAND midi-parser-fuzz-test)
  set_tests_properties(midi-parser-fuzz-test PROPERTIES LABELS bridge)
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    # MIDI and recording on Linux against ALSA itself, silent: the sequencer with the test as the controller and the
    # synth (skips without /dev/snd/seq), and inputs and outputs through ALSA's file plug-in (tests/alsa-io-test.cpp).
    # PipeWire and JACK (PipeWire's libjack) the same way, under tests/pipewire-loop.sh's own silent PipeWire
    # (skips without one).
    foreach(t alsa-midi-test alsa-io-test pipewire-io-test)
      add_executable(${t} tests/${t}.cpp)
      target_link_libraries(${t} PRIVATE daw_plugin_host)
      add_test(NAME ${t} COMMAND ${t})
      set_tests_properties(${t} PROPERTIES LABELS bridge)
    endforeach()
    # Togeda's own declarations of PipeWire's structs and values (io/PipeWireLib.h) against PipeWire's headers, where
    # they're installed (libpipewire-0.3-dev; MIT). Nothing else builds with them.
    find_path(TOGEDA_PW_INCLUDE pipewire/stream.h PATH_SUFFIXES pipewire-0.3)
    find_path(TOGEDA_SPA_INCLUDE spa/pod/pod.h PATH_SUFFIXES spa-0.2)
    if(TOGEDA_PW_INCLUDE AND TOGEDA_SPA_INCLUDE)
      add_executable(pipewire-abi-test tests/pipewire-abi-test.cpp)
      target_include_directories(pipewire-abi-test PRIVATE ${TOGEDA_PW_INCLUDE} ${TOGEDA_SPA_INCLUDE})
      target_link_libraries(pipewire-abi-test PRIVATE daw_io)
      add_test(NAME pipewire-abi-test COMMAND pipewire-abi-test)
      set_tests_properties(pipewire-abi-test PROPERTIES LABELS bridge)
    endif()
  endif()
  option(TOGEDA_FUZZ "Build the libFuzzer programs (Clang with -fsanitize=fuzzer)" OFF)
  if(TOGEDA_FUZZ)
    add_executable(midi-parser-fuzz tests/midi-parser-fuzz-test.cpp io/Midi.cpp)
    target_include_directories(midi-parser-fuzz PRIVATE io)
    target_compile_definitions(midi-parser-fuzz PRIVATE TOGEDA_LIBFUZZER=1)
    target_compile_options(midi-parser-fuzz PRIVATE -fsanitize=fuzzer,address,undefined -g)
    target_link_options(midi-parser-fuzz PRIVATE -fsanitize=fuzzer,address,undefined)
  endif()
  # Not in CI. native-load-bench: Native playback under load, old priorities vs real time and workgroups (takes
  # the whole machine).
  # native-edit-bench: the engine while the person edits, a snapshot every 30 ms on a 5,000-clip project.
  foreach(t native-load-bench native-edit-bench)
    add_executable(${t} tests/${t}.cpp)
    target_link_libraries(${t} PRIVATE daw_bridge_core)
  endforeach()
  # Local tests (web/scripts/local-tests.sh, docs/dev/bridge.md "Local engine tests"), not in CI: stuck notes under
  # random edits while playing, edits at a 64-frame buffer, the Engine Rates, export edges, device loss and sleep.
  foreach(t native-stuck-notes-test native-play-start-test native-stop-tail-test native-dropout-test native-loop-pages-test native-rates-test native-export-edge-test native-device-test
      media-corpus-test)
    add_executable(${t} tests/${t}.cpp)
    target_link_libraries(${t} PRIVATE daw_bridge_core)
    add_test(NAME ${t} COMMAND ${t})
    set_tests_properties(${t} PROPERTIES LABELS nightly ENVIRONMENT DAW_BRIDGE_CLAP_PATH=${CMAKE_BINARY_DIR}/test-clap)
    if(TARGET test-clap-delay)
      add_dependencies(${t} test-clap-delay)
    endif()
  endforeach()
  # native-reverb-tail-test: Apple's AUMatrixReverb on a track rings on through the native engine (#856). Mac, local.
  if(APPLE)
    add_executable(native-reverb-tail-test tests/native-reverb-tail-test.cpp)
    target_link_libraries(native-reverb-tail-test PRIVATE daw_bridge_core)
    target_sources(native-reverb-tail-test PRIVATE ${MAC_PLUGIN_SOURCES})
    target_compile_definitions(native-reverb-tail-test PRIVATE DAW_BRIDGE_AU=1)
    target_compile_options(native-reverb-tail-test PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
    target_link_libraries(native-reverb-tail-test PRIVATE ${MAC_FRAMEWORKS})
  endif()
  # plugin-reopen-test: every plug-in's settings and sound through save and reopen (AU on a Mac, as the headless host).
  add_executable(plugin-reopen-test tests/plugin-reopen-test.cpp)
  target_link_libraries(plugin-reopen-test PRIVATE daw_bridge_core)
  if(APPLE)
    target_sources(plugin-reopen-test PRIVATE ${MAC_PLUGIN_SOURCES})
    target_compile_definitions(plugin-reopen-test PRIVATE DAW_BRIDGE_AU=1)
    target_compile_options(plugin-reopen-test PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
    target_link_libraries(plugin-reopen-test PRIVATE ${MAC_FRAMEWORKS})
  endif()
endif()

if(APPLE)
  # ---------- helpers/ ----------
  # The scan helper, a background-only app copied into the app's Contents/Helpers (helpers/Helper.cpp).
  add_executable(DawBridgeHelper MACOSX_BUNDLE helpers/Helper.cpp plugin_host/Vst3Editor.mm plugin_host/ClapEditor.mm)
  target_link_libraries(DawBridgeHelper PRIVATE daw_plugin_host ${MAC_FRAMEWORKS})
  target_compile_options(DawBridgeHelper PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
  set_target_properties(DawBridgeHelper PROPERTIES
    OUTPUT_NAME "Togeda Helper"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/helpers/HelperInfo.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge.helper
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})

  # Plug-ins in their own process (plugin_host/RemoteHost.h): an agent app, so its plug-in windows open, copied
  # into Contents/Helpers too (helpers/PluginHelper.mm).
  add_executable(DawPluginHelper MACOSX_BUNDLE helpers/PluginHelper.mm ${MAC_PLUGIN_SOURCES})
  target_link_libraries(DawPluginHelper PRIVATE daw_plugin_host ${MAC_FRAMEWORKS})
  target_compile_options(DawPluginHelper PRIVATE -fobjc-arc)
  set_target_properties(DawPluginHelper PROPERTIES
    OUTPUT_NAME "Togeda Plug-ins"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/helpers/PluginHelperInfo.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge.plugins
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})

  # Sparkle 2.10.1 (MIT) updates the app (Leo 2026-10-27; 2.6.4 until 2026-12-11: 2.9+ reads the appcast's
  # sparkle:hardwareRequirements, so Intel copies skip the Apple-silicon-only builds). Only fetched here:
  # crates/app/macos/bundle.sh copies Sparkle.framework out of this build's _deps folder into Togeda.app.
  FetchContent_Declare(sparkle
    URL https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz
    URL_HASH SHA256=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27
    DOWNLOAD_EXTRACT_TIMESTAMP ON
    SOURCE_SUBDIR no-cmake)
  FetchContent_MakeAvailable(sparkle)
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  # ---------- helpers/ on Linux ----------
  # The scan helper (helpers/Helper.cpp, as on a Mac) and the plug-in helper with its windows
  # (helpers/PluginHelperLinux.cpp), installed beside the app or in lib/togeda: Scan.cpp's scanHelperPath() and the
  # app's plug-in helper (crates/engine bundled_plugin_helper) look there.
  add_executable(togeda-helper helpers/Helper.cpp)
  target_link_libraries(togeda-helper PRIVATE daw_plugin_host)
  add_executable(togeda-plugins helpers/PluginHelperLinux.cpp)
  target_link_libraries(togeda-plugins PRIVATE daw_plugin_host)
  install(TARGETS togeda-helper togeda-plugins RUNTIME DESTINATION lib/togeda)
  # Local, not registered with ctest: it needs an X server (Xvfb will do) and plug-ins installed, and links libX11
  # itself to close a window as a person would (tests/linux-plugin-window-test.cpp).
  find_library(DAW_X11_LIB X11)
  if(TOGEDA_TESTS AND DAW_X11_INCLUDE AND DAW_X11_LIB)
    add_executable(linux-plugin-window-test tests/linux-plugin-window-test.cpp)
    target_link_libraries(linux-plugin-window-test PRIVATE daw_plugin_host ${DAW_X11_LIB})
    add_dependencies(linux-plugin-window-test togeda-helper togeda-plugins)
  endif()
endif()
