# DAW Bridge: the desktop app that runs plug-ins for browser DAW tracks
# (prototype; brief in the project files, browser-daw/bridge). It only runs
# plug-ins: search, chains and parameters live in the browser.
#
# Audio Units hosted with Apple's own APIs (Leo 2026-10-26: no JUCE), and VST3
# through the Steinberg VST3 SDK (MIT since 3.8). The core is plain C++20
# behind a small format interface (src/core/Host.h); CLAP can join later.
#
#   cmake -S bridge -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release
#   cmake --build build-bridge
#
# Targets: "DAW Bridge.app" (macOS), and daw-bridge-headless (any platform:
# no window, prompts answered by environment variables) for tests.
# Licences: Mbed TLS Apache-2.0, nlohmann/json MIT, VST3 SDK MIT.
cmake_minimum_required(VERSION 3.24)
project(daw_bridge VERSION 0.1.0 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
if(APPLE)
  enable_language(OBJCXX)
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
  target_include_directories(vst3_hosting PUBLIC ${VST3})
  target_compile_definitions(vst3_hosting PUBLIC RELEASE=1)
  target_compile_options(vst3_hosting PRIVATE -w)
endif()

add_library(daw_bridge_core STATIC
  src/core/Bridge.cpp
  src/core/Chain.cpp
  src/core/Cert.cpp
  src/core/Server.cpp
  src/core/TestHost.cpp
  src/core/Util.cpp)
target_include_directories(daw_bridge_core PUBLIC src/core)
target_link_libraries(daw_bridge_core PUBLIC mbedtls mbedx509 mbedcrypto nlohmann_json::nlohmann_json)
target_compile_options(daw_bridge_core PRIVATE -Wall -Wextra)
target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_VERSION="${PROJECT_VERSION}")
if(DAW_BRIDGE_VST3)
  target_sources(daw_bridge_core PRIVATE src/core/Vst3Host.cpp)
  target_link_libraries(daw_bridge_core PUBLIC vst3_hosting)
  target_compile_definitions(daw_bridge_core PUBLIC DAW_BRIDGE_VST3=1)
endif()

set(MAC_FRAMEWORKS "-framework Foundation" "-framework AudioToolbox" "-framework AVFoundation"
  "-framework CoreAudioKit" "-framework AppKit")

add_executable(daw-bridge-headless src/headless/main.cpp)
target_link_libraries(daw-bridge-headless PRIVATE daw_bridge_core)
if(APPLE)
  target_sources(daw-bridge-headless PRIVATE src/mac/AuHost.mm src/mac/Vst3Editor.mm)
  target_compile_definitions(daw-bridge-headless PRIVATE DAW_BRIDGE_AU=1)
  target_compile_options(daw-bridge-headless PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
  target_link_libraries(daw-bridge-headless PRIVATE ${MAC_FRAMEWORKS})

  add_executable(DawBridge MACOSX_BUNDLE src/mac/App.mm src/mac/AuHost.mm src/mac/Vst3Editor.mm)
  target_link_libraries(DawBridge PRIVATE daw_bridge_core ${MAC_FRAMEWORKS})
  target_compile_options(DawBridge PRIVATE -fobjc-arc)
  set_target_properties(DawBridge PROPERTIES
    OUTPUT_NAME "DAW Bridge"
    MACOSX_BUNDLE_INFO_PLIST ${CMAKE_CURRENT_SOURCE_DIR}/src/mac/Info.plist.in
    MACOSX_BUNDLE_GUI_IDENTIFIER com.leonidstern.dawbridge
    MACOSX_BUNDLE_BUNDLE_VERSION ${PROJECT_VERSION}
    MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})
endif()
