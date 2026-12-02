// Songs in a folder, like a Pro Tools session (Togeda for Mac, rec 3 of the
// offline-first plan, Leo 2026-11-08). The Togeda window keeps a copy of each
// song it opens in ~/Music/Togeda/<Song name>/, so it shows in Finder and Time
// Machine backs it up:
//
//   <Song name>.togeda   the song with its whole history (a Loro snapshot)
//   Audio Files/         the song's audio as it came in, one file per sound
//   Picture/             the song's video, as an agent's `togeda picture --attach`
//                        puts it; the window links it from there (songPicture)
//   Bounced Files/       where the window's exports offer to save
//   Backups/             <Song name> <date time>.togeda, at most one per 5
//                        minutes, the newest 10
//   Alternatives/<Alt>/  each alternative of the song (Leo 2026-11-30, "need
//                        better version control to avoid this spam", recs 1-6):
//                        <Alt>.togeda, its own Backups/ and a .togeda-alt.json
//                        ({project, altOf, name}) that tells which song it is;
//                        it shares the song's Audio Files, Bounced Files and
//                        Picture, so one song stays one folder in the Finder
//
// It's a copy: the window's browser storage stays the working copy and every
// edit still goes to the server. Only the window's own connection may write
// (Bridge::handleSongs); every name is cleaned (safeName) and every path stays
// under the root.
//
// Which folder is which song is kept by project id in song-folders.json in
// Bridge's data folder, so renaming the song renames its folder (and its
// .togeda file) instead of starting a new one.
#pragma once

#include <condition_variable>
#include <cstdint>
#include <deque>
#include <functional>
#include <mutex>
#include <thread>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

constexpr size_t kSongChunk = 4u << 20;               // bytes per write message (base64 grows it by a third)
constexpr uint64_t kMaxSongFile = 16ull << 30;        // larger files aren't written
constexpr double kBackupEverySec = 5 * 60;
constexpr size_t kBackupsKept = 10;

// A file or folder name from a song's or a file's name: no / \ : or control
// characters, no leading dots or spaces, no trailing dots or spaces, at most
// 100 bytes (cut on a UTF-8 character boundary); `fallback` when nothing is left.
std::string safeName(const std::string& name, const std::string& fallback);

// One thread that runs the songs' slow file work in order (zipping a song file, hashing a sound), so the main
// thread doesn't wait on the disk; each job posts its answer back to the main thread itself.
class SongWorker {
public:
    SongWorker();
    ~SongWorker();  // finishes the job running, drops the rest
    void post(std::function<void()> job);

private:
    std::mutex mutex_;
    std::condition_variable cv_;
    std::deque<std::function<void()>> jobs_;
    bool quit_ = false;
    std::thread thread_;
};

class SongFolders {
public:
    SongFolders(fs::path root, fs::path index);

