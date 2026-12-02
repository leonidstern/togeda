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
//   Backups/             the project's backups (the app writes them)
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
    // The folder its song file and Backups are in: the song's folder, or an alternative's own.
    fs::path songDir(const std::string& project) const;
    // Hashes of the song's audio already in Audio Files (and still there).
    std::vector<std::string> have(const std::string& project) const;
    fs::path folder(const std::string& project) const;
    // A sound of the song in Audio Files, by its SHA-256; empty when it isn't there.
    fs::path audioFile(const std::string& project, const std::string& hash) const;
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

    // A sound the app made itself (Commit Track, Consolidate, Render with Plug-in in the app, NativeExport.h):
    // the whole file `from` (with its sha256) moved into Audio Files under a free name like `name`, and kept as the
    // song's, so the window's own copy of it is skipped. Its place, or empty with `error`.
    fs::path placeAudio(const std::string& project, const fs::path& from, const std::string& hash, const std::string& name, std::string& error);
    // Sounds another writer put in Audio Files (an agent's import, a project `togeda new` made): hashed and listed as
    // the song's, by file name.
    std::vector<std::string> adoptAudio(const std::string& project);

private:
    struct Song {
        std::string folder;                        // its folder's name under the root, or a whole path (adopt anywhere)
        std::string name;                          // the song's name (cleaned) when the folder was named
        std::map<std::string, std::string> audio;  // hash -> file name in Audio Files
        bool locked = false;
        // An alternative (Alternatives/<alt>/ in the song's folder): `folder` is then the song's folder as it was
        // last seen, the song's own entry wins while there is one; its sounds are kept in the song's `audio`.
        std::string alt, altOf;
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
    std::string freeFolderName(const std::string& want, const std::string& project) const;

    fs::path root_, index_;
    std::map<std::string, Song> songs_;  // by project id
};

}  // namespace bridge
