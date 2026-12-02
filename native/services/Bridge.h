// The bridge core: pairing and authentication, the plug-in catalogue, track
// chains and their audio streams, for the Togeda window's page (and the CLI's
// headless host). Browsers don't connect since B3. Plug-ins load without a
// local prompt (Leo, 2026-10-27): the window pairs by itself (appPairing),
// tests and the CLI with a fixed code. Platform code (mac/, win/ or headless/)
// supplies the main thread and the plug-in hosts; everything here except the
// I/O callbacks runs on that main thread.
#pragma once

#include <atomic>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <tuple>
#include <thread>
#include <vector>

#include <nlohmann/json.hpp>

#include "Chain.h"
#include "DropBlame.h"
#include "Hardware.h"
#include "Host.h"
#include "Midi.h"
#include "Places.h"
#include "Server.h"
#if DAW_BRIDGE_NATIVE
#include "MediaStore.h"
#include "NativeEngine.h"
#include "NativeOut.h"
#endif
#include "PictureRead.h"
#include "ShareVideo.h"
#include "AppState.h"
#include "DocStore.h"
#include "KeptStore.h"
#include "SignIn.h"
#include "SongFolders.h"
#include "Uploads.h"
#include "Util.h"

namespace bridge {

struct Platform {
    // Runs fn on the main thread, later.
    std::function<void(std::function<void()>)> postMain;
    // Status changed (main thread), for the window.
    std::function<void()> changed;
    // A window connection (the native editor) changed the app's state (AppState.h): a host that shows the state hears it.
    // Main thread; `value` null when the key was removed.
    std::function<void(const std::string& key, const std::string* value)> appStateChanged;
    // The sign-in session goes here instead of app-state.json (the Mac's Keychain). Unset: the file (0600).
    SecretStore secrets;
    // Opens a web address in the person's browser (sign-in on the web, SignIn.h). Unset: no sign-in.
    std::function<bool(const std::string& url)> openUrl;
    // Shows the folder dialog for Places; answers with the path, or "" when
    // cancelled, on the main thread. Unset: pages can't add places.
    std::function<void(std::function<void(std::string path)>)> pickFolder;
    // The Togeda window's songs (SongFolders.h), main thread: show a folder in
    // the Finder; the song open in the window now ("" when none), whose
    // Bounced Files the window's save sheet starts in.
    std::function<void(const std::string& path)> reveal;
    std::function<void(const std::string& path)> songFolder;
    // Moves a file or folder to the system's Trash, main thread; true when it went (an alternative deleted for
    // good, what Combine into One Project leaves of a folder). Unset: <songs>/.Trash (SongFolders::trash).
    std::function<bool(const fs::path& path)> trash;
    // A file was opened (offerFile) with no Togeda window connected to tell:
    // the window opens and asks for it ("opens") once its page is up.
    std::function<void()> opened;
    // Sends an HTTP request and waits (the app's uploader, Uploads.h): the Mac
    // app's NSURLSession; unset: plainHttp (http:// only, tests).
    HttpFn http;
    // Downloads an https address to a file and waits, on a thread of its own: "" when it's there, else why not
    // (a picture from a link, rec 12 of the picture pins page). The Mac app's NSURLSession; unset: not offered.
    std::function<std::string(const std::string& url, const std::string& dest)> download;
    // Make Playable Copy… (rec 11 of the picture pins page): asks for a video and writes an H.264 copy into
    // `dir`; progress and done on the main thread (done: path, or "" and an error, or "" alone when canceled).
    // The Mac app's AVFoundation (services/PlayableCopy.h); unset: not offered.
    std::function<void(const std::string& dir, std::function<void(double)> progress,
                       std::function<void(std::string path, std::string error)> done)>
        playableCopy;
    // An AAC copy (256 kbps .m4a) of a WAV, on the calling thread: "" when written, else why not. The Mac app's
    // AudioToolbox (services/M4a.h); unset: the page makes the M4A from the WAV itself.
    std::function<std::string(const std::string& wav, const std::string& m4a)> m4a;
    // Export Video, To Share, made in the app (ShareVideo.h), on the calling thread: "" when written, else why
    // not ("cancelled" once `cancel` is set; nothing is left at job.out then). progress(0..1) now and then.
    // The Mac app's AVFoundation (services/ShareVideo.mm); unset: the page makes it with WebCodecs.
    std::function<std::string(const ShareVideoJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel)>
        shareVideo;
    // Export Video of a cut list (job.cutPlan set): its stretches drawn, kept in job.cutCache and joined, with job.wav,
    // into job.out (.mov); on the calling thread, "" when written, else why not. The Mac app (services/CutRender.mm).
    std::function<std::string(const ShareVideoJob& job, const std::function<void(double)>& progress, const std::atomic<bool>& cancel)>
        cutVideo;
    // A cut list's own text (the project's .cut) made into the plan cutVideo draws (CutRender.h cutListPlan): shots
    // placed, every file a full path in `picture`, shapes as polylines. "" and the plan in `out`, else why not. The Mac
    // app (services/CutRender.mm); unset: the editor must send the plan itself.
    std::function<std::string(const std::string& list, const std::string& picture, std::string& out)> cutListPlan;
    // The picture's cut marks, fingerprints and guide track read in the app (PictureRead.h, rec 6), on the calling
    // thread. The Mac app's AVFoundation (services/ReadPicture.mm); unset: the page reads them with WebCodecs.
    PictureCells pictureCells;
    PictureSound pictureSound;
    // A sound file decoded with Apple's decoders (rec 9: M4A, AAC, ALAC, CAF, MP3, 3GP…), interleaved floats at the
    // file's own rate, on the calling thread: "" when read, else why not. The Mac app's AudioToolbox (io/AppAudio.h);
    // unset: not offered (the page says it can't read the file).
    std::function<std::string(const std::string& path, std::vector<float>& interleaved, int& rate, int& channels)> decodeAudio;
    // Voice notes recorded by the app (rec 16): records the Mac's default input into `m4a` (mono AAC, at most `most`
    // seconds), `done` on the main thread with "" once it records, else why not (no microphone, not allowed);
    // voiceLevel(): the level now (0..1) and the seconds so far; voiceStop(): ends it, the seconds recorded
    // (< 0: nothing). The Mac app's AVFoundation (io/AppAudio.h); unset: the page records.
    std::function<void(const std::string& m4a, double most, std::function<void(std::string)> done)> voiceStart;
    std::function<std::pair<float, double>()> voiceLevel;
    std::function<double()> voiceStop;
};

struct BridgeOptions {
    fs::path dataDir;
    int port = 47800;
    std::vector<std::string> extraOrigins;  // DAW_BRIDGE_ORIGINS, for local dev and tests
    std::vector<std::string> uploadHosts;   // DAW_BRIDGE_UPLOAD_HOSTS: more api/edge addresses to upload to (local stacks, tests)
    std::string fixedCode;                  // tests only
    // The editor's origin, let in like the DAW's own sites;
    // "" when the app has no window.
    std::string appOrigin;
    // Where the Togeda window keeps its songs (~/Music/Togeda); empty: none.
    fs::path songsDir;
    // The native engine (NativeEngine.h) plays into nowhere instead of the
    // Mac's output: tests and builds without audio (DAW_BRIDGE_NATIVE_OUT=null).
    bool nativeNullOut = false;
};

struct BridgeStatus {
    bool listening = false;
    int port = 0;
    std::string error;         // why the bridge can't take connections (listening is false)
    std::string code;          // pairing code shown in the window ("" while pairing is paused)
    double codeLeftMs = -1;    // until the code changes (-1: it doesn't, a test's fixed code)
    bool pairingPaused = false; // wrong codes were entered: no pairing until New Code
    int plugins = 0;           // listed in the DAW (shown formats)
    bool scanning = false;     // reading installed plug-ins (Scan.h); the list grows as each format is done
    struct Skipped {
        std::string name, format;  // "Overstayer Saturator", "VST3"
        bool hung = false;         // didn't finish loading in time; otherwise it crashed
    };
    std::vector<Skipped> skipped;  // until Rescan tries them again
    struct Client {
        std::string origin;
        bool app = false;      // the Togeda window's own connection: not a browser
        bool authed = false;
        double ageMs = 0;      // since the page connected
        int tracks = 0, instances = 0;
    };
    std::vector<Client> clients;
    int pairings = 0;
    int running = 0;           // plug-ins loaded for all pages
    std::vector<std::string> midiOpen;  // MIDI inputs open for the page
    double cpu = 0;            // process CPU, % of one core
    bool playing = false;      // audio went through a chain in the last 10 s (an update waits)
};

class Bridge {
public:
    Bridge(BridgeOptions options, Platform platform);
    ~Bridge();

