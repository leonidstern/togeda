# native/: all of Togeda's C++ in one CMake tree (Leo 2026-12-01, option 4 of the native map; once engine/ and
# bridge/). Libraries, each a folder, each linking only the ones under it:
#
#   daw_core         rt/           the real-time core: mixer, player, export, plug-in lanes, warp streams
#   daw_media        media/        decode, peaks, proxies, FLAC, stretch, beats
#   daw_realtime     rt/           thread priorities, audio workgroups, the bell threads wait on
#   daw_base         base/         files, JSON helpers, processes, zip
#   daw_wire         wire/         the local WebSocket server and the block protocol
#   daw_io           io/           MIDI and the sound output
#   daw_plugin_host  plugin_host/  AU, VST3 and CLAP hosting, chains, helpers' shared memory, scans, outboard gear
#   daw_bridge_core  services/     the project services behind the socket: Bridge, the native engine, exports,
#                                  media store, project folders, uploads, sign-in
#   togeda_engine    capi/         the one shared library the GPUI app links (include/togeda_engine.h)
#   daw_bridge_web   old_app/      the old web-view app's page server; goes with old_app/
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

# The engine as a library for the GPUI app (include/togeda_engine.h, crates/engine): everything it links must be
# position independent.
option(DAW_BRIDGE_EMBED "Build libtogeda_engine, the engine for the GPUI app" OFF)
if(DAW_BRIDGE_EMBED)
  set(CMAKE_POSITION_INDEPENDENT_CODE ON)
endif()


# ---------- rt/: the real-time core (mixer, player, export, plug-in lanes, live warp streams, the snapshot) ----------
add_library(daw_core STATIC rt/mixer.cpp rt/player.cpp rt/export.cpp rt/bridge.cpp rt/stream.cpp rt/snapshot_io.cpp)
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
# Real-time checks (daw/rt.h, Leo 2026-12-01, C++ upgrades pick 1): functions marked DAW_NONBLOCKING warn about
# locks, allocations and waits inside them. Clang 20 and later; others don't know the flag.
include(CheckCXXCompilerFlag)
check_cxx_compiler_flag(-Wfunction-effects DAW_HAS_FUNCTION_EFFECTS)
if(DAW_HAS_FUNCTION_EFFECTS)
  target_compile_options(daw_core PRIVATE -Wfunction-effects -Wno-perf-constraint-implies-noexcept)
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
    target_compile_options(${name} PRIVATE -Wfunction-effects -Wno-perf-constraint-implies-noexcept)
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
# base/: files, processes, hashes, zip.
daw_native_library(daw_base base/Util.cpp base/Random.cpp base/Zip.cpp)
target_link_libraries(daw_base PUBLIC mbedcrypto daw_media)
# wire/: the local WebSocket server (Protocol.h is the block layout plug-in helpers share).
daw_native_library(daw_wire wire/Server.cpp)
target_link_libraries(daw_wire PUBLIC daw_base)
# io/: MIDI and the sound output (Core Audio on a Mac, none elsewhere).
daw_native_library(daw_io io/Midi.cpp io/NativeOut.cpp)
target_link_libraries(daw_io PUBLIC daw_realtime)
# plug_host/: plug-ins, their chains, helpers' shared memory, scans and outboard gear.
daw_native_library(daw_plugin_host plugin_host/Chain.cpp plugin_host/Spectrum.cpp plugin_host/Hardware.cpp
  plugin_host/RemoteHost.cpp plugin_host/TestHost.cpp plugin_host/Scan.cpp)
target_link_libraries(daw_plugin_host PUBLIC daw_base daw_realtime daw_io)
# services/: what the socket and the C interface offer. The native engine (NativeEngine.h) is Togeda's own C++
# engine and media code played through io/.
daw_native_library(daw_bridge_core
  services/Bridge.cpp services/Places.cpp services/Library.cpp services/SongFolders.cpp services/AppState.cpp
  services/SignIn.cpp services/DocStore.cpp services/KeptStore.cpp services/PictureRead.cpp services/Uploads.cpp
  services/Panel.cpp services/NativeEngine.cpp services/NativeExport.cpp services/Analyze.cpp
  services/MediaStore.cpp)
