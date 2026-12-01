# Togeda (bridge/, once "Togeda Bridge"): the desktop app that runs plug-ins for browser DAW tracks
# (prototype; brief in the project files, browser-daw/bridge). It only runs
# plug-ins: search, chains and parameters live in the browser.
#
# Audio Units hosted with Apple's own APIs (Leo 2026-10-26: no JUCE), VST3
# through the Steinberg VST3 SDK (MIT since 3.8), and CLAP through its C
# headers (MIT). The core is plain C++20 behind a small format interface
# (src/core/Host.h).
#
#   cmake -S bridge -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release
#   cmake --build build-bridge
#
# Targets: "Togeda.app" (macOS), "Togeda.exe" (Windows), and
# daw-bridge-headless (any platform: no window, set up by environment
# variables) for tests.
# Licences: Mbed TLS Apache-2.0, nlohmann/json MIT, VST3 SDK MIT, CLAP MIT.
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
if(WIN32)
  enable_language(RC)
  add_compile_definitions(NOMINMAX WIN32_LEAN_AND_MEAN UNICODE _UNICODE)
  if(MSVC)
    add_compile_options(/utf-8)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")  # no VC++ redistributable needed
  else()
    add_link_options(-static)  # MinGW: no runtime DLLs next to the .exe
  endif()
endif()

# The engine as a library for the GPUI app (src/embed/Engine.h, editor/engine): everything it links must be
# position independent.
option(DAW_BRIDGE_EMBED "Build libtogeda_engine, the engine for the GPUI app" OFF)
if(DAW_BRIDGE_EMBED)
  set(CMAKE_POSITION_INDEPENDENT_CODE ON)
endif()

include(FetchContent)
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
# Monocypher 4.0.2 (BSD-2 or CC0): Ed25519 checks for the Windows app's updates (core/Update.cpp).
FetchContent_Declare(monocypher
  URL https://monocypher.org/download/monocypher-4.0.2.tar.gz
  URL_HASH SHA256=38d07179738c0c90677dba3ceb7a7b8496bcfea758ba1a53e803fed30ae0879c
  DOWNLOAD_EXTRACT_TIMESTAMP ON
  SOURCE_SUBDIR no-cmake)
FetchContent_MakeAvailable(mbedtls json monocypher)
add_library(monocypher STATIC ${monocypher_SOURCE_DIR}/src/monocypher.c
  ${monocypher_SOURCE_DIR}/src/optional/monocypher-ed25519.c)
target_include_directories(monocypher PUBLIC ${monocypher_SOURCE_DIR}/src ${monocypher_SOURCE_DIR}/src/optional)
set_target_properties(monocypher PROPERTIES POSITION_INDEPENDENT_CODE ON)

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
  elseif(WIN32)
    target_sources(vst3_hosting PRIVATE ${VST3}/public.sdk/source/vst/hosting/module_win32.cpp)
    target_link_libraries(vst3_hosting PUBLIC ole32 shell32)
  elseif(UNIX)
    target_sources(vst3_hosting PRIVATE ${VST3}/public.sdk/source/vst/hosting/module_linux.cpp)
    target_link_libraries(vst3_hosting PUBLIC ${CMAKE_DL_LIBS})
  endif()
  # The SDK is C++17: its Windows module code uses u8string() as std::string.
  set_target_properties(vst3_hosting PROPERTIES CXX_STANDARD 17)
  target_include_directories(vst3_hosting PUBLIC ${VST3})
  target_compile_definitions(vst3_hosting PUBLIC RELEASE=1)
  target_compile_options(vst3_hosting PRIVATE $<IF:$<CXX_COMPILER_ID:MSVC>,/w,-w>)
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

add_library(daw_bridge_core STATIC
  src/core/Bridge.cpp
  src/core/Places.cpp
  src/core/Library.cpp
  src/core/Midi.cpp
  src/core/Chain.cpp
  src/core/Hardware.cpp
  src/core/Realtime.cpp
  src/core/AudioPriority.cpp
  src/core/Spectrum.cpp
  src/core/Random.cpp
  src/core/Server.cpp
  src/core/RemoteHost.cpp
  src/core/ShmWait.cpp
  src/core/SongFolders.cpp
  src/core/AppState.cpp
  src/core/SignIn.cpp
  src/core/DocStore.cpp
  src/core/KeptStore.cpp
  src/core/Zip.cpp
  src/core/PictureRead.cpp
  src/core/Uploads.cpp
  src/core/TestHost.cpp
  src/core/Scan.cpp
  src/core/Panel.cpp
  src/core/Update.cpp
  src/core/Util.cpp)
