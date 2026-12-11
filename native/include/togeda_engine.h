// The Togeda engine inside another program (step 9 of the Mac shell plan, Leo 2026-12-01 "do it"): the GPUI editor
// (editor/engine, Rust) runs the bridge in its own process. Everything the
// app does stays the bridge's (plug-ins in their helpers, the native engine, media, exports, uploads, the
// session): this only starts it, as tools/daw-bridge-headless.cpp does, behind a plain C interface.
//
// The editor talks to it through direct connections (togeda_engine_connect, step 9c): the same messages the loopback
// WebSocket carries, handed over in this process with no socket, port or pairing. The WebSocket stays for the tests'
// and tools' headless hosts and for an editor whose own engine couldn't start (another Togeda has the data folder).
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
    // The sign-in session's keyring when the app keeps one (Linux); both NULL: the platform's own (the Mac's
    // Keychain), else the 0600 file. Any thread, while the engine runs. read hands a key's value to put(to, …) and
    // returns 1, else 0 (missing, or the keyring didn't answer). write stores a value (NULL: deletes the key) and
    // returns 1, else 0 (it stays in the file).
    int (*secret_read)(void* ctx, const char* key, void (*put)(void* to, const unsigned char* data, size_t len), void* to);
    int (*secret_write)(void* ctx, const char* key, const unsigned char* value, size_t len);
    void* secret_ctx;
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
// A connection to the engine in this process. `fn` gets each message the engine sends on it: kind 0 text (UTF-8, not
// NUL-terminated), 1 bytes, 2 the engine closed it (data NULL). It runs on the engine's threads (the main thread, the
// media and audio threads), so it should only hand the message on. After togeda_engine_conn_close returns, or once
// the engine stopped, it is never called again.
typedef void (*TogedaConnFn)(void* ctx, int kind, const unsigned char* data, size_t len);
typedef struct TogedaConn TogedaConn;
// window 1: the editor's main connection, let in as the window at once (the engine sends hello, then ready). window 0:
// a plain one, as a socket from the window's origin (hello only; the media connection says its key). NULL when the
// engine is NULL.
TogedaConn* togeda_engine_connect(TogedaEngine* engine, int window, TogedaConnFn fn, void* ctx);
// Sends text (kind 0) or bytes (kind 1). Any thread; does nothing once the engine stopped.
void togeda_engine_conn_send(TogedaConn* conn, int kind, const unsigned char* data, size_t len);
// Closes it (the engine hears it closed, as a socket's close) and frees it. Any thread, before or after the engine
// stopped.
void togeda_engine_conn_close(TogedaConn* conn);
// Stops it and frees it. With the host's own post (or the Mac's main queue), call it on that thread; with the
// engine's own thread (Linux, no post), from any thread.
void togeda_engine_stop(TogedaEngine* engine);

#ifdef __cplusplus
}
#endif
