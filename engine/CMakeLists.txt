cmake_minimum_required(VERSION 3.24)
project(daw_engine CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(daw_core STATIC src/mixer.cpp src/player.cpp)
target_include_directories(daw_core PUBLIC include)
if(MSVC)
  target_compile_options(daw_core PRIVATE /W4)
else()
  target_compile_options(daw_core PRIVATE -Wall -Wextra -Wpedantic)
endif()

if(EMSCRIPTEN)
  # Browser build: emcmake cmake -B build-wasm && cmake --build build-wasm
  # Output daw_engine.js + .wasm, copied into web/public/engine/ by the web build.
  # -sWASM_WORKERS at compile time turns on atomics and shared memory.
  target_compile_options(daw_core PRIVATE -sWASM_WORKERS=1)
  add_executable(daw_engine src/wasm_main.cpp)
  target_link_libraries(daw_engine PRIVATE daw_core)
  target_compile_options(daw_engine PRIVATE -sWASM_WORKERS=1)
  target_link_options(daw_engine PRIVATE
    -sAUDIO_WORKLET=1
    -sWASM_WORKERS=1
    -sMODULARIZE=1
    -sEXPORT_NAME=createDawEngine
    -sENVIRONMENT=web,worker
    -sEXPORTED_FUNCTIONS=_daw_start,_daw_set_gain,_daw_quanta
    -sEXPORTED_RUNTIME_METHODS=ccall
    -sINITIAL_MEMORY=64MB)

  # Arrangement view engine: daw::Player on the worklet thread, fed snapshots
  # by web/src/arrange/engine.ts. Output goes to web/public/engine/.
  add_executable(daw_arrange src/arrange_main.cpp)
  target_link_libraries(daw_arrange PRIVATE daw_core)
  target_compile_options(daw_arrange PRIVATE -O3 -sWASM_WORKERS=1)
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
    -sEXPORTED_FUNCTIONS=_daw_start,_daw_source_new,_daw_source_data,_daw_project_begin,_daw_project_track,_daw_project_clip,_daw_project_commit,_daw_play,_daw_stop,_daw_set_loop,_daw_playing,_daw_position,_daw_take_peak,_daw_quanta
    -sEXPORTED_RUNTIME_METHODS=HEAPF32)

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
else()
  # Native build: tests now; server renders and the v2 connector later.
  enable_testing()
  add_executable(mixer_test tests/mixer_test.cpp)
  target_link_libraries(mixer_test PRIVATE daw_core)
  add_test(NAME mixer_test COMMAND mixer_test)
  add_executable(player_test tests/player_test.cpp)
  target_link_libraries(player_test PRIVATE daw_core)
  add_test(NAME player_test COMMAND player_test)
endif()