target_include_directories(daw_bridge_core PUBLIC src/core)
target_link_libraries(daw_bridge_core PUBLIC mbedcrypto nlohmann_json::nlohmann_json monocypher)
# The native engine (src/core/NativeEngine.h, how the Togeda window plays:
# always Native since B1): Togeda's own C++ engine and media code (engine/), built natively;
# only what the bridge links is built. Windows plays it through WASAPI
# (src/core/NativeOutWasapi.cpp, W2 of the Windows spec).
add_subdirectory(${CMAKE_CURRENT_SOURCE_DIR}/../engine ${CMAKE_BINARY_DIR}/engine EXCLUDE_FROM_ALL)
target_sources(daw_bridge_core PRIVATE src/core/NativeEngine.cpp src/core/NativeOut.cpp src/core/NativeExport.cpp src/core/Analyze.cpp src/core/MediaStore.cpp)
target_link_libraries(daw_bridge_core PUBLIC daw_core daw_media)
target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_NATIVE=1)
if(WIN32)
  target_sources(daw_bridge_core PRIVATE src/core/NativeOutWasapi.cpp)
endif()
target_compile_options(daw_bridge_core PRIVATE "$<IF:$<CXX_COMPILER_ID:MSVC>,/W3,-Wall;-Wextra>")
if(DAW_HAS_FUNCTION_EFFECTS)  # engine/CMakeLists.txt checked it: the real-time checks of daw/rt.h
  target_compile_options(daw_bridge_core PRIVATE -Wfunction-effects -Wno-perf-constraint-implies-noexcept)
endif()
# The headers nearly every file reads, parsed once (Leo 2026-12-01, C++ upgrades pick 4): 25% less compile CPU
# for the core. Left out of universal builds (two -arch flags), where a precompiled header can't be shared.
list(LENGTH CMAKE_OSX_ARCHITECTURES daw_archs)
if(daw_archs LESS_EQUAL 1)
  target_precompile_headers(daw_bridge_core PRIVATE <algorithm> <atomic> <chrono> <filesystem> <functional> <map>
    <memory> <mutex> <sstream> <string> <thread> <vector> <nlohmann/json.hpp>)
endif()
# Updates (Sparkle on macOS, win/Updater.cpp on Windows) are checked only by
# builds with the public key; CI derives it from the SPARKLE_PRIVATE_KEY secret.
set(DAW_BRIDGE_ED_KEY "" CACHE STRING "Update signing public key, base64 (Sparkle's SUPublicEDKey)")
set(DAW_BRIDGE_UPDATES "https://bridge.togeda.app" CACHE STRING "Where updates are published")
set(DAW_BRIDGE_FEED "${DAW_BRIDGE_UPDATES}/appcast.xml")
target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_VERSION="${PROJECT_VERSION}"
  DAW_BRIDGE_BUILD_NUMBER=${DAW_BRIDGE_BUILD} DAW_BRIDGE_ED_KEY="${DAW_BRIDGE_ED_KEY}"
  DAW_BRIDGE_WINDOWS_FEED="${DAW_BRIDGE_UPDATES}/windows.json")

# The old app's web view plumbing: the page server (AppServer), the web build packed into Togeda.exe (WebPack) and
# the web build's updater (WebUpdate). Its own library, so the GPUI app's engine (togeda_engine) and the headless
# tools don't carry it (Leo 2026-12-01, web removal step 1); it goes with the old app.
add_library(daw_bridge_web STATIC src/core/AppServer.cpp src/core/WebPack.cpp src/core/WebUpdate.cpp)
target_link_libraries(daw_bridge_web PUBLIC daw_bridge_core)
target_compile_options(daw_bridge_web PRIVATE "$<IF:$<CXX_COMPILER_ID:MSVC>,/W3,-Wall;-Wextra>")