target_link_libraries(daw_bridge_core PUBLIC daw_plugin_host daw_wire daw_io daw_base daw_realtime daw_core daw_media)
# Updates (Sparkle) are checked only by builds with the public key; CI derives it from the SPARKLE_PRIVATE_KEY
# secret.
set(DAW_BRIDGE_ED_KEY "" CACHE STRING "Update signing public key, base64 (Sparkle's SUPublicEDKey)")
set(DAW_BRIDGE_UPDATES "https://bridge.togeda.app" CACHE STRING "Where updates are published")
set(DAW_BRIDGE_FEED "${DAW_BRIDGE_UPDATES}/appcast.xml")
target_compile_definitions(daw_native_headers INTERFACE DAW_BRIDGE_VERSION="${PROJECT_VERSION}"
  DAW_BRIDGE_BUILD_NUMBER=${DAW_BRIDGE_BUILD} DAW_BRIDGE_ED_KEY="${DAW_BRIDGE_ED_KEY}")

# The old app's web view plumbing: the page server (AppServer) and the web build's updater (WebUpdate). Its own library, so the GPUI app's engine (togeda_engine) and the headless
# tools don't carry it (Leo 2026-12-01, web removal step 1); it goes with the old app.
add_library(daw_bridge_web STATIC old_app/core/AppServer.cpp old_app/core/WebUpdate.cpp)
target_include_directories(daw_bridge_web PUBLIC old_app/core)
target_link_libraries(daw_bridge_web PUBLIC daw_bridge_core)
target_compile_options(daw_bridge_web PRIVATE -Wall -Wextra)

