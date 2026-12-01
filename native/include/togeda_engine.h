// The Togeda engine inside another program (step 9 of the Mac shell plan, Leo 2026-12-01 "do it"): the GPUI editor
// (editor/engine, Rust) runs the bridge in its own process instead of next to the old Togeda.app. Everything the
// app does stays the bridge's (plug-ins in their helpers, the native engine, media, exports, uploads, the
// session): this only starts it, as App.mm and tools/daw-bridge-headless.cpp do, behind a plain C interface.
//
// The editor still talks to it over the loopback WebSocket and app-link.json (editor/applink), so nothing on that
// side changes; direct calls for the hot paths come later (9c).
#pragma once

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TogedaEngine TogedaEngine;

// Runs `run(arg)` on the thread that owns the bridge's main-thread work (plug-in views, scans, callbacks).
typedef void (*TogedaPostFn)(void* ctx, void (*run)(void* arg), void* arg);
// Something the person should see (a song file asked for the window, the open song's folder): kind + text.
typedef void (*TogedaEventFn)(void* ctx, const char* kind, const char* text);

typedef struct TogedaEngineConfig {
    const char* data_dir;       // the app's data folder ("…/Application Support/DAW Bridge"); required
    int port;                   // 0: the app's own (47800)
    const char* app_origin;     // the window's origin (app-link.json); NULL/"": none
    const char* songs_dir;      // ~/Music/Togeda; NULL/"": none
    const char* formats;        // "au,vst3,clap" (NULL: those three; tests: "test")
    const char* plugin_helper;  // the plug-in helper executable; NULL/"": this program (togeda_engine_run_helper)
    int null_out;               // 1: no sound card, a real-time clock pulls the native engine (tests, CI)
    // NULL post: the Mac's main dispatch queue on macOS, a thread of the engine's own elsewhere.
    TogedaPostFn post;
    void* post_ctx;
    TogedaEventFn event;  // may be NULL
    void* event_ctx;
    // 1: the engine's own thread even on a Mac (tests, where nothing runs the main queue; no Audio Unit views).
    int own_thread;
} TogedaEngineConfig;

// Call first thing in main(): when this process was started as one of the bridge's helpers (a plug-in scan, plug-ins
// in their own process), runs it and returns its exit code; otherwise returns -1 and does nothing.
int togeda_engine_run_helper(int argc, const char* const* argv);

// Starts the bridge. NULL on failure, with the reason in err (when given).
TogedaEngine* togeda_engine_start(const TogedaEngineConfig* config, char* err, size_t err_len);
// The port it listens on.
int togeda_engine_port(const TogedaEngine* engine);
// A .togeda or .dawproject from the Finder (Bridge::offerFile).
void togeda_engine_offer_file(TogedaEngine* engine, const char* path);
// Files the app still has to upload (they go on next time): for the Quit question.
int togeda_engine_uploads_pending(TogedaEngine* engine);
// Togeda's keys ("Mod+Z", "Space": native/plugin_host/Keys.h's words) that a plug-in's window hands back: each comes
// as an event "key" (or "keyRepeat") with the combo as its text, on the main thread. Others stay the plug-in's.
void togeda_engine_set_plugin_keys(TogedaEngine* engine, const char* const* combos, int count);
// Stops it and frees it. With the host's own post (or the Mac's main queue), call it on that thread; with the
// engine's own thread (Linux, no post), from any thread.
void togeda_engine_stop(TogedaEngine* engine);

#ifdef __cplusplus
}
#endif