    // The song's folder, made the first time and renamed with the song (when
    // the new name is free). Empty, with `error`, when it can't be made.
    // `altOf`: the project is an alternative of that song, kept in its folder's
    // Alternatives/<name>/ (the song must have a folder here). A project this
    // index doesn't know, or whose folder is gone, that a .togeda-alt.json names
    // (an agent's `togeda alt` or `togeda fold`) becomes that alternative.
    // The song's folder is returned either way: Audio Files, Bounced Files and
    // Picture are the song's.
    fs::path open(const std::string& project, const std::string& name, std::string& error, const std::string& altOf = "");
    // The song this project is an alternative of, "" for none.
    std::string altOf(const std::string& project) const;
    // The folder its song file, Backups and agents' files (.togeda-window,
    // .togeda-inbox) are in: the song's folder, or an alternative's own.
    fs::path songDir(const std::string& project) const;
    // A song's alternatives: those this index keeps and those an agent made
    // there (found by their .togeda-alt.json), with their song files.
    struct Alt { std::string project, name; fs::path file; };
    std::vector<Alt> alternatives(const std::string& project) const;
    // Combine into One Project (rec 5): `project` (a song of its own here)
    // becomes the alternative `name` of `into`. Its song file and Backups go to
    // into's Alternatives/<name>/, its sounds into into's Audio Files (the same
    // sound once), Bounced Files into Bounced Files/<name>/, Picture into
    // Picture, its own alternatives go along; what's left of its folder goes to
    // the Trash (`trash`). False, with `error`, when it can't.
    bool fold(const std::string& project, const std::string& into, const std::string& name, std::string& error);
    // An alternative deleted for good (Empty Trash): its folder goes to the
    // Trash and the index forgets it. False, with `error`, for a song with a
    // folder of its own (those keep it, as before).
    bool forget(const std::string& project, std::string& error);
    // Moves a file or folder to the system's Trash: the app sets it (the Mac's
    // and Windows' own); unset, it goes to <root>/.Trash/ (headless, tests).
    std::function<bool(const fs::path&)> trash;
    // Hashes of the song's audio already in Audio Files (and still there).
    std::vector<std::string> have(const std::string& project) const;
    fs::path folder(const std::string& project) const;
    // A sound of the song in Audio Files, by its SHA-256; empty when it isn't there.
    fs::path audioFile(const std::string& project, const std::string& hash) const;
    // Stop Sharing (cloud upload pick 7): the song made from `from` on this
    // Mac takes over its folder, its Audio Files and its lock. False when
    // `from` has no folder or `to` already has one.
    bool move(const std::string& from, const std::string& to);
    // Lock to This Mac (cloud upload pick 8): the app never uploads anything
    // of a locked song (Bridge::handleUploads, handleQuick).
    void setLocked(const std::string& project, bool on);
    bool locked(const std::string& project) const;
    // A .togeda opened from a folder under the root that no project here keeps: a project this app
    // has no folder for yet takes that folder, instead of a new "<name> 2" beside it (Leo 2026-11-28: opening a
    // folder an agent made gave "labit demo score 2" … "8", so edits went where the agent wasn't looking). Its
    // song file is named after the folder, as every project's here. False when it can't.
    // `anywhere` (the native app, which opens a .togeda in place, Leo 2026-12-02 "fix and look for more"): a folder
    // outside the root is kept too, by its whole path, and never renamed, so exports, commits and sounds land in the
    // folder the project was opened from.
    bool adopt(const std::string& project, const fs::path& dir, const std::string& name, bool anywhere = false);
    // A project this app keeps, opened from another folder no project keeps (an agent's copy of its folder):
    // that folder becomes the project's, so one project stays one folder (Leo 2026-11-28, "it should not open
    // tons of scores projects"). Its sounds are copied in again as needed. False when it can't.
    bool relink(const std::string& project, const fs::path& dir, bool anywhere = false);
    // The song whose folder `dir` is (a .togeda opened from the Finder), "" for none.
    std::string projectAt(const fs::path& dir) const;
    const fs::path& root() const { return root_; }

    // One piece of a file, in order: the song file ("song": <Song name>.togeda,
    // the song with its comments and plug-in settings) or a sound ("audio",
    // with its hash and file name). The last piece puts the file in place;
    // `done` then. A sound already there is `skipped` (and done).
    struct Chunk {
        std::string project, kind, hash, name;
        uint64_t offset = 0, size = 0;
        std::vector<uint8_t> data;
    };
    // Kind "part" (rec 21, the .togeda written by the app): a piece of what the next song file holds, by its name in
    // it ("song.loro", "comments.loro", "plugins/<sha256>"), kept aside until assemble().
    // `verify` (main thread callers that hash elsewhere): a sound's last piece isn't hashed here; it's filled in
    // and the call returns true with `done` false, and placeWritten puts it in place once hashed (SongWorker).
    struct Written { std::string project, hash, name; fs::path part; };
    bool write(const Chunk& c, bool& done, bool& skipped, std::string& error, Written* verify = nullptr);
    // A sound write() left to verify: `matched` (its bytes are its hash) puts it in Audio Files, else drops it.
    bool placeWritten(const Written& w, bool matched, std::string& error);

    // The .togeda written by the app (Leo 2026-11-30, rec 21): the window sends only the song and its comments, and
    // the plug-in settings the song file here doesn't hold yet, instead of the whole file each time.
    // partsNeed: which of `plugins` (sha256s) the window must send (the rest are in the song file now, checked);
    // it starts a new set of parts. assemble: the new song file from the parts and the old file's settings, put in
    // place as a written song file is (seen, a backup). False with `error` when a part or a setting is missing.
    std::vector<std::string> partsNeed(const std::string& project, const std::vector<std::string>& plugins);
    bool assemble(const std::string& project, const std::string& name, bool comments, const std::vector<std::string>& plugins,
                  std::string& error);
    // assemble() in three steps, so the zip is written off the main thread: start (main thread: what goes in),
    // build (any thread: the new file beside the old one, nothing of this index read), finish (main thread: put in
    // place, seen, a backup).
    struct Assembly {
        std::string project, head;
        fs::path parts, old, part;
        bool comments = false;
        std::vector<std::string> plugins;
        std::set<std::string> kept;
    };
    bool startAssemble(const std::string& project, const std::string& name, bool comments, const std::vector<std::string>& plugins,
                       Assembly& a, std::string& error);
    static bool buildAssembly(const Assembly& a, std::string& error);
    bool finishAssemble(const Assembly& a, std::string& error);
    // A sound the app made itself (Commit Track, Consolidate, Render with Plug-in in the app, NativeExport.h):
    // the whole file `from` (with its sha256) moved into Audio Files under a free name like `name`, and kept as the
    // song's, so the window's own copy of it is skipped. Its place, or empty with `error`.
    fs::path placeAudio(const std::string& project, const fs::path& from, const std::string& hash, const std::string& name, std::string& error);

