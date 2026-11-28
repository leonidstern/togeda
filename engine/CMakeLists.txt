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
if(MSVC)
  target_compile_options(daw_core PRIVATE /W4)
else()
  target_compile_options(daw_core PRIVATE -Wall -Wextra -Wpedantic)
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
if(EMSCRIPTEN)
  set(OPUS_DISABLE_INTRINSICS ON CACHE BOOL "" FORCE)
  set(OPUS_STACK_PROTECTOR OFF CACHE BOOL "" FORCE)
  set(OPUS_FORTIFY_SOURCE OFF CACHE BOOL "" FORCE)
  set(WITH_STACK_PROTECTOR OFF CACHE BOOL "" FORCE)
  set(WITH_FORTIFY_SOURCE OFF CACHE BOOL "" FORCE)
  set(WITH_AVX OFF CACHE BOOL "" FORCE)
endif()
FetchContent_Declare(opus
  URL https://github.com/xiph/opus/releases/download/v1.5.2/opus-1.5.2.tar.gz
  URL_HASH SHA256=65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_Declare(flac
  URL https://github.com/xiph/flac/releases/download/1.4.3/flac-1.4.3.tar.xz
  URL_HASH SHA256=6c58e69cd22348f441b861092b825e591d0b822e106de6eb0ee4d05d27205b70
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(opus flac)

add_library(daw_media STATIC
  src/media/sha256.cpp src/media/decode.cpp src/media/peaks.cpp src/media/resample.cpp
  src/media/proxy.cpp src/media/flac.cpp src/media/calibrate.cpp src/media/stretch.cpp src/media/beats.cpp)
target_include_directories(daw_media PUBLIC include)
# Vendored headers as system headers: their warnings aren't ours (DAW_WERROR below).
target_include_directories(daw_media SYSTEM PRIVATE third_party/dr_libs third_party/signalsmith)
# Stretch is heavy number crunching: optimise it even in Debug builds.
set_source_files_properties(src/media/stretch.cpp src/media/beats.cpp PROPERTIES COMPILE_OPTIONS "$<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O2>")
target_link_libraries(daw_media PRIVATE opus FLAC)

if(EMSCRIPTEN)
  # Browser build: emcmake cmake -B build-wasm && cmake --build build-wasm
  # Output daw_engine.js + .wasm, copied into web/public/engine/ by the web build.
  # -sWASM_WORKERS at compile time turns on atomics and shared memory.
  # Wasm SIMD (-msimd128; Chrome, Firefox, Safari 16.4+): the mix loops in
  # player.cpp are straight passes the compiler turns into 4-wide adds.
  target_compile_options(daw_core PRIVATE -sWASM_WORKERS=1 -msimd128)
  add_executable(daw_engine src/wasm_main.cpp src/input_ring.cpp)
  target_link_libraries(daw_engine PRIVATE daw_core)
  target_compile_options(daw_engine PRIVATE -sWASM_WORKERS=1)
  target_link_options(daw_engine PRIVATE
    -sAUDIO_WORKLET=1
    -sWASM_WORKERS=1
    -sMODULARIZE=1
    -sEXPORT_NAME=createDawEngine
    -sENVIRONMENT=web,worker
    -sEXPORTED_FUNCTIONS=_daw_start,_daw_set_gain,_daw_quanta,_malloc,_free
    -sEXPORTED_RUNTIME_METHODS=ccall,HEAPF32,emscriptenGetAudioObject
    -sINITIAL_MEMORY=64MB)

  # Arrangement view engine: daw::Player on the worklet thread, fed snapshots
  # by web/src/arrange/engine.ts. Output goes to web/public/engine/.
  add_executable(daw_arrange src/arrange_main.cpp src/input_ring.cpp)
  target_link_libraries(daw_arrange PRIVATE daw_core)
  target_compile_options(daw_arrange PRIVATE -O3 -sWASM_WORKERS=1 -msimd128)
  target_link_options(daw_arrange PRIVATE
    -O3
    -sAUDIO_WORKLET=1
    -sWASM_WORKERS=1
    -sMODULARIZE=1
    -sEXPORT_NAME=createDawArrange
    -sENVIRONMENT=web,worker
    -sALLOW_MEMORY_GROWTH=1
    -sINITIAL_MEMORY=256MB
    -sMAXIMUM_MEMORY=2GB
    -sEXPORTED_FUNCTIONS=_daw_start,_daw_switched,_daw_force_handoff,_daw_source_new,_daw_source_free,_daw_source_data,_daw_project_load,_daw_play,_daw_stop,_daw_set_loop,_daw_playing,_daw_position,_daw_take_peak,_daw_quanta,_daw_export_length,_daw_export_range,_daw_export_channels,_daw_export_begin,_daw_export_out_frames,_daw_export_position,_daw_export_render,_daw_export_peak,_daw_export_overs,_daw_export_loudness,_daw_export_end,_daw_export_print,_daw_export_print_window,_daw_export_order,_daw_export_input,_daw_wav_header,_daw_bridge_links,_daw_bridge_link_size,_daw_bridge_set,_daw_set_tempo,_daw_loudness,_daw_set_mono,_daw_stream_set,_daw_stream_clear,_daw_stream_done,_daw_pages_new,_daw_source_paged,_daw_source_table,_daw_disk_misses,_malloc,_free
    -sEXPORTED_RUNTIME_METHODS=HEAPF32,HEAPU8,HEAPF64,emscriptenGetAudioObject,emscriptenRegisterAudioObject)

  # First spike (engine-media.md): 32-track playback benchmark, served at /spike/.
  # Fixed 768 MB shared heap as in ENG-68. See spike/README.md.
  add_executable(daw_spike spike/engine.cpp)
  target_compile_options(daw_spike PRIVATE -O3 -msimd128 -fno-math-errno -fno-exceptions -fno-rtti -sWASM_WORKERS=1)
  target_link_options(daw_spike PRIVATE
    -O3
    -sAUDIO_WORKLET=1
    -sWASM_WORKERS=1
    -sENVIRONMENT=web,worker
    -sINITIAL_MEMORY=768MB
    -sSTACK_SIZE=256KB
    -sEXPORTED_FUNCTIONS=_main,_malloc
    -sEXPORTED_RUNTIME_METHODS=HEAPU32,HEAPF32)

  # Media worker module (media.wasm): a plain module in a dedicated Worker,
  # copied to web/public/engine/ next to the engine.
  add_executable(daw_media_wasm src/media_wasm.cpp)
  target_link_libraries(daw_media_wasm PRIVATE daw_media)
  set_target_properties(daw_media_wasm PROPERTIES OUTPUT_NAME daw_media)
  target_compile_options(daw_media_wasm PRIVATE -O3)
  target_link_options(daw_media_wasm PRIVATE
    -O3
    -sMODULARIZE=1
    -sEXPORT_NAME=createDawMedia
    -sEXPORT_ES6=1
    -sENVIRONMENT=worker
    -sALLOW_MEMORY_GROWTH=1
    -sMAXIMUM_MEMORY=4GB
    -sEXPORTED_FUNCTIONS=_malloc,_free
    -sEXPORTED_RUNTIME_METHODS=HEAPU8,HEAPF32,HEAPU32,HEAPF64)
else()
  # Native build: tests now; server renders and the v2 connector later.
  # No fused multiply-adds (clang contracts them on arm64 Macs): the tests
  # compare renders sample for sample, and Wasm has none either.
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
endif()

# Warnings are errors in our own code (Leo 2026-11-28, C++ check 1): CI's Linux
# builds pass -DDAW_WERROR=ON; local Mac and Windows builds keep warnings as
# warnings. Deprecations stay warnings (std::filesystem::u8path until C++20's
# char8_t paths are sorted out on every platform).
option(DAW_WERROR "Warnings are errors in Togeda's own C++ (CI on Linux)" OFF)
set(DAW_STRICT_FLAGS -Wall -Wextra -Wshadow -Wimplicit-fallthrough -Werror -Wno-error=deprecated-declarations)
function(daw_strict)
  if(DAW_WERROR AND NOT MSVC)
    foreach(t ${ARGN})
      if(TARGET ${t})
        target_compile_options(${t} PRIVATE ${DAW_STRICT_FLAGS})
      endif()
    endforeach()
  endif()
endfunction()
daw_strict(daw_core daw_media daw-media)