if(UNIX AND NOT APPLE)
  target_link_libraries(daw_plugin_host PUBLIC rt)  # shm_open (plug-ins in their own process, RemoteHost.cpp)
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
    target_sources(togeda_engine PRIVATE capi/EngineMac.mm services/Keychain.mm services/Http.mm services/PlayableCopy.mm services/ShareVideo.mm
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
    target_link_options(togeda_engine PRIVATE "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/capi/exports.map" -Wl,--gc-sections)
  endif()
  install(TARGETS togeda_engine LIBRARY DESTINATION lib)
  install(FILES include/togeda_engine.h DESTINATION include)
endif()

# ---------- tools/ ----------
# togeda-render: a project's mix with no app (headless agents, `togeda bounce`). Only the engine and media.
add_executable(togeda-render tools/togeda-render.cpp)
target_link_libraries(togeda-render PRIVATE daw_core daw_media)
target_include_directories(togeda-render PRIVATE media)  # Decode.h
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
  foreach(t panel-test uploads-test app-state-test sign-in-test doc-store-test kept-store-test library-test
      native-engine-test native-export-test
      native-out-test)  # the real sound output; passes with none (CI)
    add_executable(${t} tests/${t}.cpp)
    target_link_libraries(${t} PRIVATE daw_bridge_core)
  endforeach()
  add_executable(remote-host-test tests/remote-host-test.cpp)
  target_link_libraries(remote-host-test PRIVATE daw_plugin_host)
  add_executable(app-server-test tests/app-server-test.cpp)
  target_link_libraries(app-server-test PRIVATE daw_bridge_web)
  # Not in CI. native-load-bench: Native playback under load, old priorities vs real time and workgroups (takes
  # the whole machine). chain-handoff-bench: a block into a plug-in chain and back, time and heap allocations.
  # native-edit-bench: the engine while the person edits, a snapshot every 30 ms on a 5,000-clip project.
  foreach(t native-load-bench chain-handoff-bench native-edit-bench)
    add_executable(${t} tests/${t}.cpp)
    target_link_libraries(${t} PRIVATE daw_bridge_core)
  endforeach()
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

  # ---------- old_app/: the web-view Togeda.app, until the GPUI app replaces it ----------
  set(OLD old_app/mac)
  set(ICON ${CMAKE_CURRENT_SOURCE_DIR}/../crates/app/macos/AppIcon.icns)
  set_source_files_properties(${ICON} PROPERTIES MACOSX_PACKAGE_LOCATION Resources)
  add_executable(DawBridge MACOSX_BUNDLE ${OLD}/App.mm ${OLD}/Studio.mm ${OLD}/Keychain.mm ${OLD}/TestControl.mm
    ${OLD}/WebUpdate.mm ${OLD}/AppBasics.mm ${ICON} services/Http.mm services/PlayableCopy.mm
    services/ShareVideo.mm services/CutRender.mm services/ReadPicture.mm io/AppAudio.mm io/MidiMac.mm
    ${MAC_PLUGIN_SOURCES})
  target_include_directories(DawBridge PRIVATE ${OLD})
  target_link_libraries(DawBridge PRIVATE daw_bridge_web daw_bridge_core ${MAC_FRAMEWORKS} "-framework CoreMIDI" "-framework ServiceManagement" "-framework SystemConfiguration"
    "-framework WebKit" "-framework UniformTypeIdentifiers" "-framework Security"
    "-framework CoreText" "-framework CoreVideo" "-framework CoreMedia" "-framework CoreImage" "-framework ImageIO"
    "-framework VideoToolbox" "-framework QuartzCore" "-framework Metal")
  target_compile_options(DawBridge PRIVATE -fobjc-arc)
  set_target_properties(DawBridge PROPERTIES
    OUTPUT_NAME "Togeda"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/${OLD}/Info.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})
  add_dependencies(DawBridge DawBridgeHelper DawPluginHelper)
  # The Togeda window's page (old_app/mac/Studio.h): the web build (web/dist), copied
  # into Resources/web. Without it the app is Bridge alone, as before.
  set(DAW_BRIDGE_WEB_DIR "" CACHE PATH "Togeda's web build (web/dist) for the Togeda window")
  # A target that always runs (part of ALL), after DawBridge: a POST_BUILD step
  # would be skipped when only the web build changed and the app didn't relink.
  if(DAW_BRIDGE_WEB_DIR)
    add_custom_target(DawBridgeWeb ALL
      COMMAND rm -rf "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Resources/web"
      COMMAND ditto "${DAW_BRIDGE_WEB_DIR}" "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Resources/web"
      COMMENT "Copying the web build into Togeda.app")
    add_dependencies(DawBridgeWeb DawBridge)
  endif()
  add_custom_command(TARGET DawBridge POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_directory "$<TARGET_BUNDLE_DIR:DawBridgeHelper>"
      "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Helpers/Togeda Helper.app"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "$<TARGET_BUNDLE_DIR:DawPluginHelper>"
      "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Helpers/Togeda Plug-ins.app")

  # Sparkle 2.6.4 (MIT) updates the app from DAW_BRIDGE_FEED (Leo 2026-10-27).
  # The app isn't sandboxed, so Sparkle's XPC services aren't needed (Sparkle's
  # docs: they may be removed).
  FetchContent_Declare(sparkle
    URL https://github.com/sparkle-project/Sparkle/releases/download/2.6.4/Sparkle-2.6.4.tar.xz
    URL_HASH SHA256=50612a06038abc931f16011d7903b8326a362c1074dabccb718404ce8e585f0b
    DOWNLOAD_EXTRACT_TIMESTAMP ON
    SOURCE_SUBDIR no-cmake)
  FetchContent_MakeAvailable(sparkle)
  target_compile_options(DawBridge PRIVATE "-F${sparkle_SOURCE_DIR}")
  target_link_options(DawBridge PRIVATE "-F${sparkle_SOURCE_DIR}" -framework Sparkle "-Wl,-rpath,@executable_path/../Frameworks")
  add_custom_command(TARGET DawBridge POST_BUILD
    COMMAND rm -rf "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Frameworks/Sparkle.framework"
    COMMAND mkdir -p "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Frameworks"
    COMMAND ditto "${sparkle_SOURCE_DIR}/Sparkle.framework" "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Frameworks/Sparkle.framework"
    COMMAND rm -rf "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Frameworks/Sparkle.framework/Versions/B/XPCServices"
      "$<TARGET_BUNDLE_CONTENT_DIR:DawBridge>/Frameworks/Sparkle.framework/XPCServices")
endif()