    // Edits from outside the window (headless agents, web/scripts/headless/togeda.ts,
    // Leo 2026-11-28): the song file as this app last wrote or saw it is
    // remembered (its size and time); another writer changed it when it differs.
    // The window brings those edits in before it writes again (Bridge songCheck).
    bool changedOutside(const std::string& project) const;
    // The song file as it is now counts as seen.
    void seen(const std::string& project);
    // The song file's path, empty when there's none.
    fs::path songPath(const std::string& project) const;
    // Sounds another writer put in Audio Files: hashed and listed as the song's
    // (as if the window had written them), by file name.
    std::vector<std::string> adoptAudio(const std::string& project);

    // Agents and the open window (Leo 2026-11-28, "do recs" on syncing headless with the app): while the window
    // has the project open, `togeda` sees a heartbeat file in its folder (.togeda-window: this app's process and
    // the time, written at most once a second while the window looks), and asks through .togeda-inbox/ instead of
    // writing the song file: "<id>.flush" (write the song now, so I read your latest) or "<id>.togeda" (my edits:
    // bring them in and write). The window answers each with "<id>.done" ("ok" or why not).
    // kind "flush", "edit" or "ask" (a question for the window as JSON, its body: selection, show; agent comms)
    struct InboxItem { std::string id, kind; fs::path file; std::string body; };
    // inbox: the page answers the inbox; dirty: the window has edits not in the song file yet (agents skip asking
    // for a save when it hasn't, headless speed rec 2).
    void heartbeat(const std::string& project, bool inbox = true, bool dirty = true, const fs::path& at = {});  // `at`: a copy's own folder
    // How many asks wait in the project's inbox now (the app tells the window at once, rec 1).
    size_t inboxWaiting(const std::string& project) const;
    void heartbeatEnd(const std::string& project, const fs::path& at = {});  // the window closed it
    std::vector<InboxItem> inbox(const std::string& project) const;
    // The window took (or couldn't take) an inbox item: it goes, and "<id>.done" says how it went.
    void inboxDone(const std::string& project, const std::string& id, const std::string& answer);
    // The window's live events for agents (`togeda watch --window`): one JSON line each in .togeda-events.jsonl,
    // the newest 1 MB kept.
    void event(const std::string& project, const std::string& line);

    // Seconds since 1970; tests set their own clock.
    std::function<double()> now;

private:
    struct Song {
        std::string folder;                        // its folder's name under the root, or a whole path (adopt anywhere)
        std::string name;                          // the song's name (cleaned) when the folder was named
        std::map<std::string, std::string> audio;  // hash -> file name in Audio Files
        double lastBackup = 0;
        bool locked = false;
        int64_t seenTime = 0;   // the song file's modification time (file clock ticks) when last written or seen
        uint64_t seenSize = 0;
        // An alternative (Alternatives/<alt>/ in the song's folder): `folder` is then the song's folder as it was
        // last seen, the song's own entry wins while there is one; its sounds are kept in the song's `audio`.
        std::string alt, altOf;
        // Plug-in settings known to be in the song file as it was at keptTime and keptSize (in memory: checked once
        // after a launch or another writer's change, then trusted while the file stays as this app wrote it).
        std::set<std::string> kept;
        int64_t keptTime = 0;
        uint64_t keptSize = 0;
    };
    void load();
    void save() const;
    // The song's folder name (an alternative's song's), the folder its file is in, and whose audio list is shared.
    const std::string& base(const Song& s) const;
    fs::path dirOf(const Song& s) const;
    Song& pool(Song& s);
    const Song& pool(const Song& s) const;
    std::string freeAltName(const std::string& folder, const std::string& want, const std::string& project) const;
    void writeAltNote(const Song& s, const std::string& project) const;
    // A .togeda-alt.json in some song's Alternatives/ naming this project: becomes its entry. False when none.
    bool findAlt(const std::string& project);
    bool toTrash(const fs::path& p);
    fs::path songFile(const Song& s) const;
    std::string stem(const Song& s) const;  // its song file's name without .togeda
    void backup(Song& s);
    void markSeen(Song& s) const;
    std::string freeFolderName(const std::string& want, const std::string& project) const;

    fs::path root_, index_;
    std::map<std::string, Song> songs_;  // by project id
};

}  // namespace bridge