add_executable(update-test tests/update-test.cpp)
target_link_libraries(update-test PRIVATE daw_bridge_core)
add_executable(panel-test tests/panel-test.cpp)
target_link_libraries(panel-test PRIVATE daw_bridge_core)
add_executable(web-pack-test tests/web-pack-test.cpp)
target_link_libraries(web-pack-test PRIVATE daw_bridge_web)
add_executable(remote-host-test tests/remote-host-test.cpp)
target_link_libraries(remote-host-test PRIVATE daw_bridge_core)
add_executable(uploads-test tests/uploads-test.cpp)
target_link_libraries(uploads-test PRIVATE daw_bridge_core)
add_executable(app-state-test tests/app-state-test.cpp)
target_link_libraries(app-state-test PRIVATE daw_bridge_core)
add_executable(sign-in-test tests/sign-in-test.cpp)
target_link_libraries(sign-in-test PRIVATE daw_bridge_core)
add_executable(doc-store-test tests/doc-store-test.cpp)
target_link_libraries(doc-store-test PRIVATE daw_bridge_core)
add_executable(kept-store-test tests/kept-store-test.cpp)
target_link_libraries(kept-store-test PRIVATE daw_bridge_core)
add_executable(library-test tests/library-test.cpp)
target_link_libraries(library-test PRIVATE daw_bridge_core)
if(NOT WIN32)
  add_executable(app-server-test tests/app-server-test.cpp)
  target_link_libraries(app-server-test PRIVATE daw_bridge_web)
endif()
add_executable(native-engine-test tests/native-engine-test.cpp)
target_link_libraries(native-engine-test PRIVATE daw_bridge_core)
add_executable(native-export-test tests/native-export-test.cpp)
target_link_libraries(native-export-test PRIVATE daw_bridge_core)
# togeda-render: a project's mix with no app (headless agents, web/scripts/headless/togeda.ts bounce).
add_executable(togeda-render src/tools/togeda-render.cpp)
target_link_libraries(togeda-render PRIVATE daw_core daw_media)
# Small (rec 9): unused code left out at link time, symbols stripped; still -O3 (renders as fast as before).
if(APPLE)
  target_link_options(togeda-render PRIVATE -Wl,-dead_strip -Wl,-x -Wl,-S)
  target_link_libraries(togeda-render PRIVATE "-framework AudioToolbox" "-framework CoreFoundation")
elseif(NOT WIN32)
  target_link_options(togeda-render PRIVATE -Wl,--gc-sections -s)
  target_compile_options(togeda-render PRIVATE -ffunction-sections -fdata-sections)
endif()
# togeda-picture: a video's size, rate, timecode, cuts and stills for agents (Mac: AVFoundation; togeda.ts picture).
if(APPLE)
  # Cuts and fingerprints by the app's own code (core/PictureRead.cpp over mac/ReadPicture.mm), so `togeda conform`
  # and the window's Conform see the same cuts.
  # A cut list's picture too (mac/CutRender.mm: stills, sheets, brightness, proxies, the cached export).
  add_executable(togeda-picture src/tools/togeda-picture.mm src/core/PictureRead.cpp src/core/Util.cpp src/mac/ReadPicture.mm
    src/mac/CutRender.mm src/mac/ShareVideo.mm)
  target_include_directories(togeda-picture PRIVATE src/core src/mac ${CMAKE_CURRENT_SOURCE_DIR}/../engine/include)
  target_compile_options(togeda-picture PRIVATE -fobjc-arc)
  target_link_libraries(togeda-picture PRIVATE daw_media mbedcrypto nlohmann_json::nlohmann_json "-framework Foundation" "-framework AVFoundation"
    "-framework CoreMedia" "-framework CoreVideo" "-framework ImageIO" "-framework CoreGraphics" "-framework UniformTypeIdentifiers"
    "-framework CoreText" "-framework CoreImage" "-framework VideoToolbox" "-framework QuartzCore" "-framework Metal" "-framework AppKit")
endif()
# togeda-listen: a song at a link (YouTube, SoundCloud, Bandcamp) heard in a hidden web view, this app's own sound
# taken with ScreenCaptureKit, for taste profiles (Mac, macOS 13+; togeda.ts taste add <link>). Nothing is downloaded.
if(APPLE)
  add_executable(togeda-listen src/tools/togeda-listen.mm)
  target_compile_options(togeda-listen PRIVATE -fobjc-arc)
  target_link_libraries(togeda-listen PRIVATE "-framework Foundation" "-framework AppKit" "-framework WebKit" "-framework CoreMedia"
    "-framework AVFoundation" "-framework CoreAudio" "-weak_framework ScreenCaptureKit")
