cmake_minimum_required(VERSION 3.24)
project(daw_engine C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(daw_core STATIC src/mixer.cpp src/player.cpp src/export.cpp src/bridge.cpp src/stream.cpp src/snapshot_io.cpp)
target_include_directories(daw_core PUBLIC include)
# Live warp streams (src/stream.cpp) run Signalsmith Stretch: as in daw_media,
# optimised even in Debug, and the vendored header's warnings left out.
target_include_directories(daw_core SYSTEM PRIVATE third_party/signalsmith)
set_source_files_properties(src/stream.cpp PROPERTIES COMPILE_OPTIONS "$<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O2>")
# On a Mac, Signalsmith's FFTs and vector maths run on Accelerate (vDSP) instead of its own code.
if(APPLE)
  target_compile_definitions(daw_core PRIVATE SIGNALSMITH_USE_ACCELERATE)
  target_link_libraries(daw_core PUBLIC "-framework Accelerate")
endif()
if(MSVC)
  target_compile_options(daw_core PRIVATE /W4)
else()
  target_compile_options(daw_core PRIVATE -Wall -Wextra -Wpedantic)
endif()
# Real-time checks (daw/rt.h, Leo 2026-12-01, C++ upgrades pick 1): functions marked DAW_NONBLOCKING warn about
# locks, allocations and waits inside them. Clang 20 and later; others don't know the flag.
include(CheckCXXCompilerFlag)
check_cxx_compiler_flag(-Wfunction-effects DAW_HAS_FUNCTION_EFFECTS)
if(DAW_HAS_FUNCTION_EFFECTS)
  target_compile_options(daw_core PRIVATE -Wfunction-effects -Wno-perf-constraint-implies-noexcept)
endif()


# ---------- Media library (decode, peaks, proxies, takes, calibration) ----------
# Codecs come as release tarballs pinned by hash. Licences: dr_libs MIT-0
# (vendored), Signalsmith Stretch MIT (vendored), libopus BSD-3, libFLAC BSD-3.
include(FetchContent)
set(BUILD_SHARED_LIBS OFF)
set(OPUS_BUILD_PROGRAMS OFF CACHE BOOL "" FORCE)
set(OPUS_BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_PKG_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
set(OPUS_INSTALL_CMAKE_CONFIG_MODULE OFF CACHE BOOL "" FORCE)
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
  src/media/sha256.cpp src/media/decode.cpp src/media/peaks.cpp src/media/resample.cpp
  src/media/proxy.cpp src/media/flac.cpp src/media/calibrate.cpp src/media/stretch.cpp src/media/beats.cpp src/media/hpss.cpp)
target_include_directories(daw_media PUBLIC include PRIVATE third_party/dr_libs third_party/signalsmith)
# Stretch is heavy number crunching: optimise it even in Debug builds.
set_source_files_properties(src/media/stretch.cpp src/media/beats.cpp src/media/hpss.cpp PROPERTIES COMPILE_OPTIONS "$<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O2>")
target_link_libraries(daw_media PRIVATE opus FLAC)
# The resampler gives the same samples however a file is cut into chunks (played from disk or from
# memory) only without fused multiply-adds, which clang makes on arm64 Macs.
set_source_files_properties(src/media/resample.cpp PROPERTIES COMPILE_OPTIONS "$<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-ffp-contract=off>")
if(APPLE)
  target_link_libraries(daw_media PUBLIC "-framework Accelerate")  # daw/fft.h on a Mac is vDSP
  target_compile_definitions(daw_media PRIVATE SIGNALSMITH_USE_ACCELERATE)  # and Signalsmith Stretch's FFTs
endif()

# Native build: tests now; server renders and the v2 connector later.
# No fused multiply-adds (clang contracts them on arm64 Macs): the tests
# compare renders sample for sample.
if(NOT MSVC)
  target_compile_options(daw_core PRIVATE -ffp-contract=off)
  add_compile_options(-ffp-contract=off)
endif()
enable_testing()
add_executable(mixer_test tests/mixer_test.cpp)
target_link_libraries(mixer_test PRIVATE daw_core)
add_test(NAME mixer_test COMMAND mixer_test)
add_executable(player_test tests/player_test.cpp)
target_link_libraries(player_test PRIVATE daw_core)
add_test(NAME player_test COMMAND player_test)
add_executable(stream_test tests/stream_test.cpp)
target_link_libraries(stream_test PRIVATE daw_core)
add_test(NAME stream_test COMMAND stream_test)
add_executable(bridge_test tests/bridge_test.cpp)
target_link_libraries(bridge_test PRIVATE daw_core)
add_test(NAME bridge_test COMMAND bridge_test)
add_executable(export_test tests/export_test.cpp)
target_link_libraries(export_test PRIVATE daw_core)
add_test(NAME export_test COMMAND export_test)
add_executable(media_test tests/media_test.cpp)
target_link_libraries(media_test PRIVATE daw_media)
add_test(NAME media_test COMMAND media_test)
add_executable(snapshot_test tests/snapshot_test.cpp)
target_link_libraries(snapshot_test PRIVATE daw_core)
add_test(NAME snapshot_test COMMAND snapshot_test ${CMAKE_CURRENT_SOURCE_DIR}/tests/snapshot_v1.bin)

# Server tool for media-jobs (CD-79): probe, peaks and proxy in one pass.
add_executable(daw-media tools/daw_media.cpp)
target_link_libraries(daw-media PRIVATE daw_media)

# Speed benches (not tests): a big song through the player and a bounce, block times and a hash of the samples.
add_executable(player_bench tests/player_bench.cpp)
target_link_libraries(player_bench PRIVATE daw_core)
# Round 2 benches: snapshot parse and swap, stem passes, warp renders and live streams, decode, peaks, proxies, plug-in lanes.
add_executable(round2_bench tests/round2_bench.cpp)
target_link_libraries(round2_bench PRIVATE daw_core daw_media)