    void addHost(std::unique_ptr<Host> host);
    // MIDI controllers (Midi.h); before start(). Without it pages see no ports.
    void setMidi(std::unique_ptr<MidiPorts> midi) { midi_ = std::move(midi); }
    // Files the person picked in the app's own open panel for the Togeda window (Add Video, Link Video;
    // rec 7): a video among them can be read by name as the window's picture (songPicture), so To Share is made
    // here from any linked original, not only one in the project folder's Picture. Kept across launches.
    void picked(const std::vector<fs::path>& files);
    // Files the window got from the disk (dropped from the Finder, picked in File › Import, read from Places; rec 17):
    // where each one is, by name and size, so the project's Audio Files gets its copy straight from there
    // (songAdopt) instead of the page sending the bytes back. In memory only, the newest 500.
    void seenLocal(const fs::path& file);
    // A project's sound by SHA-256: its Audio Files, else the window's media store (MediaStore.h); empty when neither.
    fs::path soundFile(const std::string& project, const std::string& hash) const;
    // Outboard gear (Hardware.h): adds the built-in "Hardware" plug-ins and
    // the Audio menu's Hardware Interface. Before start().
    void setHardware(std::shared_ptr<HardwareHub> hub);
    // The microphone in Native (Leo 2026-11-30, rec 18): the Mac's own input (its default input device, inputs
    // only), recorded by the app like an interface pair, on the host clock. Before start().
    void setMic(std::shared_ptr<HardwareHub> mic) { mic_ = std::move(mic); }
    bool start();
    void stop();