endif()
add_executable(native-out-test tests/native-out-test.cpp)  # the real sound output; passes with none (CI)
target_link_libraries(native-out-test PRIVATE daw_bridge_core)
if(NOT WIN32)
  # Native playback under load, old priorities vs real time and workgroups (not in CI: it takes the whole machine).
  add_executable(native-load-bench tests/native-load-bench.cpp)
  target_link_libraries(native-load-bench PRIVATE daw_bridge_core)
  # A block into a plug-in chain and back: time and heap allocations (C++ upgrades pick 2; not in CI).
  add_executable(chain-handoff-bench tests/chain-handoff-bench.cpp)
  target_link_libraries(chain-handoff-bench PRIVATE daw_bridge_core)
  # The native engine while the person edits: a snapshot every 30 ms on a 5,000-clip project played from disk (not in CI).
  add_executable(native-edit-bench tests/native-edit-bench.cpp)
  target_link_libraries(native-edit-bench PRIVATE daw_bridge_core)
endif()
if(UNIX AND NOT APPLE)
  target_link_libraries(daw_bridge_core PUBLIC rt)  # shm_open (plug-ins in their own process, core/RemoteHost.cpp)
endif()
if(WIN32)
  # avrt: MMCSS for chain threads and the output (core/Realtime.cpp, NativeOutWasapi.cpp); synchronization:
  # WaitOnAddress, a chain's thread waiting for blocks (core/ShmWait.cpp)
  target_link_libraries(daw_bridge_core PUBLIC ws2_32 ole32 avrt synchronization)
elseif(APPLE)
  target_link_libraries(daw_bridge_core PUBLIC "-framework AudioToolbox" "-framework CoreAudio")  # audio work intervals (core/Realtime.cpp), output device (core/NativeOut.cpp)
  target_sources(daw_bridge_core PRIVATE src/mac/HardwareMac.cpp)  # the audio interface for hardware plug-ins (core/Hardware.h)
  target_sources(daw_bridge_core PRIVATE src/mac/M4a.cpp)  # an export's M4A copy, made in the app (core/NativeExport.h)
  target_link_libraries(daw_bridge_core PUBLIC "-framework CoreFoundation")
endif()
if(DAW_BRIDGE_VST3)
  target_sources(daw_bridge_core PRIVATE src/core/Vst3Host.cpp)
  target_link_libraries(daw_bridge_core PUBLIC vst3_hosting)
  target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_VST3=1)
endif()

if(DAW_BRIDGE_CLAP)
  target_sources(daw_bridge_core PRIVATE src/core/ClapHost.cpp)
  target_link_libraries(daw_bridge_core PUBLIC clap_headers ${CMAKE_DL_LIBS})
  target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_CLAP=1)
  if(APPLE)
    target_link_libraries(daw_bridge_core PUBLIC "-framework CoreFoundation")
  endif()
endif()

set(MAC_FRAMEWORKS "-framework Foundation" "-framework AudioToolbox" "-framework AVFoundation"
  "-framework CoreAudioKit" "-framework AppKit")