    // Play and Stop from a key in the Togeda app (Leo 2026-11-30, "make shortcuts desktop native as well"): the
    // app's key goes straight to the native engine, without waiting for the page. Main thread. keyStop stops a
    // playing (or asked) engine and gives the frame it had played to; false when it wasn't playing. keyPlay plays
    // from `from` at the tempo there; false without a native engine.
    bool keyStop(int64_t& at);
    bool keyPlay(int64_t from, double bpm, int num, int den);

    // Main thread, for the window.
    BridgeStatus status() const;
    // A new pairing code; the old one stops working at once.
    void newCode();
    // The Togeda window's own pairing, made the first time: the window hands it
    // to its page, so the page needs no code (pairing stays the only trust step,
    // and the window is ours). {id, token}; empty without an appOrigin.
    std::pair<std::string, std::string> appPairing();
    // Writes {port, origin, id, token} of that pairing to <dataDir>/app-link.json (private) for a native editor.
    void publishAppLink();
    // Plug-in windows float above other apps' windows (the browser's); saved, on by default.
    bool pluginWindowsInFront() const { return pluginWindowsInFront_; }
    void setPluginWindowsInFront(bool on);
    void rescan();
    // Formats ("AU", "VST3", "CLAP", "Test") the DAW's plug-in list leaves
    // out. Saved; projects that already use such a plug-in still load it.
    std::vector<std::string> formats() const;
    bool formatShown(const std::string& format) const { return !hiddenFormats_.count(format); }
    void setFormatShown(const std::string& format, bool shown);
    const fs::path& dataDir() const { return options_.dataDir; }
    // What the window used to keep in its web view's storage (AppState.h); null when the app has no window. Main
    // thread. A change made here through the platform (the web window's pages) goes to the socket's window
    // connections with appStateTold.
    AppState* appState() { return state_.get(); }
    KeptStore* kept() { return kept_.get(); }  // KeptStore.h: the window's offline store
    void appStateTold(const std::string& key, const std::string* value);
    // Sign-in on the web (SignIn.h), main thread: start it (done once: "" signed in, "canceled", or why not), and
    // the togeda-bridge://auth link it comes back on (false: not this sign-in's).
    void signIn(const SupabaseSite& site, SignIn::Done done);
    bool signInBack(const std::string& url);
    // Files the app still has to upload (Uploads.h): Quit says they go on next time.
    int uploadsPending() const { return uploads_ ? uploads_->pending() : 0; }
    // Places (see Places.h). Main thread.
    const std::vector<Place>& places() const { return places_; }
    std::string addPlace(const fs::path& folder);  // its id ("" if not a folder)
    void removePlace(const std::string& id);
    // A file opened from the Finder (double-click, Open With, File > Open…):
    // a song's .togeda, or a .dawproject to import as a new song. The Togeda
    // window opens it ("opens"). Main thread.
    void offerFile(const fs::path& file);