# The engine inside the GPUI app (step 9 of the Mac shell plan): one shared library with a C interface
# (src/embed/Engine.h); editor/engine's build.rs builds it with -DDAW_BRIDGE_EMBED=ON.
if(DAW_BRIDGE_EMBED)
  add_library(togeda_engine SHARED src/embed/Engine.cpp)
  target_link_libraries(togeda_engine PRIVATE daw_bridge_core)
  target_include_directories(togeda_engine PUBLIC src/embed)
  if(APPLE)
    target_sources(togeda_engine PRIVATE src/embed/EngineMac.mm src/mac/Http.mm src/mac/PlayableCopy.mm src/mac/ShareVideo.mm
      src/mac/ReadPicture.mm src/mac/AppAudio.mm src/mac/MidiMac.mm src/mac/AuHost.mm src/mac/Vst3Editor.mm src/mac/ClapEditor.mm)
    target_include_directories(togeda_engine PRIVATE src/mac)
    target_compile_definitions(togeda_engine PRIVATE DAW_BRIDGE_AU=1)
    target_compile_options(togeda_engine PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
    target_link_libraries(togeda_engine PRIVATE ${MAC_FRAMEWORKS} "-framework CoreMIDI" "-framework SystemConfiguration"
      "-framework UniformTypeIdentifiers" "-framework CoreText" "-framework CoreVideo" "-framework CoreMedia")
    # The cut list's native picture (togeda_engine_cut_*, PR #443): built once that file is in the tree.
    if(EXISTS ${CMAKE_CURRENT_SOURCE_DIR}/src/mac/CutRender.mm)
      target_sources(togeda_engine PRIVATE src/mac/CutRender.mm)
      target_link_libraries(togeda_engine PRIVATE "-framework VideoToolbox" "-framework QuartzCore"
        "-framework CoreImage" "-framework ImageIO" "-framework Metal")
    endif()
    # Only the C interface leaves the library.
    target_link_options(togeda_engine PRIVATE "-Wl,-exported_symbol,_togeda_engine_*" -Wl,-dead_strip
      "-Wl,-install_name,@rpath/libtogeda_engine.dylib")
  elseif(UNIX)
    target_link_options(togeda_engine PRIVATE "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/src/embed/exports.map" -Wl,--gc-sections)
  endif()
  install(TARGETS togeda_engine LIBRARY DESTINATION lib)
  install(FILES src/embed/Engine.h DESTINATION include)
endif()

add_executable(daw-bridge-headless src/headless/main.cpp)
target_link_libraries(daw-bridge-headless PRIVATE daw_bridge_core)
# Small, as togeda-render (Leo 2026-11-28, "strip host too"): unused code left out, symbols stripped.
if(APPLE)
  target_link_options(daw-bridge-headless PRIVATE -Wl,-dead_strip -Wl,-x -Wl,-S)
elseif(NOT WIN32)
  target_link_options(daw-bridge-headless PRIVATE -Wl,--gc-sections -s)
endif()
if(APPLE)
  target_sources(daw-bridge-headless PRIVATE src/mac/AuHost.mm src/mac/Vst3Editor.mm src/mac/ClapEditor.mm)
  target_compile_definitions(daw-bridge-headless PRIVATE DAW_BRIDGE_AU=1)
  target_compile_options(daw-bridge-headless PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
  target_link_libraries(daw-bridge-headless PRIVATE ${MAC_FRAMEWORKS})

  # The scan helper, a background-only app copied into the app's Contents/Helpers (src/mac/Helper.cpp).
  add_executable(DawBridgeHelper MACOSX_BUNDLE src/mac/Helper.cpp src/mac/Vst3Editor.mm src/mac/ClapEditor.mm)
  target_link_libraries(DawBridgeHelper PRIVATE daw_bridge_core ${MAC_FRAMEWORKS})
  target_compile_options(DawBridgeHelper PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
  set_target_properties(DawBridgeHelper PROPERTIES
    OUTPUT_NAME "Togeda Helper"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/src/mac/HelperInfo.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge.helper
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})

  # Plug-ins in their own process (core/RemoteHost.h): an agent app, so its
  # plug-in windows open, copied into Contents/Helpers too (src/mac/PluginHelper.mm).
  add_executable(DawPluginHelper MACOSX_BUNDLE src/mac/PluginHelper.mm src/mac/AuHost.mm src/mac/Vst3Editor.mm src/mac/ClapEditor.mm)
  target_link_libraries(DawPluginHelper PRIVATE daw_bridge_core ${MAC_FRAMEWORKS})
  target_compile_options(DawPluginHelper PRIVATE -fobjc-arc)
  set_target_properties(DawPluginHelper PROPERTIES
    OUTPUT_NAME "Togeda Plug-ins"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/src/mac/PluginHelperInfo.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge.plugins
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})

  set_source_files_properties(src/mac/AppIcon.icns PROPERTIES MACOSX_PACKAGE_LOCATION Resources)
  add_executable(DawBridge MACOSX_BUNDLE src/mac/App.mm src/mac/Studio.mm src/mac/Keychain.mm src/mac/TestControl.mm src/mac/WebUpdate.mm src/mac/AppBasics.mm src/mac/Http.mm src/mac/PlayableCopy.mm src/mac/ShareVideo.mm src/mac/CutRender.mm src/mac/ReadPicture.mm src/mac/AppAudio.mm src/mac/AuHost.mm src/mac/Vst3Editor.mm
    src/mac/ClapEditor.mm src/mac/MidiMac.mm src/mac/AppIcon.icns)
  target_link_libraries(DawBridge PRIVATE daw_bridge_web daw_bridge_core ${MAC_FRAMEWORKS} "-framework CoreMIDI" "-framework ServiceManagement" "-framework SystemConfiguration"
    "-framework WebKit" "-framework UniformTypeIdentifiers" "-framework Security"
    "-framework CoreText" "-framework CoreVideo" "-framework CoreMedia" "-framework CoreImage" "-framework ImageIO"
    "-framework VideoToolbox" "-framework QuartzCore" "-framework Metal")
  target_compile_options(DawBridge PRIVATE -fobjc-arc)
  set_target_properties(DawBridge PROPERTIES
    OUTPUT_NAME "Togeda"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/src/mac/Info.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge
    MACOSX_BUNDLE_BUNDLE_VERSION ${DAW_BRIDGE_BUILD}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})
  add_dependencies(DawBridge DawBridgeHelper DawPluginHelper)
  # The Togeda window's page (src/mac/Studio.h): the web build (web/dist), copied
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
elseif(WIN32)
  set(WIN_SOURCES src/win/PluginWindow.cpp src/win/Vst3Editor.cpp src/win/ClapEditor.cpp src/win/TogedaBridge.rc)
  set(WIN_LIBS user32 gdi32 ole32 shell32 comctl32)
  target_sources(daw-bridge-headless PRIVATE ${WIN_SOURCES})
  target_link_libraries(daw-bridge-headless PRIVATE ${WIN_LIBS})

  # The Togeda window (src/win/Studio.h) on WebView2: Microsoft's SDK (BSD-3),
  # its loader linked in, so Togeda.exe stays one file.
  FetchContent_Declare(webview2
    URL https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2/1.0.2903.40
    URL_HASH SHA256=ef128016dd1e51c59178c827ed5b8aa3322c57afa8675d930f8109505542ad74
    DOWNLOAD_NAME webview2.zip
    DOWNLOAD_EXTRACT_TIMESTAMP ON)
  FetchContent_MakeAvailable(webview2)
  # The web build (web/dist) inside Togeda.exe as one resource (src/core/WebPack.h,
  # tools/pack-web.py). Without it the app is the plug-in host alone, as before;
  # a local build can also point DAW_BRIDGE_WEB_DIR at web/dist when it runs.
  set(DAW_BRIDGE_WEB_DIR "" CACHE PATH "Togeda's web build (web/dist), packed into Togeda.exe")
  set(WEB_PACK_SOURCES)
  if(DAW_BRIDGE_WEB_DIR)
    find_package(Python3 REQUIRED COMPONENTS Interpreter)
    file(GLOB_RECURSE web_files CONFIGURE_DEPENDS "${DAW_BRIDGE_WEB_DIR}/*")
    set(web_pack "${CMAKE_BINARY_DIR}/web.pack")
    add_custom_command(OUTPUT "${web_pack}"
      COMMAND Python3::Interpreter "${CMAKE_CURRENT_SOURCE_DIR}/tools/pack-web.py" "${DAW_BRIDGE_WEB_DIR}" "${web_pack}"
      DEPENDS ${web_files} "${CMAKE_CURRENT_SOURCE_DIR}/tools/pack-web.py"
      COMMENT "Packing the web build into Togeda.exe")
    # One .rc for Togeda.exe, TogedaBridge.rc plus the pack (found through
    # src/win in its include path): with two .rc files in the Visual Studio
    # target the pack was left out of the .exe.
    file(TO_NATIVE_PATH "${web_pack}" web_pack_native)
    string(REPLACE "\\" "\\\\" web_pack_native "${web_pack_native}")
    file(WRITE "${CMAKE_BINARY_DIR}/Togeda.rc"
      "#include \"TogedaBridge.rc\"\n2 RCDATA \"${web_pack_native}\"\n")
    set_source_files_properties("${CMAKE_BINARY_DIR}/Togeda.rc" PROPERTIES OBJECT_DEPENDS "${web_pack}")
    set(WEB_PACK_SOURCES "${CMAKE_BINARY_DIR}/Togeda.rc" "${web_pack}")
  else()
    set(WEB_PACK_SOURCES src/win/TogedaBridge.rc)
  endif()

  list(REMOVE_ITEM WIN_SOURCES src/win/TogedaBridge.rc)
  add_executable(TogedaBridge WIN32 src/win/App.cpp src/win/Studio.cpp src/win/Updater.cpp src/win/MidiWin.cpp ${WIN_SOURCES} ${WEB_PACK_SOURCES})
  target_include_directories(TogedaBridge PRIVATE src/win "${webview2_SOURCE_DIR}/build/native/include")
  target_link_libraries(TogedaBridge PRIVATE daw_bridge_web daw_bridge_core ${WIN_LIBS} winhttp winmm dwmapi shlwapi propsys version
    "${webview2_SOURCE_DIR}/build/native/x64/WebView2LoaderStatic.lib")
  set_target_properties(TogedaBridge PROPERTIES OUTPUT_NAME "Togeda")
  if(MSVC)  # the manifest comes from TogedaBridge.rc
    target_link_options(daw-bridge-headless PRIVATE /MANIFEST:NO)
    target_link_options(TogedaBridge PRIVATE /MANIFEST:NO)
  endif()
endif()