    // The editor in this process (togeda_engine.h's connections): the same messages as a socket's, handed over
    // directly. `c` is made by the caller with `origin` and `local` set; it gets its id here. Any thread; the text and
    // the open and close go to the main thread as a socket's do, bytes are taken on the caller's thread.
    void openLocal(const Connection::Ptr& c);
    void localText(const Connection::Ptr& c, std::string text);
    void localBinary(const Connection::Ptr& c, std::vector<uint8_t> data);
    void closeLocal(const Connection::Ptr& c);
    const std::string& appOrigin() const { return options_.appOrigin; }

private:
    struct TrackState;
    struct Session;
    using SessionPtr = std::shared_ptr<Session>;

    // Main thread.
    void onOpen(Connection::Ptr c);
    void onText(Connection::Ptr c, const std::string& text);
    void onClose(Connection::Ptr c);
    void handle(const SessionPtr& s, const nlohmann::json& msg);
    void send(const Session& s, const nlohmann::json& msg) const;
    void applyChain(const SessionPtr& s, const std::string& track);
    // A Togeda drum kit's state (AUSampler, web/src/arrange/sampler.ts) with this Mac's paths in place of its
    // togeda-audio:<sha256> sounds; how many sounds aren't in the project's Audio Files here (0: ready).
    int localKit(const std::string& project, const std::string& plugin, std::vector<uint8_t>& state) const;
    void tick();
    void pokeInbox();
    void sendStats();
    void flushParams();
    void flushLevels();
    void flushStops();

    bool originAllowed(const std::string& origin) const;
    void loadState();
    void saveState() const;
    const std::vector<PluginDesc>& catalog() const { return catalog_; }
    // Lists installed plug-ins on the scan thread, one format after another;
    // each format's list replaces its part of the catalogue when it's done.
    void startScan();
    void publishCatalog();  // to paired pages, and chains waiting for a plug-in
    // The last scan's list (plugin-list.json in the data folder, with each plug-in's Host::recipe), so a project's
    // plug-ins load at launch without waiting for the scan; the scan replaces each format's part as it ends.
    void loadKnownPlugins();
    void saveKnownPlugins() const;
    bool scannedOnce_ = false;  // the first scan runs at user-initiated QoS, later ones (Rescan) in the background
    const PluginDesc* findPlugin(const std::string& id);
    // A loaded print chain's key for the Print Cache when the editor sends none (printCache.ts printKey's chain
    // part): its rate and, per slot, the plug-in and its version, bypass, settings, kept values and automation.
    std::string chainPrintKey(const nlohmann::json& spec);
    Host* hostFor(const std::string& id);

    BridgeOptions options_;
    Platform platform_;
    std::vector<std::unique_ptr<Host>> hosts_;
    std::vector<PluginDesc> catalog_;
    std::map<std::string, std::vector<std::string>> skipped_, hung_;  // format -> file names (Host::skipped, hung)
    bool scanning_ = false;
    std::thread scanner_;
    std::atomic<bool> scanCancel_{false};
    uint64_t scanGen_ = 0;  // main thread: a scan's results count only while its number is current
    std::unique_ptr<Server> server_;
    ServerHandlers handlers_;  // the server's, kept for the local connections
    std::atomic<int> nextLocalId_{1 << 30};  // apart from the server's ids
    std::string error_;
    std::string code_;
    // The code before the current one when it ran out: still accepted for a
    // moment, so someone typing as it changes isn't turned away, and never
    // counted as a wrong code (only a guess is).
    std::string lastCode_;
    double lastCodeEndMs_ = 0;
    void makeCode();
    int wrongCodes_ = 0;
    bool pairingPaused_ = false;
    double codeMadeMs_ = 0;

    struct Pairing {
        std::string id, token, origin, name;
        double created = 0;
    };
    std::vector<Pairing> pairings_;
    std::set<std::string> hiddenFormats_;
    bool pluginWindowsInFront_ = true;
    void sendPlugins(const Session& s);
    std::vector<Place> places_;
    nlohmann::json placesMessage() const;
    void sendPlaces();  // to every paired page
    bool handlePlaces(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // Songs in a folder (SongFolders.h): only the Togeda window's connection.
    std::unique_ptr<SongFolders> songs_;
    std::unique_ptr<AppState> state_;  // AppState.h: the window's connections only
    std::unique_ptr<KeptStore> kept_;  // KeptStore.h: the page's offline store, through Studio
    std::unique_ptr<SignIn> signIn_;   // SignIn.h: made with state_
    std::unique_ptr<DocStore> docs_;   // DocStore.h: projects' working copies for the native editor
    std::unique_ptr<SongWorker> signInWork_;  // its HTTP calls, off the main thread; after signIn_, so it ends first
    bool handleAppState(const SessionPtr& sp, const std::string& t, const nlohmann::json& msg);
    // The window's media made here (MediaStore.h): its own connection, let in with mediaKey_ (given only to the
    // window's own authenticated page); mediaConns_ under ioMutex_, as binary frames come on I/O threads.
    std::unique_ptr<MediaStore> media_;
    std::string mediaKey_;
    std::set<int> mediaConns_;
    // Zipping song files and hashing sounds, in order, off the main thread (made when first needed).
    std::unique_ptr<SongWorker> songWork_;
    // A job on songWork_ whose answer (made on the main thread) goes to connection `conn`, if it's still there.
    void songJob(int conn, std::function<std::function<nlohmann::json()>()> job);
    // The window's open projects, one per page: each tab of the window is its own page (Leo 2026-11-30, project
    // tabs), and every open one keeps its heartbeat so agents' edits reach it live.
    struct OpenSong {
        std::string project;
        bool inbox = false;    // its page answers agents' inbox (songCheck {inbox: true}): only then a heartbeat
        bool dirty = true;     // its edits not in the song file yet (songDirty), in the heartbeat
        size_t inboxSeen = 0;  // asks waiting at the last look (the page is told when there are new ones)
        fs::path dir;          // the folder its .togeda was opened from in place (songOpen `dir`), when not the one kept by id
    };
    std::map<int, OpenSong> openSongs_;  // by connection
    int songFront_ = 0;                  // the page in front (songFront, else the last songOpen): its folder for save sheets
    void songEnd(int conn);              // a page's project closes: its heartbeat ends unless another page has it
    int songConnOf(const std::string& project) const;  // the page that has the project open, 0 when none
    // The folder a page's project writes to: the one its file was opened from (a second copy of a project open in
    // another tab exports, prints and beats in its own folder), else the project's folder kept by id.
    fs::path songFolderOf(int conn, const std::string& project) const;
    fs::path openedDir_;      // the folder of the last .togeda opened from the Finder (SongFolders::adopt)
    std::string openedName_;  // ... and its file's name (the project it opens has that name)
    double openedAt_ = 0;  // ... and that song (agents see a heartbeat in its folder, SongFolders::heartbeat)
    bool handleSongs(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // Files opened from the Finder (offerFile): waiting for the window, then
    // readable by token until the app quits.
    struct Offer {
        std::string token, kind, name;
        fs::path file;
    };
    std::vector<std::string> offersWaiting_;
    std::map<std::string, Offer> offers_;
    // Files on their way in for Apple's decoders (rec 9), by job: who sends it, where, how much came.
    struct Convert {
        int conn = 0;
        fs::path dir, file;
        uint64_t size = 0, got = 0;
    };
    std::map<int, Convert> converts_;
    // The voice note the app records (rec 16): who asked, and where (empty: none).
    int voiceConn_ = 0;
    fs::path voiceFile_;
    bool handleOpens(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // Quick copies of a song's sounds (cloud upload pick 5): who waits for one being made.
    std::map<std::string, std::vector<std::pair<int, nlohmann::json>>> quickWaiting_;
    bool handleQuick(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // The app uploads a shared project's audio from its folder (Uploads.h, cloud upload pick 6).
    std::unique_ptr<Uploads> uploads_;
    std::shared_ptr<std::atomic<bool>> uploadsQueued_ = std::make_shared<std::atomic<bool>>(false);
    int uploadsPausedBy_ = 0;  // the window's connection while it exports (songUploadsPause)
    void startUploads();
    nlohmann::json uploadsMessage() const;
    bool handleUploads(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // Ask Agent (Leo 2026-11-28, "try it"): Claude Code run headless on a project's folder for one comment.
    std::map<std::string, std::shared_ptr<std::atomic<bool>>> agentRuns_;  // thread -> its cancel flag, while it runs
    bool handleAgents(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    // Mixes and stems made in the app (NativeExport.h): the one running, by job id.
    struct ExportRun {
        int conn = 0;
        std::shared_ptr<std::atomic<bool>> cancel;
        bool read = false;  // a picture read (pictureRead): runs beside an export
        bool audio = false;  // a Commit's print into Audio Files: up to kAudioAtOnce run side by side
    };
    static constexpr int kAudioAtOnce = 4;  // the page's commit.ts AT_ONCE
    std::map<int, ExportRun> exports_;
    std::shared_ptr<HardwareHub> mic_;  // setMic
    std::map<std::string, fs::path> picked_;  // "<project>/<file name>" (or the name alone) -> where it is (picked())
    std::vector<std::pair<std::string, fs::path>> local_;  // "<file name>\n<size>" -> where it is (seenLocal), oldest first
    std::map<int, std::set<fs::path>> parts_;  // a connection's exportSave files still coming (.part)
    void loadPicked();
    int nextExport_ = 1;
    bool handleExport(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    bool processRun(const SessionPtr& s, const nlohmann::json& msg, const nlohmann::json& req, const std::string& project);
    bool pictureRead(const SessionPtr& s, const nlohmann::json& msg, const nlohmann::json& req, const std::string& project);
    // The native engine (NativeEngine.h): how the Togeda window always plays (Native since B1).
#if DAW_BRIDGE_NATIVE
    std::unique_ptr<NativeEngine> native_;
    std::unique_ptr<NativeOut> nativeOut_;
    NativeEngine::Take nativeTake_;               // the last take, until the page has read it
    std::shared_ptr<HardwareHub> nativeSpeaker_;  // tests: the loop gear the null output plays into
#endif
    int nativeConn_ = 0;           // the window's connection that turned it on
    std::string nativeProject_;    // whose song folder it plays from
    std::set<std::string> nativeMissing_;  // said once
    bool nativePlayed_ = false;            // the last state sent said it played
    bool nativeSounded_ = false;  // a meter moved in the last state sent while stopped
    int nativeOutVersion_ = 0;             // the output's info last sent
    long nativeOver_ = 0;                  // the output's overloads, and the engine's late plug-in blocks, last seen
    int nativeLate_ = 0;
    int nativeLinkLate_[64] = {};  // each engine link's late blocks, last seen (daw::kBridgeLinks of them)
    DropBlame nativeBlame_;        // which plug-in a dropout comes from (recs 19)
    bool handleNative(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    std::map<std::string, int> nativeLinks_;  // track id -> engine link, as the page last said
    void wireNative(const Session& s);
    std::set<std::string> nativeFocus_;  // tracks the person is touching (nativeFocus)
    void focusNative();
    void latencyNative();
    void thruNative(const Session& s);
    // Low Latency Monitoring (rec 4, `nativeLowLatency`): while on, the tracks named (the armed one and Main) play
    // without plug-ins over `max` frames of latency. Kept so chains made later get it too (wireNative).
    bool lowOn_ = false;
    int lowMax_ = 240;
    std::set<std::string> lowTracks_;
    std::vector<std::string> lowLatencyNative(const Session& s);
    void nativeOff();
    nlohmann::json nativeOutJson() const;
    void flushNative();
    // The output went away or came back, or the Mac slept or woke (NativeOut::Event, recs 24): main thread.
    void nativeOutEvent(int event, int generation);
    int nativeOutGen_ = 0;

    // MIDI (Midi.h). Ports are open while a paired page wants them; input
    // goes to one page only, the one last clicked in (midiFocus).
    std::unique_ptr<MidiPorts> midi_;
    std::set<std::string> midiOffIn_, midiOffOut_;  // switched off by the person; saved
    std::map<std::string, std::string> midiIn_, midiOut_;  // ports there now -> "" when open, else why not
    int midiOwner_ = 0;                                   // connection id
    std::mutex midiMutex_;
    std::vector<std::pair<std::string, std::vector<uint8_t>>> midiQueue_;  // from MIDI threads, for flushMidi
    std::vector<double> midiAt_;  // when each came in (nowMs), so the page can place what was played
    bool midiFlushing_ = false;                           // under midiMutex_
    bool refreshMidi();
    void flushMidi();
    void sendMidiPorts();
    void sendMidiOwner();
    bool handleMidi(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);

    // Outboard gear (Hardware.h): "hwStatus" and "hwPick"; a slot's "hw" is with the slot commands.
    std::shared_ptr<HardwareHub> hardware_;
    bool handleHardware(const SessionPtr& s, const std::string& t, const nlohmann::json& msg);
    nlohmann::json hardwareStatus();
    // postMain, skipped once the bridge is gone. Holds its own copy of postMain, so a thread that still
    // holds it after the bridge is destroyed never reaches into the bridge.
    std::function<void(std::function<void()>)> onMain_;
    uint64_t nextRequest_ = 0, nextSlotSerial_ = 0;  // main thread: plug-in requests and slots made

    std::map<int, SessionPtr> sessions_;  // main thread
    // I/O threads look streams up here.
    mutable std::mutex ioMutex_;
    std::map<int, std::map<int, std::shared_ptr<Chain>>> streams_;  // connection -> stream -> chain

    std::thread ticker_;
    std::atomic<bool> quit_{false};
    double lastCpuMs_ = 0, lastCpuWall_ = 0, cpu_ = 0;
    double lastNetMs_ = 0, net_ = 0;  // streaming share of cpu_
    std::shared_ptr<std::atomic<bool>> alive_ = std::make_shared<std::atomic<bool>>(true);
};

}  // namespace bridge
